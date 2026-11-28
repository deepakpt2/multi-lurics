"use client";

import { useId, useState } from "react";
import { useTranslations } from "next-intl";
import { api, call } from "@/api/client";
import type { components } from "@/api/schema";
import { Loaded, useLoad } from "../catalogue/common";
import { useSubmit } from "../form";
import { ProblemAlert } from "../states";

type S = components["schemas"];
type Community = S["CommunitySettingsDoc"];
type Trust = S["TrustPolicyBody"];

const num = (v: string) => (v.trim() === "" ? 0 : Math.trunc(Number(v)) || 0);

function NumberInput({ label, value, onChange, min }: { label: string; value: number; onChange: (n: number) => void; min?: number }) {
  const id = useId();
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <input id={id} type="number" inputMode="numeric" min={min} value={value} onChange={(e) => onChange(num(e.target.value))} />
    </div>
  );
}

function Errors({ errors }: { errors: { field: string; code: string }[] }) {
  const t = useTranslations("validation");
  if (errors.length === 0) return null;
  return (
    <ul className="field-error" role="alert">
      {errors.map((e) => (
        <li key={`${e.field}-${e.code}`}>
          <code dir="ltr">{e.field}</code> {t.has(e.code) ? t(e.code) : t("generic")}
        </li>
      ))}
    </ul>
  );
}

function TrustForm({ initial }: { initial: Trust }) {
  const t = useTranslations("settings");
  const ta = useTranslations("admin");
  const id = useId();
  const [roles, setRoles] = useState(initial.auto_publish_roles);
  const [min, setMin] = useState(initial.auto_publish_min_published?.toString() ?? "");
  const [saved, setSaved] = useState(false);
  const save = useSubmit(async () => {
    setSaved(false);
    await call(api.PUT("/api/v1/admin/trust-policy", { body: { auto_publish_roles: roles, auto_publish_min_published: min.trim() === "" ? null : num(min) } }));
    setSaved(true);
  });
  return (
    <form onSubmit={(e) => (e.preventDefault(), void save.submit())}>
      <h2>{t("trustTitle")}</h2>
      <p>{t("trustIntro")}</p>
      <fieldset>
        <legend>{t("trustRoles")}</legend>
        {(["moderator", "admin"] as const).map((r) => (
          <label key={r} className="check">
            <input type="checkbox" checked={roles.includes(r)} onChange={(e) => setRoles(e.target.checked ? [...roles, r] : roles.filter((x) => x !== r))} />
            <span>{ta(`roles.${r}`)}</span>
          </label>
        ))}
      </fieldset>
      <div className="field">
        <label htmlFor={`${id}-m`}>{t("trustMin")}</label>
        <input id={`${id}-m`} type="number" min={1} inputMode="numeric" value={min} onChange={(e) => setMin(e.target.value)} />
        <p className="muted small">{t("trustMinHint")}</p>
      </div>
      <Errors errors={save.fieldErrors} />
      {save.error !== undefined && save.fieldErrors.length === 0 && <ProblemAlert error={save.error} />}
      {saved && <p role="status">{t("saved")}</p>}
      <button type="submit" className="button primary" disabled={save.submitting}>
        {t("saveTrust")}
      </button>
    </form>
  );
}

const LIMITS = ["comment_chars", "bio_chars", "report_detail_chars", "appeal_chars", "note_chars"] as const;

