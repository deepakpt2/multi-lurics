import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { Breadcrumbs } from "@/components/breadcrumbs";
import { ChapterColumns } from "@/components/library/columns";
import { Contents } from "@/components/library/contents";
import { LibraryTools, ReadingArea } from "@/components/library/reader";
import { UsedInList } from "@/components/library/used-in";
import { Link } from "@/i18n/navigation";
import { MAX_COLUMNS, fetchSection, fetchWork, isChapter, placeName, sectionName, sectionPath, workName, workPath, type Section, type SectionView } from "@/lib/library";
import { shareCard } from "@/lib/library-share";
import { parseIds } from "@/lib/lyric-panes";
import { breadcrumbLd, localeAlternates, safeJson } from "@/lib/seo";

export const dynamic = "force-dynamic";

/** Between a section's number and its name. */
const COLON = ": ";

/** `?e=id,id` names the texts read side by side, so a view can be shared as it stands. */
type Props = { params: Promise<{ locale: string; work: string; path: string[] }>; searchParams: Promise<Record<string, string | string[] | undefined>> };
const columnsOf = async (searchParams: Props["searchParams"]) => parseIds((await searchParams).e).slice(0, MAX_COLUMNS);

/** "Chapter 2: Sankhya Yoga", with the sections above for a work that has them. */
function pageTitle(view: SectionView, locale: string) {
  const here = view.trail[view.trail.length - 1];
  const place = placeName(view.work.levels, view.trail);
  return `${workName(view.work, locale)}, ${here.title ? `${place}: ${here.title}` : place}`;
}

export async function generateMetadata({ params, searchParams }: Props): Promise<Metadata> {
  const { locale, work, path } = await params;
  const r = await fetchSection(work, path.join("/"), (await columnsOf(searchParams)).join(","));
  if (!r.ok) return { robots: { index: false } };
  const view = r.data;
  const here = view.trail[view.trail.length - 1];
  const t = await getTranslations({ locale, namespace: "library" });
  const title = pageTitle(view, locale);
  const opening = view.texts[0]?.verses[0]?.text.replace(/\s+/g, " ").slice(0, 150);
  const description = opening ?? t("sectionDescription", { title });
  return {
    title,
    description,
    alternates: localeAlternates(locale, sectionPath(view.work.slug, here.path)),
    openGraph: shareCard(view.work, title, description),
  };
}

export default async function Page({ params, searchParams }: Props) {
  const { locale, work, path } = await params;
  setRequestLocale(locale);
  const asked = await columnsOf(searchParams);
  const result = await fetchSection(work, path.join("/"), asked.join(","));
  if (!result.ok) {
    if (result.status === 404) notFound();
    throw new Error(`library API answered ${result.status}`);
  }
  const view = result.data;
  const { work: w, trail } = view;
  const here = trail[trail.length - 1];
  const chapter = isChapter(w, here);
  // The whole work, for the list under a section and for the chapter picker.
  const all = await fetchWork(work);
  const sections = all.ok ? all.data.sections : [];
  const byId = new Map(sections.map((s) => [s.id, s]));
  const trailOf = (s: Section): Section[] => {
    const above = s.parent_id ? byId.get(s.parent_id) : undefined;
    return above ? [...trailOf(above), s] : [s];
  };
  const [t, tc] = await Promise.all([getTranslations("library"), getTranslations("breadcrumbs")]);
  const name = workName(w, locale);
  const crumbs = trail.map((s) => ({ label: sectionName(w.levels, s), href: sectionPath(w.slug, s.path) }));
  const ld = breadcrumbLd(locale, [
    [tc("home"), ""],
    [t("title"), "/library"],
    [name, workPath(w.slug)],
    ...crumbs.map((c) => [c.label, c.href] as [string, string]),
  ]);
  const step = (to: Section[] | null | undefined, rel: "prev" | "next") => {
    if (!to) return <span />;
    const target = to[to.length - 1];
    return (
      <Link href={sectionPath(w.slug, target.path)} rel={rel} className={`button chapter-step ${rel}`}>
        {rel === "prev" && <ChevronLeft size={18} aria-hidden="true" />}
        <span>
          <small>{rel === "prev" ? t("previous") : t("next")}</small>
          <bdi translate="no">{placeName(w.levels, to)}</bdi>
        </span>
        {rel === "next" && <ChevronRight size={18} aria-hidden="true" />}
      </Link>
    );
  };
  const heading = (
    <>
      <h1 translate="no">
        {sectionName(w.levels, here)}
        {here.title && (
          <>
            {COLON}
            <bdi>{here.title}</bdi>
          </>
        )}
      </h1>
      {here.original_title && (
        <p className="lead" lang={w.language} translate="no">
          <bdi>{here.original_title}</bdi>
        </p>
      )}
    </>
  );
  return (
    <>
      <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: safeJson(ld) }} />
      <Breadcrumbs items={[{ label: t("title"), href: "/library" }, { label: <bdi translate="no">{name}</bdi>, href: workPath(w.slug) }, ...crumbs]} />
      {chapter ? (
        <article className="reader">
          {heading}
          <LibraryTools work={w.slug} chapterId={here.id} />
          {view.published_editions.length > 0 ? (
            <ReadingArea
              key={here.path}
              work={w.slug}
              here={{ path: here.path, label: placeName(w.levels, trail) }}
              chapters={sections.filter((s) => s.published).map((s) => ({ path: s.path, label: placeName(w.levels, trailOf(s)) }))}
            >
              <ChapterColumns
                key={here.path}
                work={w.slug}
                path={here.path}
                sectionId={here.id}
                editions={view.editions}
                published={view.published_editions}
                texts={view.texts}
                asked={asked}
                usedIn={view.used_in}
              />
            </ReadingArea>
          ) : (
            <p className="muted">{t("noText")}</p>
          )}
          <nav className="chapter-nav" aria-label={t("chapterNav")}>
            {step(view.previous, "prev")}
            {step(view.next, "next")}
          </nav>
          <UsedInList songs={view.used_in} />
        </article>
      ) : (
        <>
          {heading}
          <LibraryTools work={w.slug} />
          <Contents work={w} sections={sections} parent={here.id} />
        </>
      )}
    </>
  );
}
