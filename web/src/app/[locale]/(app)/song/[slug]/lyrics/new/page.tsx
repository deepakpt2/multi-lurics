import { getTranslations, setRequestLocale } from "next-intl/server";
import { NewLyrics } from "@/components/lyrics/lyrics";
import { decodeSlug } from "@/lib/seo";

type Props = { params: Promise<{ locale: string; slug: string }>; searchParams: Promise<Record<string, string | string[] | undefined>> };

export default async function Page({ params, searchParams }: Props) {
  const { locale, slug } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("lyrics");
  const query = Object.fromEntries(Object.entries(await searchParams).filter((e): e is [string, string] => typeof e[1] === "string"));
  return (
    <>
      <h1>{t("newTitle")}</h1>
      <NewLyrics songKey={decodeSlug(slug)} query={query} />
    </>
  );
}
