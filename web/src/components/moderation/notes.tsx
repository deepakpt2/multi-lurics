"use client";

import { useState } from "react";
import { useFormatter, useTranslations } from "next-intl";
import { api, call } from "@/api/client";
import type { components } from "@/api/schema";
import { usePaged } from "../catalogue/common";
import { TextArea } from "../dialog";
import { useSubmit } from "../form";
import { LoadingState, ProblemAlert } from "../states";

type Note = components["schemas"]["Note"];
export type NoteSubject = "contribution" | "comment" | "user" | "report";

function Open({ subject, id }: { subject: NoteSubject; id: string }) {
  const t = useTranslations("notes");
  const format = useFormatter();
  const [body, setBody] = useState("");
  const list = usePaged<Note>(`notes:${subject}:${id}`, (cursor) =>
    call(api.GET("/api/v1/moderation/notes", { params: { query: { subject_type: subject, subject_id: id, cursor } } })),
  );
  const add = useSubmit(async () => {
    await call(api.POST("/api/v1/moderation/notes", { body: { subject_type: subject, subject_id: id, body: body.trim() } }));
    setBody("");
    list.retry();
  });
  return (
    <div className="notes">
      {list.status === "loading" && <LoadingState />}
      {list.status === "error" && <ProblemAlert error={list.error} onReload={list.retry} />}
      {list.status === "ready" && list.items.length === 0 && <p className="muted small">{t("none")}</p>}
      <ul>
        {list.items.map((n) => (
          <li key={n.id}>
            <p dir="auto">{n.body}</p>
            <p className="muted small">{t("by", { name: n.author_name, date: format.dateTime(new Date(n.created_at), { dateStyle: "medium", timeStyle: "short" }) })}</p>
          </li>
        ))}
      </ul>
      {list.hasMore && (
        <button type="button" className="button" onClick={list.loadMore}>
          {t("more")}
        </button>
      )}
      <form onSubmit={(e) => (e.preventDefault(), body.trim() && void add.submit())}>
        <TextArea label={t("add")} hint={t("hint")} value={body} onChange={setBody} rows={2} />
        {add.error !== undefined && <ProblemAlert error={add.error} />}
        <button type="submit" className="button" disabled={!body.trim() || add.submitting}>
          {t("save")}
        </button>
      </form>
    </div>
  );
}

/** Private notes moderators keep about a lyric, comment, report or person. Loaded only when opened. */
export function ModeratorNotes({ subject, id }: { subject: NoteSubject; id: string }) {
  const t = useTranslations("notes");
  const [open, setOpen] = useState(false);
  return (
    <details className="notes-box" onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary>{t("title")}</summary>
      {open && <Open subject={subject} id={id} />}
    </details>
  );
}
