import { Suspense } from "react";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { AuditLog } from "@/components/admin/audit";

export default async function Page({ params }: { params: Promise<{ locale: string }> }) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("audit");
  return (
    <>
      <h1>{t("title")}</h1>
      <Suspense>
        <AuditLog />
      </Suspense>
    </>
  );
}
