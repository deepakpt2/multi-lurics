import { setRequestLocale } from "next-intl/server";
import { SongById } from "@/components/catalogue/songs";

type Props = { params: Promise<{ locale: string; id: string }> };

/** An id is not an address: links that only know a song's id land here and move on to it. */
export default async function Page({ params }: Props) {
  const { locale, id } = await params;
  setRequestLocale(locale);
  return <SongById id={id} />;
}
