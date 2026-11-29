"use client";

import { useEffect, useState } from "react";
import { useTranslations } from "next-intl";
import { BarChart3, BookOpen, ClipboardList, FileText, Flag, Gavel, GitPullRequest, Image as ImageIcon, Library, ListMusic, Mic2, Scale, SlidersHorizontal, Tags, Trash2, Users, type LucideIcon } from "lucide-react";
import { api, call } from "@/api/client";
import type { components } from "@/api/schema";
import { Link } from "@/i18n/navigation";
import { useSession } from "../session";

type Summary = components["schemas"]["ModerationSummary"];

type Card = { href: string; icon: LucideIcon; label: string; waiting?: (s: Summary) => number };

function Cards({ label, cards, summary }: { label: string; cards: Card[]; summary?: Summary }) {
  const t = useTranslations("moderation");
  return (
    <nav className="hub" aria-label={label}>
      {cards.map((c) => {
        const n = summary && c.waiting ? c.waiting(summary) : undefined;
        return (
          <Link key={c.href} href={c.href} className="hub-card">
            <c.icon size={22} aria-hidden="true" />
            <span>{c.label}</span>
            {n !== undefined && n > 0 && (
              <span className="count" aria-label={t("waiting", { count: n })}>
                {n}
              </span>
            )}
          </Link>
        );
      })}
    </nav>
  );
}

/** Every moderation screen, with how much is waiting in each queue; administrators see theirs too. */
export function ModerationHub() {
  const t = useTranslations("moderation");
  const tl = useTranslations("localization");
  const tn = useTranslations("nav");
  const { isModerator, isAdmin } = useSession();
  const [summary, setSummary] = useState<Summary>();
  useEffect(() => {
    if (!isModerator) return;
    let live = true;
    // Counts are a convenience: the cards work without them.
    call(api.GET("/api/v1/moderation/summary")).then(
      (s) => live && setSummary(s),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [isModerator]);
  const queues: Card[] = [
    { href: "/moderation/lyrics", icon: FileText, label: tl("lyricsQueueLink"), waiting: (s) => s.lyrics + s.corrections },
    { href: "/moderation/entities", icon: GitPullRequest, label: tl("proposalsQueueLink"), waiting: (s) => s.proposals },
    { href: "/moderation/images", icon: ImageIcon, label: t("cards.images"), waiting: (s) => s.images },
    { href: "/moderation/community", icon: Flag, label: t("cards.reports"), waiting: (s) => s.reports + s.appeals },
    { href: "/library-manage", icon: BookOpen, label: tn("library"), waiting: (s) => s.library + s.library_links },
    { href: "/moderation/legal", icon: Scale, label: t("cards.legal"), waiting: (s) => s.legal_notices },
    { href: "/moderation/removed", icon: Trash2, label: t("cards.removed") },
    { href: "/moderation/terms", icon: Tags, label: t("cards.terms") },
  ];
  // The full lists, for editing records directly. Everyone else reaches songs and their people through browse.
  const catalogue: Card[] = [
    { href: "/songs", icon: Library, label: tn("songs") },
    { href: "/artists", icon: Mic2, label: tn("artists") },
    { href: "/albums", icon: ListMusic, label: tn("albums") },
  ];
  const admin: Card[] = [
    { href: "/admin/users", icon: Users, label: t("cards.users") },
    { href: "/admin/legal", icon: Gavel, label: t("cards.legalAppeals"), waiting: (s) => s.legal_appeals },
    { href: "/admin/settings", icon: SlidersHorizontal, label: t("cards.settings") },
    { href: "/admin/audit", icon: ClipboardList, label: t("cards.audit") },
    { href: "/admin/search", icon: BarChart3, label: t("cards.searchStats") },
    { href: "/admin/metadata", icon: Tags, label: t("cards.metadata") },
  ];
  return (
    <>
      <Cards label={tl("queueTitle")} cards={queues} summary={summary} />
      {isModerator && (
        <>
          <h2>{tn("catalogueTools")}</h2>
          <Cards label={tn("catalogueTools")} cards={catalogue} />
        </>
      )}
      {isAdmin && (
        <>
          <h2>{t("adminTitle")}</h2>
          <Cards label={t("adminTitle")} cards={admin} summary={summary} />
        </>
      )}
      {summary && (
        <p className="muted small" role="status">
          {t("namesWaiting", { translations: summary.translations, aliases: summary.aliases })}
        </p>
      )}
    </>
  );
}
