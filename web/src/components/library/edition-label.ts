"use client";

import { useLocale, useTranslations } from "next-intl";
import type { Edition } from "@/lib/library";
import { languageName, scriptName } from "@/lib/language-name";

/** What a text of a work is called: its language (and script, for a transliteration), and its name when that is needed to tell two apart. */
export function useEditionLabel(editions: Edition[]) {
  const ui = useLocale();
  const tl = useTranslations("lyrics");
  const language = (e: Edition) => {
    const name = languageName(e.language, ui);
    return e.type === "transliteration" ? `${name} · ${scriptName(e.script, ui)}` : name;
  };
  /** Among texts of one type: "English", or "English (A translation)". `among` is the texts it must be told apart from. */
  const inType = (e: Edition, among = editions) => (among.filter((x) => x.type === e.type && language(x) === language(e)).length > 1 ? `${language(e)} (${e.name})` : language(e));
  /** On its own: "Translation · English". */
  const full = (e: Edition, among = editions) => `${tl(`types.${e.type as "original"}`)} · ${inType(e, among)}`;
  return { inType, full };
}
