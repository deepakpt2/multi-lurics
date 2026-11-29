import type { Metadata } from "next";
import { permanentRedirect } from "next/navigation";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { BrowseView } from "@/components/browse/browse";
import type { DirectoryGroup } from "@/components/browse/directory";
import { browseHref, fetchBrowse, loneValue, parseState, toQuery, type BrowseState, type FacetKey, type FacetResponse, type SongsResponse } from "@/lib/browse";
import { siteUrl } from "@/lib/seo";

// The address is the state (filters, page, size): render per request, never from a build-time copy.
export const dynamic = "force-dynamic";

type Props = {
  params: Promise<{ locale: string }>;
  searchParams: Promise<Record<string, string | string[] | undefined>>;
};

/** The state as the server understood it: each filter under its current slug, once. */
function canonicalState(state: ReturnType<typeof parseState>, data: SongsResponse) {
  const seen = new Set<string>();
  const filters = data.filters
    .map((f) => ({ facet: f.facet, slug: f.slug }))
    .filter((f) => !seen.has(`${f.facet}:${f.slug}`) && seen.add(`${f.facet}:${f.slug}`));
  return { ...state, filters };
}

/** The cards offered, in order. */
const DIRECTORY: FacetKey[] = ["singer", "lyricist", "composer", "album", "year", "raga", "deity", "language", "category", "form", "religion", "occasion", "source", "tag", "artist"];
const NAMES_PER_CARD = "18";

/** The first names of each kind that fit the filters, a few requests at a time. */
async function loadDirectory(state: BrowseState, locale: string): Promise<DirectoryGroup[]> {
  const query = toQuery({ filters: state.filters, texts: state.texts }, { page_size: NAMES_PER_CARD });
  const groups: DirectoryGroup[] = [];
  for (let i = 0; i < DIRECTORY.length; i += 4) {
    const batch = DIRECTORY.slice(i, i + 4).map(async (facet) => ({ facet, result: await fetchBrowse<FacetResponse>(`facets/${facet}`, query, locale) }));
    groups.push(...(await Promise.all(batch)));
  }
  return groups;
}

export async function generateMetadata({ params, searchParams }: Props): Promise<Metadata> {
  const { locale } = await params;
  const state = parseState(await searchParams);
  const [t, r] = await Promise.all([getTranslations({ locale, namespace: "browse" }), fetchBrowse<SongsResponse>("songs", toQuery(state), locale)]);
  const data = r.ok ? r.data : null;
  const names = data?.filters.filter((f) => f.resolved).map((f) => f.label.text).join(", ");
  const here = data ? canonicalState(state, data) : undefined;
  const canonical = here ? `${siteUrl()}/${locale}${browseHref(here)}` : undefined;
  return {
    title: names ? t("byTitle", { filters: names }) : t("title"),
    description: t("metaDescription"),
    alternates: canonical ? { canonical } : undefined,
    // A list with nothing in it, or a filter that does not exist, is not worth indexing.
    robots: { index: Boolean(data && data.total > 0 && !state.texts?.length && data.filters.every((f) => f.resolved)), follow: true },
  };
}

export default async function Page({ params, searchParams }: Props) {
  const { locale } = await params;
  setRequestLocale(locale);
  const state = parseState(await searchParams);
  const result = await fetchBrowse<SongsResponse>("songs", toQuery(state), locale);
  if (result.ok) {
    // A renamed person or album keeps working, and a lone value has a page of its own: send the old
    // address to the current one for good.
    const canonical = canonicalState(state, result.data);
    const ownPage = result.data.filters.every((f) => f.resolved) && loneValue(canonical);
    if (canonical.filters.length === state.filters.length && (ownPage || toQuery(canonical) !== toQuery(state))) {
      permanentRedirect(`/${locale}${browseHref(canonical)}`);
    }
  }
  return <BrowseView state={state} result={result} directory={await loadDirectory(state, locale)} />;
}
