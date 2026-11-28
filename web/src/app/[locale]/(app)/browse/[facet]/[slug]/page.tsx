import type { Metadata } from "next";
import { notFound, permanentRedirect } from "next/navigation";
import { setRequestLocale } from "next-intl/server";
import { MetadataPage } from "@/components/browse/metadata-page";
import { browseHref, fetchBrowse, isFacet, isNarrowed, itemHref, parseState, toQuery, type BrowseState, type FacetKey, type SongsResponse } from "@/lib/browse";
import { siteUrl } from "@/lib/seo";

type Props = {
  params: Promise<{ locale: string; facet: string; slug: string }>;
  searchParams: Promise<Record<string, string | string[] | undefined>>;
};

const decode = (s: string) => {
  try {
    return decodeURIComponent(s).normalize("NFC");
  } catch {
    return s;
  }
};

/** The state of a value's page: what the address adds to the value itself. */
function extraState(facet: FacetKey, slug: string, search: Record<string, string | string[] | undefined>) {
  const state = parseState(search);
  return { ...state, filters: state.filters.filter((f) => f.facet !== facet || f.slug !== slug) };
}

/** Songs of one value and any further filters, grouped by album; the page size is the largest the API allows. */
async function load(locale: string, facet: FacetKey, slug: string, state: BrowseState) {
  const query = toQuery({ filters: [{ facet, slug }, ...state.filters], texts: state.texts, sort: "album", pageSize: 50, page: state.page });
  return fetchBrowse<SongsResponse>("songs", query, locale);
}

export async function generateMetadata({ params, searchParams }: Props): Promise<Metadata> {
  const { locale, facet, slug } = await params;
  if (!isFacet(facet)) return { robots: { index: false } };
  const narrowed = isNarrowed(extraState(facet, decode(slug), await searchParams));
  const r = await load(locale, facet, decode(slug), parseState({}));
  const f = r.ok ? r.data.filters[0] : undefined;
  if (!f?.resolved) return { robots: { index: false } };
  return {
    title: f.label.text,
    alternates: { canonical: `${siteUrl()}/${locale}${itemHref(facet, f.slug)}` },
    // The value's plain page is the one to index.
    robots: { index: !narrowed, follow: true },
  };
}

export default async function Page({ params, searchParams }: Props) {
  const { locale, facet, slug: raw } = await params;
  if (!isFacet(facet)) notFound();
  setRequestLocale(locale);
  const slug = decode(raw);
  const state = extraState(facet, slug, await searchParams);
  const result = await load(locale, facet, slug, state);
  if (result.ok) {
    const f = result.data.filters[0];
    if (!f?.resolved) notFound();
    // A renamed value keeps its old address: send it to the current one.
    if (f.slug !== slug) permanentRedirect(`/${locale}${browseHref(state, itemHref(facet, f.slug))}`);
  }
  return <MetadataPage facet={facet} slug={slug} state={state} result={result} />;
}
