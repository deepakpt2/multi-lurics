import { getTranslations, setRequestLocale } from "next-intl/server";
import { ChapterEditor } from "@/components/library/text-editor";
import { isType } from "@/lib/lyric-panes";

type Props = { params: Promise<{ locale: string; id: string }>; searchParams: Promise<Record<string, string | string[] | undefined>> };

export default async function Page({ params, searchParams }: Props) {
  const { locale, id } = await params;
  setRequestLocale(locale);
  const { edition, add } = await searchParams;
  const t = await getTranslations("libraryManage");
  return (
    <>
      <h1>{t("editor.title")}</h1>
      <ChapterEditor id={id} edition={typeof edition === "string" ? edition : undefined} add={typeof add === "string" && isType(add) ? add : undefined} />
    </>
  );
}
