import { Music } from "lucide-react";
import { useTranslations } from "next-intl";
import type { UsedIn, Verse } from "@/lib/library";

/** "12", or "3–4" for verses printed together. */
export const verseNumber = (v: { from: number; to: number }) => (v.to === v.from ? `${v.from}` : `${v.from}–${v.to}`);

/** Beside a verse that songs link to: how many, leading to the list of them. */
export function SongsMarker({ songs, from, to }: { songs: UsedIn[]; from: number; to: number }) {
  const t = useTranslations("library");
  const count = new Set(songs.filter((u) => u.verse_from != null && u.verse_from <= to && (u.verse_to ?? u.verse_from) >= from).map((u) => u.song_id)).size;
  if (count === 0) return null;
  const label = t("usedIn.marker", { count, number: verseNumber({ from, to }) });
  return (
    <a href="#used-in" className="verse-songs" aria-label={label} title={label}>
      <Music size={14} aria-hidden="true" /> {count}
    </a>
  );
}

/**
 * A chapter's verses. Each is a place a link can point to (`#v12`); verses printed together answer to
 * every number they cover. A verse that songs link to is marked.
 */
export function Verses({ preamble, verses, lang, dir, usedIn = [] }: { preamble: string | null | undefined; verses: Verse[]; lang?: string; dir?: string; usedIn?: UsedIn[] }) {
  const t = useTranslations("library");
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
            <a href={`#v${v.from}`} className="verse-number" aria-label={t("verse", { number: verseNumber(v) })}>
              {verseNumber(v)}
            </a>
            <p lang={lang} dir={dir} translate="no">
              {v.text}
            </p>
            <SongsMarker songs={usedIn} from={v.from} to={v.to} />
          </li>
        ))}
      </ol>
    </div>
  );
}
