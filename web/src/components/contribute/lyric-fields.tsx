"use client";

import { useTranslations } from "next-intl";
import { useId, useState } from "react";
import type { components } from "@/api/schema";
import { ENGLISH, LYRIC_TYPES, type Block } from "@/lib/contribute";
import { useLoad } from "../catalogue/common";
import { LanguagePicker } from "../localization/language-picker";
import { languageLabel, listScripts, scriptLabel } from "../localization/names";

type Language = components["schemas"]["Language"];

/**
 * The fields for one set of new lyrics: what it is (original, translation, transliteration), its
 * language and script, and the text.
 */
export function LyricFields({
  block,
  onChange,
  songLanguage,
  inputRef,
}: {
  block: Block;
  onChange: (change: Partial<Block>) => void;
  /** The song's language, when it is known here. */
  songLanguage?: Language | null;
  inputRef?: React.Ref<HTMLInputElement>;
}) {
  const t = useTranslations("contribute");
  const tl = useTranslations("lyrics");
  const id = useId();
  const refs = useLoad("scripts", async () => (await listScripts()).items);
  const [own, setOwn] = useState<Language | null>(null);
  // True while the person is typing over the language: the box is theirs until they leave it.
  const [typing, setTyping] = useState(false);
  const fromSong = !block.language && !!block.followsSong && !typing;
  const language = block.language ? own : fromSong ? (songLanguage ?? null) : null;
  const code = block.language || (fromSong ? (songLanguage?.iso639_3 ?? "") : "");
  const tag = language ? (language.iso639_1 ?? language.iso639_3) : undefined;
  const rtl = language?.is_rtl ?? false;
  const scripts = refs.state.status === "ready" ? refs.state.data : [];
  // The song carries its English name and its name in its own language; any other language may add one.
  const askTitle = !!code && code !== ENGLISH && code !== songLanguage?.iso639_3;

  return (
    <>
      <div className="field" role="radiogroup" aria-label={t("fields.type")}>
        <span className="field-label">{t("fields.type")}</span>
        <div className="segmented">
          {LYRIC_TYPES.map((x) => (
            <button key={x} type="button" role="radio" aria-checked={block.type === x} onClick={() => onChange({ type: x })}>
              {tl(`types.${x}`)}
            </button>
          ))}
        </div>
        {block.type !== "original" && <p className="muted small">{t("hints.noOriginalNeeded")}</p>}
      </div>
      <div className="field" onBlur={() => setTyping(false)}>
        <label htmlFor={`${id}-lang`}>{t("fields.lyricLanguage")}</label>
        <LanguagePicker
          id={`${id}-lang`}
          inputRef={inputRef}
          value={code}
          onLoaded={(l) => {
            if (block.language) setOwn(l);
          }}
          onChange={(next, l) => {
            setOwn(l ?? null);
            setTyping(!next);
            // Language and script are separate choices; a new language goes back to its usual script.
            onChange({ language: next, script: "" });
          }}
        />
      </div>
      <div className="field">
        <label htmlFor={`${id}-script`}>{t("fields.script")}</label>
        <select id={`${id}-script`} value={block.script} onChange={(e) => onChange({ script: e.target.value })}>
          <option value="">{t("scriptAuto")}</option>
          {scripts.map((x) => (
            <option key={x.id} value={x.iso15924}>
              {scriptLabel(x)}
            </option>
          ))}
        </select>
      </div>
      {askTitle && (
        <div className="field">
          <label htmlFor={`${id}-title`}>{t("fields.titleIn", { language: language ? languageLabel(language) : code })}</label>
          <input id={`${id}-title`} dir={rtl ? "rtl" : "auto"} lang={tag} translate="no" value={block.title} onChange={(e) => onChange({ title: e.target.value })} />
          <p className="muted small">{t("hints.titleIn")}</p>
        </div>
      )}
      <div className="field">
        <label htmlFor={`${id}-body`}>{t("fields.lyrics")}</label>
        <textarea
          id={`${id}-body`}
          className="lyrics-input"
          rows={14}
          dir={language ? (rtl ? "rtl" : "ltr") : "auto"}
          lang={tag}
          translate="no"
          value={block.body}
          onChange={(e) => onChange({ body: e.target.value })}
        />
        <p className="muted small">{tl("bodyHint")}</p>
        <p className="muted small">{tl("pagesHint")}</p>
      </div>
    </>
  );
}
