import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { FacetList } from "@/components/browse/facet-list";
import { fetchBrowse, isFacet, isNarrowed, parseState, toQuery, type FacetResponse } from "@/lib/browse";
import { breadcrumbLd, localeAlternates, safeJson } from "@/lib/seo";

type Props = {
  params: Promise<{ locale: string; facet: string }>;
  searchParams: Promise<Record<string, string | string[] | undefined>>;
};

const qOf = (v: string | string[] | undefined) => (Array.isArray(v) ? v[0] : v)?.trim() ?? "";

export async function generateMetadata({ params, searchParams }: Props): Promise<Metadata> {
  const { locale, facet } = await params;
  if (!isFacet(facet)) return { robots: { index: false } };
  const sp = await searchParams;
  const t = await getTranslations({ locale, namespace: "browse" });
  return {
    title: t("facetPage.title", { facets: t(`facets.${facet}`) }),
    description: t("facetPage.description", { facets: t(`facets.${facet}`) }),
    // The plain list is the page to index; searches and filtered views are not.
    alternates: localeAlternates(locale, `/browse/${facet}`),
    robots: { index: !isNarrowed(parseState(sp)) && !qOf(sp.q), follow: true },
  };
}

export default async function Page({ params, searchParams }: Props) {
  const { locale, facet } = await params;
  if (!isFacet(facet)) notFound();
  setRequestLocale(locale);
  const sp = await searchParams;
  const state = parseState(sp);
  const q = qOf(sp.q);
  const result = await fetchBrowse<FacetResponse>(`facets/${facet}`, toQuery(state, { q }), locale);
  const [t, tc] = await Promise.all([getTranslations("browse.facets"), getTranslations("breadcrumbs")]);
  const trail = breadcrumbLd(locale, [[tc("home"), ""], [tc("browse"), "/browse"], [t(facet), `/browse/${facet}`]]);
  return (
    <>
      <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: safeJson(trail) }} />
      <FacetList facet={facet} state={state} q={q} result={result} />
    </>
  );
}
