import type { components } from "@/api/schema";
import { offeredLocales, routing } from "@/i18n/routing";
import { withoutMarkers } from "./lyric-pages";

export type PublicPage = components["schemas"]["PublicPage"];
export type PageRef = components["schemas"]["PageRef"];
export type Scope = "song" | "artist";
export type Fetched = { kind: "page"; page: PublicPage } | { kind: "moved"; to: PageRef } | { kind: "missing" };

/** Server-side only: where the API lives (the browser goes through the same-origin proxy instead). */
export const apiOrigin = () => process.env.API_ORIGIN ?? "http://127.0.0.1:8787";

/** Public origin used in canonical URLs, hreflang and sitemaps. */
export function siteUrl(): string {
  return (process.env.SITE_URL ?? process.env.LYRICS_APP_BASE_URL ?? "http://localhost:3000").replace(/\/+$/, "");
}

export const SCOPES: readonly Scope[] = ["song", "artist"];

/** The cache tag the worker invalidates when this address's page changes (see `page_tags`). */
export const slugTag = (scope: string, locale: string, slug: string) => `slug:${scope}:${locale}:${slug}`;

export function decodeSlug(raw: string): string {
  try {
    return decodeURIComponent(raw).normalize("NFC");
  } catch {
    return raw;
  }
}

/** Absolute, percent-encoded URL of a page. Query parameters are never part of it. */
export const pageUrl = (ref: PageRef, scope: string) => `${siteUrl()}${pagePath(ref, scope)}`;
export const pagePath = (ref: PageRef, scope: string) => `/${ref.locale}/${scope}/${encodeURIComponent(ref.slug)}`;

/**
 * Fetches a public page through the API. Cached (ISR) and tagged by address so a publish, rename
 * or unpublish can invalidate exactly the right pages. Unpublished content comes back 404 and
 * is never stored: the API marks it `no-store`, and only successful answers are kept.
 */
export async function fetchPage(scope: Scope, locale: string, slug: string): Promise<Fetched> {
  const url = `${apiOrigin()}/api/v1/pages/${scope}/${encodeURIComponent(slug)}?locale=${encodeURIComponent(locale)}`;
  const res = await fetch(url, { redirect: "manual", next: { revalidate: 300, tags: [slugTag(scope, locale, slug)] } });
  if (res.status === 301) return { kind: "moved", to: (await res.json()) as PageRef };
  if (res.status === 404) return { kind: "missing" };
  if (!res.ok) throw new Error(`page API answered ${res.status}`);
  return { kind: "page", page: (await res.json()) as PublicPage };
}

type SitemapItem = components["schemas"]["SitemapItem"];
export type Sitemap = { total: number; page_size: number; pages: number; items: SitemapItem[] };

export async function fetchSitemap(page: number): Promise<Sitemap> {
  const res = await fetch(`${apiOrigin()}/api/v1/sitemap?page=${page}`, { next: { revalidate: 300, tags: ["sitemap"] } });
  if (!res.ok) throw new Error(`sitemap API answered ${res.status}`);
  return (await res.json()) as Sitemap;
}

/** The same page in each offered language, for `hreflang`; `path` starts after the locale. */
export function localeAlternates(locale: string, path: string) {
  const at = (l: string) => `${siteUrl()}/${l}${path}`;
  return {
    canonical: at(locale),
    languages: { ...Object.fromEntries(offeredLocales.map((l) => [l, at(l)])), "x-default": at(routing.defaultLocale) },
  };
}

/** schema.org trail from the home page; each step is `[name, path after the locale]`. */
export function breadcrumbLd(locale: string, steps: [string, string][]) {
  return {
    "@context": "https://schema.org",
    "@type": "BreadcrumbList",
    itemListElement: steps.map(([name, path], i) => ({ "@type": "ListItem", position: i + 1, name, item: `${siteUrl()}/${locale}${path}` })),
  };
}

export type BrowseIndex = components["schemas"]["BrowseIndexResponse"];

export async function fetchBrowseIndex(page: number): Promise<BrowseIndex> {
  const res = await fetch(`${apiOrigin()}/api/v1/browse/index?page=${page}`, { next: { revalidate: 300, tags: ["sitemap"] } });
  if (!res.ok) throw new Error(`browse index API answered ${res.status}`);
  return (await res.json()) as BrowseIndex;
}

/** JSON for a `<script type="application/ld+json">`: nothing in it can close the tag. */
export const safeJson = (value: unknown) =>
  JSON.stringify(value).replace(/</g, "\\u003c").replace(/\u2028/g, "\\u2028").replace(/\u2029/g, "\\u2029");

/** schema.org description of the page: a MusicComposition (with its performance) or the artist. */
export function jsonLd(p: PublicPage): Record<string, unknown> {
  const url = pageUrl(p.canonical, p.scope);
  const person = (c: PublicPage["credits"][number]["artist"]) => ({
    "@type": "Person",
    name: c.label.text,
    ...(c.page ? { url: pageUrl(c.page, "artist") } : {}),
  });
  const credited = (role: string) => p.credits.filter((c) => c.role === role).map((c) => person(c.artist));
  if (p.scope === "song") {
    const inLanguage = p.language ?? p.lyrics[0]?.language;
    const singers = credited("singer");
    const lyrics = p.lyrics.find((l) => l.is_primary) ?? p.lyrics[0];
    return {
      "@context": "https://schema.org",
      "@type": "MusicComposition",
      name: p.title.text,
      ...(p.original_title ? { alternateName: p.original_title } : {}),
      url,
      inLanguage,
      ...(p.raga || p.deity || p.tags.length ? { keywords: [p.raga, p.deity, ...p.tags].filter(Boolean).join(", ") } : {}),
      composer: credited("composer"),
      lyricist: credited("lyricist"),
      ...(lyrics ? { lyrics: { "@type": "CreativeWork", text: withoutMarkers(lyrics.body), inLanguage: lyrics.language } } : {}),
      ...(singers.length || p.album
        ? {
            recordedAs: {
              "@type": "MusicRecording",
              name: p.title.text,
              ...(singers.length ? { byArtist: singers } : {}),
              ...(p.album ? { inAlbum: { "@type": "MusicAlbum", name: p.album.label.text } } : {}),
            },
          }
        : {}),
    };
  }
  return { "@context": "https://schema.org", "@type": p.kind === "group" ? "MusicGroup" : "Person", name: p.title.text, url };
}

/** First lines of the primary lyric (or the credits) as a plain description. */
export function describe(p: PublicPage, max = 160): string | undefined {
  const body = (p.lyrics.find((l) => l.is_primary) ?? p.lyrics[0])?.body;
  const text = body && withoutMarkers(body).replace(/\s+/g, " ").trim();
  if (!text) return undefined;
  return [...text].length > max ? `${[...text].slice(0, max - 1).join("").trimEnd()}…` : text;
}

export const xmlEscape = (s: string) =>
  s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/'/g, "&apos;");
