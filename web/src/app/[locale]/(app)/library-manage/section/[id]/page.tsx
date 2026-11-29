import { getTranslations, setRequestLocale } from "next-intl/server";
import { ChapterEditor } from "@/components/library/text-editor";

export default async function Page({ params }: { params: Promise<{ locale: string; id: string }> }) {
  const { locale, id } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("libraryManage");
  return (
    <>
      <h1>{t("editor.title")}</h1>
      <ChapterEditor id={id} />
    </>
  );
}
