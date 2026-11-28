import { getTranslations, setRequestLocale } from "next-intl/server";
import { RemovedContent } from "@/components/moderation/removals";

export default async function Page({ params }: { params: Promise<{ locale: string }> }) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("moderation");
  return (
    <>
      <h1>{t("removedTitle")}</h1>
      <RemovedContent />
    </>
  );
}
