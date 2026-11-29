"use client";

import { useTranslations } from "next-intl";
import { useState } from "react";
import { api, call } from "@/api/client";
import { Link } from "@/i18n/navigation";
import { passageHref, passageLabel, verseRange, versesIn, type Passage, type Relation, type SectionView } from "@/lib/library";
import { useLoad } from "../catalogue/common";
import { ProblemAlert } from "../states";

/** The linked verses, fetched when asked for. */
function Preview({ passage }: { passage: Passage }) {
  const t = useTranslations("library.passages");
  const path = passage.trail[passage.trail.length - 1]?.path ?? "";
  const load = useLoad<SectionView>(`${passage.work.slug}/${path}`, () =>
    call(api.GET("/api/v1/library/works/{key}/section", { params: { path: { key: passage.work.slug }, query: { path } } })),
  );
  if (load.state.status === "loading") return <p className="muted small">{t("loading")}</p>;
  if (load.state.status === "error") return <ProblemAlert error={load.state.error} />;
  const { text, edition } = load.state.data;
  const verses = versesIn(text?.verses ?? [], passage.verse_from, passage.verse_to);
  if (verses.length === 0) return <p className="muted small">{t("gone")}</p>;
  return (
    <ol className="passage-text">
      {verses.map((v) => (
        <li key={v.from}>
          <span className="verse-number">{verseRange(v.from, v.to)}</span>
          <p lang={edition?.language} dir={edition?.dir} translate="no">
            {v.text}
          </p>
        </li>
      ))}
    </ol>
  );
}

function Entry({ passage }: { passage: Passage }) {
  const t = useTranslations("library.passages");
  const tr = useTranslations("library.relations");
  const [open, setOpen] = useState(false);
  return (
    <li>
      <p>
        <span className="muted">{tr(passage.relation as Relation)}</span>{" "}
        <Link href={passageHref(passage)}>
          <bdi translate="no">{passageLabel(passage)}</bdi>
        </Link>
      </p>
      {passage.status === "ok" ? (
        <details onToggle={(e) => setOpen(e.currentTarget.open)}>
          <summary>{t("show")}</summary>
          {open && <Preview passage={passage} />}
        </details>
      ) : (
        <p className="muted small">{t("gone")}</p>
      )}
    </li>
  );
}

/** On a song's page: the passages of the Library it comes from. */
export function SongPassages({ passages }: { passages: Passage[] }) {
  const t = useTranslations("library.passages");
  return (
    <section aria-labelledby="passages-title">
      <h2 id="passages-title">{t("title")}</h2>
      <ul className="song-passages">
        {passages.map((p) => (
          <Entry key={`${p.section_id}:${p.verse_from}:${p.verse_to}`} passage={p} />
        ))}
      </ul>
    </section>
  );
}