function CommunityForm({ initial }: { initial: Community }) {
  const t = useTranslations("settings");
  const id = useId();
  const [doc, setDoc] = useState(initial);
  const [terms, setTerms] = useState(initial.spam.blocked_terms.join("\n"));
  const [saved, setSaved] = useState(false);
  const set = (patch: Partial<Community>) => {
    setSaved(false);
    setDoc((d) => ({ ...d, ...patch }));
  };
  const label = (key: string) => (t.has(`keys.${key}`) ? t(`keys.${key}`) : key);
  const save = useSubmit(async () => {
    setSaved(false);
    const blocked_terms = terms.split("\n").map((s) => s.trim()).filter(Boolean);
    const next = await call(api.PUT("/api/v1/admin/community-settings", { body: { ...doc, spam: { ...doc.spam, blocked_terms } } }));
    setDoc(next);
    setTerms(next.spam.blocked_terms.join("\n"));
    setSaved(true);
  });
  return (
    <form onSubmit={(e) => (e.preventDefault(), void save.submit())}>
      <h2>{t("communityTitle")}</h2>
      <fieldset>
        <legend>{t("spam")}</legend>
        <div className="field">
          <label htmlFor={`${id}-b`}>{t("blockedTerms")}</label>
          <textarea
            id={`${id}-b`}
            rows={5}
            dir="auto"
            value={terms}
            onChange={(e) => {
              setSaved(false);
              setTerms(e.target.value);
            }}
          />
          <p className="muted small">{t("blockedTermsHint")}</p>
        </div>
        <div className="settings-grid">
          {(["max_links", "max_repeat_run", "duplicate_window_secs"] as const).map((k) => (
            <NumberInput key={k} min={0} label={label(k)} value={doc.spam[k]} onChange={(n) => set({ spam: { ...doc.spam, [k]: n } })} />
          ))}
        </div>
      </fieldset>
      <fieldset>
        <legend>{t("rate")}</legend>
        {Object.entries(doc.rate).map(([action, r]) => (
          <div key={action} className="settings-grid">
            <NumberInput min={1} label={t("rateMax", { action: label(action) })} value={r.max} onChange={(n) => set({ rate: { ...doc.rate, [action]: { ...r, max: n } } })} />
            <NumberInput min={1} label={t("rateWindow", { action: label(action) })} value={r.window_secs} onChange={(n) => set({ rate: { ...doc.rate, [action]: { ...r, window_secs: n } } })} />
          </div>
        ))}
      </fieldset>
      <fieldset>
        <legend>{t("limits")}</legend>
        <div className="settings-grid">
          {LIMITS.map((k) => (
            <NumberInput key={k} min={1} label={label(k)} value={doc.limits[k]} onChange={(n) => set({ limits: { ...doc.limits, [k]: n } })} />
          ))}
        </div>
      </fieldset>
      <fieldset>
        <legend>{t("minReputation")}</legend>
        <div className="settings-grid">
          {Object.entries(doc.min_reputation).map(([k, v]) => (
            <NumberInput key={k} min={0} label={label(k)} value={v} onChange={(n) => set({ min_reputation: { ...doc.min_reputation, [k]: n } })} />
          ))}
        </div>
      </fieldset>
      <fieldset>
        <legend>{t("points")}</legend>
        <div className="settings-grid">
          {Object.entries(doc.points).map(([k, v]) => (
            <NumberInput key={k} label={label(k)} value={v} onChange={(n) => set({ points: { ...doc.points, [k]: n } })} />
          ))}
        </div>
      </fieldset>
      <fieldset>
        <legend>{t("levels")}</legend>
        {doc.levels.map((l, i) => (
          <div key={l.name} className="settings-grid">
            <NumberInput label={t("levelFrom", { name: label(l.name) })} value={l.min} onChange={(n) => set({ levels: doc.levels.map((x, j) => (j === i ? { ...x, min: n } : x)) })} />
          </div>
        ))}
      </fieldset>
      <Errors errors={save.fieldErrors} />
      {save.error !== undefined && save.fieldErrors.length === 0 && <ProblemAlert error={save.error} />}
      {saved && <p role="status">{t("saved")}</p>}
      <button type="submit" className="button primary" disabled={save.submitting}>
        {t("saveCommunity")}
      </button>
    </form>
  );
}

/** Who publishes without review, and the community rules. */
export function SettingsAdmin() {
  const trust = useLoad("trust-policy", () => call(api.GET("/api/v1/admin/trust-policy")));
  const community = useLoad("community-settings", () => call(api.GET("/api/v1/admin/community-settings")));
  return (
    <div className="settings">
      <Loaded load={trust}>{(p) => <TrustForm initial={p} />}</Loaded>
      <Loaded load={community}>{(c) => <CommunityForm initial={c} />}</Loaded>
    </div>
  );
}
