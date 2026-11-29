import { setRequestLocale } from "next-intl/server";
import { ChangePasswordView } from "@/components/password";

export default async function Page({ params }: { params: Promise<{ locale: string }> }) {
  const { locale } = await params;
  setRequestLocale(locale);
  return (
    <div className="narrow">
      <ChangePasswordView />
    </div>
  );
}
