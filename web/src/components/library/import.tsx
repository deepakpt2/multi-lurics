"use client";

import { useRef, useState } from "react";
import { useTranslations } from "next-intl";
import { Download, FileUp, ShieldCheck } from "lucide-react";
import { api, call, toProblem } from "@/api/client";
import { Link } from "@/i18n/navigation";
import { importBatches, importColumns, importTemplate, parseLibraryImport, type Edition, type ImportResult, type ParsedImport, type Work } from "@/lib/library";
import { Loaded, useLoad } from "../catalogue/common";
import { ErrorState } from "../states";
import { useEditionLabel } from "./edition-label";
import { ModeratorsOnly } from "./manage";

type Mode = "check" | "publish" | "review";
type Phase =
  | { kind: "idle" }
  | { kind: "working"; mode: Mode; done: number }
  | { kind: "done"; mode: Mode; results: ImportResult[] }
  | { kind: "error"; error: unknown };

/** `File.text()` where there is one; a FileReader where there is not (older browsers). */
const readText = (file: File): Promise<string> =>
  typeof file.text === "function"
    ? file.text()
    : new Promise((resolve, reject) => {
        const r = new FileReader();
        r.onload = () => resolve(String(r.result ?? ""));
        r.onerror = () => reject(r.error);
        r.readAsText(file);
      });

function download(name: string, text: string) {
  const url = URL.createObjectURL(new Blob([text], { type: "text/csv;charset=utf-8" }));
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  a.click();
  URL.revokeObjectURL(url);
}

const SHOWN_ROWS = 20;

