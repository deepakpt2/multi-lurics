import { useLocale, useTranslations } from "next-intl";
import { Link } from "@/i18n/navigation";
import { isChapter, sectionName, sectionPath, workName, workPath, type Section, type Work } from "@/lib/library";
import { WorkCover } from "./cover";

/** The works there are to read. */
export function WorkList({ works }: { works: Work[] }) {
  const t = useTranslations("library");
  const locale = useLocale();
  return (
    <ul className="work-list">
      {works.map((w) => (
        <li key={w.id}>
          <Link href={workPath(w.slug)} className="work-card">
            <WorkCover cover={w.cover} small />
            <span className="work-card-text">
              <span className="work-title" translate="no">
                <bdi>{workName(w, locale)}</bdi>
              </span>
              {w.original_title && (
                <bdi lang={w.language} translate="no" className="work-original">
                  {w.original_title}
                </bdi>
              )}
              {w.author && (
                <bdi className="muted" translate="no">
                  {w.author}
                </bdi>
              )}
              {w.description && <span className="muted work-description">{w.description}</span>}
              <span className="badge">{t("chapters", { count: w.chapters })}</span>
            </span>
          </Link>
        </li>
      ))}
    </ul>
  );
}

function Name({ work, s }: { work: Work; s: Section }) {
  return (
    <>
      <span className="section-number" translate="no">
        {sectionName(work.levels, s)}
      </span>
      {s.title && (
        <bdi className="section-title" translate="no">
          {s.title}
        </bdi>
      )}
      {s.original_title && (
        <bdi className="section-original" lang={work.language} translate="no">
          {s.original_title}
        </bdi>
      )}
    </>
  );
}

/**
 * The sections under `parent` (the whole work when absent): chapters as a grid of links, anything above
 * them as headed groups.
 */
export function Contents({ work, sections, parent = null, level = 2 }: { work: Work; sections: Section[]; parent?: string | null; level?: number }) {
  const here = sections.filter((s) => (s.parent_id ?? null) === parent);
  if (here.length === 0) return null;
  if (isChapter(work, here[0])) {
    return (
      <ol className="chapter-grid">
        {here.map((s) => (
          <li key={s.id}>
            <Link href={sectionPath(work.slug, s.path)} className="chapter-link">
              <Name work={work} s={s} />
            </Link>
          </li>
        ))}
      </ol>
    );
  }
  const Heading = `h${Math.min(level, 4)}` as "h2";
  return (
    <div className="section-groups">
      {here.map((s) => (
        <section key={s.id}>
          <Heading className="section-heading">
            <Link href={sectionPath(work.slug, s.path)}>
              <Name work={work} s={s} />
            </Link>
          </Heading>
          <Contents work={work} sections={sections} parent={s.id} level={level + 1} />
        </section>
      ))}
    </div>
  );
}
