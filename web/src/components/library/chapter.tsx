import { Music } from "lucide-react";
import { useTranslations } from "next-intl";
import type { UsedIn, Verse } from "@/lib/library";

/**
 * A chapter's verses. Each is a place a link can point to (`#v12`); verses printed together answer to
 * every number they cover. A verse that songs link to is marked.
 */
export function Verses({ preamble, verses, lang, dir, usedIn = [] }: { preamble: string | null | undefined; verses: Verse[]; lang?: string; dir?: string; usedIn?: UsedIn[] }) {
  const t = useTranslations("library");
  const number = (v: Verse) => (v.to === v.from ? `${v.from}` : `${v.from}–${v.to}`);
  const songsFor = (v: Verse) =>
    new Set(usedIn.filter((u) => u.verse_from != null && u.verse_from <= v.to && (u.verse_to ?? u.verse_from) >= v.from).map((u) => u.song_id)).size;
  return (
    <div className="verses">
      {preamble && (
        <p className="verse-preamble" lang={lang} dir={dir} translate="no">
          {preamble}
        </p>
      )}
      <ol>
        {verses.map((v) => (
          <li key={v.from} id={`v${v.from}`} className="verse">
            {Array.from({ length: Math.min(v.to - v.from, 100) }, (_, i) => (
              <span key={i} id={`v${v.from + i + 1}`} className="verse-anchor" />
            ))}
            <a href={`#v${v.from}`} className="verse-number" aria-label={t("verse", { number: number(v) })}>
              {number(v)}
            </a>
            <p lang={lang} dir={dir} translate="no">
              {v.text}
            </p>
            {songsFor(v) > 0 && (
              <a href="#used-in" className="verse-songs" aria-label={t("usedIn.marker", { count: songsFor(v), number: number(v) })} title={t("usedIn.marker", { count: songsFor(v), number: number(v) })}>
                <Music size={14} aria-hidden="true" /> {songsFor(v)}
              </a>
            )}
          </li>
        ))}
      </ol>
    </div>
  );
}
