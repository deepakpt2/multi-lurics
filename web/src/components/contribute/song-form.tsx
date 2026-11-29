"use client";

import { Plus, Trash2 } from "lucide-react";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useId, useRef, useState } from "react";
import { ApiProblem, api, call } from "@/api/client";
import type { components } from "@/api/schema";
import { Link, useRouter } from "@/i18n/navigation";
import {
  DEVOTIONAL_FORMS,
  EMPTY_DRAFT,
  ENGLISH,
  RELIGIONS,
  SONG_TYPES,
  buildPatch,
  buildSubmission,
  draftOf,
  gaps,
  type Block,
  type Draft,
  type DraftKey,
  type Gap,
  type Prefill,
} from "@/lib/contribute";
import { songPath } from "@/lib/song-path";
import { youtubeId } from "@/lib/youtube";
import { useLoad } from "../catalogue/common";
import { DEBOUNCE_MS } from "../entities/entity-picker";
import { useSubmit } from "../form";
import { LanguagePicker } from "../localization/language-picker";
import { languageName } from "../localization/localized";
import { languageLabel } from "../localization/names";
import { useSession } from "../session";
import { ProblemAlert } from "../states";
import { LyricFields } from "./lyric-fields";
import { NamePicker, type Chosen } from "./name-picker";
import { PassagePicker, type Copied } from "./passage-picker";

type S = components["schemas"];
type Language = S["Language"];
export type SavedSong = { song: S["SongDetail"]; lyrics: S["SongLyric"][] };

let n = 0;
const blockKey = () => `b${++n}`;
const firstBlock = (): Block => ({ key: blockKey(), type: "original", language: "", followsSong: true, script: "", body: "", title: "" });
const newDraft = (prefill?: Prefill): Draft => ({ ...EMPTY_DRAFT, ...prefill?.values, blocks: [firstBlock()] });

/** The form's own fields, as the server names them in field errors. */
type Field =
  | "passages" | "category" | "language" | "title" | "original_title" | "singers" | "composers" | "lyricists" | "album" | "year"
  | "religion" | "deity" | "devotional_form" | "source_work" | "occasions" | "raga" | "tags" | "youtube" | "lyrics";
const PEOPLE = ["singers", "composers", "lyricists"] as const;
type NameField = (typeof PEOPLE)[number] | "album";

/** Existing songs with a similar title, as you type, so the same song is not added twice. */
function SimilarSongs({ title }: { title: string }) {
  const t = useTranslations("contribute");
  const q = title.trim();
  const [found, setFound] = useState<{ q: string; items: { id: string; slug?: string | null; text: string; detail?: string }[] } | null>(null);
  useEffect(() => {
    if (q.length < 2) return;
    const ctl = new AbortController();
    const timer = setTimeout(() => {
      call(api.GET("/api/v1/search", { params: { query: { q, type: "songs", limit: 5 } }, signal: ctl.signal }))
        .then((r) => {
          if (ctl.signal.aborted) return;
          const items = (r.groups.find((g) => g.type === "songs")?.items ?? []).map((i) => ({ id: i.id, slug: i.slug, text: i.display.text, detail: i.year ? String(i.year) : undefined }));
          setFound({ q, items });
        })
        .catch(() => undefined);
    }, DEBOUNCE_MS);
    return () => {
      clearTimeout(timer);
      ctl.abort();
    };
  }, [q]);
  if (q.length < 2 || found?.q !== q || found.items.length === 0) return null;
  return (
    <div className="alert alert-warning similar" role="status">
      <p>{t("similar.title")}</p>
      <ul>
        {found.items.map((i) => (
          <li key={i.id}>
            <Link href={songPath(i.slug ?? i.id)} target="_blank">
              <span dir="auto">{i.text}</span>
            </Link>
            {i.detail && <small className="muted"> {i.detail}</small>}
          </li>
        ))}
      </ul>
      <p className="muted small">{t("similar.hint")}</p>
    </div>
  );
}

