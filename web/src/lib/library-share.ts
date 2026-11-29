/** Server-side only: what a link to a Library page shows when it is shared. */
import { mediaUrl } from "./images";
import type { Work } from "./library";
import { siteUrl } from "./seo";

export const shareCard = (work: Work, title: string, description: string) => ({
  type: "book" as const,
  title,
  description,
  ...(work.cover ? { images: [`${siteUrl()}${mediaUrl(work.cover, 640)}`] } : {}),
});
