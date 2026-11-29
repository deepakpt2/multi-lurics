"use client";

import { useMemo, useState } from "react";
import { useTranslations } from "next-intl";
import { api, call } from "@/api/client";
import type { components } from "@/api/schema";
import { Link } from "@/i18n/navigation";
import { parseVerses, placeName, sectionPath } from "@/lib/library";
import { Loaded, useLoad } from "../catalogue/common";
import { useSubmit } from "../form";
import { useSession } from "../session";
import { ProblemAlert } from "../states";
import { Verses } from "./chapter";
import { EditionNote } from "./edition-note";
import { Row } from "./fields";

type Editor = components["schemas"]["LibraryEditor"];

/** Punctuation between the parts of a heading. */
const COMMA = ", ";
const COLON = ": ";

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
        body: { body: text, base_revision_id: view.published?.id ?? null, note: note.trim() || null },
      }),
    );
    onSaved(done.published);
  });
  const lang = view.edition?.language;
  const dir = view.edition?.dir ?? "auto";
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        void save.submit();
      }}
    >
      {view.mine_pending && <p className="alert alert-warning">{t("yourPending")}</p>}
      <Row name="body" label={t("text")} hint={t("textHint")} errors={save.fieldErrors}>
        {(p) => <textarea {...p} className="lyrics-input chapter-input" rows={18} lang={lang} dir={dir} translate="no" value={text} onChange={(e) => setText(e.target.value)} />}
      </Row>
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

/** Writes one chapter's text. Whether it is published at once or reviewed first is the server's rule. */
export function ChapterEditor({ id }: { id: string }) {
  const t = useTranslations("libraryManage.editor");
  const tm = useTranslations("libraryManage");
  const { user } = useSession();
  const [saved, setSaved] = useState<boolean>();
  const load = useLoad(`${id}|${user?.id ?? ""}`, () => call(api.GET("/api/v1/library/sections/{id}/text", { params: { path: { id } } })));
  if (user === undefined) return null;
  if (user === null)
    return (
      <p className="alert alert-warning">
        <Link href="/login">{t("signIn")}</Link>
      </p>
    );
  return (
    <Loaded load={load}>
      {(view) => {
        const here = view.trail[view.trail.length - 1];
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
                <Link href={sectionPath(view.work.slug, here.path)} className="button">
                  {tm("readerView")}
                </Link>
              )}
            </p>
            {saved !== undefined && (
              <p className="alert alert-success" role="status">
                {saved ? t("published") : t("sent")}
              </p>
            )}
            {view.edition ? (
              <>
                <Form
                  key={`${view.published?.id}|${view.mine_pending?.id}`}
                  view={view}
                  onReload={load.reload}
                  onSaved={(published) => {
                    setSaved(published);
                    load.reload();
                  }}
                />
                <EditionNote edition={view.edition} />
              </>
            ) : (
              <p className="alert alert-warning">{tm("edition.needed")}</p>
            )}
            <History view={view} />
          </>
        );
      }}
    </Loaded>
  );
}
