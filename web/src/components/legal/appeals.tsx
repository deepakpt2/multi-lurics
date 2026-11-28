"use client";

import { useId, useState } from "react";
import { useFormatter, useTranslations } from "next-intl";
import { api, call } from "@/api/client";
import type { components } from "@/api/schema";
import { Link } from "@/i18n/navigation";
import { Loaded, useLoad, usePaged } from "../catalogue/common";
import { ActionDialog, TextArea } from "../dialog";
import { EmptyState, LoadingState, ProblemAlert } from "../states";

type S = components["schemas"];
const STATUSES = ["open", "upheld", "denied"] as const;

function AppealRow({ a, onDone }: { a: S["TakedownAppeal"]; onDone: () => void }) {
  const t = useTranslations("legal");
  const uid = useId();
  const [note, setNote] = useState("");
  const [error, setError] = useState<unknown>();
  const [busy, setBusy] = useState(false);
  const n = a.notice;
  const decide = async (uphold: boolean) => {
    if (busy) return;
    setBusy(true);
    setError(undefined);
    try {
      await call(api.POST("/api/v1/admin/legal/appeals/{id}/decide", { params: { path: { id: a.id } }, body: { uphold, note: note.trim() || null } }));
      onDone();
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <li className="proposal" data-testid="takedown-appeal">
      {n && (
        <>
          <p>
            <span className="badge">{t(`kindsShort.${n.kind as "copyright"}`)}</span> <span dir="ltr">{n.reference}</span>{" "}
            {n.contribution_id && <Link href={`/contributions/${n.contribution_id}`}>{n.song_title ?? t("open")}</Link>}
          </p>
          <h3>{t("theNotice")}</h3>
          <p dir="auto">{n.statement}</p>
          {n.decision_note && <p dir="auto">{t("decisionNote", { note: n.decision_note })}</p>}
        </>
      )}
      <h3>{t("theAppeal")}</h3>
      <p dir="auto">{a.statement}</p>
      {a.status === "open" ? (
        <>
          <div className="field">
            <label htmlFor={`${uid}-note`}>{t("note")}</label>
            <input id={`${uid}-note`} value={note} dir="auto" onChange={(e) => setNote(e.target.value)} />
          </div>
          {error !== undefined && <ProblemAlert error={error} />}
          <p className="actions">
            <button type="button" className="button primary" disabled={busy} onClick={() => decide(true)}>
              {t("reinstate")}
            </button>
            <button type="button" className="button" disabled={busy} onClick={() => decide(false)}>
              {t("denyAppeal")}
            </button>
          </p>
        </>
      ) : (
        <>
          <span className="badge">{t(`appealStatuses.${a.status as "denied"}`)}</span>
          {a.decision_note && <p dir="auto">{t("decisionNote", { note: a.decision_note })}</p>}
        </>
      )}
    </li>
  );
}

/** Administrators decide appeals against takedowns; never their own takedown. */
export function TakedownAppealQueue() {
  const t = useTranslations("legal");
  const tm = useTranslations("catalogue");
  const id = useId();
  const [status, setStatus] = useState<(typeof STATUSES)[number]>("open");
  const list = usePaged<S["TakedownAppeal"]>(`takedown-appeals:${status}`, (cursor) => call(api.GET("/api/v1/admin/legal/appeals", { params: { query: { status, cursor } } })));
  return (
    <>
      <div className="filters">
        <div className="field">
          <label htmlFor={id}>{t("show")}</label>
          <select id={id} value={status} onChange={(e) => setStatus(e.target.value as (typeof STATUSES)[number])}>
            {STATUSES.map((s) => (
              <option key={s} value={s}>
                {t(`appealStatuses.${s}`)}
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
        <EmptyState title={status === "open" ? t("noAppeals") : t("noneListed")} />
      ) : (
        <>
          <ul className="proposals">
            {list.items.map((a) => (
              <AppealRow key={a.id} a={a} onDone={list.retry} />
            ))}
          </ul>
          {list.hasMore && (
            <button type="button" className="button" onClick={list.loadMore}>
              {tm("loadMore")}
            </button>
          )}
        </>
      )}
    </>
  );
}

function Takedown({ n, onSent }: { n: S["TakedownSummary"]; onSent: () => void }) {
  const t = useTranslations("legal");
  const format = useFormatter();
  const [open, setOpen] = useState(false);
  const [statement, setStatement] = useState("");
  const canAppeal = n.status === "taken_down" && n.appeal_status !== "open";
  return (
    <li className="queue-item" data-testid="takedown">
      <p>
        <span className="badge">{t(`statuses.${n.status as "taken_down"}`)}</span> <span dir="ltr">{n.reference}</span>{" "}
        {n.contribution_id && <Link href={`/contributions/${n.contribution_id}`}>{n.song_title ?? t("open")}</Link>}
      </p>
      {n.decided_at && <p className="muted small">{format.dateTime(new Date(n.decided_at), { dateStyle: "medium" })}</p>}
      {n.decision_note && <p dir="auto">{t("decisionNote", { note: n.decision_note })}</p>}
      {n.appeal_status && <p>{t(`yourAppeal.${n.appeal_status as "open"}`)}</p>}
      {canAppeal && (
        <button type="button" className="button" onClick={() => setOpen(true)}>
          {t("appeal")}
        </button>
      )}
      {open && (
        <ActionDialog
          title={t("appeal")}
          confirmLabel={t("sendAppeal")}
          ready={statement.trim().length >= 20}
          onClose={() => setOpen(false)}
          onConfirm={async () => {
            await call(api.POST("/api/v1/legal/notices/{id}/appeal", { params: { path: { id: n.notice_id } }, body: { statement: statement.trim() } }));
            onSent();
          }}
        >
          <TextArea label={t("appealStatement")} hint={t("appealHint")} value={statement} onChange={setStatement} rows={6} required />
        </ActionDialog>
      )}
    </li>
  );
}

/** A contributor's own taken-down lyrics, with the appeal. Shows nothing when there are none. */
export function MyTakedowns() {
  const t = useTranslations("legal");
  const load = useLoad("my-takedowns", async () => (await call(api.GET("/api/v1/me/legal-notices"))).items);
  return (
    <Loaded load={load}>
      {(items) =>
        items.length === 0 ? null : (
          <section aria-labelledby="takedowns-h">
            <h2 id="takedowns-h">{t("myTakedowns")}</h2>
            <ul className="queue">
              {items.map((n) => (
                <Takedown key={n.notice_id} n={n} onSent={load.reload} />
              ))}
            </ul>
          </section>
        )
      }
    </Loaded>
  );
}
