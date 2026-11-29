import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { Breadcrumbs } from "@/components/breadcrumbs";
import { Contents } from "@/components/library/contents";
import { CoverPicture } from "@/components/library/cover-picture";
import { EditionList } from "@/components/library/edition-list";
import { ContinueReading, LibraryTools } from "@/components/library/reader";
import { WorkFacts } from "@/components/library/work-facts";
import { fetchWork, workName, workPath } from "@/lib/library";
import { shareCard } from "@/lib/library-share";
import { breadcrumbLd, localeAlternates, safeJson } from "@/lib/seo";

export const dynamic = "force-dynamic";

type Props = { params: Promise<{ locale: string; work: string }> };

export async function generateMetadata({ params }: Props): Promise<Metadata> {
  const { locale, work } = await params;
  const r = await fetchWork(work);
  if (!r.ok) return { robots: { index: false } };
  const w = r.data.work;
  const t = await getTranslations({ locale, namespace: "library" });
  const name = workName(w, locale);
  const title = w.original_title && w.original_title !== name ? `${name} (${w.original_title})` : name;
  const description = w.description ?? t("workDescription", { title: name, count: w.chapters });
  return {
    title,
    description,
    alternates: localeAlternates(locale, workPath(w.slug)),
    openGraph: shareCard(w, title, description),
  };
}

export default async function Page({ params }: Props) {
  const { locale, work } = await params;
  setRequestLocale(locale);
  const result = await fetchWork(work);
  if (!result.ok) {
    if (result.status === 404) notFound();
    throw new Error(`library API answered ${result.status}`);
  }
  const { work: w, editions, sections } = result.data;
  const [t, tc] = await Promise.all([getTranslations("library"), getTranslations("breadcrumbs")]);
  const name = workName(w, locale);
  const trail = breadcrumbLd(locale, [[tc("home"), ""], [t("title"), "/library"], [name, workPath(w.slug)]]);
  const chapters = sections.filter((s) => s.published).map((s) => s.path);
  return (
    <>
      <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: safeJson(trail) }} />
      <Breadcrumbs items={[{ label: t("title"), href: "/library" }, { label: <bdi translate="no">{name}</bdi> }]} />
      <header className="work-header">
        <CoverPicture work={w} />
        <div>
          <h1 translate="no">
            <bdi>{name}</bdi>
          </h1>
          {/* The name in English too, for a reader shown another. */}
          {name !== w.title && (
            <p className="muted" lang="en" translate="no">
              <bdi>{w.title}</bdi>
            </p>
          )}
          {w.original_title && w.original_title !== name && (
            <p className="lead" lang={w.language} translate="no">
              <bdi>{w.original_title}</bdi>
            </p>
          )}
          <WorkFacts work={w} />
          {w.description && <p className="work-about">{w.description}</p>}
        </div>
      </header>
      <ContinueReading work={w.slug} paths={chapters} />
      <LibraryTools work={w.slug} />
      <h2 className="visually-hidden">{t("contents")}</h2>
      {sections.length === 0 ? <p className="muted">{t("empty")}</p> : <Contents work={w} sections={sections} level={3} />}
      <EditionList editions={editions} />
    </>
  );
}
