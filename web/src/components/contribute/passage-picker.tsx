"use client";

import { Copy, Plus, Trash2 } from "lucide-react";
import { useTranslations } from "next-intl";
import { useId, useState } from "react";
import { api, call } from "@/api/client";
import type { DraftPassage, LyricType } from "@/lib/contribute";
import { MAX_COLUMNS, RELATIONS, passageLabel, placeName, verseRange, versesIn, type Edition, type Relation, type Section, type SectionView, type Verse, type Work } from "@/lib/library";
import { useLoad } from "../catalogue/common";
import { useEditionLabel } from "../library/edition-label";
import { ProblemAlert } from "../states";

/** A passage's text, ready to become a set of lyrics. */
export type Copied = { type: LyricType; language: string; script: string; body: string };

const readChapter = (work: string, path: string, editions?: string) =>
  call(api.GET("/api/v1/library/works/{key}/section", { params: { path: { key: work }, query: { path, editions } } }));

/** The linked verses in one of the chapter's texts. */
type Source = { edition: Edition; verses: Verse[] };

/** The three-letter code the lyric fields use. */
async function threeLetter(code: string) {
  const found = (await call(api.GET("/api/v1/languages", { params: { query: { q: code, limit: 12 } } }))).items;
  return found.find((l) => l.iso639_3 === code || l.iso639_1 === code)?.iso639_3 ?? code;
}

/** Choosing one passage: the work, one of its chapters, the verses, and how the song uses them. */
function Adder({ works, onAdd }: { works: Work[]; onAdd: (p: DraftPassage) => void }) {
  const t = useTranslations("contribute.passages");
  const tr = useTranslations("library.relations");
  const id = useId();
  const [slug, setSlug] = useState("");
  const [path, setPath] = useState("");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [relation, setRelation] = useState<Relation>("uses");
  const work = useLoad(slug, async () => (slug ? call(api.GET("/api/v1/library/works/{key}", { params: { path: { key: slug } } })) : null));
  const chapter = useLoad(`${slug}/${path}`, async () => (slug && path ? readChapter(slug, path) : null));
  const tree = work.state.status === "ready" && work.state.data?.work.slug === slug ? work.state.data : null;
  const byId = new Map(tree?.sections.map((s) => [s.id, s]));
  const trailOf = (s: Section): Section[] => {
    const above = s.parent_id ? byId.get(s.parent_id) : undefined;
    return above ? [...trailOf(above), s] : [s];
  };
  const chapters = tree?.sections.filter((s) => s.published) ?? [];
  const view: SectionView | null = chapter.state.status === "ready" && path ? chapter.state.data : null;
  const here = view?.trail[view.trail.length - 1];
  const verses = view && view.work.slug === slug && here?.path === path ? (view.texts[0]?.verses ?? []) : [];
  const first = verses.find((v) => String(v.from) === from);

  const add = () => {
    if (!view || !here) return;
    const verseFrom = first ? first.from : null;
    const verseTo = first ? (verses.find((v) => String(v.from) === to)?.to ?? first.to) : null;
    onAdd({ sectionId: here.id, work: view.work.slug, path: here.path, verseFrom, verseTo, relation, label: passageLabel({ work: view.work, trail: view.trail, verse_from: verseFrom, verse_to: verseTo }) });
    setFrom("");
    setTo("");
  };

  return (
    <div className="passage-adder">
      <div className="field">
        <label htmlFor={`${id}-work`}>{t("work")}</label>
        <select
          id={`${id}-work`}
          value={slug}
          onChange={(e) => {
            setSlug(e.target.value);
            setPath("");
            setFrom("");
            setTo("");
          }}
        >
          <option value="">{t("choose")}</option>
          {works.map((w) => (
            <option key={w.id} value={w.slug}>
              {w.title}
            </option>
          ))}
        </select>
      </div>
      {tree && (
        <div className="field">
          <label htmlFor={`${id}-chapter`}>{t("chapter")}</label>
          <select
            id={`${id}-chapter`}
            value={path}
            onChange={(e) => {
              setPath(e.target.value);
              setFrom("");
              setTo("");
            }}
          >
            <option value="">{t("choose")}</option>
            {chapters.map((s) => (
              <option key={s.id} value={s.path}>
                {[placeName(tree.work.levels, trailOf(s)), s.title].filter(Boolean).join(" · ")}
              </option>
            ))}
          </select>
        </div>
      )}
      {verses.length > 0 && (
        <>
          <div className="passage-verses">
            <div className="field">
              <label htmlFor={`${id}-from`}>{t("firstVerse")}</label>
              <select
                id={`${id}-from`}
                value={from}
                onChange={(e) => {
                  setFrom(e.target.value);
                  setTo("");
                }}
              >
                <option value="">{t("wholeChapter")}</option>
                {verses.map((v) => (
                  <option key={v.from} value={v.from}>
                    {verseRange(v.from, v.to)}
                  </option>
                ))}
              </select>
            </div>
            {first && (
              <div className="field">
                <label htmlFor={`${id}-to`}>{t("lastVerse")}</label>
                <select id={`${id}-to`} value={to} onChange={(e) => setTo(e.target.value)}>
                  <option value="">{t("sameVerse")}</option>
                  {verses
                    .filter((v) => v.from > first.from)
                    .map((v) => (
                      <option key={v.from} value={v.from}>
                        {verseRange(v.from, v.to)}
                      </option>
                    ))}
                </select>
              </div>
            )}
          </div>
          <div className="field">
            <label htmlFor={`${id}-relation`}>{t("relation")}</label>
            <select id={`${id}-relation`} value={relation} onChange={(e) => setRelation(e.target.value as Relation)}>
              {RELATIONS.map((r) => (
                <option key={r} value={r}>
                  {tr(r)}
                </option>
              ))}
            </select>
          </div>
          <p>
            <button type="button" className="button" onClick={add}>
              <Plus size={16} aria-hidden="true" /> {t("add")}
            </button>
          </p>
        </>
      )}
      {[work, chapter].map((l, i) => l.state.status === "error" && <ProblemAlert key={i} error={l.state.error} />)}
    </div>
  );
}

