"use client";

import { BookOpen, ChevronLeft, ChevronRight, CirclePlay, Info, MessageSquare } from "lucide-react";
import { useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { pageFromHash } from "@/lib/lyric-pages";

export const TABS = ["info", "lyrics", "video", "comments"] as const;
export type Tab = (typeof TABS)[number];
const ICONS = { info: Info, lyrics: BookOpen, video: CirclePlay, comments: MessageSquare };
const SWIPE = 60;

export type Section = {
  key: string;
  /** The phone tab the section belongs to. */
  tab: Tab;
  node: React.ReactNode;
  /** Left out of the wide layout: a tab's empty state, or what the wide page already shows elsewhere. */
  phoneOnly?: boolean;
  /** Not rendered, so nothing is fetched, until its tab is first opened. */
  lazy?: boolean;
};

/** A sideways drag that starts here already means something: scrolling a row, typing, or a window on top. */
function ownsSwipe(target: EventTarget, root: Element) {
  for (let el = target as Element | null; el && el !== root; el = el.parentElement) {
    if (el.matches("input, textarea, select, dialog, .modal-backdrop, .reading")) return true;
    if (el.scrollWidth > el.clientWidth + 1 && ["auto", "scroll"].includes(getComputedStyle(el).overflowX)) return true;
  }
  return false;
}

/**
 * A song's page in sections. A wide screen shows them one after another as a single page; a phone shows
 * one tab at a time, changed with the tabs, the arrows and dots underneath, or a swipe. Which of the two
 * applies is decided by the stylesheet alone, so the served page is the same for both.
 */
export function SongSections({ sections }: { sections: Section[] }) {
  const t = useTranslations("songView");
  const [active, setActive] = useState<Tab>("info");
  const [opened, setOpened] = useState<ReadonlySet<Tab>>(() => new Set<Tab>(["info"]));
  const bar = useRef<HTMLElement>(null);
  const from = useRef<{ x: number; y: number } | null>(null);
  const at = TABS.indexOf(active);

  // An address naming a page of the lyrics opens on the lyrics.
  useEffect(() => {
    if (pageFromHash(window.location.hash) === null) return;
    setActive("lyrics");
    setOpened((o) => new Set(o).add("lyrics"));
  }, []);

  const show = (tab: Tab) => {
    setActive(tab);
    setOpened((o) => (o.has(tab) ? o : new Set(o).add(tab)));
    // Changed from further down the page: start the new section at its top.
    if (bar.current && bar.current.getBoundingClientRect().top < 0) bar.current.scrollIntoView?.({ block: "start" });
  };
  const step = (by: number) => {
    const next = TABS[at + by];
    if (next) show(next);
  };

  return (
    <>
      <nav ref={bar} className="song-tabs" aria-label={t("sections")}>
        {TABS.map((tab) => {
          const Icon = ICONS[tab];
          return (
            <button key={tab} type="button" aria-pressed={active === tab} onClick={() => show(tab)}>
              <Icon size={22} aria-hidden="true" />
              <span>{t(`tabs.${tab}`)}</span>
            </button>
          );
        })}
      </nav>
      <div
        className="song-panels"
        onTouchStart={(e) => {
          const one = e.touches.length === 1 && !ownsSwipe(e.target, e.currentTarget);
          from.current = one ? { x: e.touches[0].clientX, y: e.touches[0].clientY } : null;
        }}
        onTouchEnd={(e) => {
          const start = from.current;
          from.current = null;
          // Tabs exist only on phones; a wide touch screen shows everything already.
          if (!start || !bar.current || getComputedStyle(bar.current).display === "none") return;
          const dx = e.changedTouches[0].clientX - start.x;
          const dy = e.changedTouches[0].clientY - start.y;
          if (Math.abs(dx) < SWIPE || Math.abs(dx) < 1.5 * Math.abs(dy)) return;
          // Towards the start of the line means "next", in either writing direction.
          const rtl = e.currentTarget.closest("[dir]")?.getAttribute("dir") === "rtl";
          step(dx < 0 !== rtl ? 1 : -1);
        }}
      >
        {sections.map((s) => (
          <div key={s.key} className="song-panel" data-tab={s.tab} data-active={s.tab === active || undefined} data-phone-only={s.phoneOnly || undefined}>
            {s.lazy && !opened.has(s.tab) ? null : s.node}
          </div>
        ))}
      </div>
      <div className="song-pager">
        <button type="button" className="song-arrow" aria-label={t("previous")} disabled={at === 0} onClick={() => step(-1)}>
          <ChevronLeft size={26} aria-hidden="true" />
        </button>
        <span className="song-dots">
          {TABS.map((tab) => (
            <button key={tab} type="button" aria-label={t("show", { name: t(`tabs.${tab}`) })} aria-current={active === tab || undefined} onClick={() => show(tab)} />
          ))}
        </span>
        <button type="button" className="song-arrow" aria-label={t("next")} disabled={at === TABS.length - 1} onClick={() => step(1)}>
          <ChevronRight size={26} aria-hidden="true" />
        </button>
      </div>
    </>
  );
}
