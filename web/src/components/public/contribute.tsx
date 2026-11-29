"use client";

import * as Dropdown from "@radix-ui/react-dropdown-menu";
import { Camera, HandHeart, Languages, LogIn, PenLine, Type } from "lucide-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { Link } from "@/i18n/navigation";
import type { LyricType } from "@/lib/contribute";
import { songPath } from "@/lib/song-path";
import { AddLyricsDialog } from "../contribute/add-lyrics";
import { useSession } from "../session";

type Target = { kind: "song"; id: string; slug: string; title?: string } | { kind: "artist" | "album"; id: string };

function MenuLink({ href, icon: I, children }: { href: string; icon: typeof Type; children: React.ReactNode }) {
  return (
    <Dropdown.Item asChild>
      <Link href={href} className="menu-item">
        <I size={16} aria-hidden="true" />
        {children}
      </Link>
    </Dropdown.Item>
  );
}

function MenuAction({ icon: I, onSelect, children }: { icon: typeof Type; onSelect: () => void; children: React.ReactNode }) {
  return (
    <Dropdown.Item className="menu-item" onSelect={onSelect}>
      <I size={16} aria-hidden="true" />
      {children}
    </Dropdown.Item>
  );
}

/**
 * Every page has a way to add to it. Anyone signed in may add a translation or transliteration, lyrics in
 * another script, and details that are missing; changing what is already there stays with the person who
 * created it and the moderators. Signed out, the button asks to sign in.
 */
export function ContributeButton({ target }: { target: Target }) {
  const t = useTranslations("public.contribute");
  const { user } = useSession();
  const [adding, setAdding] = useState<LyricType | null>(null);
  if (user === undefined) return null;
  if (user === null)
    return (
      <Link href="/login" className="button">
        <LogIn size={16} aria-hidden="true" /> {t("signIn")}
      </Link>
    );
  const details = target.kind === "song" ? `${songPath(target.slug)}/complete` : `/${target.kind}s/${target.id}/complete`;
  return (
    <>
      <Dropdown.Root>
        <Dropdown.Trigger className="button primary">
          <HandHeart size={16} aria-hidden="true" /> {t("button")}
        </Dropdown.Trigger>
        <Dropdown.Portal>
          <Dropdown.Content className="menu" align="start" sideOffset={8}>
            <Dropdown.Label className="menu-label">{t("label")}</Dropdown.Label>
            {target.kind === "song" && (
              <>
                <MenuAction icon={Languages} onSelect={() => setAdding("translation")}>
                  {t("translation")}
                </MenuAction>
                <MenuAction icon={Type} onSelect={() => setAdding("transliteration")}>
                  {t("transliteration")}
                </MenuAction>
                <MenuAction icon={PenLine} onSelect={() => setAdding("original")}>
                  {t("original")}
                </MenuAction>
              </>
            )}
            <MenuLink href={details} icon={PenLine}>
              {t("details")}
            </MenuLink>
            {target.kind !== "song" && (
              <p className="menu-note muted small">
                <Camera size={14} aria-hidden="true" /> {t("photoHint")}
              </p>
            )}
          </Dropdown.Content>
        </Dropdown.Portal>
      </Dropdown.Root>
      {adding && target.kind === "song" && <AddLyricsDialog songId={target.id} title={target.title} type={adding} onClose={() => setAdding(null)} />}
    </>
  );
}
