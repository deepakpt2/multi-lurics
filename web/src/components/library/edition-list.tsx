"use client";

import { useTranslations } from "next-intl";
import type { Edition } from "@/lib/library";
import { useEditionLabel } from "./edition-label";
import { EditionNote } from "./edition-note";

/** Under a work: every text it can be read in, each with its source and licence. */
export function EditionList({ editions }: { editions: Edition[] }) {
  const t = useTranslations("library");
  const names = useEditionLabel(editions);
  if (editions.length === 0) return null;
  if (editions.length === 1) return <EditionNote edition={editions[0]} />;
  return (
    <section aria-labelledby="texts-title">
      <h2 id="texts-title">{t("texts")}</h2>
      {editions.map((e) => (
        <EditionNote key={e.id} edition={e} label={names.full(e)} />
      ))}
    </section>
  );
}
