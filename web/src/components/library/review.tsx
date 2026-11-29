"use client";

import { useState } from "react";
import { useTranslations } from "next-intl";
import { api, call, toProblem } from "@/api/client";
import type { components } from "@/api/schema";
import { Link } from "@/i18n/navigation";
import { placeName } from "@/lib/library";
import { Loaded, useLoad } from "../catalogue/common";
import { ActionDialog, TextArea } from "../dialog";
import { useBulk } from "../moderation/bulk";
import { EmptyState, ErrorState, LoadingState } from "../states";
import { useEditionLabel } from "./edition-label";
import { ModeratorsOnly } from "./manage";

type Waiting = components["schemas"]["LibraryWaiting"];
type Action = components["schemas"]["LibraryAction"];

/** One revision's decision; anything but "done" is reported as why it could not be made. */
async function decide(id: string, action: Action, note?: string) {
  const r = await call(api.POST("/api/v1/library/review", { body: { revision_ids: [id], action, note: note?.trim() || null } }));
  const outcome = r.results[0]?.outcome;
  if (outcome !== "done") {
    const code = outcome === "stale" ? "stale_revision" : outcome === "not_found" ? "not_found" : "already_decided";
    throw toProblem({ type: "about:blank", title: code, status: 409, code }, 409);
  }
}

function Changes({ id, lang, onClose }: { id: string; lang: string; onClose: () => void }) {
  const t = useTranslations("libraryManage.review");
  const load = useLoad(id, () => call(api.GET("/api/v1/library/revisions/{id}", { params: { path: { id } } })));
  return (
    <>
      <Loaded load={load}>
        {(v) => (
          <div className="diff" role="group" aria-label={t("changes")}>
            {v.changes.map((h, i) =>
              h.lines.map((line, j) => {
                const Tag = h.op === "insert" ? "ins" : h.op === "delete" ? "del" : "span";
                return (
                  <p key={`${i}-${j}`} className="diff-line" data-op={h.op} dir="auto" lang={lang} translate="no">
                    <span aria-hidden="true">{h.op === "insert" ? "+" : h.op === "delete" ? "−" : " "}</span>
                    <Tag>{line || " "}</Tag>
                  </p>
                );
              }),
            )}
          </div>
        )}
      </Loaded>
      <button type="button" className="button ghost" onClick={onClose}>
        {t("hideChanges")}
      </button>
    </>
  );
}

function Item({ w, place, text, check, onDecided }: { w: Waiting; place: string; text: string; check: React.ReactNode; onDecided: () => void }) {
  const t = useTranslations("libraryManage.review");
  const [open, setOpen] = useState(false);
  const [asking, setAsking] = useState<Action>();
  const [note, setNote] = useState("");
  const here = w.trail[w.trail.length - 1];
  const name = `${place} (${text})`;
  return (
    <li className="review-item">
      {check}
      <h3 translate="no">
        <bdi>{place}</bdi>
      </h3>
      <p className="muted small">
        {t.rich("by", { name: () => <bdi translate="no">{w.created_by_name}</bdi> })} <time dateTime={w.created_at}>{new Date(w.created_at).toISOString().slice(0, 10)}</time>
        {w.note && <bdi> {w.note}</bdi>}
      </p>
      <p className="chips">
        <span className="badge">{text}</span>
        <span className="badge">{w.replaces ? t("replaces") : t("new")}</span>
        {w.stale && <span className="badge status-unverified">{t("stale")}</span>}
      </p>
      <p className="actions">
        <button type="button" className="button" aria-expanded={open} aria-label={t("showChangesOf", { name })} onClick={() => setOpen((o) => !o)}>
          {t("showChanges")}
        </button>
        {!w.stale && (
          <button type="button" className="button primary" aria-label={t("publishOf", { name })} onClick={() => setAsking("publish")}>
            {t("publish")}
          </button>
        )}
        <button type="button" className="button" aria-label={t("rejectOf", { name })} onClick={() => setAsking("reject")}>
          {t("reject")}
        </button>
        <Link href={`/library-manage/section/${here.id}?edition=${w.edition.id}`} className="button ghost" aria-label={t("openOf", { name })}>
          {t("open")}
        </Link>
      </p>
      {open && <Changes id={w.revision_id} lang={w.edition.language} onClose={() => setOpen(false)} />}
      {asking && (
        <ActionDialog
          title={t(asking === "publish" ? "publishOf" : "rejectOf", { name })}
          confirmLabel={t(asking)}
          onClose={() => setAsking(undefined)}
          onConfirm={async () => {
            await decide(w.revision_id, asking, note);
            onDecided();
          }}
        >
          {asking === "reject" && <TextArea label={t("reason")} value={note} onChange={setNote} />}
        </ActionDialog>
      )}
    </li>
  );
}

function Queue() {
  const t = useTranslations("libraryManage.review");
  const [work, setWork] = useState("");
  // Kept while reloading, so the outcome of a bulk decision stays on screen.
  const [data, setData] = useState<components["schemas"]["LibraryQueue"]>();
  const [works, setWorks] = useState<Waiting["work"][]>([]);
  const load = useLoad(work, async () => {
    const q = await call(api.GET("/api/v1/library/review", { params: { query: work ? { work } : {} } }));
    setData(q);
    if (!work) setWorks([...new Map(q.items.map((i) => [i.work.id, i.work])).values()]);
    return q;
  });
  const items = data?.items ?? [];
  const labels = useEditionLabel([]);
  const place = (w: Waiting) => `${w.work.title}, ${placeName(w.work.levels, w.trail)}`;
  // Two of a work's texts that would be called the same are told apart by their names.
  const text = (w: Waiting) => labels.full(w.edition, [...new Map(items.filter((i) => i.work.id === w.work.id).map((i) => [i.edition.id, i.edition])).values()]);
  // Two texts of one chapter may wait at once, so the full name says which.
  const name = (w: Waiting) => `${place(w)} (${text(w)})`;
  const { check, bar } = useBulk<Waiting>({
    items,
    idOf: (w) => w.revision_id,
    nameOf: name,
    actions: [
      { key: "publish", label: t("publishSelected"), applies: (w) => !w.stale, run: (w) => decide(w.revision_id, "publish") },
      { key: "reject", label: t("rejectSelected"), run: (w) => decide(w.revision_id, "reject") },
    ],
    onFinished: load.reload,
  });
  return (
    <>
      {works.length > 1 && (
        <div className="field">
          <label htmlFor="review-work">{t("work")}</label>
          <select id="review-work" value={work} onChange={(e) => setWork(e.target.value)}>
            <option value="">{t("allWorks")}</option>
            {works.map((w) => (
              <option key={w.id} value={w.id}>
                {w.title}
              </option>
            ))}
          </select>
        </div>
      )}
      {bar}
      {load.state.status === "loading" && <LoadingState />}
      {load.state.status === "error" && <ErrorState error={load.state.error} onRetry={load.reload} />}
      {load.state.status === "ready" &&
        (items.length === 0 ? (
          <EmptyState title={t("empty")} />
        ) : (
          <>
            {data && data.total > items.length && <p className="alert alert-warning">{t("more", { shown: items.length, total: data.total })}</p>}
            <ul className="review-list">
              {items.map((w) => (
                <Item key={w.revision_id} w={w} place={place(w)} text={text(w)} check={check(w)} onDecided={load.reload} />
              ))}
            </ul>
          </>
        ))}
    </>
  );
}

/** Chapter text waiting for a moderator: one at a time or many together. */
export function LibraryReview() {
  return (
    <ModeratorsOnly>
      <Queue />
    </ModeratorsOnly>
  );
}
