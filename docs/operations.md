# Operations

One document for running Community Lyrics: release, migrations, backup and restore, incidents, dashboards,
legal workflows, capacity, limitations, and the scorecard against every phase gate.
Commands assume the compose stack in `deploy/` (`docker compose -f deploy/docker-compose.yml …`).

## Release checklist

1. `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `make test-rust`, `make web-lint web-typecheck web-test`, `make e2e` all green on the commit to ship.
2. `cargo audit` (config: `.cargo/audit.toml`) and `cd web && npm audit --omit=dev` report nothing new. Every accepted advisory is listed in the limitations register below.
3. `make openapi api-types-check`: the committed contract matches the code.
4. `scripts/restore-drill.sh` against a copy of production data passes (see Backup and restore).
5. `scripts/load.sh` on a production-like machine meets the SLOs below, or the miss is written down.
6. Read the new migrations (forward-only; see Migrations). Anything that rewrites a large table needs its own plan.
7. Take a backup (`scripts/backup.sh`), note its checksum, then `git pull && docker compose … up -d --build`.
8. After deploy: `/readyz` is 200 with the new `migration_version`; scrape `/metrics`; register a test account and confirm the verification email arrives; publish a test lyric and confirm the public page and search show it.
9. Rollback = redeploy the previous image. A migration is never rolled back; the previous release must run on the new schema (additive changes only), otherwise restore from the backup taken in step 7.

## Configuration that matters in production

| Variable | Purpose |
| --- | --- |
| `COOKIE_SECURE=true` | Session cookie is `HttpOnly; SameSite=Lax; Secure`. Never set false outside local development. |
| `SMTP_URL`, `MAIL_FROM` | Without them the worker logs that an email happened and sends nothing: nobody can verify an account. |
| `METRICS_TOKEN` | Enables `/metrics` (404 when empty). Not routed through web; scrape inside the compose network. |
| `REVALIDATE_SECRET` | Lets the worker drop cached pages when lyrics or URLs change. |
| `AUTH_RATE_PER_MIN`, `SEARCH_RATE_PER_MIN` | Per client and minute. Behind Cloudflare the client is `cf-connecting-ip`. |
| `DB_MAX_CONNECTIONS` | Per API replica. Replicas × this, plus workers × `WORKER_DB_MAX_CONNECTIONS` (2), must stay under Postgres `max_connections`. |
| `DB_MIN_CONNECTIONS`, `DB_ACQUIRE_TIMEOUT_SECS`, `DB_IDLE_TIMEOUT_SECS`, `DB_MAX_LIFETIME_SECS` | Pool upkeep (defaults 1, 5, 600, 1800); see Connections. |

## Connections

Every process keeps its connections and reuses them.

| From → to | How |
| --- | --- |
| API and worker → Postgres | One pool per process (`infrastructure::db::pool_options`). Broken idle connections are replaced before use. |
| Browser → web → API (`/api/v1`) | Next's proxy keeps connections to the API open. |
| Web server rendering a page → API | Node's `fetch` keeps connections open. |
| Worker → web (cache refresh) | One HTTP client; idle connections are dropped after 4 s, before Node closes them. |
| Worker → mail server | lettre's SMTP pool. |
| API → Google sign-in, Turnstile | One HTTP client each, created at start-up. |

**One connection per request at a time.** Code must release a pooled connection before asking for another; holding one while waiting for a second lets enough simultaneous requests use up the pool against themselves. Every API test runs the app on a pool of one connection (`tests/common`), so such a path fails the tests.

sqlx's built-in pool is all the pooling this app needs: no external pooler such as PgBouncer is used. One would only matter if the pools of many API and worker instances added up to more than Postgres' `max_connections`; in transaction mode, sqlx's prepared-statement cache would then have to be dealt with first.

## Migrations (runbook)

- Forward-only, numbered in `migrations/`. The `migrate` service runs before `api` and `worker` start; `api` serves `/readyz` 503 until the schema is current, so a half-migrated database never takes traffic.
- Write migrations so the previous release still works on the new schema: add columns nullable or with defaults, add tables and indexes, never rename or drop in the same release that stops using the old name.
- Large index builds: use `CREATE INDEX CONCURRENTLY` in a migration of its own (sqlx runs each file in a transaction unless it is a single statement marked `-- no-transaction`).
- Before applying in production: `make migrate-from-zero` (every migration applies to an empty database) and run the restore drill on a recent backup restored into staging with the new migrations applied.
- If a migration fails: the `migrate` container exits non-zero, `api` does not start, and the old containers keep serving the old schema. Fix forward with a new migration; do not edit an applied one (its checksum is recorded and the migrator refuses).

## Backup and restore

- `scripts/backup.sh [dir]`: custom-format `pg_dump` plus a SHA-256 file. Schedule it (cron on the host or a sidecar) at least daily; keep copies off the database host. Recovery point = last dump; recovery time = restore time below plus DNS/redeploy.
- `scripts/restore-drill.sh`: dumps `LYRICS_DATABASE_URL`, restores into a scratch `lyrics_restore_drill`, and fails unless migrations and checksums match, every table has the same row count, the append-only triggers and the primary-per-slot index exist, and history edits are still refused. Run it monthly and before every release that touches the schema. It refuses any database not named `lyrics_*`.
- Real restore: stop `api` and `worker`, create an empty database, `pg_restore --no-owner --dbname=… file.dump`, run `lyrics-api migrate` (applies anything newer than the backup), start the services, then check `/readyz`. Search documents, slugs and unprocessed outbox events are ordinary tables, so they return with the dump and the worker resumes where it stopped. Cached pages in `web` are not in the dump: restart `web` (or wait out the 5 minute cache) so no page outlives its data.

## Incident runbook

First look, always: `docker compose … ps`, then `curl -s http://api:8787/readyz` from inside the network, then the structured logs. Every request carries `x-request-id` (echoed in the response, in problem bodies as `request_id`, and in every log line as `request_id`): ask the reporter for it and `grep` the logs for that one id across `web`, `api` and `worker`.

### API down
`ps` shows `api` restarting or unhealthy. `logs api | tail`: exit 78 means a configuration error (the message names the variable); a migration or database error means see Database unreachable. Redeploy the previous image if a new release is the cause.

