import { useTranslations } from "next-intl";
import { Link } from "@/i18n/navigation";
import { verseRange, type Relation, type UsedIn } from "@/lib/library";
import { songPath } from "@/lib/song-path";

/** Under a chapter: the songs that link to it. */
export function UsedInList({ songs }: { songs: UsedIn[] }) {
  const t = useTranslations("library");
  if (songs.length === 0) return null;
  return (
    <section id="used-in" className="used-in" aria-labelledby="used-in-title">
      <h2 id="used-in-title">{t("usedIn.title")}</h2>
      <ul className="entity-list">
        {songs.map((s) => {
          const verses = verseRange(s.verse_from, s.verse_to);
          return (
            <li key={`${s.song_id}:${s.verse_from}:${s.verse_to}`}>
              <Link href={songPath(s.slug)}>
                <bdi translate="no">{s.title}</bdi>
              </Link>{" "}
              {s.original_title && s.original_title !== s.title && (
                <>
                  <bdi className="muted" translate="no">
                    {s.original_title}
                  </bdi>{" "}
                </>
              )}
              <span className="muted small">
                {t(`relations.${s.relation as Relation}`)}
                {t("usedIn.separator")}
                {verses ? <a href={`#v${s.verse_from}`}>{t("verse", { number: verses })}</a> : t("usedIn.wholeChapter")}
              </span>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
