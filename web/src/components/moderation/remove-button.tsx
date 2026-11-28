"use client";

import { useState } from "react";
import { useTranslations } from "next-intl";
import { Trash2 } from "lucide-react";
import { api, call } from "@/api/client";
import { ActionDialog, TextArea } from "../dialog";

export type RemovalKind = "song" | "artist" | "album" | "lyric" | "comment" | "image" | "translation" | "alias";

/**
 * Takes something down after asking why. Nothing is deleted: it can be restored from Removed content.
 * Render it only for moderators; the server checks again.
 */
export function RemoveButton({ kind, id, onRemoved }: { kind: RemovalKind; id: string; onRemoved: () => void }) {
  const t = useTranslations("moderation");
  const [open, setOpen] = useState(false);
  const [reason, setReason] = useState("");
  return (
    <>
      <button type="button" className="button danger" onClick={() => setOpen(true)}>
        <Trash2 size={14} aria-hidden="true" />
        {t(`removeAction.${kind}`)}
      </button>
      {open && (
        <ActionDialog
          title={t(`removeAction.${kind}`)}
          confirmLabel={t("confirmRemove")}
          ready={reason.trim() !== ""}
          onClose={() => setOpen(false)}
          onConfirm={async () => {
            await call(api.POST("/api/v1/moderation/removals", { body: { kind, target_id: id, reason: reason.trim() } }));
            onRemoved();
          }}
        >
          <p>{t(`removeHelp.${kind}`)}</p>
          <TextArea label={t("reason")} hint={t("reasonHint")} value={reason} onChange={setReason} required />
        </ActionDialog>
      )}
    </>
  );
}
