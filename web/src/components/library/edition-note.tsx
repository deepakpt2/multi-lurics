import { useTranslations } from "next-intl";
import type { Edition } from "@/lib/library";

/** Which text this is, where it came from and on what terms. Shown wherever the text is. */
export function EditionNote({ edition, label }: { edition: Edition | null | undefined; /** Which column it belongs to, when there are several. */ label?: string }) {
  const t = useTranslations("library");
  if (!edition) return null;
  return (
    <footer className="edition-note">
      {label && <p>{label}</p>}
      <p translate="no">
        <bdi>{edition.name}</bdi>
      </p>
      {edition.translator && <p>{t.rich("translator", { value: () => <bdi translate="no">{edition.translator}</bdi> })}</p>}
      {edition.year != null && <p>{t("year", { year: String(edition.year) })}</p>}
      <p>{t.rich("source", { value: () => <bdi translate="no">{edition.source}</bdi> })}</p>
      <p>{t.rich("licence", { value: () => <bdi translate="no">{edition.licence}</bdi> })}</p>
    </footer>
  );
}
