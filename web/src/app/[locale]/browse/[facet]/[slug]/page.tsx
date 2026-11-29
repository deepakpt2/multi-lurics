import type { Metadata } from "next";
import { notFound, permanentRedirect } from "next/navigation";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { MetadataPage } from "@/components/browse/metadata-page";
import { WorkList } from "@/components/library/contents";
import { browseHref, fetchBrowse, isFacet, isNarrowed, itemHref, parseState, toQuery, type BrowseState, type FacetKey, type SongsResponse } from "@/lib/browse";
import { fetchLibrary, type Work } from "@/lib/library";
import { breadcrumbLd, localeAlternates, safeJson } from "@/lib/seo";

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

/** A value's name as shown: coded values (religion, type, form) are translated. */
async function valueName(locale: string, facet: FacetKey, text: string) {
  const group = { religion: "religions", category: "songCategories", form: "devotionalForms" }[facet as "religion"];
  if (!group) return text;
  const t = await getTranslations({ locale, namespace: "catalogue" });
  const key = `${group}.${text}` as never;
  return t.has(key) ? t(key) : text;
}

/** The state of a value's page: what the address adds to the value itself. */
function extraState(facet: FacetKey, slug: string, search: Record<string, string | string[] | undefined>) {
  const state = parseState(search);
  return { ...state, filters: state.filters.filter((f) => f.facet !== facet || f.slug !== slug) };
}

/** The Library's works that carry this value: those of a deity, a tag or a religion. */
async function worksOf(facet: FacetKey, slug: string): Promise<Work[]> {
  if (facet !== "deity" && facet !== "tag" && facet !== "religion") return [];
  const r = await fetchLibrary<{ items: Work[] }>("");
  if (!r.ok) return [];
  return r.data.items.filter((w) => (facet === "religion" ? w.religion === slug : facet === "deity" ? w.deity?.slug === slug : w.tags.some((t) => t.slug === slug)));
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
  if (!r.ok || !f?.resolved) return { robots: { index: false } };
  const t = await getTranslations({ locale, namespace: "browse" });
  const title = t("item.pageTitle", { facet, name: await valueName(locale, facet, f.label.text) });
  return {
    title,
    description: t("item.pageDescription", { title, count: r.data.total }),
    alternates: localeAlternates(locale, itemHref(facet, f.slug)),
    // The value's plain page is the one to index, once it has something to read.
    robots: { index: !narrowed && (r.data.total > 0 || (await worksOf(facet, f.slug)).length > 0), follow: true },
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
  const f = result.ok ? result.data.filters[0] : undefined;
  const [t, tc, tl] = await Promise.all([getTranslations("browse.facets"), getTranslations("breadcrumbs"), getTranslations("library")]);
  const works = f ? await worksOf(facet, f.slug) : [];
  const trail =
    f &&
    breadcrumbLd(locale, [
      [tc("home"), ""],
      [tc("browse"), "/browse"],
      [t(facet), `/browse/${facet}`],
      [await valueName(locale, facet, f.label.text), itemHref(facet, f.slug)],
    ]);
  return (
    <>
      {trail && <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: safeJson(trail) }} />}
      <MetadataPage
        facet={facet}
        slug={slug}
        state={state}
        result={result}
        library={
          works.length > 0 && (
            <section aria-labelledby="library-works">
              <h2 id="library-works">{tl("inLibrary")}</h2>
              <WorkList works={works} />
            </section>
          )
        }
      />
    </>
  );
}
