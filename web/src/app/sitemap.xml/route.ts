import { fetchBrowseIndex, fetchSitemap, siteUrl, xmlEscape } from "@/lib/seo";

export const dynamic = "force-dynamic";


/** Index of sitemap files: one per page of the songs-and-artists feed, then one per page of browse values. */
export async function GET() {
  const [songs, browse] = await Promise.all([fetchSitemap(0), fetchBrowseIndex(0)]);
  const names = [
    ...Array.from({ length: Math.max(songs.pages, 1) }, (_, n) => `${n}`),
    ...Array.from({ length: Math.max(browse.pages, 1) }, (_, n) => `browse-${n}`),
  ];
  const files = names.map((n) => `  <sitemap><loc>${xmlEscape(`${siteUrl()}/sitemaps/${n}.xml`)}</loc></sitemap>`);
  const xml = `<?xml version="1.0" encoding="UTF-8"?>\n<sitemapindex xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${files.join("\n")}\n</sitemapindex>\n`;
  return new Response(xml, { headers: { "content-type": "application/xml; charset=utf-8" } });
}
