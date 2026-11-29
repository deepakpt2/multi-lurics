"use client";

import { useEffect, useRef, useState } from "react";
import { useTranslations } from "next-intl";
import { ActionDialog } from "../dialog";
import { useProblemMessage } from "../states";

export type BulkAction<T> = {
  key: string;
  /** The button, and the heading of its confirmation. */
  label: string;
  /** Which of the selected items this applies to; all of them when absent. */
  applies?: (item: T) => boolean;
  /** The same request the item's own button sends. */
  run: (item: T) => Promise<unknown>;
};

type Report = { done: number; total: number; failed: { name: string; error: unknown }[] };

/**
 * Deciding several queue items at once: a tick box on each, and a bar that sends each item's own request,
 * one after another, so every rule, conflict check and audit entry is the same as deciding it alone. What
 * could not be done is listed and stays in the queue. Call it above the queue's loading state, so the
 * outcome stays on screen while the queue reloads.
 */
export function useBulk<T>({
  items,
  idOf,
  nameOf,
  actions,
  onFinished,
}: {
  items: T[];
  idOf: (item: T) => string;
  nameOf: (item: T) => string;
  actions: BulkAction<T>[];
  onFinished: () => void;
}) {
  const t = useTranslations("bulk");
  const message = useProblemMessage();
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());
  const [asking, setAsking] = useState<BulkAction<T>>();
  const [progress, setProgress] = useState<number>();
  const [report, setReport] = useState<Report>();
  // Closing the confirmation, or leaving the page, stops after the request already on its way.
  const stop = useRef(false);
  useEffect(() => {
    stop.current = false;
    return () => {
      stop.current = true;
    };
  }, []);

  const eligible = (item: T) => actions.some((a) => a.applies?.(item) ?? true);
  const choosable = items.filter(eligible);
  const selected = choosable.filter((i) => picked.has(idOf(i)));
  const targets = (a: BulkAction<T>) => selected.filter((i) => a.applies?.(i) ?? true);

  const run = async (action: BulkAction<T>, list: T[]) => {
    stop.current = false;
    const result: Report = { done: 0, total: list.length, failed: [] };
    for (const [n, item] of list.entries()) {
      if (stop.current) break;
      setProgress(n + 1);
      try {
        await action.run(item);
        result.done += 1;
      } catch (error) {
        result.failed.push({ name: nameOf(item), error });
      }
    }
    setProgress(undefined);
    setPicked(new Set());
    setReport(result);
    onFinished();
  };

  const check = (item: T) =>
    eligible(item) ? (
      <label className="bulk-check">
        <input
          type="checkbox"
          aria-label={t("selectOne", { name: nameOf(item) })}
          checked={picked.has(idOf(item))}
          onChange={(e) =>
            setPicked((cur) => {
              const next = new Set(cur);
              if (e.target.checked) next.add(idOf(item));
              else next.delete(idOf(item));
              return next;
            })
          }
        />
        <span aria-hidden="true">{t("select")}</span>
      </label>
    ) : null;

  const bar = (
    <>
      {report && (
        <div className={report.failed.length > 0 ? "alert alert-warning" : "alert alert-success"} role="status">
          <p>{t("outcome", { done: report.done, total: report.total })}</p>
          {report.failed.length > 0 && (
            <ul>
              {report.failed.map((f, i) => (
                <li key={i}>
                  {t.rich("failure", { item: () => <bdi translate="no">{f.name}</bdi>, reason: message(f.error) })}
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
      {choosable.length > 0 && (
        <div className="bulk-bar" role="group" aria-label={t("tools")}>
          <label className="bulk-check">
            <input
              type="checkbox"
              checked={selected.length === choosable.length}
              ref={(el) => {
                if (el) el.indeterminate = selected.length > 0 && selected.length < choosable.length;
              }}
              onChange={(e) => setPicked(new Set(e.target.checked ? choosable.map(idOf) : []))}
            />
            <span>{t("selectAll")}</span>
          </label>
          <span className="muted small">{t("selected", { count: selected.length })}</span>
          {actions.map((a, i) => (
            <button
              key={a.key}
              type="button"
              className={i === 0 ? "button primary" : "button"}
              disabled={targets(a).length === 0}
              onClick={() => {
                setReport(undefined);
                setAsking(a);
              }}
            >
              {t("action", { label: a.label, count: targets(a).length })}
            </button>
          ))}
        </div>
      )}
      {asking && (
        <ActionDialog
          title={asking.label}
          confirmLabel={t("confirm")}
          onClose={() => {
            stop.current = true;
            setAsking(undefined);
          }}
          onConfirm={() => run(asking, targets(asking))}
        >
          {progress === undefined ? (
            <>
              <p>{t("explain", { count: targets(asking).length })}</p>
              <ul className="bulk-names">
                {targets(asking).map((i) => (
                  <li key={idOf(i)}>
                    <bdi translate="no">{nameOf(i)}</bdi>
                  </li>
                ))}
              </ul>
            </>
          ) : (
            <p role="status">{t("progress", { n: progress, total: targets(asking).length })}</p>
          )}
        </ActionDialog>
      )}
    </>
  );

  return { check, bar };
}