function Importer({ work, editions }: { work: Work; editions: Edition[] }) {
  const t = useTranslations("libraryManage.import");
  const names = useEditionLabel(editions);
  const [edition, setEdition] = useState(editions[0].id);
  const [parsed, setParsed] = useState<ParsedImport | null>(null);
  const [fileName, setFileName] = useState("");
  const [phase, setPhase] = useState<Phase>({ kind: "idle" });
  const input = useRef<HTMLInputElement>(null);

  const choose = async (file: File | undefined) => {
    if (!file) return;
    setFileName(file.name);
    setPhase({ kind: "idle" });
    setParsed(parseLibraryImport(await readText(file), work.levels));
  };

  const usable = parsed !== null && parsed.missing.length === 0 && parsed.badRows.length === 0 && parsed.entries.length > 0;
  const run = async (mode: Mode) => {
    if (!parsed) return;
    const results: ImportResult[] = [];
    setPhase({ kind: "working", mode, done: 0 });
    try {
      for (const chapters of importBatches(parsed.entries)) {
        const r = await call(
          api.POST("/api/v1/library/works/{key}/import", {
            params: { path: { key: work.id } },
            body: { edition_id: edition, chapters, dry_run: mode === "check", publish: mode === "publish" },
          }),
        );
        results.push(...r.results);
        setPhase({ kind: "working", mode, done: results.length });
      }
      setPhase({ kind: "done", mode, results });
    } catch (error) {
      setPhase({ kind: "error", error });
    }
  };

  const results = phase.kind === "done" ? phase.results : [];
  const count = (...statuses: ImportResult["status"][]) => results.filter((r) => statuses.includes(r.status)).length;
  const checked = phase.kind === "done" && phase.mode === "check";
  const ready = checked && count("would_create", "would_update", "named") > 0;
  const busy = phase.kind === "working";
  const place = (path: number[]) => path.map((n, i) => `${work.levels[i] ?? ""} ${n}`.trim()).join(", ");
  const problem = (p: ImportResult["problems"][number]) => {
    const what = t.has(`problems.${p.code}`) ? t(`problems.${p.code}` as never) : p.code;
    return p.verse ? t("atVerse", { problem: what, verse: p.verse }) : what;
  };

  return (
    <div className="import">
      {editions.length > 1 && (
        <div className="field">
          <label htmlFor="import-edition">{t("edition")}</label>
          <select
            id="import-edition"
            value={edition}
            disabled={busy}
            onChange={(e) => {
              setEdition(e.target.value);
              // What was checked was checked against the other text.
              setPhase({ kind: "idle" });
            }}
          >
            {editions.map((e) => (
              <option key={e.id} value={e.id}>
                {names.full(e)}
              </option>
            ))}
          </select>
        </div>
      )}
      <ol className="import-steps">
        <li>
          <h2>{t("step1.title")}</h2>
          <p>{t("step1.body")}</p>
          <p>
            <code dir="ltr">{importColumns(work.levels).join(", ")}</code>
          </p>
          <button type="button" className="button" onClick={() => download(`${work.slug}-template.csv`, importTemplate(work.levels))}>
            <Download size={16} aria-hidden="true" /> {t("step1.download")}
          </button>
        </li>
        <li>
          <h2>{t("step2.title")}</h2>
          <p>{t("step2.body")}</p>
          <input ref={input} type="file" accept=".csv,.tsv,.txt,text/csv,text/plain" className="visually-hidden" aria-label={t("step2.choose")} onChange={(e) => void choose(e.target.files?.[0])} />
          <button type="button" className="button primary" disabled={busy} onClick={() => input.current?.click()}>
            <FileUp size={16} aria-hidden="true" /> {t("step2.choose")}
          </button>
          {parsed && (
            <div className="import-summary" role="status">
              <p className="import-file">
                <strong dir="auto">{fileName}</strong>
                <span>{t("step2.found", { chapters: parsed.entries.length, verses: parsed.verses })}</span>
              </p>
              {parsed.missing.length > 0 && <p className="alert alert-error">{t("step2.missing", { columns: parsed.missing.join(", ") })}</p>}
              {parsed.badRows.length > 0 && (
                <p className="alert alert-error">
                  {t("step2.badRows", { count: parsed.badRows.length, rows: parsed.badRows.slice(0, SHOWN_ROWS).join(", ") })}
                </p>
              )}
              {parsed.ignored.length > 0 && <p className="alert alert-warning">{t("step2.ignored", { columns: parsed.ignored.join(", ") })}</p>}
              {parsed.missing.length === 0 && parsed.entries.length === 0 && <p className="alert alert-warning">{t("step2.empty")}</p>}
            </div>
          )}
        </li>
        <li>
          <h2>{t("step3.title")}</h2>
          <p>{t("step3.body")}</p>
          <p className="actions">
            <button type="button" className="button" disabled={!usable || busy} onClick={() => void run("check")}>
              <ShieldCheck size={16} aria-hidden="true" /> {t("step3.check")}
            </button>
            <button type="button" className="button primary" disabled={!ready || busy} onClick={() => void run("publish")}>
              {t("step3.publish")}
            </button>
            <button type="button" className="button" disabled={!ready || busy} onClick={() => void run("review")}>
              {t("step3.review")}
            </button>
          </p>
          {phase.kind === "working" && parsed && (
            <p role="status" aria-live="polite">
              <progress value={phase.done} max={parsed.entries.length} /> {t("progress", { done: phase.done, total: parsed.entries.length })}
            </p>
          )}
          {phase.kind === "error" && <ErrorState error={toProblem(phase.error, 0)} />}
        </li>
      </ol>

      {phase.kind === "done" && (
        <section aria-labelledby="import-result" className="import-result">
          <h2 id="import-result">{checked ? t("result.checked") : t("result.imported")}</h2>
          <ul className="import-counts">
            {checked ? (
              <>
                <li>{t("result.wouldCreate", { count: count("would_create") })}</li>
                <li>{t("result.wouldUpdate", { count: count("would_update") })}</li>
              </>
            ) : (
              <>
                <li>{t("result.published", { count: count("published") })}</li>
                <li>{t("result.pending", { count: count("pending") })}</li>
              </>
            )}
            <li>{t("result.named", { count: count("named") })}</li>
            <li>{t("result.unchanged", { count: count("unchanged") })}</li>
            <li className={count("failed") > 0 ? "import-bad" : undefined}>{t("result.failed", { count: count("failed") })}</li>
          </ul>
          {count("pending") > 0 && (
            <p>
              <Link href="/library-manage/review" className="button primary">
                {t("result.toReview")}
              </Link>
            </p>
          )}
          {count("failed") > 0 && (
            <table className="import-table">
              <caption className="visually-hidden">{t("result.table")}</caption>
              <thead>
                <tr>
                  <th scope="col">{t("result.where")}</th>
                  <th scope="col">{t("result.what")}</th>
                </tr>
              </thead>
              <tbody>
                {results
                  .filter((r) => r.status === "failed")
                  .map((r, i) => (
                    <tr key={i} data-status={r.status}>
                      <td translate="no">{place(r.path)}</td>
                      <td>{r.problems.map(problem).join(" · ")}</td>
                    </tr>
                  ))}
              </tbody>
            </table>
          )}
        </section>
      )}
    </div>
  );
}

/** Adds many chapters from a spreadsheet: choose the file, check it, then import. */
export function LibraryImport({ slug }: { slug: string }) {
  const t = useTranslations("libraryManage");
  const load = useLoad(slug, () => call(api.GET("/api/v1/library/works/{key}", { params: { path: { key: slug } } })));
  return (
    <ModeratorsOnly>
      <Loaded load={load}>
        {({ work, editions }) => (
          <>
            <h2 translate="no">
              <bdi>{work.title}</bdi>
            </h2>
            <p className="actions">
              <Link href={`/library-manage/work/${work.slug}`} className="button">
                {t("backToWork")}
              </Link>
            </p>
            {editions.length > 0 ? <Importer work={work} editions={editions} /> : <p className="alert alert-warning">{t("edition.needed")}</p>}
          </>
        )}
      </Loaded>
    </ModeratorsOnly>
  );
}
