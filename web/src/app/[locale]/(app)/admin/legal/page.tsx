import { getTranslations, setRequestLocale } from "next-intl/server";
import { TakedownAppealQueue } from "@/components/legal/appeals";

export default async function Page({ params }: { params: Promise<{ locale: string }> }) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("legal");
  return (
    <>
      <h1>{t("appealsTitle")}</h1>
      <TakedownAppealQueue />
    </>
  );
}
