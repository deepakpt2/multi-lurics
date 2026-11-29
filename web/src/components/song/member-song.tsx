"use client";

import { usePathname } from "@/i18n/navigation";
import { decodeSlug } from "@/lib/seo";
import { SongDetail } from "../catalogue/songs";
import { NotFoundMessage } from "../not-found-message";
import { useSession } from "../session";
import { LoadingState } from "../states";

/**
 * A song nobody has published lyrics for has no public page, so its address answers "not found" to the
 * public and to search engines. Signed in, the same address shows the song so it can be worked on; the
 * server still decides what this person may read.
 */
export function SongNotPublic() {
  const slug = /^\/song\/([^/]+)$/.exec(usePathname())?.[1];
  const { user } = useSession();
  if (!slug || user === null) return <NotFoundMessage />;
  if (user === undefined) return <LoadingState />;
  return <SongDetail songKey={decodeSlug(slug)} />;
}
