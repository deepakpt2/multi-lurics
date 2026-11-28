"use client";

import { useId, useState } from "react";
import { useTranslations } from "next-intl";
import { api, ApiProblem, call } from "@/api/client";
import type { components } from "@/api/schema";
import { Loaded, useLoad } from "../catalogue/common";
import { ActionDialog } from "../dialog";
import { useSession } from "../session";
import { EmptyState } from "../states";

type Term = components["schemas"]["Term"];
type TermKind = "raga" | "deity" | "tag";
const TERM_KINDS: TermKind[] = ["raga", "deity", "tag"];

function RenameDialog({
  kind,
  term,
  onClose,
  onDone,
  onTaken,
  children,
}: {
  kind: TermKind;
  term: Term;
  onClose: () => void;
  onDone: () => void;
  onTaken: (id: string) => void;
  children?: React.ReactNode;
}) {
  const t = useTranslations("terms");
  const id = useId();
  const [name, setName] = useState(term.name);
  return (
    <ActionDialog
      title={t("renameTitle", { name: term.name })}
      confirmLabel={t("rename")}
      ready={name.trim() !== "" && name.trim() !== term.name}
      onClose={onClose}
      onConfirm={async () => {
        try {
          await call(api.PATCH("/api/v1/moderation/terms/{kind}/{id}", { params: { path: { kind, id: term.id } }, body: { name: name.trim(), expected_version: term.version } }));
        } catch (e) {
          if (e instanceof ApiProblem && e.code === "name_taken" && e.problem.existing_id) onTaken(e.problem.existing_id);
          throw e;
        }
        onDone();
      }}
    >
      <p>{t("renameHelp")}</p>
      <div className="field">
        <label htmlFor={id}>{t("newName")}</label>
        <input id={id} value={name} dir="auto" onChange={(e) => setName(e.target.value)} />
      </div>
      {children}
    </ActionDialog>
  );
}

function MergeDialog({ kind, term, others, preset, onClose, onDone }: { kind: TermKind; term: Term; others: Term[]; preset?: string; onClose: () => void; onDone: () => void }) {
  const t = useTranslations("terms");
  const id = useId();
  const [into, setInto] = useState(preset ?? "");
  const target = others.find((o) => o.id === into);
  return (
    <ActionDialog
      title={t("mergeTitle", { name: term.name })}
      confirmLabel={t("merge")}
      ready={target !== undefined}
      onClose={onClose}
      onConfirm={async () => {
        if (!target) return;
        await call(
          api.POST("/api/v1/entities/merges", {
            body: { entity_type: kind, from_id: term.id, into_id: target.id, expected_from_version: term.version, expected_into_version: target.version },
          }),
        );
        onDone();
      }}
    >
      <p>{t("mergeHelp")}</p>
      <div className="field">
        <label htmlFor={id}>{t("mergeInto")}</label>
        <select id={id} value={into} onChange={(e) => setInto(e.target.value)}>
          <option value="">{t("choose")}</option>
          {others.map((o) => (
            <option key={o.id} value={o.id}>
              {t("option", { name: o.name, songs: o.songs })}
            </option>
          ))}
        </select>
      </div>
    </ActionDialog>
  );
}

function List({ kind, q }: { kind: TermKind; q: string }) {
  const t = useTranslations("terms");
  const { isAdmin } = useSession();
  const load = useLoad(`terms:${kind}:${q}`, async () => (await call(api.GET("/api/v1/moderation/terms/{kind}", { params: { path: { kind }, query: { q: q || undefined } } }))).items);
  const [renaming, setRenaming] = useState<Term>();
  const [merging, setMerging] = useState<{ term: Term; into?: string }>();
  const [taken, setTaken] = useState<string>();
  return (
    <Loaded load={load}>
      {(items) =>
        items.length === 0 ? (
          <EmptyState title={t("none")} />
        ) : (
          <>
            <ul className="queue">
              {items.map((term) => (
                <li key={term.id} className="queue-item term-row" data-testid="term">
                  <p>
                    <strong dir="auto" translate="no">
                      {term.name}
                    </strong>{" "}
                    <span className="muted small">{t("songs", { count: term.songs })}</span>
                  </p>
                  <p className="actions">
                    <button type="button" className="button" onClick={() => (setTaken(undefined), setRenaming(term))}>
                      {t("rename")}
                    </button>
                    {isAdmin && items.length > 1 && (
                      <button type="button" className="button" onClick={() => setMerging({ term })}>
                        {t("mergeButton")}
                      </button>
                    )}
                  </p>
                </li>
              ))}
            </ul>
            {renaming && (
              <RenameDialog kind={kind} term={renaming} onClose={() => setRenaming(undefined)} onDone={load.reload} onTaken={setTaken}>
                {taken && isAdmin && items.some((i) => i.id === taken) && (
                  <p className="actions">
                    <button type="button" className="button" onClick={() => (setMerging({ term: renaming, into: taken }), setRenaming(undefined))}>
                      {t("mergeButton")}
                    </button>
                  </p>
                )}
              </RenameDialog>
            )}
            {merging && (
              <MergeDialog
                kind={kind}
                term={merging.term}
                preset={merging.into}
                others={items.filter((i) => i.id !== merging.term.id)}
                onClose={() => setMerging(undefined)}
                onDone={load.reload}
              />
            )}
          </>
        )
      }
    </Loaded>
  );
}

/** Corrects the names of ragas, deities and tags, and (administrators) merges two that are the same. */
export function Terms() {
  const t = useTranslations("terms");
  const id = useId();
  const [kind, setKind] = useState<TermKind>("raga");
  const [q, setQ] = useState("");
  const [applied, setApplied] = useState("");
  return (
    <section>
      <p className="lead">{t("intro")}</p>
      <form role="search" className="filters" onSubmit={(e) => (e.preventDefault(), setApplied(q.trim()))}>
        <div className="field">
          <label htmlFor={`${id}-k`}>{t("kind")}</label>
          <select id={`${id}-k`} value={kind} onChange={(e) => setKind(e.target.value as TermKind)}>
            {TERM_KINDS.map((k) => (
              <option key={k} value={k}>
                {t(`kinds.${k}`)}
              </option>
            ))}
          </select>
        </div>
        <div className="field">
          <label htmlFor={`${id}-q`}>{t("search")}</label>
          <input id={`${id}-q`} type="search" value={q} dir="auto" onChange={(e) => setQ(e.target.value)} />
        </div>
        <button type="submit" className="button">
          {t("find")}
        </button>
      </form>
      <List kind={kind} q={applied} />
    </section>
  );
}
