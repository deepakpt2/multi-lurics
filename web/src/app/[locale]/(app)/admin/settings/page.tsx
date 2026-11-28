import { getTranslations, setRequestLocale } from "next-intl/server";
import { SettingsAdmin } from "@/components/admin/settings";

export default async function Page({ params }: { params: Promise<{ locale: string }> }) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("settings");
  return (
    <>
      <h1>{t("title")}</h1>
      <SettingsAdmin />
    </>
  );
}
