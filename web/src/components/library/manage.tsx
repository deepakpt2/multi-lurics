"use client";

import { useEffect, useState } from "react";
import { useTranslations } from "next-intl";
import { ClipboardCheck, FileUp, PenLine, Plus, X } from "lucide-react";
import { api, call } from "@/api/client";
import type { components } from "@/api/schema";
import { Link, useRouter } from "@/i18n/navigation";
import { WORK_CATEGORIES, isChapter, passageLabel, sectionName, sectionPath, workPath, type Edition, type Section, type Work, type WorkView } from "@/lib/library";
import { RELIGIONS } from "@/lib/contribute";
import { songPath } from "@/lib/song-path";
import { Loaded, useLoad } from "../catalogue/common";
import { ActionDialog } from "../dialog";
import { useSubmit } from "../form";
import { NamePicker, type Chosen } from "../contribute/name-picker";
import { LanguagePicker } from "../localization/language-picker";
import { CoverPicture } from "./cover-picture";
import { EditionForm } from "./edition-form";
import { useEditionLabel } from "./edition-label";
import { useSession } from "../session";
import { ProblemAlert } from "../states";
import { Input, Row } from "./fields";

const blank = (s: string) => s.trim() || null;
const levelsOf = (s: string) => s.split(",").map((x) => x.trim()).filter(Boolean);

/** Shows the screen to moderators only; the server checks every request as well. */
export function ModeratorsOnly({ children }: { children: React.ReactNode }) {
  const t = useTranslations("libraryManage");
  const { user, isModerator } = useSession();
  if (user === undefined) return null;
  if (!isModerator) return <p className="alert alert-warning">{t("moderatorsOnly")}</p>;
  return <>{children}</>;
}

type WorkName = { key: number; language: string; name: string };
type WorkForm = {
  title: string;
  originalTitle: string;
  description: string;
  religion: string;
  author: string;
  category: string;
  deity: Chosen[];
  tags: Chosen[];
  names: WorkName[];
  language: string;
  levels: string;
};

const formOf = (w?: Work): WorkForm => ({
  title: w?.title ?? "",
  originalTitle: w?.original_title ?? "",
  description: w?.description ?? "",
  religion: w?.religion ?? "",
  author: w?.author ?? "",
  category: w?.category ?? "",
  deity: w?.deity ? [{ name: w.deity.name, saved: true }] : [],
  tags: w?.tags.map((x) => ({ name: x.name, saved: true })) ?? [],
  names: w?.names.map((n, key) => ({ key, ...n })) ?? [],
  language: w?.language ?? "",
  levels: w?.levels.join(", ") ?? "",
});

function WorkFields({ form, set, errors }: { form: WorkForm; set: (f: WorkForm) => void; errors: { field: string; code: string }[] }) {
  const t = useTranslations("libraryManage");
  const tc = useTranslations("catalogue");
  const tl = useTranslations("library");
  const tv = useTranslations("validation");
  const put = (k: keyof WorkForm) => (v: string) => set({ ...form, [k]: v });
  const wrong = (field: string) => {
    const found = errors.find((e) => e.field === field);
    return found && tv(found.code as "invalid_value");
  };
  return (
    <>
      <Input name="title" label={t("work.title")} hint={t("work.titleHint")} errors={errors} value={form.title} onChange={put("title")} />
      <Input name="original_title" label={t("work.originalTitle")} errors={errors} value={form.originalTitle} onChange={put("originalTitle")} />
      <Row name="language" label={t("work.language")} errors={errors}>
        {(p) => <LanguagePicker id={p.id} invalid={p["aria-invalid"]} value={form.language} onChange={put("language")} />}
      </Row>
      <Input name="levels" label={t("work.levels")} hint={t("work.levelsHint")} errors={errors} value={form.levels} onChange={put("levels")} />
      <Input name="author" label={t("work.author")} hint={t("work.authorHint")} errors={errors} value={form.author} onChange={put("author")} />
      <Row name="category" label={t("work.category")} errors={errors}>
        {(p) => (
          <select {...p} value={form.category} onChange={(e) => put("category")(e.target.value)}>
            <option value="">{t("work.noCategory")}</option>
            {WORK_CATEGORIES.map((c) => (
              <option key={c} value={c}>
                {tl(`categories.${c}`)}
              </option>
            ))}
          </select>
        )}
      </Row>
      <Row name="religion" label={t("work.religion")} errors={errors}>
        {(p) => (
          <select {...p} value={form.religion} onChange={(e) => put("religion")(e.target.value)}>
            <option value="">{t("work.noReligion")}</option>
            {RELIGIONS.map((r) => (
              <option key={r} value={r}>
                {tc(`religions.${r}`)}
              </option>
            ))}
          </select>
        )}
      </Row>
      <NamePicker label={t("work.deity")} type="deity" single value={form.deity} onChange={(deity) => set({ ...form, deity })} error={wrong("deity")} />
      <NamePicker label={t("work.tags")} type="tag" value={form.tags} onChange={(tags) => set({ ...form, tags })} error={wrong("tags")} />
      <Row name="description" label={t("work.description")} errors={errors}>
        {(p) => <textarea {...p} rows={3} dir="auto" value={form.description} onChange={(e) => put("description")(e.target.value)} />}
      </Row>
      <OtherNames names={form.names} onChange={(names) => set({ ...form, names })} error={wrong("names")} />
    </>
  );
}