/** A typed name that several people or albums have: the contributor says which one is meant. */
function WhichOne({ field, name, ids, onPick }: { field: NameField; name: string; ids: readonly string[]; onPick: (c: Chosen) => void }) {
  const t = useTranslations("contribute.ambiguous");
  const load = useLoad(ids.join(), () =>
    Promise.all(
      ids.map(async (id) => {
        if (field === "album") {
          const a = await call(api.GET("/api/v1/albums/{id}", { params: { path: { id } } }));
          return { id, name: a.title, detail: a.release_year ? String(a.release_year) : "", href: `/albums/${id}` };
        }
        const a = await call(api.GET("/api/v1/artists/{id}", { params: { path: { id } } }));
        return { id, name: a.name, detail: a.disambiguation ?? "", href: `/artists/${id}` };
      }),
    ),
  );
  const found = load.state.status === "ready" ? load.state.data : [];
  return (
    <div className="alert alert-warning" role="alert">
      <p>{t("title", { name })}</p>
      {load.state.status === "error" && <ProblemAlert error={load.state.error} />}
      <ul className="entity-list">
        {found.map((c) => (
          <li key={c.id}>
            <button type="button" className="button" onClick={() => onPick({ id: c.id, name: c.name })}>
              {t("use", { name: c.detail ? `${c.name} (${c.detail})` : c.name })}
            </button>{" "}
            <Link href={c.href} target="_blank">
              {t("view")}
            </Link>
          </li>
        ))}
      </ul>
      <p className="actions">
        <button type="button" className="button" onClick={() => onPick({ name, createNew: true })}>
          {t("new", { name })}
        </button>
      </p>
    </div>
  );
}

/** A saved set of lyrics the viewer may revise: only its text changes here. */
function SavedLyrics({ block, lyric, onBody }: { block: Block; lyric: S["SongLyric"]; onBody: (body: string) => void }) {
  const t = useTranslations("contribute");
  const tl = useTranslations("lyrics");
  const locale = useLocale();
  const id = useId();
  return (
    <fieldset className="lyric-entry">
      <legend>
        {[tl(`types.${block.type}`), languageName(block.language, locale)].join(tl("separator"))}
      </legend>
      <p className="meta">
        <span className="badge" data-status={lyric.contribution.status}>
          {tl(`status.${lyric.contribution.status}`)}
        </span>{" "}
        <Link href={`/contributions/${block.contributionId}/history`}>{tl("history")}</Link>
      </p>
      {lyric.review_note && <p className="alert alert-warning">{tl("reviewNoteShown", { note: lyric.review_note })}</p>}
      <div className="field">
        <label htmlFor={id}>{t("fields.lyrics")}</label>
        <textarea id={id} className="lyrics-input" rows={14} dir={lyric.contribution.dir} lang={block.language} translate="no" value={block.body} onChange={(e) => onBody(e.target.value)} />
      </div>
    </fieldset>
  );
}

/**
 * The one song form, for a new song (`prefill`) and for a saved one (`saved`). It writes the details,
 * the people, the album and the lyrics together. When the viewer is not the song's creator or a
 * moderator, what is already filled in is fixed and they can only add what is missing; the server
 * enforces the same rule.
 */
