import { useTranslations } from "next-intl";
import { Link } from "@/i18n/navigation";

/** One step of the trail. The last one is where the visitor is, and is never a link. */
export type Crumb = { label: React.ReactNode; href?: string; locale?: string };

/** Where the visitor is, from the home page down. Server and browser pages both use it. */
export function Breadcrumbs({ items }: { items: Crumb[] }) {
  const t = useTranslations("breadcrumbs");
  const trail: Crumb[] = [{ label: t("home"), href: "/" }, ...items];
  return (
    <nav aria-label={t("label")} className="breadcrumbs">
      <ol>
        {trail.map((c, i) => {
          const here = i === trail.length - 1;
          return (
            <li key={i}>
              {c.href && !here ? (
                <Link href={c.href} locale={c.locale as never}>
                  {c.label}
                </Link>
              ) : (
                <span aria-current={here ? "page" : undefined}>{c.label}</span>
              )}
            </li>
          );
        })}
      </ol>
    </nav>
  );
}
