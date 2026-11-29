"use client";

import { useId, useState } from "react";
import { Ban, CircleCheck, KeyRound, MailCheck, RotateCcwKey, ShieldCheck, ShieldOff, UserCog } from "lucide-react";
import { useFormatter, useTranslations } from "next-intl";
import { api, call } from "@/api/client";
import type { components } from "@/api/schema";
import { Link } from "@/i18n/navigation";
import { usePaged } from "../catalogue/common";
import { ActionDialog } from "../dialog";
import { useSession } from "../session";
import { EmptyState, LoadingState, ProblemAlert } from "../states";
import { DisableDialog, EnableDialog, type AccountChange } from "./account-dialogs";

type AdminUser = components["schemas"]["AdminUser"];
type Asking = "disable" | "enable" | "verify" | "reset" | "require" | { role: "moderator" | "admin"; grant: boolean };

const ROLES = ["moderator", "admin"] as const;
const STATUSES = ["active", "unverified", "disabled"] as const;

/** One account and everything an administrator may do with it. Each action asks first. */
export function UserCard({ u, self, onChange, detail }: { u: AdminUser; self: boolean; onChange: (u: AdminUser) => void; detail?: boolean }) {
  const t = useTranslations("admin");
  const format = useFormatter();
  const [asking, setAsking] = useState<Asking>();
  const [notice, setNotice] = useState<string>();
  const close = () => setAsking(undefined);
  const has = (r: string) => u.roles.includes(r);
  const changed = (c: AccountChange) => {
    onChange(c.user);
    const parts = [c.user.status === "disabled" ? t("disabledNotice", { count: c.removed }) : t("enabledNotice", { count: c.restored })];
    if (c.not_restored.length > 0) parts.push(t("notRestored", { count: c.not_restored.length }));
    setNotice(parts.join(" "));
  };
  const ask = (a: Asking) => {
    setNotice(undefined);
    setAsking(a);
  };
  return (
    <div className="user-card" data-testid="user-row">
      <div className="user-head">
        <div>
          <strong dir="auto" translate="no">
            {u.display_name}
          </strong>
          {self && <span className="badge">{t("you")}</span>}
          <p className="muted small" dir="ltr">
            {u.email}
          </p>
        </div>
        <p className="chips">
          <span className={`badge status-${u.status}`}>{t(`status.${u.status as "active"}`)}</span>
          {u.must_change_password && <span className="badge status-unverified">{t("mustChange")}</span>}
          {u.roles.map((r) => (
            <span key={r} className="badge role">
              {t(`roles.${r as "admin"}`)}
            </span>
          ))}
        </p>
      </div>
      <p className="muted small">{t("joined", { date: format.dateTime(new Date(u.created_at), { dateStyle: "medium" }) })}</p>
      {notice && <p role="status">{notice}</p>}
      <p className="actions">
        {!detail && (
          <Link className="button" href={`/admin/users/${u.id}`}>
            {t("viewActivity")}
          </Link>
        )}
        {!self && (
          <>
            {ROLES.map((role) => (
              <button key={role} type="button" className="button" onClick={() => ask({ role, grant: !has(role) })}>
                {role === "admin" ? <UserCog size={16} aria-hidden="true" /> : has(role) ? <ShieldOff size={16} aria-hidden="true" /> : <ShieldCheck size={16} aria-hidden="true" />}
                {role === "moderator" ? (has(role) ? t("removeModerator") : t("makeModerator")) : has(role) ? t("removeAdmin") : t("makeAdmin")}
              </button>
            ))}
            {detail && u.status === "unverified" && (
              <button type="button" className="button" onClick={() => ask("verify")}>
                <MailCheck size={16} aria-hidden="true" />
                {t("verifyEmail")}
              </button>
            )}
            {detail && u.status !== "disabled" && (
              <button type="button" className="button" onClick={() => ask("reset")}>
                <KeyRound size={16} aria-hidden="true" />
                {t("sendReset")}
              </button>
            )}
            {detail && u.status !== "disabled" && !u.must_change_password && (
              <button type="button" className="button" onClick={() => ask("require")}>
                <RotateCcwKey size={16} aria-hidden="true" />
                {t("requireChange")}
              </button>
            )}
            {u.status === "disabled" ? (
              <button type="button" className="button" onClick={() => ask("enable")}>
                <CircleCheck size={16} aria-hidden="true" />
                {t("enable")}
              </button>
            ) : (
              <button type="button" className="button danger" onClick={() => ask("disable")}>
                <Ban size={16} aria-hidden="true" />
                {t("disable")}
              </button>
            )}
          </>
        )}
      </p>
      {asking === "disable" && <DisableDialog user={u} onClose={close} onDone={changed} />}
      {asking === "enable" && <EnableDialog user={u} onClose={close} onDone={changed} />}
      {(asking === "verify" || asking === "reset") && (
        <ActionDialog
          title={t(asking === "verify" ? "verifyEmail" : "sendReset")}
          confirmLabel={t("confirm")}
          onClose={close}
          onConfirm={async () => {
            const params = { params: { path: { id: u.id } } };
            if (asking === "verify") {
              onChange(await call(api.POST("/api/v1/admin/users/{id}/verify-email", params)));
              setNotice(t("verified"));
            } else {
              await call(api.POST("/api/v1/admin/users/{id}/password-reset", params));
              setNotice(t("resetSent"));
            }
          }}
        >
          <p>{t(asking === "verify" ? "verifyHelp" : "resetHelp", { email: u.email })}</p>
        </ActionDialog>
      )}
      {asking === "require" && (
        <ActionDialog
          title={t("requireChange")}
          confirmLabel={t("confirm")}
          onClose={close}
          onConfirm={async () => {
            onChange(await call(api.POST("/api/v1/admin/users/{id}/require-password-change", { params: { path: { id: u.id } } })));
            setNotice(t("passwordRequired"));
          }}
        >
          <p>{t("requireChangeHelp", { email: u.email })}</p>
        </ActionDialog>
      )}
      {typeof asking === "object" && (
        <ActionDialog
          title={t(`roleTitle.${asking.grant ? "grant" : "revoke"}`, { role: t(`roles.${asking.role}`), name: u.display_name })}
          confirmLabel={t("confirm")}
          onClose={close}
          onConfirm={async () => {
            const params = { params: { path: { id: u.id, role: asking.role } } };
            onChange(await call(asking.grant ? api.PUT("/api/v1/admin/users/{id}/roles/{role}", params) : api.DELETE("/api/v1/admin/users/{id}/roles/{role}", params)));
          }}
        >
          <p>{asking.grant ? t(`roleHelp.${asking.role}`) : t("roleRevokeHelp")}</p>
        </ActionDialog>
      )}
    </div>
  );
}

