import { getTranslations, setRequestLocale } from "next-intl/server";
import { WorkManager } from "@/components/library/manage";

export default async function Page({ params }: { params: Promise<{ locale: string; work: string }> }) {
  const { locale, work } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("libraryManage");
  return (
    <>
      <h1>{t("work.manage")}</h1>
      <WorkManager slug={work} />
    </>
  );
}
