"use client";

import { X } from "lucide-react";
import { useTranslations } from "next-intl";
import { useEffect, useId, useState } from "react";
import { DEBOUNCE_MS, suggest, type EntityType, type Suggestion } from "../entities/entity-picker";

/**
 * A person, album, raga, deity or tag: an existing one (its `id`, or `saved` when the song already has
 * it) or a new name typed in. `createNew` says a typed person or album is a different one from any that
 * has the name already.
 */
export type Chosen = { id?: string; name: string; locked?: boolean; saved?: boolean; createNew?: boolean };

/**
 * A text box that suggests what already exists as you type, so people choose it instead of making a
 * second copy. Typing a name that is not there and pressing Enter (or the "new" row) adds it as new;
 * the server still checks names and aliases again when the song is saved. `locked` entries (pre-filled
 * from the page the contributor came from) are shown but cannot be removed; `readOnly` locks the whole
 * field.
 */
export function NamePicker({
  label,
  type,
  value,
  onChange,
  single,
  hint,
  error,
  readOnly,
}: {
  label: string;
  type: Extract<EntityType, "artist" | "album" | "raga" | "deity" | "tag">;
  value: Chosen[];
  onChange: (v: Chosen[]) => void;
  /** At most one value (an album, a raga). */
  single?: boolean;
  hint?: string;
  error?: string;
  readOnly?: boolean;
}) {
  const t = useTranslations("contribute.picker");
  const uid = useId();
  const [text, setText] = useState("");
  const [items, setItems] = useState<Suggestion[]>([]);
  const [active, setActive] = useState(-1);
  const q = text.trim();
  const closed = readOnly || (single && value.length > 0);

  useEffect(() => {
    if (!q || closed) {
      setItems([]);
      return;
    }
    const ctl = new AbortController();
    const timer = setTimeout(() => {
      suggest(type, q, ctl.signal)
        .then((r) => {
          if (ctl.signal.aborted) return;
          setItems(r);
          setActive(-1);
        })
        .catch(() => undefined);
    }, DEBOUNCE_MS);
    return () => {
      clearTimeout(timer);
      ctl.abort();
    };
  }, [q, type, closed]);

  const taken = (name: string, id?: string) => value.some((v) => (id && v.id === id) || v.name.toLowerCase() === name.toLowerCase());
  const add = (c: Chosen) => {
    if (!c.name.trim() || taken(c.name, c.id)) return setText("");
    onChange(single ? [c] : [...value, c]);
    setText("");
    setItems([]);
  };
  const exact = items.some((s) => s.display.text.toLowerCase() === q.toLowerCase());
  // Two people or albums may share a name, so a new one can be added beside an existing one. Ragas,
  // deities and tags are one record per name.
  const mayShare = type === "artist" || type === "album";
  const rows = [
    ...items.filter((s) => !taken(s.display.text, s.id)).map((s) => ({ key: s.id, label: s.display.text, note: s.detail ?? undefined, pick: () => add({ id: s.id, name: s.display.text }) })),
    ...(q && (!exact || mayShare) && !taken(q) ? [{ key: "new", label: t("addNew", { name: q }), note: undefined, pick: () => add({ name: q, createNew: exact || undefined }) }] : []),
  ];
  const listId = `${uid}-list`;

  return (
    <div className="field name-picker">
      {closed ? <span className="field-label">{label}</span> : <label htmlFor={`${uid}-in`}>{label}</label>}
      {value.length > 0 && (
        <ul className="chips">
          {value.map((v) => (
            <li key={`${v.id ?? ""}-${v.name}`} className="chip" data-new={(!v.id && !v.saved) || undefined}>
              <span dir="auto">{v.name}</span>
              {!v.id && !v.saved && <small className="muted">{t("new")}</small>}
              {v.locked || readOnly ? (
                <small className="muted">{t("fixed")}</small>
              ) : (
                <button type="button" className="chip-remove" aria-label={t("remove", { name: v.name })} onClick={() => onChange(value.filter((x) => x !== v))}>
                  <X size={14} aria-hidden="true" />
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
      {!closed && (
        <>
          <input
            id={`${uid}-in`}
            type="text"
            dir="auto"
            autoComplete="off"
            role="combobox"
            aria-expanded={rows.length > 0}
            aria-controls={listId}
            aria-activedescendant={active >= 0 ? `${uid}-o${active}` : undefined}
            aria-invalid={error ? true : undefined}
            value={text}
            onChange={(e) => setText(e.target.value)}
            // A name that was typed but not picked from the list is still meant. If several records
            // have it, the server asks which one when the song is saved. Albums are also left to the
            // server, which tells apart films of one name by the song's language and year.
            onBlur={() => {
              if (!q) return;
              const same = items.filter((s) => s.display.text.toLowerCase() === q.toLowerCase());
              add(same.length === 1 && type !== "album" ? { id: same[0].id, name: same[0].display.text } : { name: q, saved: same.length > 0 || undefined });
            }}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") {
                e.preventDefault();
                setActive((a) => Math.min(rows.length - 1, a + 1));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setActive((a) => Math.max(-1, a - 1));
              } else if (e.key === "Enter" && q) {
                e.preventDefault();
                (rows[active] ?? rows.find((r) => r.key !== "new") ?? rows[0])?.pick();
              }
            }}
          />
          {rows.length > 0 && (
            <ul id={listId} role="listbox" className="suggest-list" aria-label={t("suggestions")}>
              {rows.map((r, i) => (
                <li key={r.key} id={`${uid}-o${i}`} role="option" aria-selected={i === active}>
                  {/* Keeps the box focused so the click lands before anything is added on leaving it. */}
                  <button type="button" tabIndex={-1} data-active={i === active || undefined} onMouseDown={(e) => e.preventDefault()} onClick={r.pick}>
                    <span dir="auto">{r.label}</span>
                    {r.note && <small className="muted"> {r.note}</small>}
                  </button>
                </li>
              ))}
            </ul>
          )}
        </>
      )}
      {hint && <p className="muted small">{hint}</p>}
      {error && <p className="field-error">{error}</p>}
    </div>
  );
}