### Database unreachable
`/readyz` returns 503 `database_unavailable` and `lyrics_up_database` is 0. Check `db` is up and its disk is not full. The API recovers by itself when Postgres returns (the pool reconnects); nothing to restart. Reads of cached pages keep working at the web tier for up to 5 minutes. If the data is lost or corrupt, follow Backup and restore.

### Elevated 5xx
Group by route in the latency histogram (`status=~"5.."`). One route: read its handler's log lines by request id. All routes: database or pool (below). After a release: redeploy the previous image first, investigate second.

### Slow reads
Check `lyrics_db_pool_connections{state="idle"}`: zero idle for minutes means the pool is saturated; raise `DB_MAX_CONNECTIONS` (keep replicas × value under Postgres `max_connections`) or add API replicas. Otherwise check Postgres (`pg_stat_activity`, `pg_stat_statements` if enabled) for a slow query, and run `EXPLAIN (ANALYZE)` on it against production-sized data before adding an index.

### Outbox backlog
`lyrics_outbox_oldest_pending_seconds` is climbing. `logs worker`: a repeating `event failed` line names the topic and error. Email topics failing means SMTP is unreachable or rejecting: fix SMTP, the events retry with backoff and nothing is lost. `search.reindex` failing means a database error. A poisoned event never blocks others (each is leased and retried independently). To inspect: `SELECT topic, attempts, last_error FROM outbox WHERE processed_at IS NULL ORDER BY created_at LIMIT 20`. Scale the worker with `up -d --scale worker=2`: leases are exclusive, so replicas never process the same event concurrently.

### Abuse
Sustained 429s: find the client in the proxy logs (Cloudflare analytics shows the source). Per-client limits are in the API; for a determined attacker block at Cloudflare. Spam in content: tighten `community-settings` (admin UI/API: blocked terms, link limits, rate limits) without a deploy; take it down with **Remove** on the page, or disable the account (see Moderation and accounts).

### Content incidents
Pending or private text visible publicly is a severity-1 incident: take the affected route offline at the proxy, then find the leak with the isolation suite (`cargo test -p api --test isolation`), fix, and purge `web` caches by restarting it. Record it in the audit log notes and tell the affected contributors.

## Dashboards (build these in Grafana from the Prometheus metrics)