export function UsersAdmin() {
  const t = useTranslations("admin");
  const id = useId();
  const { user: me } = useSession();
  const [q, setQ] = useState("");
  const [applied, setApplied] = useState("");
  const [role, setRole] = useState<(typeof ROLES)[number] | "">("");
  const [status, setStatus] = useState<(typeof STATUSES)[number] | "">("");
  const list = usePaged<AdminUser>(`users:${applied}:${role}:${status}`, (cursor) =>
    call(api.GET("/api/v1/admin/users", { params: { query: { q: applied || undefined, role: role || undefined, status: status || undefined, cursor } } })),
  );
  const [edited, setEdited] = useState<Record<string, AdminUser>>({});
  return (
    <section>
      <p className="lead">{t("usersIntro")}</p>
      <form role="search" className="search-form" onSubmit={(e) => (e.preventDefault(), setApplied(q.trim()))}>
        <label className="visually-hidden" htmlFor="user-q">
          {t("search")}
        </label>
        <input id="user-q" type="search" value={q} placeholder={t("search")} dir="auto" onChange={(e) => setQ(e.target.value)} />
        <button type="submit" className="button primary">
          {t("searchButton")}
        </button>
      </form>
      <div className="filters">
        <div className="field">
          <label htmlFor={`${id}-r`}>{t("roleFilter")}</label>
          <select id={`${id}-r`} value={role} onChange={(e) => setRole(e.target.value as typeof role)}>
            <option value="">{t("anyRole")}</option>
            {ROLES.map((r) => (
              <option key={r} value={r}>
                {t(`roles.${r}`)}
              </option>
            ))}
          </select>
        </div>
        <div className="field">
          <label htmlFor={`${id}-s`}>{t("statusFilter")}</label>
          <select id={`${id}-s`} value={status} onChange={(e) => setStatus(e.target.value as typeof status)}>
            <option value="">{t("anyStatus")}</option>
            {STATUSES.map((s) => (
              <option key={s} value={s}>
                {t(`status.${s}`)}
              </option>
            ))}
          </select>
        </div>
      </div>
      {list.status === "loading" && <LoadingState />}
      {list.status === "error" && <ProblemAlert error={list.error} onReload={list.retry} />}
      {list.status !== "loading" && list.status !== "error" && list.items.length === 0 && <EmptyState title={t("noUsers")} />}
      <ul className="queue">
        {list.items.map((u) => (
          <li key={u.id}>
            <UserCard u={edited[u.id] ?? u} self={me?.id === u.id} onChange={(n) => setEdited((m) => ({ ...m, [n.id]: n }))} />
          </li>
        ))}
      </ul>
      {list.hasMore && (
        <button type="button" className="button" onClick={list.loadMore} disabled={list.status === "more"}>
          {t("loadMore")}
        </button>
      )}
    </section>
  );
}
