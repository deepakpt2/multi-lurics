"use client";

import { useId, useState } from "react";
import { useFormatter, useTranslations } from "next-intl";
import { RotateCcw } from "lucide-react";
import { api, call } from "@/api/client";
import type { components } from "@/api/schema";
import { Link } from "@/i18n/navigation";
import { usePaged } from "../catalogue/common";
import { useSession } from "../session";
import { EmptyState, ErrorState, LoadingState, ProblemAlert } from "../states";
import type { RemovalKind } from "./remove-button";

type Removal = components["schemas"]["Removal"];

export const KINDS: RemovalKind[] = ["song", "artist", "album", "lyric", "comment", "image", "translation", "alias"];
const STATES = ["removed", "restored", "all"] as const;

function Row({ r, onRestored }: { r: Removal; onRestored: (r: Removal) => void }) {
  const t = useTranslations("moderation");
  const format = useFormatter();
  const { isAdmin } = useSession();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>();
  const when = (d: string) => format.dateTime(new Date(d), { dateStyle: "medium", timeStyle: "short" });
  const restore = async () => {
    setBusy(true);
    setError(undefined);
    try {
      onRestored(await call(api.POST("/api/v1/moderation/removals/{id}/restore", { params: { path: { id: r.id } } })));
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <li className="queue-item" data-testid="removal">
      <p>
        <span className="badge">{t(`kinds.${r.kind as RemovalKind}`)}</span>{" "}
        {r.context && r.kind !== "image" && (
          <strong dir="auto" translate="no">
            {r.context}
          </strong>
        )}
      </p>
      {r.label && (
        <p dir="auto" translate="no" className="excerpt">
          {r.label}
        </p>
      )}
      <p>{t("reasonLine", { reason: r.reason })}</p>
      <p className="muted small">{t("removedBy", { name: r.removed_by_name, date: when(r.removed_at) })}</p>
      {r.restored_at && <p className="muted small">{t("restoredBy", { name: r.restored_by_name ?? "", date: when(r.restored_at) })}</p>}
      {r.subject_user && (
        <p className="muted small">
          {isAdmin ? <Link href={`/admin/users/${r.subject_user}`}>{t("author", { name: r.subject_name ?? "" })}</Link> : t("author", { name: r.subject_name ?? "" })}
        </p>
      )}
      {r.kind === "lyric" && <Link href={`/contributions/${r.target_id}`}>{t("open")}</Link>}
      {error !== undefined && <ProblemAlert error={error} />}
      {!r.restored_at && (
        <p className="actions">
          <button type="button" className="button" disabled={busy} onClick={() => void restore()}>
            <RotateCcw size={14} aria-hidden="true" />
            {t("restore")}
          </button>
        </p>
      )}
    </li>
  );
}

/** Everything that was taken down, and the way back. */
export function RemovedContent() {
  const t = useTranslations("moderation");
  const id = useId();
  const [state, setState] = useState<(typeof STATES)[number]>("removed");
  const [kind, setKind] = useState<RemovalKind | "">("");
  const [changed, setChanged] = useState<Record<string, Removal>>({});
  const list = usePaged<Removal>(`removals:${state}:${kind}`, (cursor) =>
    call(api.GET("/api/v1/moderation/removals", { params: { query: { state, kind: kind || undefined, cursor } } })),
  );
  return (
    <section>
      <p className="lead">{t("removedIntro")}</p>
      <div className="filters">
        <div className="field">
          <label htmlFor={`${id}-s`}>{t("show")}</label>
          <select id={`${id}-s`} value={state} onChange={(e) => setState(e.target.value as (typeof STATES)[number])}>
            {STATES.map((s) => (
              <option key={s} value={s}>
                {t(`states.${s}`)}
              </option>
            ))}
          </select>
        </div>
        <div className="field">
          <label htmlFor={`${id}-k`}>{t("kindFilter")}</label>
          <select id={`${id}-k`} value={kind} onChange={(e) => setKind(e.target.value as RemovalKind | "")}>
            <option value="">{t("allKinds")}</option>
            {KINDS.map((k) => (
              <option key={k} value={k}>
                {t(`kinds.${k}`)}
              </option>
            ))}
          </select>
        </div>
      </div>
      {list.status === "loading" ? (
        <LoadingState />
      ) : list.status === "error" && list.items.length === 0 ? (
        <ErrorState error={list.error} onRetry={list.retry} />
      ) : list.items.length === 0 ? (
        <EmptyState title={t("nothingRemoved")} />
      ) : (
        <ul className="queue">
          {list.items.map((r) => (
            <Row key={r.id} r={changed[r.id] ?? r} onRestored={(n) => setChanged((c) => ({ ...c, [n.id]: n }))} />
          ))}
        </ul>
      )}
      {list.hasMore && (
        <button type="button" className="button" onClick={list.loadMore} disabled={list.status === "more"}>
          {t("more")}
        </button>
      )}
    </section>
  );
}
