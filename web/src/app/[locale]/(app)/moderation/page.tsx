import { getTranslations, setRequestLocale } from "next-intl/server";
import { AliasQueue, ModerationQueue } from "@/components/localization/moderation";
import { ModerationHub } from "@/components/moderation/hub";

export default async function Page({ params }: { params: Promise<{ locale: string }> }) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("localization");
  return (
    <>
      <h1>{t("queueTitle")}</h1>
      <ModerationHub />
      <h2>{t("namesQueueTitle")}</h2>
      <ModerationQueue />
      <h2>{t("aliasQueueTitle")}</h2>
      <AliasQueue />
    </>
  );
}
