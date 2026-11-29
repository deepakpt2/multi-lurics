import { getTranslations, setRequestLocale } from "next-intl/server";
import { LibraryReview } from "@/components/library/review";

export default async function Page({ params }: { params: Promise<{ locale: string }> }) {
  const { locale } = await params;
  setRequestLocale(locale);
  const t = await getTranslations("libraryManage");
  return (
    <>
      <h1>{t("review.title")}</h1>
      <LibraryReview />
    </>
  );
}
