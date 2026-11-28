"use client";

import { useId, useState } from "react";
import { useTranslations } from "next-intl";
import { api, call } from "@/api/client";
import type { components } from "@/api/schema";
import { Loaded, useLoad } from "../catalogue/common";
import { ActionDialog, TextArea } from "../dialog";
import { KINDS } from "../moderation/removals";
import type { RemovalKind } from "../moderation/remove-button";

type S = components["schemas"];
export type AccountChange = S["AccountChange"];
type Choice = "keep" | "all" | "selected";
const CHOICES: Choice[] = ["keep", "all", "selected"];

const keyOf = (i: { kind: string; id: string }) => `${i.kind}:${i.id}`;

type Option = { key: string; kind: string; label: string; context?: string | null; warning?: string };

/** Checkboxes grouped by the kind of content, each group with one box for all of it. */
function Checklist({ options, chosen, onChange }: { options: Option[]; chosen: Set<string>; onChange: (next: Set<string>) => void }) {
  const t = useTranslations("moderation");
  const ta = useTranslations("admin");
  const set = (keys: string[], on: boolean) => {
    const next = new Set(chosen);
    keys.forEach((k) => (on ? next.add(k) : next.delete(k)));
    onChange(next);
  };
  return (
    <div className="checklist">
      {KINDS.map((kind) => {
        const group = options.filter((o) => o.kind === kind);
        if (group.length === 0) return null;
        const keys = group.map((o) => o.key);
        return (
          <fieldset key={kind}>
            <legend>{t(`kinds.${kind}`)}</legend>
            {group.length > 1 && (
              <label className="check all">
                <input type="checkbox" checked={keys.every((k) => chosen.has(k))} onChange={(e) => set(keys, e.target.checked)} />
                <span>{ta("selectAll", { count: group.length })}</span>
              </label>
            )}
            {group.map((o) => (
              <label key={o.key} className="check">
                <input type="checkbox" checked={chosen.has(o.key)} onChange={(e) => set([o.key], e.target.checked)} />
                <span>
                  <bdi translate="no">{[o.context, o.label].filter(Boolean).join(" — ").slice(0, 160) || o.key}</bdi>
                  {o.warning && <small className="warning"> {o.warning}</small>}
                </span>
              </label>
            ))}
          </fieldset>
        );
      })}
    </div>
  );
}

function Selection({ userId, chosen, onChange }: { userId: string; chosen: Set<string>; onChange: (s: Set<string>) => void }) {
  const t = useTranslations("admin");
  const load = useLoad(`activity:${userId}`, () => call(api.GET("/api/v1/admin/users/{id}/activity", { params: { path: { id: userId } } })));
  return (
    <Loaded load={load}>
      {(a) => {
        const options = a.items
          .filter((i) => i.removable)
          .map((i) => ({ key: keyOf(i), kind: i.kind, label: i.label ?? "", context: i.kind === "image" ? null : i.context, warning: i.shared ? t("sharedWarning") : undefined }));
        return options.length === 0 ? (
          <p className="muted">{t("nothingToRemove")}</p>
        ) : (
          <>
            {a.truncated && <p className="muted small">{t("truncated")}</p>}
            <Checklist options={options} chosen={chosen} onChange={onChange} />
          </>
        );
      }}
    </Loaded>
  );
}

/** Accounts are disabled, never deleted. The administrator says what happens to the person's contributions. */
export function DisableDialog({ user, onClose, onDone }: { user: S["AdminUser"]; onClose: () => void; onDone: (c: AccountChange) => void }) {
  const t = useTranslations("admin");
  const id = useId();
  const [reason, setReason] = useState("");
  const [choice, setChoice] = useState<Choice>();
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const ready = reason.trim() !== "" && choice !== undefined && (choice !== "selected" || chosen.size > 0);
  return (
    <ActionDialog
      title={t("disableTitle", { name: user.display_name })}
      confirmLabel={t("disableConfirm")}
      ready={ready}
      onClose={onClose}
      onConfirm={async () => {
        if (!choice) return;
        const items =
          choice === "selected"
            ? [...chosen].map((k) => {
                const [kind, itemId] = k.split(":");
                return { kind, id: itemId };
              })
            : [];
        onDone(await call(api.POST("/api/v1/admin/users/{id}/disable", { params: { path: { id: user.id } }, body: { content: choice, items, reason: reason.trim() } })));
      }}
    >
      <p>{t("disableHelp")}</p>
      <TextArea label={t("disableReason")} value={reason} onChange={setReason} required />
      <fieldset className="choices">
        <legend>{t("contentQuestion")}</legend>
        {CHOICES.map((c) => (
          <label key={c} className="check">
            <input type="radio" name={`${id}-content`} value={c} checked={choice === c} onChange={() => setChoice(c)} />
            <span>
              <strong>{t(`content.${c}`)}</strong>
              <small id={`${id}-${c}`}>{t(`contentHelp.${c}`)}</small>
            </span>
          </label>
        ))}
      </fieldset>
      {choice === "selected" && <Selection userId={user.id} chosen={chosen} onChange={setChosen} />}
    </ActionDialog>
  );
}

/** Every removal of this person's content that is still in force. */
async function openRemovals(userId: string): Promise<S["Removal"][]> {
  const out: S["Removal"][] = [];
  let cursor: string | undefined;
  for (let page = 0; page < 20; page++) {
    const p = await call(api.GET("/api/v1/moderation/removals", { params: { query: { user_id: userId, state: "removed", limit: 100, cursor } } }));
    out.push(...p.items);
    if (!p.next_cursor) break;
    cursor = p.next_cursor;
  }
  return out;
}

function Restores({ removals, chosen, onChange }: { removals: S["Removal"][]; chosen: Set<string>; onChange: (s: Set<string>) => void }) {
  const t = useTranslations("admin");
  if (removals.length === 0) return <p className="muted">{t("nothingToRestore")}</p>;
  return (
    <>
      <p>{t("restoreQuestion")}</p>
      <Checklist
        options={removals.map((r) => ({ key: r.id, kind: r.kind as RemovalKind, label: r.label ?? "", context: r.kind === "image" ? null : r.context, warning: r.batch_id ? undefined : t("removedSeparately", { reason: r.reason }) }))}
        chosen={chosen}
        onChange={onChange}
      />
    </>
  );
}

export function EnableDialog({ user, onClose, onDone }: { user: S["AdminUser"]; onClose: () => void; onDone: (c: AccountChange) => void }) {
  const t = useTranslations("admin");
  // What was removed when the account was disabled starts ticked; other removals do not.
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const load = useLoad(`removals:${user.id}`, async () => {
    const removals = await openRemovals(user.id);
    setChosen(new Set(removals.filter((r) => r.batch_id).map((r) => r.id)));
    return removals;
  });
  return (
    <ActionDialog
      title={t("enableTitle", { name: user.display_name })}
      confirmLabel={t("enableConfirm")}
      ready={load.state.status === "ready"}
      onClose={onClose}
      onConfirm={async () => {
        onDone(await call(api.POST("/api/v1/admin/users/{id}/enable", { params: { path: { id: user.id } }, body: { restore: [...chosen] } })));
      }}
    >
      <p>{t("enableHelp")}</p>
      <Loaded load={load}>{(removals) => <Restores removals={removals} chosen={chosen} onChange={setChosen} />}</Loaded>
    </ActionDialog>
  );
}
