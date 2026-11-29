"use client";

import { Plus, X } from "lucide-react";
import { useTranslations } from "next-intl";
import { useEffect, useState } from "react";
import { api, call } from "@/api/client";
import { Link } from "@/i18n/navigation";
import { MAX_COLUMNS, alignVerses, type ChapterText, type Edition, type UsedIn } from "@/lib/library";
import { TYPES, emptyPane, initialPanes, isType, ofType, parseIds, withType, type LyricType, type Pane } from "@/lib/lyric-panes";
import { ProblemAlert } from "../states";
import { SongsMarker, Verses, verseNumber } from "./chapter";
import { EditionNote } from "./edition-note";
import { useEditionLabel } from "./edition-label";

/** The reader's choice of columns, kept for each work so it follows them from chapter to chapter. */
export const columnsKey = (work: string) => `library.columns.${work}`;

function remembered(work: string): string[] {
  try {
    return parseIds(window.localStorage.getItem(columnsKey(work)) ?? "");
  } catch {
    return [];
  }
}
function remember(work: string, ids: string[]) {
  try {
    window.localStorage.setItem(columnsKey(work), ids.join(","));
  } catch {
    // Blocked storage: the choice lasts for this page.
  }
}

/** Whether the signed-in viewer may send text, asked only when something could be offered. */
function useMaySend(ask: boolean) {
  const [may, setMay] = useState(false);
  useEffect(() => {
    if (!ask) return;
    let live = true;
    call(api.GET("/api/v1/library/access")).then(
      (a) => live && setMay(a.can_submit),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [ask]);
  return may;
}

/**
 * A chapter's text, in one column or several side by side with the verses lined up: the original,
 * translations and transliterations, chosen as on a song's page.
 */
export function ChapterColumns({
  work,
  path,
  sectionId,
  editions,
  published,
  texts,
  asked,
  usedIn = [],
}: {
  work: string;
  path: string;
  sectionId: string;
  editions: Edition[];
  /** The editions this chapter has text in. */
  published: string[];
  /** The text the page came with. */
  texts: ChapterText[];
  /** Edition ids named in the address. */
  asked: string[];
  usedIn?: UsedIn[];
}) {
  const t = useTranslations("library.columns");
  const tl = useTranslations("lyrics");
  const names = useEditionLabel(editions);
  const [panes, setPanes] = useState<Pane[]>(() => initialPanes(editions, asked.length > 0 ? asked : texts.map((x) => x.edition_id)));
  const [loaded, setLoaded] = useState(() => new Map(texts.map((x) => [x.edition_id, x])));
  const [failed, setFailed] = useState<unknown>();
  const [chosen, setChosen] = useState(false);

  // An address that names no columns opens the ones last read in this work.
  useEffect(() => {
    if (asked.length > 0) return;
    const before = remembered(work).filter((x) => editions.some((e) => e.id === x));
    if (before.length === 0) return;
    // A chapter none of them reach is read as it came.
    if (before.some((x) => published.includes(x))) setPanes(initialPanes(editions, before));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const shown = panes.flatMap((p) => (p.lyricId ? [p.lyricId] : []));
  const missing = [...new Set(shown.filter((x) => published.includes(x) && !loaded.has(x)))].slice(0, MAX_COLUMNS).join(",");
  useEffect(() => {
    if (!missing) return;
    let live = true;
    setFailed(undefined);
    call(api.GET("/api/v1/library/works/{key}/section", { params: { path: { key: work }, query: { path, editions: missing } } })).then(
      (v) => live && setLoaded((m) => new Map([...m, ...v.texts.map((x) => [x.edition_id, x] as const)])),
      (e) => live && setFailed(e),
    );
    return () => {
      live = false;
    };
  }, [work, path, missing]);

  // Once the reader has chosen, the address and this browser keep the choice.
  const key = shown.join(",");
  useEffect(() => {
    if (!chosen) return;
    remember(work, key ? key.split(",") : []);
    const url = new URL(window.location.href);
    if (key) url.searchParams.set("e", key);
    else url.searchParams.delete("e");
    window.history.replaceState(null, "", url);
  }, [chosen, work, key]);

  const change = (f: (ps: Pane[]) => Pane[]) => {
    setChosen(true);
    setPanes(f);
  };
  const update = (paneKey: string, f: (p: Pane) => Pane) => change((ps) => ps.map((p) => (p.key === paneKey ? f(p) : p)));

  const columns = panes.map((p) => {
    const edition = editions.find((e) => e.id === p.lyricId);
    return { pane: p, edition, text: edition ? loaded.get(edition.id) : undefined };
  });
  const lacking = columns.some((c) => !c.text);
  const maySend = useMaySend(lacking);

  /** Why a column has no text, and what can be done about it. */
  const empty = ({ pane, edition }: (typeof columns)[number]) => {
    if (!edition) {
      if (ofType(editions, pane.type).length > 0) return <p className="muted">{t("pick")}</p>;
      return (
        <p className="muted">
          {t("none", { type: tl(`types.${pane.type}`).toLowerCase() })}{" "}
          {maySend && <Link href={`/library-manage/section/${sectionId}?add=${pane.type}`}>{t("addOne")}</Link>}
        </p>
      );
    }
    if (published.includes(edition.id)) return failed === undefined ? <p className="muted">{t("loading")}</p> : <ProblemAlert error={failed} />;
    return (
      <p className="muted">
        {t("notHere")} {maySend && <Link href={`/library-manage/section/${sectionId}?edition=${edition.id}`}>{t("addText")}</Link>}
      </p>
    );
  };

  const several = columns.length > 1;
  const only = columns[0];
  const rows = several ? alignVerses(columns.map((c) => c.text?.verses)) : [];
  return (
    <>
      <div className="column-bar">
        <div className="column-heads" style={{ ["--columns" as string]: columns.length }}>
          {columns.map(({ pane, edition }, n) => {
            const same = ofType(editions, pane.type);
            return (
              <div key={pane.key} className="column-head" role="group" aria-label={t("column", { n: n + 1 })}>
                <select aria-label={t("type")} value={pane.type} onChange={(e) => isType(e.target.value) && update(pane.key, (x) => withType(editions, x, e.target.value as LyricType))}>
                  {TYPES.map((x) => (
                    <option key={x} value={x}>
                      {tl(`types.${x}`)}
                    </option>
                  ))}
                </select>
                <select aria-label={t("language")} value={edition?.id ?? ""} disabled={same.length === 0} onChange={(e) => update(pane.key, (x) => ({ ...x, lyricId: e.target.value || null }))}>
                  <option value="">{t("choose")}</option>
                  {same.map((e) => (
                    <option key={e.id} value={e.id}>
                      {names.inType(e)}
                    </option>
                  ))}
                </select>
                {several && (
                  <button type="button" className="icon-button" aria-label={t("close", { n: n + 1 })} title={t("close", { n: n + 1 })} onClick={() => change((ps) => ps.filter((x) => x.key !== pane.key))}>
                    <X size={16} aria-hidden="true" />
                  </button>
                )}
              </div>
            );
          })}
        </div>
        {columns.length < MAX_COLUMNS && (
          <button type="button" className="button" onClick={() => change((ps) => [...ps, emptyPane(editions, ps)])}>
            <Plus size={16} aria-hidden="true" /> {t("add")}
          </button>
        )}
      </div>
      {!several ? (
        only.text && only.edition ? (
          <Verses preamble={only.text.preamble} verses={only.text.verses} lang={only.edition.language} dir={only.edition.dir} usedIn={usedIn} />
        ) : (
          empty(only)
        )
      ) : (
        <div className="parallel" style={{ ["--columns" as string]: columns.length }}>
          {lacking && (
            <div className="parallel-row">
              {columns.map((c) => (
                <div key={c.pane.key} className="parallel-cell">
                  {!c.text && empty(c)}
                </div>
              ))}
            </div>
          )}
          {columns.some((c) => c.text?.preamble) && (
            <div className="parallel-row">
              {columns.map((c) => (
                <p key={c.pane.key} className="parallel-cell verse-preamble" lang={c.edition?.language} dir={c.edition?.dir} translate="no">
                  {c.text?.preamble}
                </p>
              ))}
            </div>
          )}
          <ol>
            {rows.map((row) => (
              <li key={row.from} id={`v${row.from}`} className="parallel-row verse-row">
                {Array.from({ length: Math.min(row.to - row.from, 100) }, (_, i) => (
                  <span key={i} id={`v${row.from + i + 1}`} className="verse-anchor" />
                ))}
                <a href={`#v${row.from}`} className="verse-number" aria-label={t("verse", { number: verseNumber(row) })}>
                  {verseNumber(row)}
                </a>
                {columns.map((c, i) => (
                  <div key={c.pane.key} className="parallel-cell">
                    {/* On a narrow screen the columns stack, so each says which text it is. */}
                    {c.edition && <span className="parallel-label muted">{names.full(c.edition)}</span>}
                    {c.text && row.cells[i].length === 0 && <p className="muted">{t("missing")}</p>}
                    {row.cells[i].map((v) => (
                      <p key={v.from} lang={c.edition?.language} dir={c.edition?.dir} translate="no">
                        {/* A text that numbers these verses one by one says which is which. */}
                        {row.cells[i].length > 1 && <small className="muted">{verseNumber(v)} </small>}
                        {v.text}
                      </p>
                    ))}
                  </div>
                ))}
                <SongsMarker songs={usedIn} from={row.from} to={row.to} />
              </li>
            ))}
          </ol>
        </div>
      )}
      {[...new Map(columns.flatMap((c) => (c.text && c.edition ? [[c.edition.id, c.edition] as const] : [])))].map(([key, e]) => (
        <EditionNote key={key} edition={e} label={several ? names.full(e) : undefined} />
      ))}
    </>
  );
}
