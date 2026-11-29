"use client";

import { useEffect, useState } from "react";
import { useTranslations } from "next-intl";
import { AArrowDown, AArrowUp, BookOpen, PenLine, Settings2 } from "lucide-react";
import { api, call } from "@/api/client";
import type { components } from "@/api/schema";
import { Link, useRouter } from "@/i18n/navigation";
import { sectionPath } from "@/lib/library";

const SIZE_KEY = "library.textSize";
export const lastReadKey = (work: string) => `library.last.${work}`;
const SIZES = [0.95, 1.1, 1.25, 1.45, 1.7];

/** Storage can be unavailable (private windows, blocked site data): reading works without it. */
function stored(key: string): string | null {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}
function store(key: string, value: string) {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    // Nothing to do: the choice lasts for this page only.
  }
}

export type Place = { path: string; label: string };

/** A chapter's text with its tools: jump to another chapter, change the text size. Remembers the place. */
export function ReadingArea({ work, here, chapters, children }: { work: string; here: Place; chapters: Place[]; children: React.ReactNode }) {
  const t = useTranslations("library");
  const router = useRouter();
  const [size, setSize] = useState(1);
  useEffect(() => {
    const saved = stored(SIZE_KEY);
    if (saved !== null && SIZES[Number(saved)] !== undefined) setSize(Number(saved));
  }, []);
  useEffect(() => {
    store(lastReadKey(work), JSON.stringify(here));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [work, here.path]);
  const change = (by: number) => {
    const next = Math.min(SIZES.length - 1, Math.max(0, size + by));
    setSize(next);
    store(SIZE_KEY, String(next));
  };
  return (
    <>
      <div className="reader-tools">
        <label>
          <span>{t("goTo")}</span>
          <select value={here.path} onChange={(e) => router.push(sectionPath(work, e.target.value))}>
            {chapters.map((c) => (
              <option key={c.path} value={c.path}>
                {c.label}
              </option>
            ))}
          </select>
        </label>
        <div role="group" aria-label={t("textSize")}>
          <button type="button" className="button" onClick={() => change(-1)} disabled={size === 0} aria-label={t("smaller")}>
            <AArrowDown size={18} aria-hidden="true" />
          </button>
          <button type="button" className="button" onClick={() => change(1)} disabled={size === SIZES.length - 1} aria-label={t("larger")}>
            <AArrowUp size={18} aria-hidden="true" />
          </button>
        </div>
      </div>
      <div className="reader-text" style={{ fontSize: `${SIZES[size]}rem` }}>
        {children}
      </div>
    </>
  );
}

/** "Continue reading", when this browser has been in the work before. */
export function ContinueReading({ work, paths }: { work: string; paths: string[] }) {
  const t = useTranslations("library");
  const [place, setPlace] = useState<Place>();
  useEffect(() => {
    try {
      const p = JSON.parse(stored(lastReadKey(work)) ?? "null") as Place | null;
      // A chapter since taken down is not offered.
      if (p && typeof p.label === "string" && paths.includes(p.path)) setPlace(p);
    } catch {
      // A damaged entry is ignored.
    }
  }, [work, paths]);
  if (!place) return null;
  return (
    <p>
      <Link href={sectionPath(work, place.path)} className="button primary">
        <BookOpen size={16} aria-hidden="true" /> {t("continue", { place: place.label })}
      </Link>
    </p>
  );
}

/** Links to the editing screens, for those the server says may use them. */
export function LibraryTools({ work, chapterId }: { work?: string; chapterId?: string }) {
  const t = useTranslations("library");
  const [access, setAccess] = useState<components["schemas"]["LibraryAccess"]>();
  useEffect(() => {
    let live = true;
    call(api.GET("/api/v1/library/access")).then(
      (a) => live && setAccess(a),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, []);
  const edit = chapterId && access?.can_submit;
  if (!edit && !access?.can_manage) return null;
  return (
    <p className="actions library-tools">
      {edit && (
        <Link href={`/library-manage/section/${chapterId}`} className="button">
          <PenLine size={16} aria-hidden="true" /> {t("editText")}
        </Link>
      )}
      {access?.can_manage && (
        <Link href={work ? `/library-manage/work/${work}` : "/library-manage"} className="button">
          <Settings2 size={16} aria-hidden="true" /> {work ? t("manageWork") : t("manage")}
        </Link>
      )}
    </p>
  );
}
