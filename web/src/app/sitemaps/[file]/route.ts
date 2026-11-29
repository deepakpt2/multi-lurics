import { offeredLocales, routing } from "@/i18n/routing";
import { itemHref } from "@/lib/browse";
import { fetchLibrarySitemap } from "@/lib/library";
import { fetchBrowseIndex, fetchSitemap, localeAlternates, pageUrl, xmlEscape } from "@/lib/seo";

export const dynamic = "force-dynamic";

const link = (hreflang: string, href: string) => `<xhtml:link rel="alternate" hreflang="${xmlEscape(hreflang)}" href="${xmlEscape(href)}"/>`;
const entry = (loc: string, alternates: string[], lastmod?: string) =>
  `  <url><loc>${xmlEscape(loc)}</loc>${lastmod ? `<lastmod>${lastmod}</lastmod>` : ""}${alternates.join("")}</url>`;

/** Songs and artists: each public page once, at its canonical URL, with `hreflang` alternates for the locales that have content. */
async function songsAndArtists(page: number) {
  const { items } = await fetchSitemap(page);
  return items.map((i) => {
    const alt = i.alternates.map((a) => link(a.locale, pageUrl(a, i.scope)));
    alt.push(link("x-default", pageUrl(i.canonical, i.scope)));
    return entry(pageUrl(i.canonical, i.scope), alt, i.lastmod);
  });
}

/** The same path in each offered language, each entry pointing at the others. */
function localized(path: string, lastmod?: string) {
  const { languages } = localeAlternates(routing.defaultLocale, path);
  const alt = Object.entries(languages).map(([l, href]) => link(l, href));
  return offeredLocales.map((l) => entry(localeAlternates(l, path).canonical, alt, lastmod));
}

/** The Library: every work and section with something to read; the first file also lists the Library itself. */
async function libraryPages(page: number) {
  const { items } = await fetchLibrarySitemap(page);
  return [...(page === 0 && items.length > 0 ? localized("/library") : []), ...items.flatMap((i) => localized(`/library/${i.path}`, i.lastmod))];
}

/** Browse pages: every metadata value with a published song, each once per offered language; the first file also lists the kinds. */
async function browsePages(page: number) {
  const { items } = await fetchBrowseIndex(page);
  const kinds = page === 0 && items.length > 0 ? ["/browse", ...[...new Set(items.map((i) => i.facet))].map((f) => `/browse/${f}`)] : [];
  return [...kinds.flatMap((path) => localized(path)), ...items.flatMap((i) => localized(itemHref(i.facet, i.slug), i.lastmod))];
}

/** One sitemap file: `{n}.xml` for songs and artists, `browse-{n}.xml` for browse pages, `library-{n}.xml`. */
export async function GET(_req: Request, { params }: { params: Promise<{ file: string }> }) {
  const { file } = await params;
  const m = /^(browse-|library-)?(\d{1,6})\.xml$/.exec(file);
  if (!m) return new Response("not found", { status: 404 });
  const urls = await (m[1] === "browse-" ? browsePages : m[1] === "library-" ? libraryPages : songsAndArtists)(Number(m[2]));
  const xml = `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">\n${urls.join("\n")}\n</urlset>\n`;
  return new Response(xml, { headers: { "content-type": "application/xml; charset=utf-8" } });
}
