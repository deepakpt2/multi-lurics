/* Presentational parts of a song page, shared by the public (server) and in-app (browser) pages. */
import { useTranslations } from "next-intl";
import type { components } from "@/api/schema";
import { Name } from "../localization/localized";

export type InfoRow = { label: string; values: React.ReactNode[] };

/**
 * A name on the song page. A name stored as it was entered is shown plainly; one served in another
 * language than the reader's keeps its label.
 */
export function SongName({ display }: { display: components["schemas"]["Display"] }) {
  if (display.language) return <Name display={display} />;
  return (
    <span dir={display.dir} translate="no">
      {display.text}
    </span>
  );
}

export function SongHero({ title, subtitle }: { title: React.ReactNode; subtitle?: React.ReactNode[] }) {
  const separator = useTranslations("lyrics")("separator");
  const parts = subtitle?.filter(Boolean) ?? [];
  return (
    <header className="song-hero">
      <h1>{title}</h1>
      {parts.length > 0 && (
        <p>
          {parts.map((part, i) => (
            <span key={i}>
              {i > 0 && separator}
              {part}
            </span>
          ))}
        </p>
      )}
    </header>
  );
}

export function SongInfo({
  heading,
  picture,
  title,
  names,
  language,
  rows,
  hint,
  children,
}: {
  heading: string;
  picture: React.ReactNode;
  title: React.ReactNode;
  /** The song's other own names, e.g. the one in its own language. */
  names?: React.ReactNode;
  language: { label: string; name?: React.ReactNode };
  rows: InfoRow[];
  hint: string;
  children?: React.ReactNode;
}) {
  const separator = useTranslations("lyrics")("separator");
  return (
    <section className="song-info" aria-labelledby="song-info-title">
      <h2 id="song-info-title">{heading}</h2>
      <div className="song-info-body">
        {picture}
        <div className="song-info-text">
          <p className="song-info-title">{title}</p>
          {names}
          {language.name && (
            <p className="song-info-language">
              {language.label}
              {separator}
              <span>{language.name}</span>
            </p>
          )}
          <dl className="song-rows">
            {rows
              .filter((r) => r.values.length > 0)
              .map((r) => (
                <div key={r.label}>
                  <dt>{r.label}</dt>
                  <dd>
                    {r.values.map((v, i) => (
                      <span key={i}>
                        {i > 0 && ", "}
                        {v}
                      </span>
                    ))}
                  </dd>
                </div>
              ))}
          </dl>
          {children}
          <p className="song-info-hint">{hint}</p>
        </div>
      </div>
    </section>
  );
}

/** What a phone tab shows when there is nothing in it yet. */
export function SongEmpty({ heading, text, action }: { heading: string; text: string; action?: React.ReactNode }) {
  return (
    <section className="song-card-empty">
      <h2>{heading}</h2>
      <p className="muted">{text}</p>
      {action}
    </section>
  );
}
