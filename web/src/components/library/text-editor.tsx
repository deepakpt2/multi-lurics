"use client";

import { useMemo, useState } from "react";
import { Copy } from "lucide-react";
import { useTranslations } from "next-intl";
import { api, call } from "@/api/client";
import type { components } from "@/api/schema";
import { Link } from "@/i18n/navigation";
import { parseVerses, placeName, sectionPath, verseRange, type Edition } from "@/lib/library";
import { Loaded, useLoad } from "../catalogue/common";
import { ActionDialog } from "../dialog";
import { useSubmit } from "../form";
import { useSession } from "../session";
import { ProblemAlert } from "../states";
import { Verses } from "./chapter";
import { EditionForm } from "./edition-form";
import { useEditionLabel } from "./edition-label";
import { EditionNote } from "./edition-note";
import { Row } from "./fields";

type Editor = components["schemas"]["LibraryEditor"];

/** Punctuation between the parts of a heading. */
const COMMA = ", ";
const COLON = ": ";

/** Another text of the chapter, beside the box, to translate or transliterate from. */
function Reference({ view }: { view: Editor }) {
  const t = useTranslations("libraryManage.editor");
  const names = useEditionLabel(view.editions);
  const text = view.reference;
  const edition = view.editions.find((e) => e.id === text?.edition_id);
  if (!text || !edition) return null;
  return (
    <aside className="editor-reference panel" aria-label={t("reference", { name: names.full(edition) })}>
      <h3>{names.full(edition)}</h3>
      <div className="reader-text">
        <Verses preamble={text.preamble} verses={text.verses} lang={edition.language} dir={edition.dir} />
      </div>
    </aside>
  );
}

function Form({ view, onSaved, onReload }: { view: Editor; onSaved: (published: boolean) => void; onReload: () => void }) {
  const t = useTranslations("libraryManage.editor");
  const tv = useTranslations("validation");
  // Someone's own waiting text is what they were working on.
  const [text, setText] = useState(view.mine_pending?.body ?? view.published?.body ?? "");
  const [note, setNote] = useState(view.mine_pending?.note ?? "");
  const [preview, setPreview] = useState(false);
  const parsed = useMemo(() => parseVerses(text), [text]);
  const save = useSubmit(async () => {
    const done = await call(
      api.POST("/api/v1/library/sections/{id}/text", {
        params: { path: { id: view.trail[view.trail.length - 1].id } },
        body: { edition_id: view.edition?.id ?? null, body: text, base_revision_id: view.published?.id ?? null, note: note.trim() || null },
      }),
    );
    onSaved(done.published);
  });
  const lang = view.edition?.language;
  const dir = view.edition?.dir ?? "auto";
  // The reference's verse numbers, ready to be filled in: texts line up by number.
  const numbers = view.reference?.verses.map((v) => `[${verseRange(v.from, v.to).replace("–", "-")}]\n`).join("\n");
  return (
    <form
      className={view.reference ? "editor-columns" : undefined}
      onSubmit={(e) => {
        e.preventDefault();
        void save.submit();
      }}
    >
      <div>
        {view.mine_pending && <p className="alert alert-warning">{t("yourPending")}</p>}
        <Row name="body" label={t("text")} hint={t("textHint")} errors={save.fieldErrors}>
          {(p) => <textarea {...p} className="lyrics-input chapter-input" rows={18} lang={lang} dir={dir} translate="no" value={text} onChange={(e) => setText(e.target.value)} />}
        </Row>
        {numbers && !text.trim() && (
          <p>
            <button type="button" className="button" onClick={() => setText(numbers)}>
              <Copy size={16} aria-hidden="true" /> {t("copyNumbers")}
            </button>
          </p>
        )}
        <p className="muted small" role="status">
          {!text.trim()
            ? t("startHint")
            : "verses" in parsed
              ? t("count", { count: parsed.verses.length })
              : `${tv(parsed.code)}${parsed.verse ? ` ${t("atVerse", { number: parsed.verse })}` : ""}`}
        </p>
        <Row name="note" label={t("note")} errors={save.fieldErrors}>
          {(p) => <input {...p} type="text" dir="auto" value={note} onChange={(e) => setNote(e.target.value)} />}
        </Row>
        {save.error !== undefined && <ProblemAlert error={save.error} onReload={onReload} />}
        <p className="actions">
          <button type="submit" className="button primary" disabled={save.submitting || !("verses" in parsed)}>
            {view.access.can_manage ? t("publish") : t("send")}
          </button>
          <button type="button" className="button" aria-pressed={preview} disabled={!("verses" in parsed)} onClick={() => setPreview((v) => !v)}>
            {t("preview")}
          </button>
        </p>
        {preview && "verses" in parsed && (
          <div className="reader-text panel">
            <Verses preamble={parsed.preamble} verses={parsed.verses} lang={lang} dir={dir} />
          </div>
        )}
      </div>
      <Reference view={view} />
    </form>
  );
}

function History({ view }: { view: Editor }) {
  const t = useTranslations("libraryManage.editor");
  if (view.history.length === 0) return null;
  return (
    <section>
      <h2>{t("history")}</h2>
      <ul className="manage-list">
        {view.history.map((r) => (
          <li key={r.id}>
            <span className={r.is_current ? "badge status-active" : "badge"}>{r.is_current ? t("current") : t(`status.${r.status}`)}</span>
            <bdi translate="no">{r.created_by_name}</bdi>
            <time dateTime={r.created_at}>{new Date(r.created_at).toISOString().slice(0, 10)}</time>
            {r.note && <bdi className="muted">{r.note}</bdi>}
            {r.decision_note && <bdi className="muted">{t("reason", { reason: r.decision_note })}</bdi>}
          </li>
        ))}
      </ul>
    </section>
  );
}

