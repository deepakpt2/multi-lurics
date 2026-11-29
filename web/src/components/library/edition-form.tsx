"use client";

import { useState } from "react";
import { useTranslations } from "next-intl";
import { api, call } from "@/api/client";
import type { Edition, Work } from "@/lib/library";
import { TYPES } from "@/lib/lyric-panes";
import { useSubmit } from "../form";
import { LanguagePicker } from "../localization/language-picker";
import { ProblemAlert } from "../states";
import { Input, Row } from "./fields";

/**
 * Which text an edition is and where it came from. Without `edition` it adds one: an original,
 * translation or transliteration.
 */
export function EditionForm({ work, edition, type, onSaved }: { work: Work; edition?: Edition; /** The type a new one starts on. */ type?: string; onSaved: (saved: Edition) => void }) {
  const t = useTranslations("libraryManage");
  const tl = useTranslations("lyrics");
  const start = type ?? "original";
  const [form, setForm] = useState({
    type: edition?.type ?? start,
    // A translation is into another language; the other two are usually the work's own.
    language: edition?.language ?? (start === "translation" ? "" : work.language),
    script: edition?.script ?? "",
    name: edition?.name ?? "",
    source: edition?.source ?? "",
    licence: edition?.licence ?? "",
    translator: edition?.translator ?? "",
    year: edition?.year != null ? String(edition.year) : "",
  });
  const put = (k: keyof typeof form) => (v: string) => setForm((f) => ({ ...f, [k]: v }));
  const save = useSubmit(async () => {
    const body = { ...form, year: form.year.trim() ? Number(form.year) : null };
    const saved = edition
      ? await call(api.PATCH("/api/v1/library/editions/{id}", { params: { path: { id: edition.id } }, body }))
      : await call(api.POST("/api/v1/library/works/{key}/editions", { params: { path: { key: work.id } }, body }));
    onSaved(saved);
  });
  const errors = save.fieldErrors;
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        void save.submit();
      }}
    >
      <Input name="name" label={t("edition.name")} hint={t("edition.nameHint")} errors={errors} value={form.name} onChange={put("name")} />
      <Row name="type" label={t("edition.type")} errors={errors}>
        {(p) => (
          <select {...p} value={form.type} onChange={(e) => put("type")(e.target.value)}>
            {TYPES.map((x) => (
              <option key={x} value={x}>
                {tl(`types.${x}`)}
              </option>
            ))}
          </select>
        )}
      </Row>
      <Row name="language" label={t("edition.language")} errors={errors}>
        {(p) => (
          <LanguagePicker
            id={p.id}
            invalid={p["aria-invalid"]}
            value={form.language}
            // Another language is usually written in another script.
            onChange={(language) => setForm((f) => ({ ...f, language, script: "" }))}
          />
        )}
      </Row>
      <Input name="script" label={t("edition.script")} hint={t("edition.scriptHint")} errors={errors} value={form.script} onChange={put("script")} />
      <Input name="translator" label={t("edition.translator")} hint={t("edition.translatorHint")} errors={errors} value={form.translator} onChange={put("translator")} />
      <Input name="year" type="number" label={t("edition.year")} errors={errors} value={form.year} onChange={put("year")} />
      <Input name="source" label={t("edition.source")} hint={t("edition.sourceHint")} errors={errors} value={form.source} onChange={put("source")} />
      <Input name="licence" label={t("edition.licence")} hint={t("edition.licenceHint")} errors={errors} value={form.licence} onChange={put("licence")} />
      {save.error !== undefined && <ProblemAlert error={save.error} />}
      {edition && save.state.status === "success" && (
        <p className="alert alert-success" role="status">
          {t("saved")}
        </p>
      )}
      <p className="actions">
        <button type="submit" className="button primary" disabled={save.submitting}>
          {edition ? t("edition.save") : t("edition.create")}
        </button>
      </p>
    </form>
  );
}
