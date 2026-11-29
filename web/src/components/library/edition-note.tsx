import { useTranslations } from "next-intl";
import type { Edition } from "@/lib/library";

/** Which text this is, where it came from and on what terms. Shown wherever the text is. */
export function EditionNote({ edition }: { edition: Edition | null | undefined }) {
  const t = useTranslations("library");
  if (!edition) return null;
  return (
    <footer className="edition-note">
      <p translate="no">
        <bdi>{edition.name}</bdi>
      </p>
      <p>{t.rich("source", { value: () => <bdi translate="no">{edition.source}</bdi> })}</p>
      <p>{t.rich("licence", { value: () => <bdi translate="no">{edition.licence}</bdi> })}</p>
    </footer>
  );
}