/**
 * A song's links to the Library. Hidden while there is nothing to link to. `onCopy` puts a linked
 * passage's text into the lyrics; the song keeps that copy as its own.
 */
export function PassagePicker({
  value,
  onChange,
  readOnly,
  onCopy,
  error,
}: {
  value: DraftPassage[];
  onChange: (passages: DraftPassage[]) => void;
  readOnly?: boolean;
  onCopy: (c: Copied) => void;
  error?: string;
}) {
  const t = useTranslations("contribute.passages");
  const tr = useTranslations("library.relations");
  const works = useLoad("library", async () => (await call(api.GET("/api/v1/library"))).items.filter((w) => w.chapters > 0 && !w.hidden));
  const found = works.state.status === "ready" ? works.state.data : [];
  const [copied, setCopied] = useState<string | null>(null);
  const [failed, setFailed] = useState<unknown>();
  const [gone, setGone] = useState<string | null>(null);
  const [choosing, setChoosing] = useState<{ key: string; sources: Source[] } | null>(null);
  const names = useEditionLabel(choosing?.sources.map((s) => s.edition) ?? []);
  if (value.length === 0 && (readOnly || found.length === 0)) return null;

  const take = async ({ edition, verses }: Source, key: string) => {
    setChoosing(null);
    try {
      onCopy({
        type: edition.type as LyricType,
        language: await threeLetter(edition.language),
        script: edition.script,
        body: verses.map((v) => v.text).join("\n\n"),
      });
      setCopied(key);
    } catch (e) {
      setFailed(e);
    }
  };
  /** Copies at once when one text has the verses; with a translation or transliteration too, asks which. */
  const copy = async (p: DraftPassage, key: string) => {
    setFailed(undefined);
    setGone(null);
    setCopied(null);
    setChoosing(null);
    try {
      let view = await readChapter(p.work, p.path);
      if (view.published_editions.length > 1) view = await readChapter(p.work, p.path, view.published_editions.slice(0, MAX_COLUMNS).join(","));
      const sources = view.texts.flatMap((x): Source[] => {
        const edition = view.editions.find((e) => e.id === x.edition_id);
        const verses = versesIn(x.verses, p.verseFrom, p.verseTo);
        return edition && verses.length > 0 ? [{ edition, verses }] : [];
      });
      if (sources.length === 0) setGone(key);
      else if (sources.length === 1) await take(sources[0], key);
      else setChoosing({ key, sources });
    } catch (e) {
      setFailed(e);
    }
  };

  return (
    <fieldset className="passage-picker">
      <legend>{t("title")}</legend>
      <p className="muted small">{t("hint")}</p>
      {value.length > 0 && (
        <ul className="passage-chosen">
          {value.map((p, i) => {
            const key = `${p.sectionId}:${p.verseFrom}:${p.verseTo}`;
            return (
              <li key={key}>
                <bdi translate="no">{p.label}</bdi>
                {readOnly ? (
                  <span className="muted small">{tr(p.relation)}</span>
                ) : (
                  <select aria-label={t("relationOf", { name: p.label })} value={p.relation} onChange={(e) => onChange(value.map((x, n) => (n === i ? { ...x, relation: e.target.value as Relation } : x)))}>
                    {RELATIONS.map((r) => (
                      <option key={r} value={r}>
                        {tr(r)}
                      </option>
                    ))}
                  </select>
                )}
                <button type="button" className="button" aria-label={t("copyOf", { name: p.label })} onClick={() => void copy(p, key)}>
                  <Copy size={16} aria-hidden="true" /> {t("copy")}
                </button>
                {!readOnly && (
                  <button type="button" className="icon-button" aria-label={t("removeOf", { name: p.label })} title={t("removeOf", { name: p.label })} onClick={() => onChange(value.filter((_, n) => n !== i))}>
                    <Trash2 size={16} aria-hidden="true" />
                  </button>
                )}
                {choosing?.key === key && (
                  <div className="passage-sources" role="group" aria-label={t("copyWhich")}>
                    <span className="muted small">{t("copyWhich")}</span>
                    {choosing.sources.map((source) => (
                      <button key={source.edition.id} type="button" className="button" onClick={() => void take(source, key)}>
                        {names.full(source.edition)}
                      </button>
                    ))}
                  </div>
                )}
                {gone === key && (
                  <span className="field-error" role="status">
                    {t("copyGone")}
                  </span>
                )}
                {copied === key && (
                  <span className="muted small" role="status">
                    {t("copied")}
                  </span>
                )}
              </li>
            );
          })}
        </ul>
      )}
      {failed !== undefined && <ProblemAlert error={failed} />}
      {error && <p className="field-error">{error}</p>}
      {!readOnly && found.length > 0 && <Adder works={found} onAdd={(p) => onChange([...value.filter((x) => !(x.sectionId === p.sectionId && x.verseFrom === p.verseFrom && x.verseTo === p.verseTo)), p])} />}
    </fieldset>
  );
}
