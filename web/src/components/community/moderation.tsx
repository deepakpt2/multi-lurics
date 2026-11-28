"use client";

import { useId, useState } from "react";
import { useTranslations } from "next-intl";
import { api, call } from "@/api/client";
import type { components } from "@/api/schema";
import { Link } from "@/i18n/navigation";
import { usePaged } from "../catalogue/common";
import { ModeratorNotes } from "../moderation/notes";
import { useSession } from "../session";
import { EmptyState, LoadingState, ProblemAlert } from "../states";

type S = components["schemas"];
const STATUSES = ["open", "upheld", "dismissed"] as const;

/** What a report or appeal is about, readable where it is decided. */
function Target({ type, target }: { type: string; target: S["TargetPreview"] }) {
  const t = useTranslations("community");
  const { isAdmin } = useSession();
  const author = t("writtenBy", { name: target.author_name });
  return (
    <div className="target">
      <blockquote dir="auto" translate="no">
        {target.text}
      </blockquote>
      <p className="muted small">
        {isAdmin ? <Link href={`/admin/users/${target.author_id}`}>{author}</Link> : author}
        {t("dot")}
        <Link href={`/contributions/${target.contribution_id}`}>{t("onSong", { song: target.song_title })}</Link>{" "}
        {(target.state === "hidden" || target.state === "removed") && <span className="badge">{t(`targetStates.${target.state}`)}</span>}
        {type === "comment" && target.state === "visible" && <span className="badge">{t("targetStates.visible")}</span>}
      </p>
    </div>
  );
}

function ReportRow({ r, onDone }: { r: S["Report"]; onDone: () => void }) {
  const t = useTranslations("community");
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState("");
  const [error, setError] = useState<unknown>();
  const decide = async (resolution: "upheld" | "dismissed", action?: "hide_comment" | "remove_lyric") => {
    if (busy) return;
    setBusy(true);
    setError(undefined);
    try {
      await call(api.POST("/api/v1/moderation/reports/{id}/resolve", { params: { path: { id: r.id } }, body: { resolution, action, note: note.trim() || null } }));
      onDone();
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  const up = r.target?.state !== "hidden" && r.target?.state !== "removed";
  return (
    <li className="proposal" data-testid="report">
      <p>
        <span className="badge">{t(`targets.${r.target_type as "comment"}`)}</span> <span className="badge">{t(`reasons.${r.reason as "spam"}`)}</span>{" "}
        {r.status !== "open" && <span className="badge">{t(`reportStatuses.${r.status as "upheld"}`)}</span>}
      </p>
      {r.target ? <Target type={r.target_type} target={r.target} /> : <p className="muted">{t("targetGone")}</p>}
      {r.detail && (
        <p dir="auto" className="muted">
          {t("reporterSaid", { detail: r.detail })}
        </p>
      )}
      {r.status === "open" ? (
        <>
          <div className="field">
            <label htmlFor={`note-${r.id}`}>{t("moderatorNote")}</label>
            <input id={`note-${r.id}`} value={note} dir="auto" onChange={(e) => setNote(e.target.value)} />
          </div>
          {error !== undefined && <ProblemAlert error={error} />}
          <p className="actions">
            <button type="button" className="button primary" disabled={busy} onClick={() => decide("upheld")}>
              {t("uphold")}
            </button>
            {r.target_type === "comment" && up && (
              <button type="button" className="button" disabled={busy} onClick={() => decide("upheld", "hide_comment")}>
                {t("upholdHide")}
              </button>
            )}
            {r.target_type === "contribution" && up && (
              <button type="button" className="button danger" disabled={busy} onClick={() => decide("upheld", "remove_lyric")}>
                {t("upholdRemove")}
              </button>
            )}
            <button type="button" className="button" disabled={busy} onClick={() => decide("dismissed")}>
              {t("dismiss")}
            </button>
          </p>
        </>
      ) : (
        r.resolution_note && <p dir="auto">{t("decisionNote", { note: r.resolution_note })}</p>
      )}
      <ModeratorNotes subject="report" id={r.id} />
    </li>
  );
}

export function ReportQueue() {
  const t = useTranslations("community");
  const id = useId();
  const [status, setStatus] = useState<(typeof STATUSES)[number]>("open");
  const list = usePaged<S["Report"]>(`reports:${status}`, (cursor) => call(api.GET("/api/v1/moderation/reports", { params: { query: { status, cursor } } })));
  return (
    <>
      <div className="filters">
        <div className="field">
          <label htmlFor={id}>{t("show")}</label>
          <select id={id} value={status} onChange={(e) => setStatus(e.target.value as (typeof STATUSES)[number])}>
            {STATUSES.map((s) => (
              <option key={s} value={s}>
                {t(`reportStatuses.${s}`)}
              </option>
            ))}
          </select>
        </div>
      </div>
      {list.status === "loading" ? (
        <LoadingState />
      ) : list.status === "error" ? (
        <ProblemAlert error={list.error} onReload={list.retry} />
      ) : list.items.length === 0 ? (
        <EmptyState title={status === "open" ? t("noReports") : t("noneListed")} />
      ) : (
        <>
          <ul className="proposals">
            {list.items.map((r) => (
              <ReportRow key={r.id} r={r} onDone={list.retry} />
            ))}
          </ul>
          {list.hasMore && (
            <button type="button" className="button" onClick={list.loadMore}>
              {t("more")}
            </button>
          )}
        </>
      )}
    </>
  );
}

function AppealRow({ a, onDone }: { a: S["Appeal"]; onDone: () => void }) {
  const t = useTranslations("community");
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState("");
  const [error, setError] = useState<unknown>();
  const decide = async (decision: "upheld" | "denied") => {
    setBusy(true);
    setError(undefined);
    try {
      await call(api.POST("/api/v1/moderation/appeals/{id}/decide", { params: { path: { id: a.id } }, body: { decision, note: note.trim() || null } }));
      onDone();
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <li className="proposal" data-testid="appeal">
      {a.target ? <Target type="comment" target={a.target} /> : <p className="muted">{t("targetGone")}</p>}
      <p dir="auto">{t("appealSaid", { message: a.message })}</p>
      <div className="field">
        <label htmlFor={`appeal-${a.id}`}>{t("moderatorNote")}</label>
        <input id={`appeal-${a.id}`} value={note} dir="auto" onChange={(e) => setNote(e.target.value)} />
      </div>
      {error !== undefined && <ProblemAlert error={error} />}
      <p className="actions">
        <button type="button" className="button primary" disabled={busy} onClick={() => decide("upheld")}>
          {t("restore")}
        </button>
        <button type="button" className="button" disabled={busy} onClick={() => decide("denied")}>
          {t("deny")}
        </button>
      </p>
    </li>
  );
}

export function AppealQueue() {
  const t = useTranslations("community");
  const list = usePaged<S["Appeal"]>("appeals", (cursor) => call(api.GET("/api/v1/moderation/appeals", { params: { query: { cursor } } })));
  if (list.status === "loading") return <LoadingState />;
  if (list.status === "error") return <ProblemAlert error={list.error} onReload={list.retry} />;
  if (list.items.length === 0) return <EmptyState title={t("noAppeals")} />;
  return (
    <>
      <ul className="proposals">
        {list.items.map((a) => (
          <AppealRow key={a.id} a={a} onDone={list.retry} />
        ))}
      </ul>
      {list.hasMore && (
        <button type="button" className="button" onClick={list.loadMore}>
          {t("more")}
        </button>
      )}
    </>
  );
}
