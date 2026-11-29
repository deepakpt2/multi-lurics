"use client";

import { useCallback, useEffect, useState } from "react";
import { useTranslations } from "next-intl";
import { api, call } from "@/api/client";
import type { components } from "@/api/schema";
import { Link, useRouter } from "@/i18n/navigation";
import { songPath } from "@/lib/song-path";
import { Name } from "../localization/localized";
import { EmptyState, LoadingState, ProblemAlert } from "../states";

export type SearchItem = components["schemas"]["SearchItem"];
type Group = components["schemas"]["SearchGroup"];

export const entityHref = (i: Pick<SearchItem, "type" | "id" | "slug">) =>
  i.type === "song" && i.slug ? songPath(i.slug) : `/${i.type}s/${i.id}`;

/** One result: where it goes, what it is, and — when it was not the shown name — what matched. */
function Result({ item, onChoose }: { item: SearchItem; onChoose?: () => void }) {
  const t = useTranslations("search");
  const tr = useTranslations();
  const kind =
    item.sub_kind && (item.type === "artist" || item.type === "album") ? tr(`catalogue.${item.type}Kinds.${item.sub_kind}`) : undefined;
  const via = item.match.via;
  return (
    <>
      <span className="entity-title">
        <Link href={entityHref(item)} onClick={onChoose}>
          <Name display={item.display} />
        </Link>
        <small className="badge">{t(`types.${item.type}`)}</small>
        {via !== "name" && <small className="badge">{t(`matched.${via}`)}</small>}
      </span>
      {via !== "name" && (
        <span className="muted small">
          {t("matchedText")} <bdi dir="auto" translate="no">{item.match.text}</bdi>
        </span>
      )}
      <span className="muted small">
        {[kind, item.detail, item.year]
          .filter((x) => x != null && x !== "")
          .join(t("separator"))}
      </span>
    </>
  );
}

type Results = { status: "loading" } | { status: "ready"; groups: Group[] } | { status: "error"; error: unknown };

/** The full search page: typed groups, each with its own "load more". */
export function SearchResults({ initialQuery }: { initialQuery: string }) {
  const t = useTranslations("search");
  const router = useRouter();
  const [input, setInput] = useState(initialQuery);
  const [state, setState] = useState<Results>({ status: "loading" });
  const [more, setMore] = useState<{ type: string; error?: unknown } | null>(null);
  const [nonce, setNonce] = useState(0);
  const q = initialQuery.trim();

  useEffect(() => {
    setInput(initialQuery);
  }, [initialQuery]);

  useEffect(() => {
    if (!q) return;
    setState({ status: "loading" });
    const ctl = new AbortController();
    call(api.GET("/api/v1/search", { params: { query: { q } }, signal: ctl.signal })).then(
      (r) => !ctl.signal.aborted && setState({ status: "ready", groups: r.groups }),
      (error) => !ctl.signal.aborted && setState({ status: "error", error }),
    );
    return () => ctl.abort();
  }, [q, nonce]);

  const loadMore = useCallback(
    async (g: Group) => {
      if (!g.next_cursor || more) return;
      setMore({ type: g.type });
      try {
        const r = await call(api.GET("/api/v1/search", { params: { query: { q, type: g.type as never, cursor: g.next_cursor } } }));
        const next = r.groups[0];
        setState((s) =>
          s.status !== "ready"
            ? s
            : { status: "ready", groups: s.groups.map((x) => (x.type === g.type ? { ...x, items: [...x.items, ...next.items], next_cursor: next.next_cursor } : x)) },
        );
        setMore(null);
      } catch (error) {
        setMore({ type: g.type, error });
      }
    },
    [q, more],
  );

  const shown = state.status === "ready" ? state.groups.filter((g) => g.items.length > 0) : [];
  return (
    <>
      <form
        role="search"
        className="search-form"
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          if (input.trim()) router.push(`/search?q=${encodeURIComponent(input.trim())}`);
        }}
      >
        <label htmlFor="search-q">{t("label")}</label>
        <input id="search-q" type="search" dir="auto" autoComplete="off" value={input} onChange={(e) => setInput(e.target.value)} />
        <button type="submit" className="button primary">
          {t("submit")}
        </button>
      </form>
      {!q && <EmptyState title={t("prompt")} />}
      {q && state.status === "loading" && <LoadingState />}
      {q && state.status === "error" && (
        <div>
          <ProblemAlert error={state.error} />
          <button type="button" className="button" onClick={() => setNonce((n) => n + 1)}>
            {t("retry")}
          </button>
        </div>
      )}
      {q && state.status === "ready" && shown.length === 0 && <EmptyState title={t("noResults", { query: q })} />}
      {shown.map((g) => (
        <section key={g.type} aria-labelledby={`group-${g.type}`}>
          <h2 id={`group-${g.type}`}>{t(`groups.${g.type as "songs"}`)}</h2>
          <ul className="entity-list search-results">
            {g.items.map((item) => (
              <li key={`${item.type}-${item.id}`}>
                <Result item={item} />
              </li>
            ))}
          </ul>
          {more?.type === g.type && more.error !== undefined && <ProblemAlert error={more.error} />}
          {g.next_cursor && (
            <button type="button" className="button" disabled={more?.type === g.type && more.error === undefined} onClick={() => loadMore(g)}>
              {t("loadMore")}
            </button>
          )}
        </section>
      ))}
    </>
  );
}