const body = (f: WorkForm) => ({
  title: f.title,
  original_title: blank(f.originalTitle),
  description: blank(f.description),
  religion: blank(f.religion),
  author: blank(f.author),
  category: blank(f.category),
  deity: f.deity[0]?.name ?? null,
  tags: f.tags.map((x) => x.name),
  names: f.names.map(({ language, name }) => ({ language, name })),
  language: f.language,
  levels: levelsOf(f.levels),
});

/** The work's name for readers of other languages, one row each. */
function OtherNames({ names, onChange, error }: { names: WorkName[]; onChange: (names: WorkName[]) => void; error?: string }) {
  const t = useTranslations("libraryManage.work");
  const change = (key: number, part: Partial<WorkName>) => onChange(names.map((n) => (n.key === key ? { ...n, ...part } : n)));
  return (
    <fieldset className="work-names">
      <legend>{t("names")}</legend>
      <p className="muted small">{t("namesHint")}</p>
      {names.map((n, i) => (
        <div key={n.key} className="work-name" role="group" aria-label={t("nameRow", { n: i + 1 })}>
          <div className="field">
            <label htmlFor={`work-name-language-${n.key}`}>{t("nameLanguage")}</label>
            <LanguagePicker id={`work-name-language-${n.key}`} value={n.language} onChange={(language) => change(n.key, { language })} />
          </div>
          <div className="field">
            <label htmlFor={`work-name-${n.key}`}>{t("nameText")}</label>
            <input id={`work-name-${n.key}`} type="text" dir="auto" lang={n.language || undefined} value={n.name} onChange={(e) => change(n.key, { name: e.target.value })} />
          </div>
          <button type="button" className="icon-button" aria-label={t("removeName", { n: i + 1 })} title={t("removeName", { n: i + 1 })} onClick={() => onChange(names.filter((x) => x.key !== n.key))}>
            <X size={16} aria-hidden="true" />
          </button>
        </div>
      ))}
      {error && <p className="field-error">{error}</p>}
      <button type="button" className="button" onClick={() => onChange([...names, { key: 1 + Math.max(-1, ...names.map((n) => n.key)), language: "", name: "" }])}>
        <Plus size={16} aria-hidden="true" /> {t("addName")}
      </button>
    </fieldset>
  );
}

function NewWork() {
  const t = useTranslations("libraryManage");
  const router = useRouter();
  const [form, setForm] = useState(formOf());
  const save = useSubmit(async () => {
    const w = await call(api.POST("/api/v1/library/works", { body: body(form) }));
    router.push(`/library-manage/work/${w.slug}`);
  });
  return (
    <details className="panel">
      <summary>{t("work.new")}</summary>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void save.submit();
        }}
      >
        <WorkFields form={form} set={setForm} errors={save.fieldErrors} />
        {save.error !== undefined && <ProblemAlert error={save.error} />}
        <p className="actions">
          <button type="submit" className="button primary" disabled={save.submitting}>
            {t("work.create")}
          </button>
        </p>
      </form>
    </details>
  );
}