1. **Traffic and errors**: request rate by route template; 4xx and 5xx rate; 429 rate.
2. **Latency**: p50/p95/p99 by route group (public read, search, typeahead, write) with the SLO lines from the capacity table.
3. **Database**: pool total/idle, `lyrics_up_database`, Postgres connections and slow queries (postgres exporter).
4. **Worker**: outbox pending, retrying, oldest pending age.
5. **Moderation and legal** (from SQL, via Grafana's Postgres data source): open reports, open legal notices, open appeals, oldest age of each. These are queue-health numbers, not alerts.
6. **Edge**: Cloudflare cache hit ratio, origin 5xx.

Alert rules: `deploy/alerts.yml` (each carries a runbook link to the sections above).

## Legal workflows

- **Policies** are public pages in both locales: `/legal/terms`, `/legal/privacy`, `/legal/content-policy`, linked from every page footer. They are working drafts: have a lawyer review them before launch (register item L1).
- **Notice** (copyright complaint, other content complaint, privacy request): `/legal/notice` or `POST /api/v1/legal/notices`. No account needed; rate limited per client; the filer must confirm good faith; only a *published* contribution can be named (an unknown and a pending id answer the same, so a notice cannot probe for private submissions). The filer gets a reference (`LN-…`); contact details are visible only to staff.
- **Decision** (moderator, `/moderation/legal`): `takedown` withdraws the public pointer of the contribution (revisions are untouched), promotes the oldest remaining published alternative if it was the primary, queues search/cache invalidation, and is audited as `contribution.taken_down`. `reject` or `close` record the outcome. A notice is decided once (409 otherwise). Privacy requests cannot take content down; handle the data request by hand (below) and `close` with a note.
- **Appeal**: only the contributor of a taken-down work (`POST /api/v1/legal/notices/{id}/appeal`; anyone else sees 404). One open appeal per notice; contributors file it under **My contributions**. An **admin who did not decide the takedown** decides it (`/admin/legal`); upholding republishes exactly the withdrawn revision (as an alternative if the slot got a new primary) and audits `contribution.reinstated`. Refused staff attempts are audited as `moderation.denied`.
- **Privacy request handling (manual, target 30 days)**: export = the user's row, contributions, comments, ratings, bookmarks, reports (SQL, by user id). Erasure = delete the account's personal data (email, display name, sessions) and keep published contributions under an anonymised author so revision history stays intact; record the action in the audit log. Notices from the filer are kept for 24 months as evidence, then deleted.
- **Counter-notice for non-contributors** is not modelled (register item L2).

## Moderation and accounts (migration 0025)

**Nothing is deleted.** Taking something down changes the record so the public no longer sees it and writes a row to `content_removals` (who, why, and what is needed to put it back). `/moderation/removed` lists these and restores them. Articles are the exception: deleting one is permanent.

| Removed | What happens | Restoring |
| --- | --- | --- |
| Song | Hidden from everyone but moderators; its lyrics come down with it | Lyrics return with it |
| Lyric | Withdrawn; the next published alternative becomes primary | Refused while its song is removed |
| Artist, album | Hidden and taken off the songs that used it | Put back on those songs (an album only where no other has been chosen since) |
| Picture | Withdrawn, files kept | Refused if another picture has taken its place |
| Comment | Hidden, and can be appealed. Removed on its own it costs its author reputation (not when removed by disabling the account) | Reputation returns |
| Translated or alternative name | Marked rejected | Previous review state returns |

- **What the public can find:** a song is listed and searchable once it has published lyrics. Until then only its creator and moderators see it in lists; a signed-in member can open it by its address. An artist or album whose songs are all unlisted is not searchable.
- **Disabling an account** ends its sessions and asks what happens to the person's contributions: **keep** them, remove **all** of them, or **choose**. “All” leaves songs, artists and albums that other people's work depends on, and rejects the person's corrections and proposals still waiting for review. Ratings, reactions, and details filled in on other people's songs are not reverted. Disabling an already disabled account removes more.
- **Enabling** it offers the removals still in force, with those made during disabling ticked. Any that cannot come back yet (for example lyrics of a song that is still removed) stay in the list and are reported.
- A removal does not stop an active user from adding similar content again; disable the account for that.
- **Merging songs** (admins) moves lyrics, credits, tags and names to the surviving song, fills its empty details, and redirects the old address. It cannot be undone.

## Capacity and SLOs

Reproduce: `scripts/load.sh` (release build, fresh `lyrics_load` database, API + worker + Next, 300 seeded songs, 20 s per workload, 16 concurrent clients; writes `load-report.json`; `ENFORCE=1` exits non-zero on a miss). Raw result of the run recorded here: `docs/load-report.json`.

These figures were measured before songs became a single record (migration 0024) and have not been re-measured; a write now saves a song with one set of lyrics.

Machine: 5 cores, 6 GB, Postgres and the load generator on the same box (so numbers are pessimistic for the server and optimistic for the network). Release build.

| Workload | SLO (p95) | Measured p95 | p50 | Throughput | Errors |
| --- | --- | --- | --- | --- | --- |
| Public read (`GET /contributions/{id}`, `/songs/{id}/contributions`) | 150 ms | 8.0 ms | 3.7 ms | 3,647 req/s | 0 |
| Search (`GET /search`) | 300 ms | 267 ms | 193 ms | 86 req/s | 0 |
| Typeahead (`GET /search/suggest`, many client IPs) | 100 ms | 79.5 ms | 54 ms | 310 req/s | 0 |
| Write (`POST /songs`, 6 signed-in writers) | 400 ms | 17.5 ms | 8.3 ms | 625 req/s | 0 |
| Public page (`/en/song/{slug}`, warm ISR) | 400 ms | 269 ms | 223 ms | 71 req/s | 0 |
| Public page, first render (cold ISR, 4 at a time) | none | 113 ms | 70 ms | — | 0 |

Error budget: under 0.5% non-429 errors per workload. Run-to-run variance on this shared box is about ±30% on search and typeahead (three runs: search p95 236–309 ms, typeahead 79–129 ms), so the two tightest SLOs are met with little margin here and should be re-measured on production hardware.

**What was measured before changing anything.** Search was the slowest API workload. Its candidate query takes about 3 ms on its own (`EXPLAIN ANALYZE`, 1,299 documents), and raising the database pool from 10 to 30 connections did not help (search p95 236 → 260 ms, typeahead 87 → 125 ms), so neither the SQL nor the pool is the bottleneck on this box: with 16 clients on 5 cores shared with Postgres, Node and Next, latency is CPU contention. No optimisation was made: there is no measured bottleneck to fix. The first run in which three workloads missed their SLO ran while compile jobs were using the same cores; it is not used.

### Decision: Redis and a dedicated search engine
**Not adopted.** Postgres met every SLO at 300 songs / 1,299 search documents with the working set in memory; nothing measured points at Postgres as the limit. Revisit when any of these is true on production hardware: search p95 above 300 ms for a week at under 50% CPU; `search_documents` above ~500k rows with a sequential-scan plan on the candidate query (the trigram GIN index exists and will be chosen at size; confirm with `EXPLAIN`); public read p95 above 150 ms because of database load rather than pool size. First steps before a new service: more API replicas, a read replica for search, then (only if still needed) a dedicated engine behind the existing `SearchService` trait, which exists so the swap does not touch handlers.

## Scaling, caching and CDN

- **Stateless tiers.** `web`, `api` and `worker` hold no state beyond what is described here; sessions are database rows and the cookie is an opaque token. They scale independently: `docker compose … up -d --scale api=3 --scale worker=2` (no fixed container names or host ports). Rate-limit buckets are in-process, so with N API replicas a client may get up to N times the limit.
- **Never cached:** every API response that depends on the caller or on unpublished state sends `Cache-Control: private, no-store` (lyrics, comparison, community, legal, moderation, admin); search responses that could differ per caller are tested for it, and 404/429/5xx are never cached. `cargo test -p api --test isolation` fails if pending text appears in any public API, search, suggest, sitemap, or comparison response, or if those routes become cacheable.
- **Cached on purpose:** public pages (Next ISR, 5 minute revalidate) and public API reads that carry `public, max-age`. Invalidation is explicit: the worker calls `/api/revalidate` (shared secret) with tags when lyrics are published, unpublished, renamed or reindexed; a failed call is retried, never dropped. A takedown therefore removes a page from `web` within seconds, and from the CDN as soon as the CDN honours `s-maxage`/purge (see register item C1).
- **CDN (Cloudflare).** Cache only `GET /en|ar/song/*`, `/sitemap*`, `/robots.txt` and static assets. Bypass `/api/*`, `/metrics` and anything with the session cookie.

## Security review

- **Sessions and CSRF:** opaque server-side session ids in an `HttpOnly; SameSite=Lax; Secure` cookie; state-changing requests also need `X-Requested-With` (a custom header cannot be sent cross-origin without a CORS preflight, which the API never grants); tested.
- **Abuse:** per-client token bucket on login/register/verify/password reset and legal notices (`AUTH_RATE_PER_MIN`), typeahead (`SEARCH_RATE_PER_MIN`), per-user action limits with Postgres advisory locks for community writes, spam heuristics and length limits (configurable).
- **Uploads:** one endpoint accepts files, `POST /api/v1/images` (signed-in, CSRF header, body limited to `MEDIA_MAX_BYTES`). The type is decided from the content (JPEG, PNG, WebP, GIF only; SVG and anything else is refused), dimensions are capped (`MEDIA_MAX_SIDE`, decoder memory limit), and the image is decoded and re-encoded to square JPEGs, so EXIF/GPS and embedded payloads are dropped. Stored names are server-generated UUIDs (never the uploaded name) and served with `nosniff` and a sandbox CSP. A person may hold 5 unsent and 10 pending images.
- **Output escaping:** React escapes all text; JSON-LD is serialised with `<` escaped; lyric text is rendered as text with explicit `dir`/`lang`, never as HTML.
- **Dependencies:** `npm audit --omit=dev` found a high PostCSS advisory (via Next); fixed with an `overrides` pin to PostCSS 8.5.33, now 0 findings. `cargo audit` reports two advisories that are in `Cargo.lock` only because `sqlx-macros` resolves every database driver (`rsa` via sqlx-mysql, `libsqlite3-sys` via sqlx-sqlite); `cargo tree -i` shows neither is compiled into any binary, so they are ignored in `.cargo/audit.toml` with that reason. `chrono` is flagged unmaintained (no fix exists; register item D1).
- **Secrets:** SMTP credentials live only in `LYRICS_SMTP_URL`; the URL, session tokens, verification and reset links are never logged.
- **Metrics:** labels are route templates, never raw paths, ids or query strings; the endpoint needs a bearer token and is not routed through `web`.
- **Authorization suite:** `cargo test -p api --test isolation` walks the OpenAPI contract: every operation marked secured must answer 401 to an anonymous caller; no plain member may succeed on any `/moderation/` or `/admin/` operation; the list of anonymously writable endpoints is pinned, so a new unauthenticated write fails the build until reviewed; operation ids must be unique (a duplicate silently merged two endpoints' client types once).

## Accessibility audit

Automated: `web/src/test/a11y.test.tsx` runs axe-core (WCAG 2.0/2.1 A and AA plus best-practice rules) in English and Arabic over the notice form (also in its error state), the four-panel comparison with an RTL panel, the legal moderation queue, and header plus footer navigation: zero violations. Not automatable in jsdom and checked by reading the CSS: logical properties only (mirrors in RTL), focus styles on interactive elements, the skip link, form errors announced with `role="alert"`, labels bound to every input, per-text `dir`/`lang`. **Not yet done:** screen-reader pass, measured colour contrast, and touch-target sizing on real devices (register item A1).

## Known limitations register

| ID | Limitation | Impact | Mitigation / when to fix |
| --- | --- | --- | --- |
| L1 | Terms, privacy and content policy are drafts | Legal exposure | Lawyer review before launch |
| L2 | No counter-notice from non-contributors | They have to write to the operator | Add when asked for |
| L3 | Privacy export/erasure is a manual procedure | Slow, error-prone | Automate if volume justifies |
| C1 | Next ISR cache is per `web` replica; the worker's revalidate call reaches one replica | With several `web` replicas a stale page can outlive a takedown up to 5 minutes | Run one `web` replica, or add a shared cache handler / CDN purge by tag before scaling `web` |
| C2 | Rate-limit buckets are per API replica | Limits loosen with replicas | Move to Postgres or Redis counters if abuse is seen |
| M1 | Metrics are in-process and reset on restart; no tracing | Short history on restart | Prometheus keeps history; add OpenTelemetry if cross-service tracing is needed |
| M2 | Alert thresholds and dashboards are untested against live traffic | Possible noise or gaps | Tune in the first week; rules are in `deploy/alerts.yml` |
| B1 | Backups are logical dumps (RPO = backup interval), schedule is not automated here | Data since the last dump is lost | Add WAL archiving / PITR when RPO must be minutes |
| B2 | Restore drill measured at 3 MB / 45k rows (1 s); restore time at production size is unknown | RTO estimate unreliable | Re-run the drill on production-size data |
| P1 | Load numbers come from one 5-core shared box with 300 songs | Production headroom unknown | Re-run `scripts/load.sh` with larger `SONGS` on production-like hardware |
| P2 | Search and typeahead SLOs have little margin on this box | Possible misses on weaker hardware | See the Redis/search decision for next steps |
| U1 | Images are stored on local disk (one host) | Not shared across hosts; a lost volume loses images | Swap `MediaStore` for an S3-compatible store before running API replicas on several hosts; no malware scan beyond re-encoding |
| D1 | `chrono` unmaintained; two lockfile-only advisories ignored | None known | Revisit at each release |
| A1 | Accessibility: no manual screen-reader or contrast audit | Unknown real-world issues | Before launch |
| W1 | Reputation scores are computed on read (sum of events) | Cost grows with event count | Add a summary table + worker job only if profile reads become slow |
| X1 | Docker image build and CI workflow not executed in this environment | Deploy files unproven here | Run `docker compose build` and push to CI before launch |
| X2 | Moderators bypass reputation thresholds; ratings, reactions, bookmarks are not audited; a saved comparison keeps unavailable panels | Carried from Phase 8 | As noted in the Phase 8 report |

## Scorecard against every phase exit gate

Evidence is the automated suite run at this commit (Rust workspace all green, web 130/130, e2e 8/8) unless noted. "Held" means the gate's checks still pass; it does not mean nothing is left (see the register).

| Phase | Gate | Status | Evidence / caveat |
| --- | --- | --- | --- |
| 0 | Operating rules, repo skeleton, CI definitions | Held | `make ci` targets exist; CI workflow and Docker build were never executed in this environment (X1) |
| 1 | Foundation, identity, API contract | Held | auth/foundation suites; contract test `openapi_spec_is_committed_and_current`; new: unique operation ids, anonymous-write allow-list |
| 2 | Catalogue CRUD, optimistic concurrency | Held | catalogue suites incl. stale-write 409 and unauthorized cases |
| 3 | Localization, language ≠ script | Held | localization suites |
| 4 | Contributions, immutable revisions, primary-per-slot | Held | lyrics suites; DB triggers survive restore (drill) |
| 5 | Entity suggestion and merge | Held | entity suites; no merge UI (carried) |
| 6 | Public multilingual search | Held | search suites; typeahead limiter; SLOs met (capacity table) |
| 7 | SEO, slugs, ISR, invalidation | Held | seo suites + e2e; per-replica ISR cache limitation (C1) |
| 8 | Comparison and community | Held | community suite 14/14 + e2e; gaps as in the Phase 8 report (X2) |
| 9 | Production readiness | See the report | Metrics, auth rate limits, SMTP delivery, legal workflow, backup + restore drill, load script and SLO table, isolation/authz suite, accessibility audit (automated), runbooks, alerts, register |

## Browse (`/browse`)

Public, read-only, published songs only. `GET /api/v1/browse/songs`, `/browse/facets/{facet}` and `/browse/suggest` take filters as `facet=slug` pairs and searched words as `text=` (up to 5); the web address carries the same parameters, so a view is shareable and survives refresh and back/forward. Facets (artist, singer, lyricist, composer, album, raga, deity, religion, category, form, language, tag, year, occasion, source) are defined once, in `infrastructure::browse::Facet`; the web mirror is `FACET_KEYS` in `web/src/lib/browse.ts` and the generated API types fail the build if the two drift.

- **How filters combine.** Everything combines with AND, except that several values of a kind a song has only one of (album, raga, deity, religion, type, form, language, year, source) mean any of them; two singers, writers, composers, tags or occasions mean songs with both. Lists of values and suggestions leave out their own kind's filter for those one-per-song kinds, so a second value can be added (`Facet::single`, mirrored by `SINGLE` in `web/src/lib/browse.ts`).
- **Searched words** (`text=`) match a song's own names (typos forgiven), raga, deity and tags, the name of anyone credited on it or of its album (in any verified name, or by sound across scripts: see Names in other languages), and lines of its published lyrics (three or more characters).
- **One search box.** The browse pages and the site header use the same component (`components/browse/filter-search.tsx`). Choosing a suggestion adds a filter (a lone filter opens that value's own page, from the header too); choosing a song opens it. Enter on free text adds a words filter on a browse page, and opens the full search (`/search`) from the header.
- **Slugs, never ids.** Artists and albums are addressed by a slug of their canonical name (`browse_slugs`, migration 0014): `yesudas`, a second person with the same name gets `yesudas-2`. A rename retires the old slug but it keeps resolving (merged entities follow `entity_merges`), and the page redirects to the current slug. The worker keeps slugs current on the `search.reindex` event; a list that meets an entity without one creates it on the spot (one small insert, idempotent).
- **Suggestions** reuse `search_documents`, so localized names, transliterations and aliases match and resolve to the one entity. With filters active, a suggestion is offered only if a published song has it *and* matches every active filter.
- **Cost.** Lists use `OFFSET` paging (page size at most 50) with `count(*) OVER()`; each filter is an `EXISTS` over indexed credit/track joins (`song_credits_artist_idx`, `songs_album_idx`). Answers carry ETag and `max-age` from the `search_ranking.cache_max_age_secs` setting, and suggestions share the typeahead rate limit. Watch `lyrics` request latency for `/browse/`; if the unfiltered total becomes slow on a very large catalogue, cache the unfiltered count rather than changing the query.

### Pages for each value, breadcrumbs and search engines
- **Addresses.** `/browse/{facet}` lists the values of one kind (years from the latest, the rest A to Z) and `/browse/{facet}/{value}` is the page of one value with its songs. A name in a list, a browse card or a song's details opens that page. `/browse?{facet}={value}` with nothing else redirects there for good; two or more filters, or searched words, stay a `?` address.
- **Years, occasions and sources** are read from the song itself. A year is addressed by its number; an occasion or source by its words joined with dashes, so spellings differing only in case, accents or punctuation are one page. Words in another script keep that script in the address. Such a page exists only while a published song carries the value.
- **Breadcrumbs** (`components/breadcrumbs.tsx`) show on browse, song and artist pages. The trail follows the catalogue (Home, Browse, the kind, the value; a song sits under its album), not the visitor's history, and is repeated as schema.org `BreadcrumbList`.
- **Indexing.** The plain list and value pages are indexable, with their own title, description and `hreflang` alternates; filtered, searched and later-page views are not (`robots.txt` also blocks every `?` address). `GET /api/v1/browse/index` lists every value that has a published song, and the web serves it as `/sitemaps/browse-{n}.xml`. Browse pages sit outside the app's loading screen so that a missing value answers 404 and a redirect 308.

### Ragas, deities and tags are entities (migration 0015)
A song's raga, deity and tags point at catalogue entities (`ragas`, `deities`, `tags`) that have localizations, transliterations, aliases and merge, like artists and albums. Saving a song with text still works: the text is matched to an existing entity by normalized name, verified localization or alias, or by a **phonetic key** (`lyrics_phonetic_key`: Malayalam, Devanagari, Tamil, Telugu and Kannada are romanized and loosely folded, so "Mohanam" and "മോഹനം" meet); only when nothing matches is a new entity created. The key is deliberately loose, so two names that no rule connects stay separate until a moderator merges them (`POST /entities/merges`, which moves the songs). The migration folded existing text values that sound alike into one entity each. Browse and typeahead use the same key, so typing in one script finds the other.

### Names in other languages
A person, album, raga, deity, tag or song is one record. Other names hang off it: **localizations** (a name in a language and script), **aliases** (other spellings) and, for a song, its name in its own language. A member's name waits for a moderator; only verified names are shown or matched as names.

- **Searching.** Any verified name finds the record, in suggestions, browse filtering, list search and the full search. Before two names are linked, one in an Indic script still finds a name that sounds like it (and the reverse) through `lyrics_phonetic_key` (Devanagari, Bengali to Malayalam range; romanization covers Devanagari, Tamil, Telugu, Kannada and Malayalam). Two Latin spellings are never matched by sound when filtering. Arabic script is not covered.
- **Showing.** The reader's language if there is a verified name in it; otherwise the entity's default language when it declares one, else the English name, else the name on the record. A third language is never substituted. Songs: the stored title is the English name.
- **Linking is what makes them one.** Typing an unlinked name in another script into the song form creates a new person; add the localization (or merge the two records) to join them. Ragas, deities and tags are the exception: they are matched by sound when saved.

## Images (migration 0016)

Songs (migration 0028), artists, albums, ragas and deities can have one public image. A song shows its own, else its album's, else a singer's; on a song page the button on the picture adds one for that song or for its album. Anyone signed in can upload from there, from the browse lists, or while proposing a new entity; it is reviewed like lyrics: moderators and contributors the lyrics trust policy auto-publishes are published immediately, everyone else waits in **Moderation → Images**. A new image never replaces the public one before approval; approving it retires the old one and deletes its files. Images sent with a new-entity proposal are decided with the proposal. Merging entities or songs moves the merged one's image to the survivor if the survivor has none.

| Variable | Default | Meaning |
|---|---|---|
| `MEDIA_DIR` (`LYRICS_MEDIA_DIR`) | `/data/media` in compose | Where files live. Persistent volume; include it in backups. |
| `MEDIA_MAX_BYTES` | 5242880 | Largest upload. |
| `MEDIA_MAX_SIDE` | 8000 | Largest width or height accepted. |
| `MEDIA_SIZES` | `96,240,640` | Square sizes generated per image (16–4096, at most 8). A request is served the smallest size that fits. Changing it affects new uploads only. |

Files are at `<MEDIA_DIR>/<image id>/<size>.jpg`. `entity_images` is the record; a file without a row (a crash between the two) is harmless and can be deleted. Unsent drafts (uploaded but never attached to a proposal) are not purged automatically yet; they are capped at 5 per person.

## Home page lists and view counts (migration 0017)

The worker rebuilds five computed lists (plus the curated editors' picks) every `HOME_REFRESH_SECS` (default 3600) and stores them in `home_lists`; the API serves that snapshot, so the lists do not change between runs. On a fresh install the first request builds them once. A failed run keeps the previous lists and is retried on the next round.

| List | Contents |
|---|---|
| `popular_songs` | Top 10 by score, only songs with some activity. |
| `new_songs` | Top 10 by when their first lyric was published. |
| `popular_albums` | Top 10 by own views plus the average score of their public songs. |
| `new_albums` | Newest albums that have at least one public song. |
| `popular_artists` | Most viewed: views of the artist page plus views of songs they are credited on (any role). |

Song score = `ln(1 + views in 30 days) + 2 · ((bayes − 1) / 4) · ln(1 + ratings) + 1.5 · ln(1 + visible comments in 30 days)`, where `bayes = (5 · 3.0 + sum of ratings) / (5 + ratings)`. A song with few ratings is pulled towards a neutral 3, and a song with no ratings gets nothing from the rating term. Weights and window are constants in `crates/infrastructure/src/home.rs`; change them there and the next run applies them.

Views: public song and artist pages call `POST /api/v1/views` from the browser (so crawlers that do not run scripts are not counted). A view counts once per viewer, page and day: signed-in people by account, visitors by network address and browser. Only a SHA-256 of `(day, viewer, target)` is stored, in `view_seen`, and rows older than a day are deleted by each list run. Counts per day are in `view_counts`. Behind a proxy, set it to overwrite `cf-connecting-ip` / `x-forwarded-for`, as for the rate limits.

Visitors choose which sections show and in what order on the home page; that is kept in the browser's local storage per signed-in user (`lyrics.home.v1:<user id>`; `guest` when signed out), never on the server.

## Lyric search, related songs, video, devotional structure (migration 0019)

* **Whole-text lyric search.** `lyric_search` holds one row per published lyric (each line normalised with
  `lyrics_search_key`, plus the whole text for the trigram index). A trigger on `contributions` rewrites or removes the
  row whenever `published_revision_id` changes, so an unpublished or taken-down lyric leaves search at once; there is no
  worker lag. The search query adds lyric hits next to the title hits, in classes that sit below a title match:
  `lyric_opening` (the words open the song, weight 60), `lyric_line` (they start a line, 50), `lyric_inside` (somewhere
  inside a line, 30). Tune them in the `search_ranking` setting under `class_weights`. Three characters or more are
  needed (the trigram index); shorter queries only match names. A result shows the line as it was written.
* **Related songs** are computed per request from shared album (4), singer (3), deity (3), raga (2), composer or
  lyricist (2), tag (1) and devotional form (1); public songs only, at most eight, cached with the page (ISR, 5 minutes).
* **YouTube.** A song stores only the 11-character video id (`songs.youtube_id`). The API accepts any common link
  (watch, `youtu.be`, shorts, embed, live, music, with or without scheme) and keeps the id; the embed address is built in
  one place (`web/src/lib/youtube.ts`), on `youtube-nocookie.com`. If YouTube changes its embed address, change that file.
* **Devotional structure.** Devotional songs may carry a form (bhajan, stotra, aarti, chalisa, shabad, qawwali…), the
  source text and the occasions they are sung at, on top of religion, deity, raga and tags. The form is a browse facet
  (`/browse/form/aarti`). The list of forms is in `domain::catalogue::DEVOTIONAL_FORMS`, the database check and
  `DEVOTIONAL_FORMS` in `web/src/lib/contribute.ts`; change all three together.
* **Filling in what is missing.** Anyone signed in may `PATCH` a song, artist or album, but only to fill a blank field;
  changing a value that is already there (including a song's name, type, language and existing credits) is for the
  creator and moderators and answers 403. The rules are `fills` / `fills_credits` in `application/src/songs.rs` and
  `fillable` in `application/src/catalogue.rs`.
* **Bulk import** (`POST /api/v1/import/songs`, moderators and admins). Up to 100 rows per request, each checked first
  (`dry_run: true` writes nothing) and then saved through the same use case as the song form, so a row is stored whole
  or not at all (people and albums found by name or alias, otherwise created; original lyrics published). A row needs
  the name in English, type, language, the name in the song's language unless that is English, and for a devotional
  song the religion; lyrics may be left blank. A row that already exists (same name on the same album; without an album,
  same name and year) is skipped, so running a file twice is safe. A row that fails does not stop the others. The web
  page `/import` reads a CSV, sends it in batches of 25 and reports each row.
* **Languages.** Migration 0019 adds the remaining scheduled Indian languages (Odia, Assamese, Konkani, Sindhi, Kashmiri,
  Maithili, Bhojpuri, Dogri, Meitei, Santali, Bodo, Tulu, Rajasthani, Chhattisgarhi, Awadhi, Braj, Pali) and more
  international ones, with their usual scripts. The site itself is offered in English and Malayalam
  (`web/messages/ml.json` is laid over English, so untranslated text shows in English); Arabic is built and not offered.

## Articles (special occasions)

Moderators write blog-style articles at `/articles/new`: paste Markdown made elsewhere or load a `.md` file (optional `title:`, `summary:`, `slug:` front matter, or a leading `# Heading`, fills the fields), add pictures (kept in proportion, public at once, up to 60 per article) and preview before saving as a draft or publishing. Raw HTML in the text is never shown; pictures may come only from this site or an `https` address.

An article's page has the moderator controls: publish or return to draft, and **show on the home page** with an optional start and end time. The home page shows nothing for articles when none is inside its period (at most three are shown, newest first); a period that has ended hides the article by itself, with no job needed. Endpoints: `GET /api/v1/articles`, `GET /api/v1/articles/home`, `GET|PATCH|DELETE /api/v1/articles/{key}` (slug to read, id to change), `PUT /api/v1/articles/{key}/home`, `GET|POST /api/v1/articles/{key}/images`. Article pictures are served from `/api/v1/media/{id}/{width}` like other images (widths 480, 960, 1600).

## Reviewing several items at once

The lyrics, photo, new-entry, name and alternative-name queues have a tick box on each item and a bar to **Approve selected** (lyrics also **Publish selected**). There is no bulk endpoint: the browser sends each item's own request, one at a time, so permissions, conflict checks and audit entries are those of a single decision. Lyrics are decided at the revision shown in the list (`head_revision_id`), so one edited since is refused. What fails is listed with its reason and stays queued. Photos that came with a new-entry suggestion and suggestions that look like duplicates are decided one at a time; corrections and rejections have no bulk action. "Select all shown" covers the items loaded, not later pages.

## Library (migration 0029)

Long works (scriptures, epics) are kept apart from songs and read at `/library`.

**Shape.** A *work* has one to four named *levels*, outermost first (`Chapter`, or `Kanda, Sarga`). *Sections* form a tree of that depth; the deepest level is the chapter, which is one page and holds the verses. Each chapter's text is written in one or more *editions* (see below).

**Addresses.** `/{locale}/library/{work}`, `…/{section}` and `…/{section}/{chapter}`; `#v12` is verse 12. A work's address comes from its English name, a named section above chapter level from its title, everything else from its number. Addresses never change when titles or numbers are edited. Pages are in `/sitemaps/library-{n}.xml` and carry breadcrumbs.

**Who may do what.** Moderators create works and sections, change or remove editions, import, review and unpublish (Moderation → Library, `/library-manage`). Who may send chapter text and add editions is the `library_policy` setting:

```sql
-- As shipped: {"submit": "moderators", "auto_publish_roles": ["moderator", "admin"]}
UPDATE settings SET value = jsonb_set(value, '{submit}', '"members"') WHERE key = 'library_policy';
```

With `members`, signed-in users get "Edit text" on chapters they can read (and on empty ones through the editor's address) and may add editions such as translations; their text waits in the Library review queue, and the `contribute` rate limit applies. Before opening it: disabling a user does not yet withdraw or revert their Library text.

**Text and review.** A line starting `[12]` begins a verse, `[3-4]` verses printed together; lines before the first marker are the opening lines. Revisions are append-only. Publishing refuses a revision written against text that has since changed. A chapter can be unpublished and a work hidden (for mistakes or rights complaints); only sections and works that never had text can be deleted, so **check a file before importing it**.

**Import file.** One file fills one edition, chosen on the screen. CSV (UTF-8) with one column per level, named after it (for the Gita just `chapter`), then `verse`, `text`, `title`, `original_title`. One row per verse. A row with only section numbers and a title names that section; a row with text and no verse number is an opening line. The screen offers a template, checks first, then imports either published or for review. Running the same file again changes nothing.

## Translations and transliterations (migration 0031)

A work can have up to 60 editions: its original, translations and transliterations, as a song has. Each names its type, language, script and **source and licence**, which are required and shown under the text. Do not add a text you may not share: many translations are in copyright. Two editions of one type, language and script need different names.

**Reading.** A chapter has the song page's column controls: type, language and **Add a column** (up to 6). Rows line up by verse number; where one text prints verses together the others stand beside them, and a text that lacks a number says so. On a narrow screen each verse is followed by its other texts. `?e=id,id` in the address names the columns, so a view can be shared; the browser remembers the last choice for each work. Search engines are given the chapter's address without it.

**Adding.** Whoever may send text sees **Add one** where a work lacks a type, and **Add it** where a chapter lacks a chosen edition. The editor shows another text beside the box and can start with its verse numbers. Text is reviewed per chapter and edition, so a translation never replaces the original. Every edition uses the same `[12]` markers.

**Removing.** A chapter can be unpublished one edition at a time (editor) or in all of them (work screen). An edition can be removed only while it never had text; one with text is hidden by unpublishing its chapters. Changing and removing editions is for moderators. Readers see an edition only once a chapter of it is published.

## About a work, and its cover (migration 0032)

All optional, set on the work screen under **Work details**:

- **Author** (also for a traditional attribution), **kind of work** (scripture, epic, purana, hymns, poetry, commentary, other), religion and description.
- **Deity** and **tags** come from the same lists songs use: typing an existing name, in any spelling the lists know, uses that record, and merging deities or tags moves works too.
- **Names in other languages**, one per language. A reader using the site in that language sees it as the work's name, with the English name under it. The address does not change.

The work's page shows them; deity, religion and tags link to their Browse pages, and those pages list the works under **In the Library**. The Browse lists of all deities or tags (`/browse/deity`, `/browse/tag`) still count songs only, so a value used by works alone is reached from the work.

Each text can also credit a **translator or editor** and the **year published**.

**Cover.** One picture per work, added with the camera button on the work's page or its management screen. It keeps its own proportions (other pictures are cut square); without one a drawn book is shown. It appears in the Library list, on the work's page and when a link to the work or a chapter is shared. Whoever may send Library text may add one; it shows at once for the `auto_publish_roles` and otherwise waits under Moderation → photos. A moderator can remove it there or on the page. Hiding a work does not remove its cover file; deleting a work does.

## Searching the Library (migration 0033)

The full search (`/search`) has two more groups. The header search offers works by name while no browse filter is chosen; it does not suggest chapters, as it does not suggest lyrics.

| Group | Finds | A result opens |
|---|---|---|
| Library works | English, original and other-language names, author, deity and tags | The work |
| Library chapters | Section and chapter titles, and the words of published chapter text | The chapter; for a match in the text, in that edition and at the verse |

- **Only what readers can open.** Hidden works, text waiting for review and taken-down text are never found. A work or section is found once something in it is published.
- **Names** match as other names do (spelling, small typos, by sound across scripts), and also from a later word of a title ("gita").
- **Text** needs three characters or more and matches **in the script it is written in**: Latin letters find a transliteration edition, not the Devanagari original. Words may run over a line break within a verse, not from one verse into the next. Each chapter appears once, with one matching line; a line that starts with the words ranks above one that only holds them, and equal matches keep reading order.
- **Cost.** `library_name_search` and `library_verse_search` are filled by database triggers in the same transaction as the change, so there is no worker lag and nothing to rebuild; the migration indexes what already exists. Text results are limited to 600 matching chapters per query. Weights are `search_ranking`: `type_bonus.work` (3), `type_bonus.chapter` (0); text uses the lyric weights.

## Links from songs to the Library (migration 0030)

A song can point at a chapter, or at a run of its verses, as `uses` (its text), `based_on` or `retells`; at most 20 links. The song form's **From the Library** box chooses work, chapter and verses, and can copy the verses into the lyrics; the song keeps that copy and never changes with the Library. The box is hidden while no work has anything to read. The free-text *source* field of devotional songs is unrelated and unchanged. Articles and chapters have no structured links; an ordinary web address works there.

The song's page shows each link with the passage on request, in a choice of the chapter's published texts; copying into the lyrics asks which text when several have the verses. The chapter lists the songs under **Used in** and marks the linked verses. Anyone signed in may add links to a song that has none; changing them is for the song's creator and moderators. A new link must lead to published text in some edition; existing ones are kept whatever happens to the chapter:

| State | Cause | What readers see |
|---|---|---|
| `ok` | | The link opens the first verse |
| `verses_missing` | No published text of the chapter has all the linked verses | The link opens the chapter |
| `unavailable` | The chapter has no published text, or its work is hidden | Nothing; the song's editors still see it |

Moderators find the last two on `/library-manage` (and in the count on the Moderation page): put the text back, or edit the song. The links are rows in `song_passages`; the view `song_passage_states` gives their state.

## Long lyrics

Reading views of a song show long lyrics a page at a time; the stored text is untouched.

- A line such as `== Stotram ==` starts a page with that name; a line of four or more `=` starts one without.
- A stretch of more than 80 lines of text without such lines is split between stanzas, about 40 lines a page. A stanza over 60 lines is cut.
- A translation or transliteration without such lines, with the same number of stanzas as the main lyric, breaks where the main lyric does, so columns stay together.
- `#page-3` in the address opens that page. **Show all** is remembered in the reader's browser.
- All the text stays in the page, on one address, so search engines, the browser's printing and visitors without scripts get the whole lyrics.

## Contributing and metadata

`POST /api/v1/songs` saves a new song whole: details, people, album and at least one set of lyrics, in one transaction.
`PATCH /api/v1/songs/{id}` takes the same fields (only those sent change) plus new lyrics and new revisions of existing
ones; `GET /api/v1/songs/{id}/lyrics` gives the edit page the text the caller may revise, and
`POST /api/v1/songs/{id}/lyrics` adds one set of lyrics. Required: type (`film`, `non_film`, `devotional`), language,
name in English, the name in the song's language unless it is English, and religion for devotional songs. A typed name
that several people or albums share is refused with `409 ambiguous_name` (send the chosen `id`, or `create_new`); a
song of the same name already on the album is refused with `409 possible_duplicate` unless `allow_duplicate` is set.
Admins create singers, albums, ragas, deities and tags ahead of time at `/admin/metadata`
(`POST /api/v1/admin/metadata`) so contributors pick them from suggestions.

## Abuse protection

- **Per client address** (token bucket, in memory per API replica; relies on `CF-Connecting-IP` / `X-Forwarded-For` set by the proxy): typeahead and view counting (`LYRICS_SEARCH_RATE_PER_MIN`), sign-up, sign-in, password reset and legal notices (`LYRICS_AUTH_RATE_PER_MIN`).
- **Per signed-in person** (counted in Postgres, so every replica agrees; admins edit them at `/admin/community-settings`): comments, ratings, reactions, bookmarks, reports, appeals, comparisons, and (new) `contribute` (30 per hour: whole songs and lyrics) and `upload` (20 per hour: images). Moderators and admins are exempt from the last two. Reputation thresholds and spam rules (links, repeats, blocked terms) apply to comments.
- **Bot check (Cloudflare Turnstile)**: set both `LYRICS_TURNSTILE_SITE_KEY` and `LYRICS_TURNSTILE_SECRET_KEY` (setting only one stops start-up). Sign-up, sign-in, password reset and legal notices then need a solved challenge; `GET /api/v1/captcha` tells the web app whether to show it. If Cloudflare cannot be reached the form is refused rather than let through. With no keys the check is off and nothing else changes.
- **Other**: CSRF header on every state-changing request, `HttpOnly` `SameSite=Lax` session cookie, request body limits on uploads and imports, uploaded images re-encoded, Markdown articles never insert raw HTML, `Strict-Transport-Security`, `X-Frame-Options: DENY` and `Permissions-Policy` headers. Not set: a Content-Security-Policy (it needs testing against the YouTube embed and Turnstile in a browser first).

## Page addresses (slugs)

Addresses are always in Latin letters, made from the song's English title (the main title; a verified English title on an older song wins), and are the same in every language. Songs whose main title is not Latin get `id-<8 hex>` until an English title exists. Old addresses stay as history and redirect.

Every song has one address, `/{locale}/song/{slug}`, from the moment it is saved, with `/edit`, `/complete` and `/lyrics/new` under it. Songs sharing a name get the id's first eight hex digits added, in the order they were saved. Until a song has published lyrics the address answers 404 to signed-out visitors and is not in the sitemap; signed in, it shows the song to work on. `/{locale}/songs/{id}` moves on to the address, and `GET /api/v1/songs/{id}` accepts either.

The song form requires the name in English and, for a song in another language, the name in that language (kept on the song). A lyric in a third language may add the name in that language; it is stored as a name of the song in that language (a moderator verifies it, like any localization). To allow addresses in each title's own script instead, set `slug.preserve_native_script` to `true` in the `seo` setting.
