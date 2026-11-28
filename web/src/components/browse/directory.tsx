"use client";

import { useTranslations } from "next-intl";
import { Link } from "@/i18n/navigation";
import { browseHref, withFilter, type BrowseState, type FacetKey, type FacetResponse, type Loaded } from "@/lib/browse";
import { FACET_ICON } from "./facets";
import { useValueLabel } from "./filter-search";

export type DirectoryGroup = { facet: FacetKey; result: Loaded<FacetResponse> };

/**
 * A card for each kind of metadata. On a wide screen it lists names (choosing one adds it as a filter) with
 * a link to the rest; on a phone the whole card opens that kind's list. Kinds with nothing to offer are left out.
 */
export function BrowseDirectory({ state, groups }: { state: BrowseState; groups: DirectoryGroup[] }) {
  const t = useTranslations("browse");
  const label = useValueLabel();
  const shown = groups.flatMap((g) => (g.result.ok && g.result.data.items.length > 0 ? [{ facet: g.facet, data: g.result.data }] : []));
  if (shown.length === 0) return null;
  return (
    <section className="directory" aria-labelledby="directory-title">
      <h2 id="directory-title">{t("directory.title")}</h2>
      <nav aria-label={t("browseBy")}>
        <ul className="directory-cards">
          {shown.map(({ facet, data }) => {
            const Icon = FACET_ICON[facet];
            return (
              <li key={facet} className="directory-card" data-facet={facet}>
                <h3>
                  <Icon size={30} strokeWidth={1.5} aria-hidden="true" />
                  <Link href={browseHref({ filters: state.filters, texts: state.texts }, `/browse/${facet}`)}>
                    {t("directory.heading", { facets: t(`facets.${facet}`) })}
                  </Link>
                </h3>
                <p className="directory-preview" aria-hidden="true">
                  {data.items.map((v) => label(facet, v.label)).join(", ")}
                </p>
                <ul className="directory-values">
                  {data.items.map((v) => (
                    <li key={v.slug}>
                      {/* Many links: fetched when chosen, not as they scroll into view. */}
                      <Link
                        prefetch={false}
                        href={browseHref(withFilter(state, { facet, slug: v.slug }))}
                        aria-current={state.filters.some((f) => f.facet === facet && f.slug === v.slug) ? "true" : undefined}
                      >
                        {/* Names only: a card is a list to scan, so the "which language" tags are left to the pages. */}
                        <span lang={v.label.language ?? undefined} dir={v.label.dir} translate="no">
                          {label(facet, v.label)}
                        </span>
                      </Link>
                    </li>
                  ))}
                </ul>
                {data.total > data.items.length && (
                  <Link className="directory-more" href={browseHref({ filters: state.filters, texts: state.texts }, `/browse/${facet}`)}>
                    {t("directory.all", { count: data.total })}
                  </Link>
                )}
              </li>
            );
          })}
        </ul>
      </nav>
    </section>
  );
}
