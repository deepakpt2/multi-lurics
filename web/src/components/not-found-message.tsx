import { useTranslations } from "next-intl";
import { Link } from "@/i18n/navigation";

export function NotFoundMessage() {
  const t = useTranslations("notFound");
  return (
    <div className="state state-empty">
      <h1>{t("title")}</h1>
      <p>{t("body")}</p>
      <Link href="/">{t("home")}</Link>
    </div>
  );
}