/** Every work, with what waits for review, and the form that starts a new one. */
/** Song links that no longer lead where they did. Putting the verses back mends them; or edit the song. */
function BrokenLinks({ items, total }: { items: components["schemas"]["LibraryBrokenLink"][]; total: number }) {
  const t = useTranslations("libraryManage.links");
  if (total === 0) return null;
  return (
    <section aria-labelledby="broken-links">
      <h2 id="broken-links">{t("title", { count: total })}</h2>
      <p className="muted small">{t("hint")}</p>
      <ul className="manage-list">
        {items.map(({ song_id, slug, title, passage }) => {
          const path = passage.trail[passage.trail.length - 1]?.path ?? "";
          return (
            <li key={`${song_id}:${passage.section_id}:${passage.verse_from}:${passage.verse_to}`}>
              <Link href={songPath(slug)}>
                <bdi translate="no">{title}</bdi>
              </Link>
              <Link href={sectionPath(passage.work.slug, path)}>
                <bdi translate="no">{passageLabel(passage)}</bdi>
              </Link>
              <span className="badge status-disabled">{t(passage.status as "verses_missing")}</span>
              <Link href={`${songPath(slug)}/edit`} className="button" aria-label={t("editOf", { name: title })}>
                {t("edit")}
              </Link>
              <Link href={`/library-manage/section/${passage.section_id}`} className="button" aria-label={t("textOf", { name: passageLabel(passage) })}>
                {t("text")}
              </Link>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

export function LibraryManager() {
  const t = useTranslations("libraryManage");
  const tl = useTranslations("library");
  const load = useLoad("library", async () => {
    const [works, queue, links] = await Promise.all([call(api.GET("/api/v1/library")), call(api.GET("/api/v1/library/review")), call(api.GET("/api/v1/library/links"))]);
    return { works: works.items, waiting: queue.total, links };
  });
  return (
    <ModeratorsOnly>
      <Loaded load={load}>
        {({ works, waiting, links }) => (
          <>
            <p className="actions">
              <Link href="/library-manage/review" className="button primary">
                <ClipboardCheck size={16} aria-hidden="true" /> {t("reviewLink", { count: waiting })}
              </Link>
              <Link href="/library" className="button">
                {t("readerView")}
              </Link>
            </p>
            {works.length === 0 ? (
              <p className="muted">{t("noWorks")}</p>
            ) : (
              <ul className="manage-list">
                {works.map((w) => (
                  <li key={w.id}>
                    <Link href={`/library-manage/work/${w.slug}`}>
                      <bdi translate="no">{w.title}</bdi>
                    </Link>
                    <span className="badge">{tl("chapters", { count: w.chapters })}</span>
                    {w.hidden && <span className="badge status-disabled">{t("hidden")}</span>}
                  </li>
                ))}
              </ul>
            )}
            <BrokenLinks items={links.items} total={links.total} />
            <NewWork />
          </>
        )}
      </Loaded>
    </ModeratorsOnly>
  );
}

function Details({ work, onSaved }: { work: Work; onSaved: () => void }) {
  const t = useTranslations("libraryManage");
  const router = useRouter();
  const [form, setForm] = useState(formOf(work));
  const [removing, setRemoving] = useState(false);
  // A newer version (saved here, or loaded after a conflict) refills the form; the panel stays as it was.
  useEffect(() => {
    setForm(formOf(work));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [work.version]);
  const patch = (extra: { hidden?: boolean }) =>
    call(api.PATCH("/api/v1/library/works/{key}", { params: { path: { key: work.id } }, body: { expected_version: work.version, ...extra } }));
  const save = useSubmit(async () => {
    await call(api.PATCH("/api/v1/library/works/{key}", { params: { path: { key: work.id } }, body: { expected_version: work.version, ...body(form) } }));
    onSaved();
  });
  const hide = useSubmit(async () => {
    await patch({ hidden: !work.hidden });
    onSaved();
  });
  return (
    <details className="panel">
      <summary>{t("work.details")}</summary>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void save.submit();
        }}
      >
        <WorkFields form={form} set={setForm} errors={save.fieldErrors} />
        {save.error !== undefined && <ProblemAlert error={save.error} onReload={onSaved} />}
        {hide.error !== undefined && <ProblemAlert error={hide.error} onReload={onSaved} />}
        {save.state.status === "success" && (
          <p className="alert alert-success" role="status">
            {t("saved")}
          </p>
        )}
        <p className="actions">
          <button type="submit" className="button primary" disabled={save.submitting}>
            {t("save")}
          </button>
          <button type="button" className="button" disabled={hide.submitting} onClick={() => void hide.submit()}>
            {work.hidden ? t("work.show") : t("work.hide")}
          </button>
          <button type="button" className="button danger" onClick={() => setRemoving(true)}>
            {t("work.delete")}
          </button>
        </p>
      </form>
      {removing && (
        <ActionDialog
          title={t("work.delete")}
          confirmLabel={t("work.delete")}
          onClose={() => setRemoving(false)}
          onConfirm={async () => {
            await call(api.DELETE("/api/v1/library/works/{key}", { params: { path: { key: work.id } } }));
            router.push("/library-manage");
          }}
        >
          <p>{t("work.deleteExplain")}</p>
        </ActionDialog>
      )}
    </details>
  );
}

/** The work's texts: the original, translations and transliterations. */
function Editions({ work, editions, onChanged }: { work: Work; editions: Edition[]; onChanged: () => void }) {
  const t = useTranslations("libraryManage.edition");
  const names = useEditionLabel(editions);
  const [removing, setRemoving] = useState<Edition>();
  // Open to begin with while there is no edition; adding one does not close it.
  const [startOpen] = useState(editions.length === 0);
  // A saved addition leaves an empty form for the next one.
  const [added, setAdded] = useState(0);
  return (
    <section aria-labelledby="editions-title">
      <h2 id="editions-title">{t("title")}</h2>
      {editions.length === 0 && <p className="alert alert-warning">{t("needed")}</p>}
      {editions.map((e) => (
        <details key={e.id} className="panel">
          <summary>
            {names.full(e)} <span className="badge">{t("chapters", { count: e.chapters })}</span>
          </summary>
          <EditionForm work={work} edition={e} onSaved={onChanged} />
          {/* Only a text that never had any chapter can go; the server checks. */}
          {e.chapters === 0 && (
            <p className="actions">
              <button type="button" className="button ghost danger" onClick={() => setRemoving(e)}>
                {t("delete")}
              </button>
            </p>
          )}
        </details>
      ))}
      <details className="panel" open={startOpen}>
        <summary>{t("add")}</summary>
        <EditionForm
          key={added}
          work={work}
          type={editions.length === 0 ? "original" : "translation"}
          onSaved={() => {
            setAdded((n) => n + 1);
            onChanged();
          }}
        />
      </details>
      {removing && (
        <ActionDialog
          title={t("delete")}
          confirmLabel={t("delete")}
          onClose={() => setRemoving(undefined)}
          onConfirm={async () => {
            await call(api.DELETE("/api/v1/library/editions/{id}", { params: { path: { id: removing.id } } }));
            onChanged();
          }}
        >
          <p>{t("deleteExplain", { name: names.full(removing) })}</p>
        </ActionDialog>
      )}
    </section>
  );
}

function AddSection({ work, sections, onSaved }: { work: Work; sections: Section[]; onSaved: () => void }) {
  const t = useTranslations("libraryManage");
  const empty = { parent: "", number: "", title: "", originalTitle: "" };
  const [form, setForm] = useState(empty);
  const put = (k: keyof typeof form) => (v: string) => setForm((f) => ({ ...f, [k]: v }));
  const byId = new Map(sections.map((s) => [s.id, s]));
  const full = (s: Section): string => {
    const above = s.parent_id ? byId.get(s.parent_id) : undefined;
    return `${above ? `${full(above)}, ` : ""}${sectionName(work.levels, s)}`;
  };
  const parents = sections.filter((s) => !isChapter(work, s));
  const parent = byId.get(form.parent);
  const level = work.levels[parent ? parent.depth : 0];
  const save = useSubmit(async () => {
    await call(
      api.POST("/api/v1/library/works/{key}/sections", {
        params: { path: { key: work.id } },
        body: {
          parent_id: form.parent || null,
          number: form.number.trim() ? Number(form.number) : null,
          title: blank(form.title),
          original_title: blank(form.originalTitle),
        },
      }),
    );
    setForm({ ...empty, parent: form.parent });
    onSaved();
  });
  const errors = save.fieldErrors;
  return (
    <details className="panel">
      <summary>{t("section.add")}</summary>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void save.submit();
        }}
      >
        {parents.length > 0 && (
          <Row name="parent_id" label={t("section.parent")} errors={errors}>
            {(p) => (
              <select {...p} value={form.parent} onChange={(e) => put("parent")(e.target.value)}>
                <option value="">{t("section.topLevel", { level: work.levels[0] })}</option>
                {parents.map((s) => (
                  <option key={s.id} value={s.id}>
                    {full(s)}
                  </option>
                ))}
              </select>
            )}
          </Row>
        )}
        <Input name="number" type="number" label={t("section.number", { level })} hint={t("section.numberHint")} errors={errors} value={form.number} onChange={put("number")} />
        <Input name="title" label={t("section.title")} errors={errors} value={form.title} onChange={put("title")} />
        <Input name="original_title" label={t("section.originalTitle")} errors={errors} value={form.originalTitle} onChange={put("originalTitle")} />
        {save.error !== undefined && <ProblemAlert error={save.error} />}
        <p className="actions">
          <button type="submit" className="button primary" disabled={save.submitting}>
            {t("section.create", { level })}
          </button>
        </p>
      </form>
    </details>
  );
}

type Asking = { kind: "rename" | "unpublish" | "delete"; section: Section };

function SectionTable({ work, sections, onChanged }: { work: Work; sections: Section[]; onChanged: () => void }) {
  const t = useTranslations("libraryManage");
  const [asking, setAsking] = useState<Asking>();
  const [names, setNames] = useState({ number: "", title: "", originalTitle: "" });
  const name = asking ? sectionName(work.levels, asking.section) : "";
  const ask = (kind: Asking["kind"], section: Section) => {
    setNames({ number: String(section.number), title: section.title ?? "", originalTitle: section.original_title ?? "" });
    setAsking({ kind, section });
  };
  const run = async () => {
    if (!asking) return;
    const path = { id: asking.section.id };
    if (asking.kind === "rename") {
      await call(
        api.PATCH("/api/v1/library/sections/{id}", {
          params: { path },
          body: { number: Number(names.number), title: blank(names.title), original_title: blank(names.originalTitle) },
        }),
      );
    } else if (asking.kind === "unpublish") await call(api.POST("/api/v1/library/sections/{id}/unpublish", { params: { path } }));
    else await call(api.DELETE("/api/v1/library/sections/{id}", { params: { path } }));
    onChanged();
  };
  return (
    <>
      <ul className="section-rows">
        {sections.map((s) => {
          const chapter = isChapter(work, s);
          const label = sectionName(work.levels, s);
          const hasParts = sections.some((x) => x.parent_id === s.id);
          return (
            <li key={s.id} style={{ paddingInlineStart: `${(s.depth - 1) * 1.5}rem` }}>
              <span className="section-label">
                <strong translate="no">{label}</strong>
                {s.title && <bdi translate="no">{s.title}</bdi>}
                {chapter && <span className={s.published ? "badge status-active" : "badge"}>{s.published ? t("section.published") : t("section.empty")}</span>}
                {s.pending > 0 && <span className="badge status-unverified">{t("section.pending", { count: s.pending })}</span>}
              </span>
              <span className="actions">
                {chapter && (
                  <Link href={`/library-manage/section/${s.id}`} className="button" aria-label={t("section.editTextOf", { name: label })}>
                    <PenLine size={16} aria-hidden="true" /> {t("section.editText")}
                  </Link>
                )}
                {s.published && (
                  <Link href={sectionPath(work.slug, s.path)} className="button ghost" aria-label={t("section.readOf", { name: label })}>
                    {t("section.read")}
                  </Link>
                )}
                <button type="button" className="button ghost" aria-label={t("section.renameOf", { name: label })} onClick={() => ask("rename", s)}>
                  {t("section.rename")}
                </button>
                {s.published && (
                  <button type="button" className="button ghost" aria-label={t("section.unpublishOf", { name: label })} onClick={() => ask("unpublish", s)}>
                    {t("section.unpublish")}
                  </button>
                )}
                {/* Only an empty section can go; the server also keeps any that ever had text. */}
                {!hasParts && !s.published && s.pending === 0 && (
                  <button type="button" className="button ghost danger" aria-label={t("section.deleteOf", { name: label })} onClick={() => ask("delete", s)}>
                    {t("section.delete")}
                  </button>
                )}
              </span>
            </li>
          );
        })}
      </ul>
      {asking && (
        <ActionDialog
          title={t(`section.${asking.kind}Of`, { name })}
          confirmLabel={asking.kind === "rename" ? t("save") : t(`section.${asking.kind}`)}
          onClose={() => setAsking(undefined)}
          onConfirm={run}
        >
          {asking.kind === "rename" ? (
            <>
              <p className="muted small">{t("section.addressStays")}</p>
              <Input name="number" type="number" label={t("section.number", { level: work.levels[asking.section.depth - 1] })} errors={[]} value={names.number} onChange={(number) => setNames((n) => ({ ...n, number }))} />
              <Input name="title" label={t("section.title")} errors={[]} value={names.title} onChange={(title) => setNames((n) => ({ ...n, title }))} />
              <Input name="original_title" label={t("section.originalTitle")} errors={[]} value={names.originalTitle} onChange={(originalTitle) => setNames((n) => ({ ...n, originalTitle }))} />
            </>
          ) : (
            <p>{t(`section.${asking.kind}Explain`)}</p>
          )}
        </ActionDialog>
      )}
    </>
  );
}

/** One work: its details, its edition and its sections. */
export function WorkManager({ slug }: { slug: string }) {
  const t = useTranslations("libraryManage");
  // A change reloads quietly: the page stays, with its open panels, while the new state arrives.
  const [view, setView] = useState<WorkView>();
  const fetchView = () => call(api.GET("/api/v1/library/works/{key}", { params: { path: { key: slug } } }));
  const load = useLoad(slug, fetchView);
  const refresh = () => {
    fetchView().then(setView, () => load.reload());
  };
  return (
    <ModeratorsOnly>
      <Loaded load={load}>
        {(first) => {
          const { work, editions, sections } = view ?? first;
          return (
            <>
              <h2 translate="no">
                <bdi>{work.title}</bdi> {work.hidden && <span className="badge status-disabled">{t("hidden")}</span>}
              </h2>
              <p className="actions">
                <Link href={`/library-manage/work/${work.slug}/import`} className="button primary">
                  <FileUp size={16} aria-hidden="true" /> {t("importLink")}
                </Link>
                <Link href="/library-manage/review" className="button">
                  <ClipboardCheck size={16} aria-hidden="true" /> {t("review.title")}
                </Link>
                <Link href={workPath(work.slug)} className="button">
                  {t("readerView")}
                </Link>
              </p>
              <CoverPicture work={work} />
              <Details work={work} onSaved={refresh} />
              <Editions work={work} editions={editions} onChanged={refresh} />
              <AddSection work={work} sections={sections} onSaved={refresh} />
              <h3>{t("section.list")}</h3>
              {sections.length === 0 ? <p className="muted">{t("section.none")}</p> : <SectionTable work={work} sections={sections} onChanged={refresh} />}
            </>
          );
        }}
      </Loaded>
    </ModeratorsOnly>
  );
}