export function SongForm({ prefill, saved, onReload }: { prefill?: Prefill; saved?: SavedSong; onReload?: () => void }) {
  const t = useTranslations("contribute");
  const tc = useTranslations("catalogue");
  const tl = useTranslations("lyrics");
  const tv = useTranslations("validation");
  const locale = useLocale();
  const router = useRouter();
  const id = useId();
  const { user } = useSession();
  // What was loaded, to send only what changes.
  const [before, setBefore] = useState<Draft>(() => (saved ? draftOf(saved.song, saved.lyrics) : newDraft(prefill)));
  const [d, setD] = useState<Draft>(before);
  const set = <K extends DraftKey>(k: K, v: Draft[K]) => setD((x) => ({ ...x, [k]: v }));
  const setBlock = (key: string, change: Partial<Block>) => setD((x) => ({ ...x, blocks: x.blocks.map((b) => (b.key === key ? { ...b, ...change } : b)) }));
  const [songLanguage, setSongLanguage] = useState<Language | null>(null);
  /** A passage's text goes into the first set of new lyrics still empty, or a set of its own. */
  const copyPassage = (c: Copied) =>
    setD((x) => {
      const filled = { type: c.type, language: c.language, followsSong: false, script: c.script, body: c.body };
      const empty = x.blocks.find((b) => !b.contributionId && !b.body.trim());
      return { ...x, blocks: empty ? x.blocks.map((b) => (b === empty ? { ...b, ...filled } : b)) : [...x.blocks, { ...firstBlock(), ...filled }] };
    });
  const [done, setDone] = useState<S["SongSaved"] | null>(null);
  // Once a submit was refused, the list of what is missing follows the form as it is filled in.
  const [tried, setTried] = useState(false);
  const missing: Gap[] = tried ? gaps(d, !saved) : [];
  const [unchanged, setUnchanged] = useState(false);

  const fill = !!saved && !saved.song.can_edit;
  const locked = (k: Exclude<DraftKey, "blocks">) => {
    if (!saved) return prefill?.locked.has(k) ?? false;
    const v = before[k];
    return fill && v.length > 0;
  };

  // "Add it anyway" still holds while a shared name is being settled.
  const allowed = useRef(false);
  const s = useSubmit(async (draft: Draft, allowDuplicate: boolean) => {
    allowed.current = allowDuplicate;
    setUnchanged(false);
    const incomplete = gaps(draft, !saved).length > 0;
    setTried(incomplete);
    if (incomplete) return;
    if (!saved) {
      setDone(await call(api.POST("/api/v1/songs", { body: buildSubmission(draft, allowDuplicate) })));
      return;
    }
    const patch = buildPatch(before, draft, saved.song.version);
    if (Object.keys(patch).length === 1) {
      setUnchanged(true);
      return;
    }
    const result = await call(api.PATCH("/api/v1/songs/{id}", { params: { path: { id: saved.song.id } }, body: patch }));
    if (result.statuses.every((x) => x === "published") && result.kept_titles.length === 0) router.push(songPath(result.slug));
    else setDone(result);
  });

  if (user === undefined) return null;
  if (user === null)
    return (
      <p className="alert alert-warning">
        {t("signInFirst")} <Link href="/login">{t("signIn")}</Link>
      </p>
    );

  if (done) {
    const waiting = done.statuses.some((x) => x !== "published");
    return (
      <section className="contribute-done" role="status">
        <h2>{t("done.title")}</h2>
        <p>{waiting ? t("done.pending") : saved ? t("done.saved") : t("done.published")}</p>
        {done.kept_titles.length > 0 && <p>{t("done.keptTitles", { languages: done.kept_titles.map((l) => languageName(l, locale)).join(", ") })}</p>}
        <p className="actions">
          <Link className="button primary" href={songPath(done.slug)}>
            {t("done.view")}
          </Link>
          {!saved && (
            <button
              type="button"
              className="button"
              onClick={() => {
                const next = newDraft(prefill);
                setDone(null);
                setTried(false);
                setBefore(next);
                setD(next);
                setSongLanguage(null);
              }}
            >
              {t("done.another")}
            </button>
          )}
        </p>
      </section>
    );
  }

  const error = s.error instanceof ApiProblem ? s.error : undefined;
  const fieldError = (field: Field) => {
    const e = s.fieldErrors.find((x) => x.field === field);
    if (!e) return undefined;
    return tv.has(e.code) ? tv(e.code) : tv("generic");
  };
  const shown = (field: Field) => {
    const message = fieldError(field);
    return message && <p className="field-error">{message}</p>;
  };
  const invalid = (field: Field, gap?: Gap) => (fieldError(field) || (gap && missing.includes(gap)) ? true : undefined);

  // A typed name that means several records.
  const ambiguous = error?.code === "ambiguous_name" ? { field: error.fieldErrors[0]?.field as NameField, name: error.problem.detail ?? "", ids: error.problem.candidate_ids ?? [] } : null;
  const duplicate = error?.code === "possible_duplicate" ? (error.problem.candidate_ids ?? []) : null;
  const choose = (field: NameField, name: string, picked: Chosen) => {
    const meant = (c: Chosen) => !c.id && c.name.trim().toLowerCase() === name.toLowerCase();
    const next = { ...d, [field]: d[field].map((c) => (meant(c) ? picked : c)) };
    setD(next);
    void s.submit(next, allowed.current);
  };

  const isFilm = d.category === "film";
  const devotional = d.category === "devotional";
  const needsOwnName = !!d.language && d.language !== ENGLISH && d.language !== "en";
  const people = { singers: t("fields.singers"), composers: t("fields.composers"), lyricists: t("fields.lyricists") };
  const added = d.blocks.filter((b) => !b.contributionId);
  // Lyrics others wrote: listed, and changed from their own page.
  const others = saved?.lyrics.filter((l) => !l.revision_id) ?? [];
  // The song's first lyrics are the original in its language; anything after them is a further version.
  const none = d.blocks.length === 0 && others.length === 0;

  return (
    <form
      noValidate
      className="contribute-form"
      onSubmit={(e) => {
        e.preventDefault();
        void s.submit(d, false);
      }}
    >
      {s.error !== undefined && !ambiguous && !duplicate && <ProblemAlert error={s.error} onReload={onReload} />}
      {fill && <p className="muted">{t("fillHint")}</p>}
      <fieldset className="contribute-section">
        <legend>{t("sections.about")}</legend>
        <div className="field">
          <label htmlFor={`${id}-cat`}>{t("fields.category")}</label>
          <select id={`${id}-cat`} value={d.category} required disabled={locked("category")} aria-invalid={invalid("category", "category")} onChange={(e) => set("category", e.target.value as Draft["category"])}>
            <option value="">{t("choose")}</option>
            {SONG_TYPES.map((c) => (
              <option key={c} value={c}>
                {tc(`songCategories.${c}`)}
              </option>
            ))}
          </select>
          {shown("category")}
        </div>
        <div className="field">
          <label htmlFor={`${id}-lang`}>{t("fields.language")}</label>
          {locked("language") ? (
            <>
              <input id={`${id}-lang`} value={songLanguage ? languageLabel(songLanguage) : languageName(d.language, locale)} readOnly disabled />
              {!songLanguage && (
                // Still looked up: the lyric fields need its direction and script.
                <span hidden>
                  <LanguagePicker value={d.language} onChange={() => undefined} onLoaded={setSongLanguage} />
                </span>
              )}
            </>
          ) : (
            <LanguagePicker
              id={`${id}-lang`}
              value={d.language}
              invalid={invalid("language", "language")}
              onLoaded={(l) => {
                setSongLanguage(l);
                // A saved song or a link may give the short code; the form keeps one spelling.
                const same = (x: Draft): Draft => (x.language === l.iso639_1 ? { ...x, language: l.iso639_3 } : x);
                setBefore(same);
                setD(same);
              }}
              onChange={(code, l) => {
                set("language", code);
                setSongLanguage(l ?? null);
              }}
            />
          )}
          {shown("language")}
        </div>
        <div className="field">
          <label htmlFor={`${id}-title`}>{t("fields.title")}</label>
          <input id={`${id}-title`} dir="ltr" lang="en" translate="no" value={d.title} required disabled={locked("title")} aria-invalid={invalid("title", "title")} onChange={(e) => set("title", e.target.value)} />
          <p className="muted small">{t("hints.title")}</p>
          {shown("title")}
        </div>
        {!saved && <SimilarSongs title={d.title} />}
        {needsOwnName && (
          <div className="field">
            <label htmlFor={`${id}-own`}>{songLanguage ? t("fields.originalTitleIn", { language: languageLabel(songLanguage) }) : t("fields.originalTitle")}</label>
            <input
              id={`${id}-own`}
              dir={songLanguage?.is_rtl ? "rtl" : "auto"}
              lang={songLanguage?.iso639_1 ?? songLanguage?.iso639_3}
              translate="no"
              value={d.originalTitle}
              required
              disabled={locked("originalTitle")}
              aria-invalid={invalid("original_title", "originalTitle")}
              onChange={(e) => set("originalTitle", e.target.value)}
            />
            {shown("original_title")}
          </div>
        )}
        {PEOPLE.map((k) => (
          <NamePicker key={k} label={people[k]} type="artist" value={d[k]} readOnly={!!saved && locked(k)} onChange={(v) => set(k, v)} error={fieldError(k)} />
        ))}
        <NamePicker
          label={isFilm ? t("fields.film") : t("fields.album")}
          type="album"
          single
          value={d.album}
          readOnly={!!saved && locked("album")}
          onChange={(v) => set("album", v)}
          hint={prefill?.locked.has("album") ? t("hints.fixed") : undefined}
          error={fieldError("album")}
        />
        <div className="field">
          <label htmlFor={`${id}-year`}>{t("fields.year")}</label>
          <input id={`${id}-year`} type="number" inputMode="numeric" value={d.year} disabled={locked("year")} aria-invalid={invalid("year")} onChange={(e) => set("year", e.target.value)} />
          {shown("year")}
        </div>
        {devotional && (
          <>
            <div className="field">
              <label htmlFor={`${id}-rel`}>{t("fields.religion")}</label>
              <select id={`${id}-rel`} value={d.religion} required disabled={locked("religion")} aria-invalid={invalid("religion", "religion")} onChange={(e) => set("religion", e.target.value)}>
                <option value="">{t("choose")}</option>
                {RELIGIONS.map((r) => (
                  <option key={r} value={r}>
                    {tc(`religions.${r}`)}
                  </option>
                ))}
              </select>
              {shown("religion")}
            </div>
            <NamePicker label={t("fields.deity")} type="deity" single value={d.deity} readOnly={!!saved && locked("deity")} onChange={(v) => set("deity", v)} error={fieldError("deity")} />
            <div className="field">
              <label htmlFor={`${id}-form`}>{t("fields.form")}</label>
              <select id={`${id}-form`} value={d.form} disabled={locked("form")} aria-invalid={invalid("devotional_form")} onChange={(e) => set("form", e.target.value)}>
                <option value="">{t("choose")}</option>
                {DEVOTIONAL_FORMS.map((f) => (
                  <option key={f} value={f}>
                    {tc(`devotionalForms.${f}`)}
                  </option>
                ))}
              </select>
              {shown("devotional_form")}
            </div>
            <div className="field">
              <label htmlFor={`${id}-src`}>{t("fields.source")}</label>
              <input id={`${id}-src`} dir="auto" value={d.source} disabled={locked("source")} aria-invalid={invalid("source_work")} onChange={(e) => set("source", e.target.value)} />
              {shown("source_work")}
            </div>
            <div className="field">
              <label htmlFor={`${id}-occ`}>{t("fields.occasions")}</label>
              <input id={`${id}-occ`} dir="auto" value={d.occasions} disabled={locked("occasions")} aria-invalid={invalid("occasions")} onChange={(e) => set("occasions", e.target.value)} />
              <p className="muted small">{t("hints.occasions")}</p>
              {shown("occasions")}
            </div>
          </>
        )}
        <NamePicker label={t("fields.raga")} type="raga" single value={d.raga} readOnly={!!saved && locked("raga")} onChange={(v) => set("raga", v)} error={fieldError("raga")} />
        <NamePicker label={t("fields.tags")} type="tag" value={d.tags} readOnly={!!saved && locked("tags")} onChange={(v) => set("tags", v)} error={fieldError("tags")} />
        <div className="field">
          <label htmlFor={`${id}-yt`}>{t("fields.youtube")}</label>
          <input id={`${id}-yt`} dir="ltr" value={d.youtube} disabled={locked("youtube")} aria-invalid={invalid("youtube")} onChange={(e) => set("youtube", e.target.value)} />
          <p className="muted small">{t("hints.youtube")}</p>
          {d.youtube.trim() !== "" && youtubeId(d.youtube) === null && (
            <p className="muted small" role="status">
              {t("hints.youtubeUnrecognised")}
            </p>
          )}
          {shown("youtube")}
        </div>
        <PassagePicker
          value={d.passages}
          onChange={(v) => set("passages", v)}
          readOnly={!!saved && !saved.song.passages_open}
          onCopy={copyPassage}
          error={fieldError("passages")}
        />
      </fieldset>

      <fieldset className="contribute-section lyrics-section">
        <legend>{t("sections.lyrics")}</legend>
        {shown("lyrics")}
        {saved &&
          d.blocks
            .filter((b) => b.contributionId)
            .map((b) => <SavedLyrics key={b.key} block={b} lyric={saved.lyrics.find((l) => l.contribution.id === b.contributionId)!} onBody={(body) => setBlock(b.key, { body })} />)}
        {others.length > 0 && (
          <ul className="entity-list">
            {others.map((l) => (
              <li key={l.contribution.id}>
                <Link href={`/contributions/${l.contribution.id}`}>
                  {[tl(`types.${l.contribution.type}`), languageName(l.contribution.language, locale)].join(tl("separator"))}
                </Link>
              </li>
            ))}
          </ul>
        )}
        {added.map((b, i) => (
          <fieldset key={b.key} className="lyric-entry">
            <legend>{t("lyricsNumber", { n: i + 1 })}</legend>
            <LyricFields block={b} songLanguage={songLanguage} onChange={(c) => setBlock(b.key, c)} />
            {/* A new song keeps at least one set. */}
            {(saved || added.length > 1) && (
              <p>
                <button type="button" className="button" onClick={() => setD((x) => ({ ...x, blocks: x.blocks.filter((y) => y.key !== b.key) }))}>
                  <Trash2 size={16} aria-hidden="true" /> {t("removeBlock")}
                </button>
              </p>
            )}
          </fieldset>
        ))}
        <p>
          <button
            type="button"
            className="button"
            onClick={() => set("blocks", [...d.blocks, none ? firstBlock() : { ...firstBlock(), type: "translation", followsSong: false }])}
          >
            <Plus size={16} aria-hidden="true" /> {none ? t("addLyrics") : t("addMoreLyrics")}
          </button>
        </p>
      </fieldset>

      {missing.length > 0 && (
        <div className="alert alert-error" role="alert">
          <ul>
            {missing.map((m) => (
              <li key={m}>{t(`missing.${m}`)}</li>
            ))}
          </ul>
        </div>
      )}
      {unchanged && (
        <p className="alert alert-warning" role="status">
          {t("nothingChanged")}
        </p>
      )}
      {ambiguous && <WhichOne field={ambiguous.field} name={ambiguous.name} ids={ambiguous.ids} onPick={(c) => choose(ambiguous.field, ambiguous.name, c)} />}
      {duplicate && (
        <div className="alert alert-warning" role="alert">
          <p>{t("duplicate")}</p>
          <ul>
            {duplicate.map((song) => (
              <li key={song}>
                <Link href={`/songs/${song}`} target="_blank">
                  {t("duplicateView")}
                </Link>
              </li>
            ))}
          </ul>
          <p className="actions">
            <button type="button" className="button" onClick={() => void s.submit(d, true)}>
              {t("duplicateAnyway")}
            </button>
          </p>
        </div>
      )}
      <p className="muted small">{t("reviewNote")}</p>
      <p className="actions">
        <button className="button primary" type="submit" disabled={s.submitting} aria-busy={s.submitting}>
          {s.submitting ? t("submitting") : saved ? t("saveChanges") : t("submit")}
        </button>
        {saved && (
          <Link className="button" href={songPath(saved.song.slug)}>
            {tc("cancel")}
          </Link>
        )}
      </p>
    </form>
  );
}
