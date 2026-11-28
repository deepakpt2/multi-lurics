import { getTranslations, setRequestLocale } from "next-intl/server";
import { UserActivity } from "@/components/admin/user-activity";

export default async function Page({ params }: { params: Promise<{ locale: string; id: string }> }) {
  const { locale, id } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("admin");
  return (
    <>
      <h1>{t("activityTitle")}</h1>
      <UserActivity id={id} />
    </>
  );
}
