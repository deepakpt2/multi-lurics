"use client";

import { useTranslations } from "next-intl";
import { Link } from "@/i18n/navigation";
import { songPath } from "@/lib/song-path";
import { NamesLink } from "../localization/names";
import { useSession } from "../session";

/** What a signed-in person can do with a song from its public page, besides contributing. */
export function SongMemberActions({ songId, slug }: { songId: string; slug: string }) {
  const t = useTranslations("catalogue");
  const { user } = useSession();
  if (!user) return null;
  return (
    <>
      <Link className="button" href={`${songPath(slug)}/edit`}>
        {t("edit")}
      </Link>
      <NamesLink entityType="song" entityId={songId} />
    </>
  );
}
