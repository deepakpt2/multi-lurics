import { getTranslations, setRequestLocale } from "next-intl/server";
import { VerifyEmail } from "@/components/auth-forms";

export default async function Page({ params }: { params: Promise<{ locale: string }> }) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("verify");
  return (
    <div className="narrow">
      <h1>{t("title")}</h1>
      <VerifyEmail />
    </div>
  );
}
