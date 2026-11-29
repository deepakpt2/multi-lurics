/**
 * Public pages on the live stack: Next (ISR) → Rust API → Postgres, with the worker creating
 * slugs and telling Next which cached pages to drop. Run via scripts/e2e.sh.
 */
import { execFileSync } from "node:child_process";
import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { call, createApi } from "@/api/client";
import { newSong } from "./song";

const BASE = process.env.E2E_BASE_URL!;
const MAILBOX = process.env.E2E_MAILBOX!;
const DB = process.env.E2E_DB_URL!;
const PASSWORD = "correct horse battery staple";

const sql = (q: string) => execFileSync("psql", [DB, "-qAtc", q]).toString().trim();

async function signUp(email: string, role?: "moderator") {
  const jar = new Map<string, string>();
  const f: typeof fetch = async (input, init) => {
    const req = new Request(input as Request, init);
    if (jar.size) req.headers.set("cookie", [...jar].map(([k, v]) => `${k}=${v}`).join("; "));
    const res = await fetch(req, { redirect: "manual" });
    for (const c of res.headers.getSetCookie()) {
      const [k, v] = c.split(";")[0].split("=");
      if (v) jar.set(k, v);
    }
    return res;
  };
  const api = createApi(BASE, f);
  await call(api.POST("/api/v1/auth/register", { body: { email, display_name: "Tester", password: PASSWORD } }));
  let link = "";
  for (let i = 0; i < 50 && !link; i++) {
    for (const file of await readdir(MAILBOX).catch(() => [])) {
      const mail = JSON.parse(await readFile(join(MAILBOX, file), "utf8"));
      if (mail.topic === "email.verify_requested" && mail.payload.to === email) link = mail.payload.link;
    }
    if (!link) await new Promise((r) => setTimeout(r, 200));
  }
  await call(api.POST("/api/v1/auth/verify-email", { body: { token: new URL(link).hash.split("token=")[1] } }));
  if (role) sql(`INSERT INTO user_roles (user_id, role) SELECT id, '${role}' FROM users WHERE email = '${email}'`);
  await call(api.POST("/api/v1/auth/login", { body: { email, password: PASSWORD } }));
  return api;
}

const get = (path: string) => fetch(`${BASE}${path}`, { redirect: "manual" });

/** Polls until the worker has indexed and Next has dropped its cached copy. */
async function until<T>(read: () => Promise<T>, ok: (v: T) => boolean, what: string): Promise<T> {
  let last: T | undefined;
  for (let i = 0; i < 60; i++) {
    last = await read();
    if (ok(last)) return last;
    await new Promise((r) => setTimeout(r, 500));
  }
  throw new Error(`timed out waiting for ${what}`);
}

