import { getTranslations, setRequestLocale } from "next-intl/server";
import { decodeSlug } from "@/lib/seo";
import { SongEdit } from "./songs";

type Props = { params: Promise<{ locale: string; slug: string }> };

/** Route module factory for the pages under a song's address. */
export function songSubPage(view: "edit" | "complete") {
  return async function SongSubPage({ params }: Props) {
    const { locale, slug } = await params;
    setRequestLocale(locale);
    const t = await getTranslations("catalogue");
    return (
      <>
        <h1>{t(`songs.${view}Title`)}</h1>
        {/* One form for both: what the viewer may change is decided by who they are. */}
        <SongEdit songKey={decodeSlug(slug)} />
      </>
    );
  };
}