/** Adding a translation or transliteration (or the original) from a chapter's editor. */
function AddEdition({ view, type, onAdded }: { view: Editor; type?: string; onAdded: (e: Edition) => void }) {
  const t = useTranslations("libraryManage.edition");
  const [open] = useState(!!type || view.editions.length === 0);
  const start = type ?? (view.editions.length === 0 ? "original" : "translation");
  return (
    <details className="panel" open={open}>
      <summary>{t("add")}</summary>
      <EditionForm work={view.work} type={start} onSaved={onAdded} />
    </details>
  );
}

/** Takes this text of the chapter off the public pages. */
function Unpublish({ view, name, onDone }: { view: Editor; name: string; onDone: () => void }) {
  const t = useTranslations("libraryManage.editor");
  const [asking, setAsking] = useState(false);
  return (
    <>
      <p className="actions">
        <button type="button" className="button ghost danger" onClick={() => setAsking(true)}>
          {t("unpublish")}
        </button>
      </p>
      {asking && (
        <ActionDialog
          title={t("unpublish")}
          confirmLabel={t("unpublish")}
          onClose={() => setAsking(false)}
          onConfirm={async () => {
            await call(
              api.POST("/api/v1/library/sections/{id}/unpublish", {
                params: { path: { id: view.trail[view.trail.length - 1].id }, query: { edition: view.edition!.id } },
              }),
            );
            onDone();
          }}
        >
          <p>{t("unpublishExplain", { name })}</p>
        </ActionDialog>
      )}
    </>
  );
}

function Chapter({ view, add, onSwitch, onReload }: { view: Editor; add?: string; onSwitch: (edition: string) => void; onReload: () => void }) {
  const t = useTranslations("libraryManage.editor");
  const tm = useTranslations("libraryManage");
  const names = useEditionLabel(view.editions);
  const [saved, setSaved] = useState<boolean>();
  const here = view.trail[view.trail.length - 1];
  const edition = view.edition;
  return (
    <>
      <h2 translate="no">
        <bdi>{view.work.title}</bdi>
        {COMMA}
        {placeName(view.work.levels, view.trail)}
        {here.title && (
          <>
            {COLON}
            <bdi>{here.title}</bdi>
          </>
        )}
      </h2>
      <p className="actions">
        {view.access.can_manage && (
          <Link href={`/library-manage/work/${view.work.slug}`} className="button">
            {tm("backToWork")}
          </Link>
        )}
        {view.published && (
          <Link href={`${sectionPath(view.work.slug, here.path)}?e=${edition?.id}`} className="button">
            {tm("readerView")}
          </Link>
        )}
      </p>
      {edition && view.editions.length > 1 && (
        <div className="field">
          <label htmlFor="editor-edition">{t("which")}</label>
          <select id="editor-edition" value={edition.id} onChange={(e) => onSwitch(e.target.value)}>
            {view.editions.map((e) => (
              <option key={e.id} value={e.id}>
                {names.full(e)}
              </option>
            ))}
          </select>
        </div>
      )}
      <AddEdition key={add ?? ""} view={view} type={add} onAdded={(e) => onSwitch(e.id)} />
      {saved !== undefined && (
        <p className="alert alert-success" role="status">
          {saved ? t("published") : t("sent")}
        </p>
      )}
      {edition ? (
        <>
          <Form
            key={`${view.published?.id}|${view.mine_pending?.id}`}
            view={view}
            onReload={onReload}
            onSaved={(published) => {
              setSaved(published);
              onReload();
            }}
          />
          <EditionNote edition={edition} />
          {view.access.can_manage && view.published && <Unpublish view={view} name={names.full(edition)} onDone={onReload} />}
        </>
      ) : (
        <p className="alert alert-warning">{tm("edition.needed")}</p>
      )}
      <History view={view} />
    </>
  );
}

/**
 * Writes one chapter's text in one of the work's editions. Whether it is published at once or reviewed
 * first is the server's rule. `edition` and `add` come from the address: the text to open, or the type of
 * a new one to add.
 */
export function ChapterEditor({ id, edition, add }: { id: string; edition?: string; add?: string }) {
  const t = useTranslations("libraryManage.editor");
  const { user } = useSession();
  const [chosen, setChosen] = useState({ edition, add });
  const key = `${id}|${chosen.edition ?? ""}|${user?.id ?? ""}`;
  const fetchView = () => call(api.GET("/api/v1/library/sections/{id}/text", { params: { path: { id }, query: chosen.edition ? { edition: chosen.edition } : {} } }));
  const load = useLoad(key, fetchView);
  // After a save the new state arrives quietly: the page stays, with its confirmation.
  const [fresh, setFresh] = useState<{ key: string; view: Editor }>();
  const refresh = () => {
    fetchView().then((view) => setFresh({ key, view }), () => load.reload());
  };
  if (user === undefined) return null;
  if (user === null)
    return (
      <p className="alert alert-warning">
        <Link href="/login">{t("signIn")}</Link>
      </p>
    );
  const switchTo = (next: string) => {
    setFresh(undefined);
    setChosen({ edition: next, add: undefined });
    const url = new URL(window.location.href);
    url.searchParams.delete("add");
    url.searchParams.set("edition", next);
    window.history.replaceState(null, "", url);
  };
  return (
    <Loaded load={load}>
      {(first) => {
        const view = fresh?.key === key ? fresh.view : first;
        return <Chapter key={view.edition?.id ?? "none"} view={view} add={chosen.add} onSwitch={switchTo} onReload={refresh} />;
      }}
    </Loaded>
  );
}
