import type { Metadata } from "next";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { Breadcrumbs } from "@/components/breadcrumbs";
import { WorkList } from "@/components/library/contents";
import { LibraryTools } from "@/components/library/reader";
import { fetchLibrary, type Work } from "@/lib/library";
import { breadcrumbLd, localeAlternates, safeJson } from "@/lib/seo";

// Outside the (app) group: its loading screen would turn a missing page into a 200.
export const dynamic = "force-dynamic";

type Props = { params: Promise<{ locale: string }> };

const load = () => fetchLibrary<{ items: Work[] }>("");

export async function generateMetadata({ params }: Props): Promise<Metadata> {
  const { locale } = await params;
  const [t, r] = await Promise.all([getTranslations({ locale, namespace: "library" }), load()]);
  return {
    title: t("title"),
    description: t("intro"),
    alternates: localeAlternates(locale, "/library"),
    robots: { index: r.ok && r.data.items.length > 0, follow: true },
  };
}

export default async function Page({ params }: Props) {
  const { locale } = await params;
  setRequestLocale(locale);
  const [t, tc, te, result] = await Promise.all([getTranslations("library"), getTranslations("breadcrumbs"), getTranslations("errors"), load()]);
  const trail = breadcrumbLd(locale, [[tc("home"), ""], [t("title"), "/library"]]);
  return (
    <>
      <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: safeJson(trail) }} />
      <Breadcrumbs items={[{ label: t("title") }]} />
      <h1>{t("title")}</h1>
      <p className="lead">{t("intro")}</p>
      <LibraryTools />
      {!result.ok ? (
        <p className="alert alert-error" role="alert">
          {te("unavailable")}
        </p>
      ) : result.data.items.length === 0 ? (
        <p className="muted">{t("empty")}</p>
      ) : (
        <WorkList works={result.data.items} />
      )}
    </>
  );
}
