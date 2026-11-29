"use client";

import { BookOpen, Search, X } from "lucide-react";
import { useTranslations } from "next-intl";
import { useEffect, useId, useRef, useState } from "react";
import { api, call } from "@/api/client";
import { Link, useRouter } from "@/i18n/navigation";
import { workPath } from "@/lib/library";
import { browseHref, isNarrowed, withFilter, withText, withoutFilter, withoutText, type BrowseFilter, type BrowseState, type Selected, type Suggestion } from "@/lib/browse";
import { Name } from "../localization/localized";
import { ProblemAlert } from "../states";
import { FACET_ICON } from "./facets";
import { useNavigate } from "./navigate";

export const DEBOUNCE_MS = 250;
export const MIN_CHARS = 2;

type Suggestions = { status: "idle" } | { status: "loading" } | { status: "done"; items: Suggestion[] } | { status: "error"; error: unknown };

/** A facet value's label: codes (religion, category) are translated, names are shown as served. */
export function useValueLabel() {
  const t = useTranslations();
  return (facet: string, label: BrowseFilter["label"]) => {
    if (facet === "religion" && t.has(`catalogue.religions.${label.text}`)) return t(`catalogue.religions.${label.text}` as never);
    if (facet === "category" && t.has(`catalogue.songCategories.${label.text}`)) return t(`catalogue.songCategories.${label.text}` as never);
    if (facet === "form" && t.has(`catalogue.devotionalForms.${label.text}`)) return t(`catalogue.devotionalForms.${label.text}` as never);
    return label.text;
  };
}

/**
 * The search that filters: chips for what is already chosen, and one input for the next. It suggests
 * typed values ("Singer: Yesudas") limited to what exists together with the chips, so each step narrows
 * the last. Choosing metadata adds a chip; choosing a song opens it.
 *
 * Enter without a chosen suggestion is an ordinary search: on a browse page the words become a chip that
 * combines with the others; in the header (`variant="header"`) it opens the full search results.
 */
