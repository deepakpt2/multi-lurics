"use client";

import { useLocale, useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { api, call } from "@/api/client";
import { Link } from "@/i18n/navigation";
import { MAX_COLUMNS, passageHref, passageLabel, verseRange, versesIn, workName, type Passage, type Relation, type SectionView } from "@/lib/library";
import { useLoad } from "../catalogue/common";
import { ProblemAlert } from "../states";
import { useEditionLabel } from "./edition-label";

/** The linked verses, fetched when asked for, in whichever of the chapter's texts the reader picks. */
function Preview({ passage }: { passage: Passage }) {
  const t = useTranslations("library.passages");
  const path = passage.trail[passage.trail.length - 1]?.path ?? "";
  const [picked, setPicked] = useState("");
  const load = useLoad<SectionView>(`${passage.work.slug}/${path}/${picked}`, async () => {
    const read = (editions?: string) =>
      call(api.GET("/api/v1/library/works/{key}/section", { params: { path: { key: passage.work.slug }, query: { path, editions } } }));
    const first = await read(picked || undefined);
    if (picked || has(first, passage)) return first;
    // The usual text lacks these verses: another of the chapter's texts has them.
    const others = await read(first.published_editions.slice(0, MAX_COLUMNS).join(","));
    return { ...others, texts: others.texts.filter((x) => versesIn(x.verses, passage.verse_from, passage.verse_to).length > 0) };
  });
  const [seen, setSeen] = useState<SectionView>();
  const view = load.state.status === "ready" ? load.state.data : undefined;
  useEffect(() => {
    if (view) setSeen(view);
  }, [view]);
  // The choice of text stays while the next one loads.
  const known = view ?? seen;
  const names = useEditionLabel(known?.editions ?? []);
  if (load.state.status === "error") return <ProblemAlert error={load.state.error} />;
  if (!known) return <p className="muted small">{t("loading")}</p>;
  const text = view?.texts[0];
  const edition = known.editions.find((e) => e.id === (picked || text?.edition_id));
  const verses = versesIn(text?.verses ?? [], passage.verse_from, passage.verse_to);
  const choices = known.editions.filter((e) => known.published_editions.includes(e.id));
  return (
    <>
      {choices.length > 1 && (
        <p>
          <select aria-label={t("which")} value={edition?.id ?? ""} onChange={(e) => setPicked(e.target.value)}>
            {choices.map((e) => (
              <option key={e.id} value={e.id}>
                {names.full(e)}
              </option>
            ))}
          </select>
        </p>
      )}
      {!view ? (
        <p className="muted small">{t("loading")}</p>
      ) : verses.length === 0 ? (
        <p className="muted small">{t("gone")}</p>
      ) : (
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
      )}
    </>
  );
}

const has = (view: SectionView, p: Passage) => versesIn(view.texts[0]?.verses ?? [], p.verse_from, p.verse_to).length > 0;

function Entry({ passage }: { passage: Passage }) {
  const t = useTranslations("library.passages");
  const tr = useTranslations("library.relations");
  const locale = useLocale();
  const [open, setOpen] = useState(false);
  const details = useRef<HTMLDetailsElement>(null);
  // Opened before the page's scripts were ready: that opening sent us no event.
  useEffect(() => {
    if (details.current?.open) setOpen(true);
  }, []);
  return (
    <li>
      <p>
        <span className="muted">{tr(passage.relation as Relation)}</span>{" "}
        <Link href={passageHref(passage)}>
          <bdi translate="no">{passageLabel({ ...passage, work: { ...passage.work, title: workName(passage.work, locale) } })}</bdi>
        </Link>
      </p>
      {passage.status === "ok" ? (
        <details ref={details} onToggle={(e) => setOpen(e.currentTarget.open)}>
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
