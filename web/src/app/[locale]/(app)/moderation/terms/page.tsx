import { getTranslations, setRequestLocale } from "next-intl/server";
import { Terms } from "@/components/moderation/terms";

export default async function Page({ params }: { params: Promise<{ locale: string }> }) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("terms");
  return (
    <>
      <h1>{t("title")}</h1>
      <Terms />
    </>
  );
}
