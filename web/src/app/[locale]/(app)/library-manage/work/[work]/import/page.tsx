import { getTranslations, setRequestLocale } from "next-intl/server";
import { LibraryImport } from "@/components/library/import";

export default async function Page({ params }: { params: Promise<{ locale: string; work: string }> }) {
  const { locale, work } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("libraryManage");
  return (
    <>
      <h1>{t("import.title")}</h1>
      <LibraryImport slug={work} />
    </>
  );
}
