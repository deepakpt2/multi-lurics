import { getTranslations, setRequestLocale } from "next-intl/server";
import { LibraryManager } from "@/components/library/manage";

export default async function Page({ params }: { params: Promise<{ locale: string }> }) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("libraryManage");
  return (
    <>
      <h1>{t("title")}</h1>
      <LibraryManager />
    </>
  );
}
