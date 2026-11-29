"use client";

import { useTranslations } from "next-intl";
import { Link } from "@/i18n/navigation";
import { toProblem } from "@/api/client";
import {
  browseHref,
  isNarrowed,
  valueHref,
  type BrowseState,
  type FacetKey,
  type FacetResponse,
  type Loaded,
} from "@/lib/browse";
import { Name } from "../localization/localized";
import { EmptyState, ErrorState } from "../states";
import { FacetNav } from "./browse";
import { EntityImage } from "../media/entity-image";
import { FACET_ICON, IMAGE_OF } from "./facets";
import { FilterSearch, useValueLabel } from "./filter-search";
import { BrowseHero } from "./hero";
import { useNavigate } from "./navigate";
import { Pager } from "./pager";

/**
 * One kind of metadata, paged. Each entry opens that value's own page, keeping any filters the visitor
 * already chose, so "all albums of this singer" is the same list with a singer filter.
 */
export function FacetList({
  facet,
  state,
  q,
  result,
}: {
  facet: FacetKey;
  state: BrowseState;
  q: string;
  result: Loaded<FacetResponse>;
}) {
  const t = useTranslations("browse");
  const tc = useTranslations("breadcrumbs");
  const label = useValueLabel();
  const Icon = FACET_ICON[facet];
  const path = `/browse/${facet}`;
  const data = result.ok ? result.data : null;
  const { pending, push } = useNavigate();
  return (
    <div className="browse-shell">
      <BrowseHero
        crumbs={[
          { label: tc("browse"), href: "/browse" },
          { label: t(`facets.${facet}`), href: path },
          ...(isNarrowed(state) || q ? [{ label: tc("filtered") }] : []),
        ]}
        title={
          <>
            <Icon size={28} aria-hidden="true" /> {t("facetPage.title", { facets: t(`facets.${facet}`) })}
          </>
        }
      >
        <FilterSearch state={state} filters={data?.filters ?? []} onChange={(next) => push(browseHref(next, path, { q }))} busy={pending} />
      </BrowseHero>
      <FacetNav current={facet} state={state} />
      <form className="search-form" role="search" action={path} method="get">
        {state.filters.map((f) => (
          <input
            key={`${f.facet}:${f.slug}`}
            type="hidden"
            name={f.facet}
            value={f.slug}
          />
        ))}
        {state.texts?.map((x) => <input key={x} type="hidden" name="text" value={x} />)}
        <label htmlFor="facet-q">
          {t("facetPage.filter", { facets: t(`facets.${facet}`) })}
        </label>
        <input
          id="facet-q"
          name="q"
          type="search"
          dir="auto"
          autoComplete="off"
          defaultValue={q}
        />
        <button type="submit" className="button primary">
          {t("facetPage.submit")}
        </button>
      </form>
      {isNarrowed(state) && (
        <p className="muted">
          {t("facetPage.inContext", { facets: t(`facets.${facet}`) })}{" "}
          <Link href={browseHref(state)}>{t("facetPage.allSongs")}</Link>
        </p>
      )}
      {!result.ok && <ErrorState error={toProblem(null, result.status)} />}
      {data && data.items.length === 0 && (
        <EmptyState
          title={q ? t("facetPage.noMatch", { q }) : t("facetPage.empty")}
        />
      )}
      {data && data.items.length > 0 && (
        <ul className="facet-values" aria-label={t(`facets.${facet}`)}>
          {data.items.map((v) => (
            <li key={v.slug}>
              {IMAGE_OF[facet] && (
                <EntityImage
                  type={IMAGE_OF[facet]}
                  id={v.id ?? undefined}
                  imageId={v.image_id}
                  name={v.label.text}
                  size={48}
                />
              )}
              <Link
                prefetch={false}
                href={valueHref(state, facet, v.slug)}
              >
                {v.id ? <Name display={{ ...v.label, text: label(facet, v.label) }} /> : <bdi translate="no">{label(facet, v.label)}</bdi>}
              </Link>
              <small className="muted">
                {t("facetPage.songs", { count: v.songs })}
              </small>
            </li>
          ))}
        </ul>
      )}
      {data && (
        <Pager
          path={path}
          state={state}
          pages={data.total_pages}
          extra={{ q }}
        />
      )}
    </div>
  );
}