describe.runIf(BASE && MAILBOX && DB)("public pages (live stack)", () => {
  it("unpublished 404 → published page with metadata → rename redirects → unpublished again 404", async () => {
    const stamp = Date.now();
    const member = await signUp(`e2e-seo-m-${stamp}@example.com`);
    const moderator = await signUp(`e2e-seo-mod-${stamp}@example.com`, "moderator");
    const title = `Seo Song ${stamp}`;
    const slug = `seo-song-${stamp}`;
    // A member's lyrics wait for review.
    const work = await call(member.POST("/api/v1/songs", { body: newSong({ title, year: "1989" }) }));
    expect(work.statuses).toEqual(["pending"]);

    // Nothing is published: no page, and asking must not leave a cached 404 behind.
    expect((await get(`/en/song/${slug}`)).status).toBe(404);

    const lyric = await call(
      moderator.POST("/api/v1/songs/{id}/contributions", {
        params: { path: { id: work.id } },
        body: { type: "original", language: "ml", script: "Mlym", body: "ആദ്യ വരി\nരണ്ടാം വരി" },
      }),
    );
    expect(lyric.status).toBe("published");
    const live = await until(() => get(`/en/song/${slug}`), (r) => r.status === 200, "published page");
    const html = await live.text();
    expect(html).toContain(`<title>${title} lyrics</title>`);
    expect(html).toContain(`rel="canonical" href="${BASE}/en/song/${slug}"`);
    expect(html).toMatch(/hreflang="x-default"/i);
    expect(html).toContain('property="og:title"');
    expect(html).toContain('"@type":"MusicComposition"');
    expect(html).toContain("ആദ്യ വരി");
    expect(html).toMatch(/<html lang="en" dir="ltr"/);

    // Query strings do not make another page: the canonical stays the clean URL.
    const variant = await (await get(`/en/song/${slug}?utm_source=x&ref=y`)).text();
    expect(variant).toContain(`rel="canonical" href="${BASE}/en/song/${slug}"`);
    // A locale with no content for this song goes to the one that has it, permanently.
    const arabic = await get(`/ar/song/${slug}`);
    expect([301, 308]).toContain(arabic.status);
    expect(arabic.headers.get("location")).toContain(`/en/song/${slug}`);

    // Verified Arabic title: a second locale with content. The address stays in Latin letters (see SETTINGS.md).
    const arTitle = `أغنية ${stamp}`;
    sql(`INSERT INTO entity_localizations (entity_type, entity_id, language_id, script_id, name, is_preferred, provenance, source, verification_state, created_by, verified_by, verified_at)
         SELECT 'song', '${work.id}', (SELECT id FROM languages WHERE iso639_3 = 'ara'), (SELECT id FROM scripts WHERE iso15924 = 'Arab'), '${arTitle}', true, 'original', 'e2e', 'verified', u.id, u.id, now()
         FROM users u LIMIT 1`);
    const ar = await until(() => get(`/ar/song/${slug}`), (r) => r.status === 200, "arabic page");
    const arHtml = await ar.text();
    expect(arHtml).toMatch(/<html lang="ar" dir="rtl"/);
    expect(arHtml.toLowerCase()).toContain(`hreflang="en" href="${BASE}/en/song/${slug}"`);
    expect(arHtml.toLowerCase()).toContain(`hreflang="ar" href="${BASE}/ar/song/${slug}"`);
    expect(arHtml).toContain(arTitle);
    // The English page now lists both, after the worker invalidated its cached copy.
    const en = await until(async () => (await get(`/en/song/${slug}`)).text(), (t) => t.toLowerCase().includes('hreflang="ar"'), "english alternates");
    expect(en).toContain(`rel="canonical" href="${BASE}/en/song/${slug}"`);

    // Sitemap and robots.
    expect(await (await get("/robots.txt")).text()).toContain(`Sitemap: ${BASE}/sitemap.xml`);
    const index = await (await get("/sitemap.xml")).text();
    expect(index).toContain(`${BASE}/sitemaps/0.xml`);
    const map = await until(async () => (await get("/sitemaps/0.xml")).text(), (t) => t.includes(slug), "sitemap entry");
    expect(map).toContain(`<loc>${BASE}/en/song/${slug}</loc>`);
    expect(map).toContain('hreflang="x-default"');

    // Every metadata value has a page of its own, listed in the browse sitemap with each offered language.
    expect(index).toContain(`${BASE}/sitemaps/browse-0.xml`);
    const values = await until(async () => (await get("/sitemaps/browse-0.xml")).text(), (t) => t.includes("/en/browse/year/1989"), "browse sitemap entry");
    for (const path of ["/en/browse/year", "/ml/browse/year/1989", "/en/browse/language/eng", "/en/browse/category/non_film"]) {
      expect(values).toContain(`<loc>${BASE}${path}</loc>`);
    }
    const year = await get("/en/browse/year/1989");
    expect(year.status).toBe(200);
    const yearHtml = await year.text();
    expect(yearHtml).toContain("<title>Songs from 1989");
    expect(yearHtml).toContain(`rel="canonical" href="${BASE}/en/browse/year/1989"`);
    expect(yearHtml.toLowerCase()).toContain(`hreflang="ml" href="${BASE}/ml/browse/year/1989"`);
    expect(yearHtml).toContain('"@type":"BreadcrumbList"');
    expect(yearHtml).toContain('aria-label="Breadcrumb"');
    expect(yearHtml).toContain(title);
    // The list of a kind, and the old one-filter address, lead to it.
    expect(await (await get("/en/browse/year")).text()).toContain('href="/en/browse/year/1989"');
    const old = await get("/en/browse?year=1989");
    expect([301, 308]).toContain(old.status);
    expect(old.headers.get("location")).toContain("/en/browse/year/1989");
    expect((await get("/en/browse/year/1700")).status).toBe(404);
    // The song's page links to it.
    expect(await (await get(`/en/song/${slug}`)).text()).toContain('href="/en/browse/year/1989"');

    // Rename: the old address redirects to the new one for good.
    const renamed = `${title} Reprise`;
    await call(member.PATCH("/api/v1/songs/{id}", { params: { path: { id: work.id } }, body: { title: renamed, expected_version: 1 } as never }));
    const moved = await until(() => get(`/en/song/${slug}`), (r) => [301, 308].includes(r.status), "redirect from the old slug");
    expect(moved.headers.get("location")).toContain(`/en/song/${slug}-reprise`);
    expect((await get(`/en/song/${slug}-reprise`)).status).toBe(200);

    // Withdrawn: gone for everyone, at once after invalidation.
    sql(`UPDATE contributions SET status = 'rejected', is_primary = false, published_revision_id = NULL WHERE song_id = '${work.id}'`);
    await until(() => get(`/en/song/${slug}-reprise`), (r) => r.status === 404, "unpublished page to disappear");
    expect((await get(`/en/song/${slug}`)).status).toBe(404);
  });

  it("a Library work: import, a page per chapter with its breadcrumbs, the sitemap, and taking it down", async () => {
    const stamp = Date.now();
    const moderator = await signUp(`e2e-lib-mod-${stamp}@example.com`, "moderator");
    const work = await call(
      moderator.POST("/api/v1/library/works", {
        body: {
          title: `E2e Gita ${stamp}`,
          original_title: "गीता",
          language: "sa",
          levels: ["Chapter"],
          author: "E2e Author",
          category: "scripture",
          deity: `E2e Deity ${stamp}`,
          tags: [],
          names: [{ language: "ml", name: "ഇ2ഇ ഗീത" }],
        },
      }),
    );
    const path = { key: work.id };
    const sanskrit = await call(
      moderator.POST("/api/v1/library/works/{key}/editions", {
        params: { path },
        body: { type: "original", language: "sa", script: "", name: "Sanskrit text", source: "A test file", licence: "Test only", translator: "", year: null },
      }),
    );
    // Nothing to read yet: no page.
    expect((await get(`/en/library/${work.slug}`)).status).toBe(404);
    const chapters = [1, 2].map((n) => ({ path: [n], title: `Part ${n}`, verses: [{ number: "1", text: `पहला ${n}` }, { number: "2-3", text: "दूसरा" }] }));
    const done = await call(moderator.POST("/api/v1/library/works/{key}/import", { params: { path }, body: { chapters, dry_run: false, publish: true } }));
    expect(done.results.map((r) => r.status)).toEqual(["published", "published"]);

    const res = await get(`/en/library/${work.slug}/1`);
    expect(res.status).toBe(200);
    const html = await res.text();
    expect(html).toContain("पहला 1");
    expect(html).toContain('id="v3"');
    expect(html).toContain('aria-label="Breadcrumb"');
    expect(html).toContain('"@type":"BreadcrumbList"');
    expect(html).toContain(`<link rel="canonical" href="${BASE}/en/library/${work.slug}/1"`);
    expect(html).toContain(`href="/en/library/${work.slug}/2"`);
    expect(html).toContain("A test file");
    expect(await (await get(`/en/library/${work.slug}`)).text()).toContain(`href="/en/library/${work.slug}/1"`);
    expect(await (await get("/en/library")).text()).toContain(`href="/en/library/${work.slug}"`);
    expect((await get(`/en/library/${work.slug}/9`)).status).toBe(404);
    expect((await get("/en/library/no-such-work")).status).toBe(404);

    // A translation: chosen in the address, it stands beside the original, verse by verse.
    const translation = await call(
      moderator.POST("/api/v1/library/works/{key}/editions", {
        params: { path },
        body: { type: "translation", language: "en", script: "", name: "English meaning", source: "Another test file", licence: "Test only", translator: "", year: null },
      }),
    );
    await call(
      moderator.POST("/api/v1/library/works/{key}/import", {
        params: { path },
        body: { edition_id: translation.id, chapters: [{ path: [1], title: "Part 1", verses: [{ number: "2", text: "The second line" }] }], dry_run: false, publish: true },
      }),
    );
    const beside = await (await get(`/en/library/${work.slug}/1?e=${sanskrit.id},${translation.id}`)).text();
    expect(beside).toContain("पहला 1");
    expect(beside).toContain("The second line");
    expect(beside).toContain("Another test file");
    expect(beside).toContain(`<link rel="canonical" href="${BASE}/en/library/${work.slug}/1"`);

    expect(await (await get("/sitemap.xml")).text()).toContain(`${BASE}/sitemaps/library-0.xml`);
    const map = await until(async () => (await get("/sitemaps/library-0.xml")).text(), (t) => t.includes(`/en/library/${work.slug}/2`), "library sitemap entry");
    expect(map).toContain(`/ml/library/${work.slug}/1`);

    // What the work is: on its page, under its Malayalam name there, and on its deity's Browse page.
    const about = await (await get(`/en/library/${work.slug}`)).text();
    expect(about).toContain("E2e Author");
    expect(about).toContain(`href="/en/browse/deity/${work.deity!.slug}"`);
    expect(await (await get(`/ml/library/${work.slug}`)).text()).toContain("<title>ഇ2ഇ ഗീത");
    const deity = await (await get(`/en/browse/deity/${work.deity!.slug}`)).text();
    expect(deity).toContain('id="library-works"');
    expect(deity).toContain(`href="/en/library/${work.slug}"`);

    // Search finds the work by name and the chapter by its words, and the words lead to the verse.
    const named = await call(moderator.GET("/api/v1/search", { params: { query: { q: work.title, type: "works" } } }));
    expect(named.groups[0].items.map((i) => i.slug)).toContain(work.slug);
    const words = await call(moderator.GET("/api/v1/search", { params: { query: { q: "second line", type: "passages" } } }));
    const found = words.groups[0].items.find((i) => i.slug === work.slug)!;
    expect([found.path, found.verses, found.edition]).toEqual(["1", { from: 2, to: 2 }, translation.id]);
    const opened = await get(`/en/library/${found.slug}/${found.path}?e=${found.edition}`);
    expect(opened.status).toBe(200);
    const openedHtml = await opened.text();
    expect(openedHtml).toContain("The second line");
    expect(openedHtml).toContain(`id="v${found.verses!.from}"`);

    // A long song linked to a verse: its page leads there, holds every page of the lyrics, and the chapter lists it.
    const view = await call(moderator.GET("/api/v1/library/works/{key}", { params: { path: { key: work.slug } } }));
    const title = `Long Song ${stamp}`;
    const slug = `long-song-${stamp}`;
    const song = await call(
      moderator.POST("/api/v1/songs", {
        body: newSong({
          title,
          passages: [{ sectionId: view.sections[0].id, work: work.slug, path: "1", verseFrom: 2, verseTo: null, relation: "uses", label: "" }],
          blocks: [{ key: "1", type: "original", language: "mal", script: "Mlym", title: "", body: "== ഒന്നാം ഭാഗം ==\nആദ്യം\n\n== രണ്ടാം ഭാഗം ==\nഒടുക്കം" }],
        }),
      }),
    );
    expect(song.statuses).toEqual(["published"]);
    const page = await until(async () => (await get(`/en/song/${slug}`)).text(), (t) => t.includes('id="passages-title"'), "linked song page");
    expect(page).toContain(`href="/en/library/${work.slug}/1#v2"`);
    expect(page).toContain("ആദ്യം");
    expect(page).toContain("ഒടുക്കം");
    expect(page).toMatch(/class="lyric-page" hidden=""/);
    expect(page).toContain("1 of 2 · ഒന്നാം ഭാഗം");
    // Search engines are given the words, not the page lines.
    expect(page).not.toMatch(/<meta name="description" content="[^"]*==/);
    const chapter = await (await get(`/en/library/${work.slug}/1`)).text();
    expect(chapter).toContain('id="used-in"');
    expect(chapter).toContain(`href="/en/song/${slug}"`);
    expect(chapter).toContain('class="verse-songs"');

    // Taken down: gone at once, and the song's page follows.
    await call(moderator.POST("/api/v1/library/sections/{id}/unpublish", { params: { path: { id: view.sections[0].id } } }));
    expect((await get(`/en/library/${work.slug}/1`)).status).toBe(404);
    await until(async () => (await get(`/en/song/${slug}`)).text(), (t) => !t.includes('id="passages-title"'), "link removed from the song page");
  });

  it("the revalidate endpoint refuses anyone without the secret", async () => {
    const res = await fetch(`${BASE}/api/revalidate`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ tags: ["x"] }) });
    expect(res.status).toBe(401);
  });
});
