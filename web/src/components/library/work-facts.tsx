import { useLocale, useTranslations } from "next-intl";
import { Link } from "@/i18n/navigation";
import { itemHref } from "@/lib/browse";
import { languageName } from "@/lib/language-name";
import type { Work } from "@/lib/library";

/** Punctuation between the names in a list. */
const COMMA = ", ";

/** What a work is and who it comes from. A deity, religion or tag leads to its Browse page. */
export function WorkFacts({ work }: { work: Work }) {
  const t = useTranslations("library");
  const tc = useTranslations("catalogue");
  const locale = useLocale();
  const term = (facet: "deity" | "tag", { name, slug }: { name: string; slug?: string | null }) =>
    slug ? (
      <Link href={itemHref(facet, slug)} dir="auto" translate="no">
        {name}
      </Link>
    ) : (
      <bdi translate="no">{name}</bdi>
    );
  const rows: [string, React.ReactNode][] = [
    [t("facts.author"), work.author && <bdi translate="no">{work.author}</bdi>],
    [t("facts.category"), work.category && t(`categories.${work.category as "epic"}`)],
    [t("facts.language"), languageName(work.language, locale)],
    [t("facts.religion"), work.religion && <Link href={itemHref("religion", work.religion)}>{tc(`religions.${work.religion as "hindu"}`)}</Link>],
    [t("facts.deity"), work.deity && term("deity", work.deity)],
    [
      t("facts.tags"),
      work.tags.length > 0 &&
        work.tags.map((tag, i) => (
          <span key={tag.name}>
            {i > 0 && COMMA}
            {term("tag", tag)}
          </span>
        )),
    ],
  ];
  return (
    <dl className="work-facts">
      {rows
        .filter(([, value]) => value)
        .map(([label, value]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        ))}
    </dl>
  );
}
