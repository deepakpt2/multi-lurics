import { getTranslations, setRequestLocale } from "next-intl/server";
import { SearchStats } from "@/components/admin/search-stats";

export default async function Page({ params }: { params: Promise<{ locale: string }> }) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("searchStats");
  return (
    <>
      <h1>{t("title")}</h1>
      <SearchStats />
    </>
  );
}
