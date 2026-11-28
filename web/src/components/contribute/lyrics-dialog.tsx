"use client";

import { X } from "lucide-react";
import { useTranslations } from "next-intl";
import { useEffect, useId, useRef, useState } from "react";
import type { Block, LyricType } from "@/lib/contribute";
import { ProblemAlert } from "../states";
import { LyricFields } from "./lyric-fields";

/**
 * The window for adding one set of lyrics to a song from its page. Saving hands it to the page that
 * opened the window.
 */
export function LyricsDialog({
  title,
  type = "original",
  onClose,
  onSave,
}: {
  /** The song's name, shown in the heading. */
  title?: string;
  type?: LyricType;
  onClose: () => void;
  /** Resolves when saved; a rejection is shown in the window and the text is kept. */
  onSave: (b: Block) => Promise<void> | void;
}) {
  const t = useTranslations("contribute.dialog");
  const tc = useTranslations("contribute");
  const id = useId();
  const [block, setBlock] = useState<Block>({ key: "new", type, language: "", script: "", body: "", title: "" });
  const [error, setError] = useState<unknown>(undefined);
  const [gap, setGap] = useState<"language" | "lyrics" | null>(null);
  const [busy, setBusy] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const first = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    document.body.classList.add("reading-open");
    first.current?.focus();
    return () => {
      document.body.classList.remove("reading-open");
      opener?.focus?.();
    };
  }, []);

  const save = async () => {
    const g = !block.language ? "language" : !block.body.trim() ? "lyrics" : null;
    setGap(g);
    if (g) return;
    setBusy(true);
    setError(undefined);
    try {
      await onSave(block);
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  // Keep Tab inside the window and close on Escape.
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.stopPropagation();
      onClose();
    } else if (e.key === "Tab" && box.current) {
      const items = [...box.current.querySelectorAll<HTMLElement>("button, select, textarea, input, a[href]")].filter((x) => !x.hasAttribute("disabled"));
      const [a, z] = [items[0], items[items.length - 1]];
      if (e.shiftKey && document.activeElement === a) {
        e.preventDefault();
        z?.focus();
      } else if (!e.shiftKey && document.activeElement === z) {
        e.preventDefault();
        a?.focus();
      }
    }
  };

  return (
    <div className="modal-backdrop" onKeyDown={onKeyDown}>
      <div ref={box} className="modal" role="dialog" aria-modal="true" aria-labelledby={`${id}-h`}>
        <header className="modal-head">
          <h2 id={`${id}-h`}>{title ? t("titleFor", { title }) : t("title")}</h2>
          <button type="button" className="icon-button" aria-label={t("close")} onClick={onClose}>
            <X size={16} aria-hidden="true" />
          </button>
        </header>
        {error !== undefined && <ProblemAlert error={error} />}
        {gap && (
          <p className="alert alert-error" role="alert">
            {t(`missing.${gap}`)}
          </p>
        )}
        <LyricFields block={block} onChange={(c) => setBlock((b) => ({ ...b, ...c }))} inputRef={first} />
        <p className="actions">
          <button type="button" className="button primary" disabled={busy} aria-busy={busy} onClick={() => void save()}>
            {busy ? tc("submitting") : t("save")}
          </button>
          <button type="button" className="button" onClick={onClose}>
            {t("cancel")}
          </button>
        </p>
      </div>
    </div>
  );
}