export function FilterSearch({
  state,
  filters,
  onChange,
  busy,
  context = [],
  variant = "page",
}: {
  state: BrowseState;
  /** Labels for the chips, as the server resolved them. */
  filters: BrowseFilter[];
  onChange: (next: BrowseState) => void;
  busy?: boolean;
  /** Filters that are already in force but are not chips: the value a value's own page is about. */
  context?: Selected[];
  variant?: "page" | "header";
}) {
  const t = useTranslations("browse");
  const th = useTranslations("search");
  const router = useRouter();
  const uid = useId();
  const input = useRef<HTMLInputElement>(null);
  const [text, setText] = useState("");
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(-1);
  const [retry, setRetry] = useState(0);
  const [found, setFound] = useState<Suggestions>({ status: "idle" });
  const valueLabel = useValueLabel();
  // Labels of filters just chosen, shown before the server has answered with its own.
  const known = useRef(new Map<string, BrowseFilter["label"]>());
  for (const f of filters) known.current.set(`${f.facet}:${f.slug}`, f.label);

  const header = variant === "header";
  const label = header ? th("label") : t("search.label");
  const q = text.trim();
  const enough = [...q].length >= MIN_CHARS;
  const texts = state.texts ?? [];
  const asked = new URLSearchParams([
    ...[...context, ...state.filters].map((f) => [f.facet, f.slug] as [string, string]),
    ...texts.map((x) => ["text", x] as [string, string]),
  ]).toString();

  useEffect(() => {
    if (!enough) {
      setFound({ status: "idle" });
      return;
    }
    setFound({ status: "loading" });
    setActive(-1);
    const ctl = new AbortController();
    const timer = setTimeout(async () => {
      try {
        const qs = [new URLSearchParams({ q, limit: "10" }).toString(), asked].filter(Boolean).join("&");
        const r = await call(
          api.GET("/api/v1/browse/suggest", { params: { query: { q } }, querySerializer: () => qs, signal: ctl.signal }),
        );
        if (!ctl.signal.aborted) setFound({ status: "done", items: r.items });
      } catch (error) {
        if (!ctl.signal.aborted) setFound({ status: "error", error });
      }
    }, DEBOUNCE_MS);
    return () => {
      clearTimeout(timer);
      ctl.abort();
    };
  }, [q, enough, asked, retry]);

  const items = found.status === "done" ? found.items : [];
  const showList = open && enough;
  const fullSearch = `/search?q=${encodeURIComponent(q)}`;

  const done = () => {
    setText("");
    setOpen(false);
    setActive(-1);
  };

  const choose = (s: Suggestion) => {
    void api.POST("/api/v1/search/suggest/accepted").catch(() => undefined);
    done();
    if (s.kind === "song") {
      router.push(`/song/${encodeURIComponent(s.slug)}`, { locale: s.locale as never });
      return;
    }
    if (s.kind === "work") {
      router.push(workPath(s.slug));
      return;
    }
    known.current.set(`${s.kind}:${s.slug}`, s.label);
    onChange(withFilter(state, { facet: s.kind, slug: s.slug }));
    if (!header) input.current?.focus();
  };

  const search = () => {
    done();
    if (header) router.push(fullSearch);
    else onChange(withText(state, q));
  };

  const removeLast = () => {
    if (texts.length) onChange(withoutText(state, texts[texts.length - 1]));
    else if (state.filters.length) onChange(withoutFilter(state, state.filters.length - 1));
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown" && items.length) {
      e.preventDefault();
      setOpen(true);
      setActive((a) => (a + 1) % items.length);
    } else if (e.key === "ArrowUp" && items.length) {
      e.preventDefault();
      setOpen(true);
      setActive((a) => (a <= 0 ? items.length - 1 : a - 1));
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (showList && active >= 0 && items[active]) choose(items[active]);
      else if (q) search();
    } else if (e.key === "Escape") {
      setOpen(false);
      setActive(-1);
    } else if (e.key === "Backspace" && text === "") {
      removeLast();
    }
  };

  return (
    <div className={header ? "search-box" : "browse-search"} role="search" aria-label={label} aria-busy={busy || undefined}>
      <div className="search-field">
        <div className={header ? undefined : "filter-box"} onClick={() => input.current?.focus()}>
          {!header && <Search size={20} aria-hidden="true" />}
          <input
            ref={input}
            id={`${uid}-input`}
            type="text"
            role="combobox"
            aria-label={label}
            placeholder={header ? th("placeholder") : isNarrowed(state) ? t("search.placeholderMore") : t("search.placeholder")}
            aria-expanded={showList && items.length > 0}
            aria-controls={`${uid}-list`}
            aria-autocomplete="list"
            aria-activedescendant={active >= 0 ? `${uid}-o${active}` : undefined}
            autoComplete="off"
            autoCapitalize="off"
            spellCheck={false}
            enterKeyHint="search"
            dir="auto"
            value={text}
            onChange={(e) => {
              setText(e.target.value);
              setActive(-1);
              setOpen(true);
            }}
            onFocus={() => setOpen(true)}
            onBlur={() => setOpen(false)}
            onKeyDown={onKeyDown}
          />
        </div>
        <div className="search-popover" hidden={!showList}>
          {found.status === "loading" && (
            <p className="muted small" role="status">
              {t("search.searching")}
            </p>
          )}
          {found.status === "error" && (
            <div onMouseDown={(e) => e.preventDefault()}>
              <ProblemAlert error={found.error} />
              <button type="button" className="button" onClick={() => setRetry((n) => n + 1)}>
                {t("search.retry")}
              </button>
            </div>
          )}
          <ul id={`${uid}-list`} role="listbox" aria-label={t("search.suggestions")} className="entity-options" hidden={items.length === 0}>
            {items.map((s, i) => {
              const Icon = s.kind === "song" ? null : s.kind === "work" ? BookOpen : FACET_ICON[s.kind];
              return (
                <li
                  key={`${s.kind}:${s.slug}`}
                  id={`${uid}-o${i}`}
                  role="option"
                  aria-selected={i === active}
                  data-active={i === active || undefined}
                  data-kind={s.kind}
                  className="entity-option"
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => choose(s)}
                >
                  <span className="entity-title">
                    <small className="badge kind-badge" data-kind={s.kind}>
                      {Icon && <Icon size={12} aria-hidden="true" />}
                      {t(`facet.${s.kind}`)}
                    </small>
                    <Name display={{ ...s.label, text: valueLabel(s.kind, s.label), fallback: s.label.fallback && s.kind !== "work" }} />
                  </span>
                  {s.via !== "name" && (
                    <span className="muted small">
                      {t("search.matched", { text: s.matched })}
                    </span>
                  )}
                  {s.kind === "song" && <span className="muted small">{t("search.opensSong")}</span>}
                  {s.kind === "work" && <span className="muted small">{t("search.opensWork")}</span>}
                </li>
              );
            })}
          </ul>
          {found.status === "done" && (
            <p className="muted small" role="status">
              {items.length === 0 ? t("search.none", { query: q }) : t("search.count", { count: items.length })}
            </p>
          )}
          {/* Always offered, whether or not suggestions have arrived: what Enter does, and the full search. */}
          <p className="search-actions" onMouseDown={(e) => e.preventDefault()}>
            {!header && (
              <button type="button" className="button" onClick={search}>
                <Search size={16} aria-hidden="true" /> {t("search.byWords", { query: q })}
              </button>
            )}
            <Link href={fullSearch} onClick={done}>
              {t("search.searchAll", { query: q })}
            </Link>
          </p>
        </div>
      </div>
      {!header && isNarrowed(state) && (
        <div className="chip-row">
          <ul className="filter-chips" aria-label={t("search.filters")}>
            {state.filters.map((f, i) => {
              const value = known.current.get(`${f.facet}:${f.slug}`);
              const Icon = FACET_ICON[f.facet];
              const unresolved = filters.find((x) => x.facet === f.facet && x.slug === f.slug)?.resolved === false;
              const name = value ? valueLabel(f.facet, value) : f.slug;
              return (
                <li key={`${f.facet}:${f.slug}`} className="filter-chip" data-facet={f.facet} data-unresolved={unresolved || undefined}>
                  <Icon size={14} aria-hidden="true" />
                  <span className="chip-kind">{t("search.kindLabel", { kind: t(`facet.${f.facet}`) })}</span>
                  <bdi dir="auto" translate="no">
                    {name}
                  </bdi>
                  <button type="button" aria-label={t("search.remove", { facet: t(`facet.${f.facet}`), name })} onClick={() => onChange(withoutFilter(state, i))}>
                    <X size={14} aria-hidden="true" />
                  </button>
                </li>
              );
            })}
            {texts.map((x) => (
              <li key={`text:${x}`} className="filter-chip" data-facet="text">
                <Search size={14} aria-hidden="true" />
                <span className="chip-kind">{t("search.kindLabel", { kind: t("search.words") })}</span>
                <bdi dir="auto">{x}</bdi>
                <button type="button" aria-label={t("search.remove", { facet: t("search.words"), name: x })} onClick={() => onChange(withoutText(state, x))}>
                  <X size={14} aria-hidden="true" />
                </button>
              </li>
            ))}
          </ul>
          <button type="button" className="button ghost clear-all" onClick={() => onChange({ ...state, filters: [], texts: [], page: 1 })}>
            {t("search.clearAll")}
          </button>
        </div>
      )}
    </div>
  );
}

const NOTHING: BrowseState = { filters: [], texts: [], page: 1, pageSize: 20, sort: "newest" };

/** The search in the site header: choosing a filter opens browse with it; Enter searches everything. */
export function HeaderSearch() {
  const { pending, push } = useNavigate();
  return <FilterSearch variant="header" state={NOTHING} filters={[]} onChange={(s) => push(browseHref(s))} busy={pending} />;
}
