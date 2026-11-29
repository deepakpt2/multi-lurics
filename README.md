# Community Lyrics

Community multilingual lyrics platform. Rust (Axum/SQLx) modular monolith + Next.js frontend + PostgreSQL.

## Layout

| Path | Role |
|---|---|
| `crates/domain` | Entities, value objects, invariants. No I/O. |
| `crates/application` | Use cases: transactions (`AppTx`), authorization, audit + outbox writes, cursor pagination. |
| `crates/infrastructure` | Config (fail-fast), sqlx repositories, audit log, outbox, crypto. |
| `crates/api` | Axum HTTP: `/api/v1`, RFC 7807 problems, `RequireUser`/`RequireRole` extractors, OpenAPI. |
| `crates/worker` | Outbox consumer (dev mailbox sink for now). |
| `migrations/` | Forward-only SQL migrations (sqlx). Never edit an applied file. |
| `openapi/v1.json` | Committed API contract; frontend types are generated from it. |
| `web/` | Next.js App Router, `next-intl` (en, ar/RTL), typed client in `src/api`. |

## Development setup (without Docker)

To run the app on a server, skip to [Deploy](#deploy-docker--traefik).

```sh
cp .env.dev.example .env        # edit credentials; DB names must start with lyrics_
cargo install sqlx-cli --no-default-features --features postgres,rustls --locked
sqlx database create --database-url "$LYRICS_DATABASE_URL"
make migrate
(cd web && npm ci)
make dev-api    # :8787
make dev-worker # writes emails to .mailbox/
make dev-web    # :3000, proxies /api/v1 → API_ORIGIN (build-time, default http://127.0.0.1:8787)
```

A **song** is one record: type (film, non-film or devotional), language, name in English and in its own language,
singers, music directors, lyricists, album or film, year, devotional details, raga, tags, YouTube link and lyrics.
It is added and edited on one form (`/contribute`, `/songs/<id>/edit`) and saved whole by `/api/v1/songs`.

Migration `0024_unified_songs.sql` replaces the earlier composition/recording model without copying data: it stops
if those tables hold rows, so a database with songs from before it must be recreated.

## Checks (same as CI)

`make ci` runs everything. Individually: `make fmt-check clippy test-rust migrate-from-zero`,
`make api-types-check web-lint web-typecheck web-test web-build`, `make e2e`.
After changing an endpoint run `make openapi` and commit both generated files.

## Deploy (Docker + Traefik)

Stack: `db` (Postgres) → `migrate` (one-shot) → `api` + `worker` → `web` (only service on the Traefik network).
TLS is terminated by Cloudflare (cloudflared), so Traefik routes plain HTTP.

```sh
cp deploy/.env.example deploy/.env    # first time only, then fill it in
docker compose -f deploy/docker-compose.yml up -d --build
# update
git pull && docker compose -f deploy/docker-compose.yml up -d --build
```

The database is part of the stack and connects by itself; the server needs no connection string and no test database.
All per-server values live in `deploy/.env` (gitignored); `docker-compose.yml` never needs editing.

| In `deploy/.env` | Needed | What to put |
|---|---|---|
| `APP_DOMAIN` | yes | Host name Traefik routes, e.g. `lyrics.example.com` |
| `APP_PUBLIC_URL` | yes | Address people type, e.g. `https://lyrics.example.com` |
| `POSTGRES_PASSWORD` | yes | A new password (letters and digits), set before the first start |
| `ADMIN_EMAIL`, `ADMIN_PASSWORD` | for an administrator | Password of 12 characters or more |
| `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET` | for Google sign-in | Redirect URI: `<APP_PUBLIC_URL>/api/v1/auth/google/callback` |
| `TURNSTILE_SITE_KEY`, `TURNSTILE_SECRET_KEY` | for the bot check | From the Cloudflare Turnstile dashboard |
| `SMTP_URL`, `MAIL_FROM` | to send email | Without them emails are written to the `mailbox` volume |
| `PROXY_NETWORK`, `TRAEFIK_ENTRYPOINT` | if yours differ | The network and entrypoint of your Traefik |

Secrets are never in the repository: keep a copy of `deploy/.env` when moving to a new server or folder.
Without SMTP, read verification and reset links with
`docker compose -f deploy/docker-compose.yml exec worker sh -c 'cat /data/mailbox/*.json'`.
