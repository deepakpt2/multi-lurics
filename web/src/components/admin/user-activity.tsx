"use client";

import { useId, useState } from "react";
import { useFormatter, useTranslations } from "next-intl";
import { api, call } from "@/api/client";
import type { components } from "@/api/schema";
import { Link } from "@/i18n/navigation";
import { Loaded, useLoad } from "../catalogue/common";
import { ModeratorNotes } from "../moderation/notes";
import { KINDS } from "../moderation/removals";
import { RemoveButton, type RemovalKind } from "../moderation/remove-button";
import { useSession } from "../session";
import { EmptyState, ProblemAlert } from "../states";
import { UserCard } from "./users";

type S = components["schemas"];

const PAGE: Partial<Record<RemovalKind, string>> = { song: "songs", artist: "artists", album: "albums" };

function href(i: S["ContentItem"]) {
  if (i.kind === "lyric") return `/contributions/${i.id}`;
  const section = PAGE[i.kind as RemovalKind];
  if (section) return `/${section}/${i.id}`;
  return i.song_id ? `/songs/${i.song_id}` : undefined;
}

function Item({ i, onChanged }: { i: S["ContentItem"]; onChanged: () => void }) {
  const t = useTranslations("admin");
  const tm = useTranslations("moderation");
  const format = useFormatter();
  const [error, setError] = useState<unknown>();
  const [busy, setBusy] = useState(false);
  const link = href(i);
  const restore = async (removal: string) => {
    setBusy(true);
    setError(undefined);
    try {
      await call(api.POST("/api/v1/moderation/removals/{id}/restore", { params: { path: { id: removal } } }));
      onChanged();
    } catch (e) {
      setError(e);
      setBusy(false);
    }
  };
  return (
    <li className="queue-item" data-testid="content-item">
      <p>
        <span className="badge">{tm(`kinds.${i.kind as RemovalKind}`)}</span> <span className="badge">{t.has(`contentState.${i.state}`) ? t(`contentState.${i.state as "public"}`) : i.state}</span>{" "}
        {i.context && i.kind !== "image" && (
          <strong dir="auto" translate="no">
            {i.context}
          </strong>
        )}
      </p>
      {i.label && (
        <p dir="auto" translate="no" className="excerpt">
          {i.label}
        </p>
      )}
      <p className="muted small">{format.dateTime(new Date(i.created_at), { dateStyle: "medium" })}</p>
      {i.shared && <p className="muted small">{t("sharedWarning")}</p>}
      {error !== undefined && <ProblemAlert error={error} />}
      <p className="actions">
        {link && (
          <Link className="button" href={link}>
            {tm("open")}
          </Link>
        )}
        {i.removable && <RemoveButton kind={i.kind as RemovalKind} id={i.id} onRemoved={onChanged} />}
        {i.removal_id && (
          <button type="button" className="button" disabled={busy} onClick={() => void restore(i.removal_id!)}>
            {tm("restore")}
          </button>
        )}
      </p>
    </li>
  );
}

function Contributions({ items, truncated, onChanged }: { items: S["ContentItem"][]; truncated: boolean; onChanged: () => void }) {
  const t = useTranslations("admin");
  const tm = useTranslations("moderation");
  const id = useId();
  const [kind, setKind] = useState<RemovalKind | "">("");
  const shown = items.filter((i) => !kind || i.kind === kind);
  return (
    <section aria-labelledby={`${id}-h`}>
      <h2 id={`${id}-h`}>{t("contributions")}</h2>
      <div className="filters">
        <div className="field">
          <label htmlFor={`${id}-k`}>{tm("kindFilter")}</label>
          <select id={`${id}-k`} value={kind} onChange={(e) => setKind(e.target.value as RemovalKind | "")}>
            <option value="">{tm("allKinds")}</option>
            {KINDS.map((k) => (
              <option key={k} value={k}>
                {t("kindCount", { kind: tm(`kinds.${k}`), count: items.filter((i) => i.kind === k).length })}
              </option>
            ))}
          </select>
        </div>
      </div>
      {truncated && <p className="muted small">{t("truncated")}</p>}
      {shown.length === 0 ? (
        <EmptyState title={t("noContributions")} />
      ) : (
        <ul className="queue">
          {shown.map((i) => (
            <Item key={`${i.kind}:${i.id}`} i={i} onChanged={onChanged} />
          ))}
        </ul>
      )}
    </section>
  );
}

/** One account: what they added, what was reported or removed, and notes moderators kept. */
export function UserActivity({ id }: { id: string }) {
  const t = useTranslations("admin");
  const tc = useTranslations("community");
  const format = useFormatter();
  const { user: me } = useSession();
  const [changed, setChanged] = useState<S["AdminUser"]>();
  const [nonce, setNonce] = useState(0);
  const load = useLoad(`activity:${id}:${nonce}`, () => call(api.GET("/api/v1/admin/users/{id}/activity", { params: { path: { id } } })));
  const reload = () => setNonce((n) => n + 1);
  // The card stays mounted across reloads so what an action reported stays on screen.
  const [last, setLast] = useState<S["UserActivity"]>();
  if (load.state.status === "ready" && load.state.data !== last) {
    setLast(load.state.data);
    setChanged(undefined);
  }
  const data = last;
  if (!data) return <Loaded load={load}>{() => null}</Loaded>;
  return (
    <>
      <p>
        <Link href="/admin/users">{t("backToUsers")}</Link>
      </p>
      <UserCard
        detail
        u={changed ?? data.user}
        self={me?.id === id}
        onChange={(u) => {
          setChanged(u);
          reload();
        }}
      />
      <p className="actions">
        <Link className="button" href={`/admin/audit?actor=${id}`}>
          {t("theirActions")}
        </Link>
      </p>
      <ModeratorNotes subject="user" id={id} />
      <section>
        <h2>{t("reportsAgainst")}</h2>
        {data.reports_against.length === 0 ? (
          <p className="muted">{t("noReportsAgainst")}</p>
        ) : (
          <ul className="queue">
            {data.reports_against.map((r) => (
              <li key={r.id} className="queue-item">
                <p>
                  <span className="badge">{tc(`targets.${r.target_type as "comment"}`)}</span> <span className="badge">{tc(`reasons.${r.reason as "spam"}`)}</span>{" "}
                  <span className="badge">{tc(`reportStatuses.${r.status as "open"}`)}</span> <span className="muted small">{format.dateTime(new Date(r.created_at), { dateStyle: "medium" })}</span>
                </p>
                {r.label && (
                  <p dir="auto" translate="no" className="excerpt">
                    {r.label}
                  </p>
                )}
              </li>
            ))}
          </ul>
        )}
      </section>
      <Contributions items={data.items} truncated={data.truncated} onChanged={reload} />
    </>
  );
}
