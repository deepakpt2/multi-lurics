"use client";

import { useEffect, useId, useRef } from "react";
import { createPortal } from "react-dom";
import { useTranslations } from "next-intl";
import { useSubmit } from "./form";
import { ProblemAlert } from "./states";

/**
 * Asks before doing something consequential. `onConfirm` runs once; the dialog closes when it succeeds and
 * stays open with the reason when it does not.
 */
export function ActionDialog({
  title,
  confirmLabel,
  onConfirm,
  onClose,
  ready = true,
  children,
}: {
  title: string;
  confirmLabel: string;
  onConfirm: () => Promise<unknown>;
  onClose: () => void;
  /** False while something required is still missing. */
  ready?: boolean;
  children?: React.ReactNode;
}) {
  const t = useTranslations("moderation");
  const tv = useTranslations("validation");
  const id = useId();
  const ref = useRef<HTMLDialogElement>(null);
  const action = useSubmit(async () => {
    await onConfirm();
    onClose();
  });
  useEffect(() => {
    const d = ref.current;
    if (!d || d.open) return;
    if (typeof d.showModal === "function") d.showModal();
    else d.setAttribute("open", "");
  }, []);
  // Rendered at the end of the page: whatever the button sits in, the dialog's own markup stays valid.
  return createPortal(
    <dialog
      ref={ref}
      className="action-dialog"
      aria-labelledby={`${id}-h`}
      onClose={(e) => {
        e.stopPropagation();
        onClose();
      }}
    >
      <form
        onSubmit={(e) => {
          e.preventDefault();
          e.stopPropagation();
          if (ready) void action.submit();
        }}
      >
        <h2 id={`${id}-h`}>{title}</h2>
        {children}
        {action.error !== undefined && <ProblemAlert error={action.error} />}
        {action.fieldErrors.length > 0 && (
          <ul className="field-error">
            {action.fieldErrors.map((f) => (
              <li key={`${f.field}-${f.code}`}>{tv.has(f.code) ? tv(f.code) : tv("generic")}</li>
            ))}
          </ul>
        )}
        <p className="actions">
          <button type="submit" className="button primary" disabled={!ready || action.submitting} aria-busy={action.submitting}>
            {confirmLabel}
          </button>
          <button type="button" className="button" onClick={onClose}>
            {t("cancel")}
          </button>
        </p>
      </form>
    </dialog>,
    document.body,
  );
}

/** The free-text field dialogs ask for. */
export function TextArea({ label, value, onChange, hint, required, rows = 3 }: { label: string; value: string; onChange: (v: string) => void; hint?: string; required?: boolean; rows?: number }) {
  const id = useId();
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <textarea id={id} rows={rows} value={value} dir="auto" required={required} aria-describedby={hint ? `${id}-h` : undefined} onChange={(e) => onChange(e.target.value)} />
      {hint && (
        <p id={`${id}-h`} className="muted small">
          {hint}
        </p>
      )}
    </div>
  );
}
