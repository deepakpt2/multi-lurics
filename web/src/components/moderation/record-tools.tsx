"use client";

import { useState } from "react";
import { useTranslations } from "next-intl";
import { Combine } from "lucide-react";
import { api, call } from "@/api/client";
import { useRouter } from "@/i18n/navigation";
import { Picker, type PickOption } from "../catalogue/common";
import { ActionDialog } from "../dialog";
import { useSession } from "../session";
import { RemoveButton } from "./remove-button";

export type RecordKind = "song" | "artist" | "album";

const query = (prefix: string) => ({ params: { query: { prefix, limit: 20 } } });

async function search(kind: RecordKind, prefix: string): Promise<PickOption[]> {
  if (kind === "song") {
    const page = await call(api.GET("/api/v1/songs", query(prefix)));
    return page.items.map((s) => ({ id: s.id, label: s.title, note: [s.album_title, s.year].filter(Boolean).join(" ") }));
  }
  if (kind === "artist") {
    const page = await call(api.GET("/api/v1/artists", query(prefix)));
    return page.items.map((a) => ({ id: a.id, label: a.name, note: a.disambiguation ?? undefined }));
  }
  const page = await call(api.GET("/api/v1/albums", query(prefix)));
  return page.items.map((a) => ({ id: a.id, label: a.title, note: a.release_year ? String(a.release_year) : undefined }));
}

async function versionOf(kind: RecordKind, id: string): Promise<number> {
  const params = { params: { path: { id } } };
  if (kind === "song") return (await call(api.GET("/api/v1/songs/{id}", params))).version;
  if (kind === "artist") return (await call(api.GET("/api/v1/artists/{id}", params))).version;
  return (await call(api.GET("/api/v1/albums/{id}", params))).version;
}

function MergeDialog({ kind, id, version, onClose, onMerged }: { kind: RecordKind; id: string; version?: number; onClose: () => void; onMerged: (into: string) => void }) {
  const t = useTranslations("moderation");
  const [target, setTarget] = useState<PickOption>();
  return (
    <ActionDialog
      title={t(`mergeAction.${kind}`)}
      confirmLabel={t("confirmMerge")}
      ready={target !== undefined}
      onClose={onClose}
      onConfirm={async () => {
        if (!target) return;
        const [from, into] = await Promise.all([version ?? versionOf(kind, id), versionOf(kind, target.id)]);
        const versions = { from_id: id, into_id: target.id, expected_from_version: from, expected_into_version: into };
        if (kind === "song") await call(api.POST("/api/v1/moderation/song-merges", { body: versions }));
        else await call(api.POST("/api/v1/entities/merges", { body: { entity_type: kind, ...versions } }));
        onMerged(target.id);
      }}
    >
      <p>{t(`mergeHelp.${kind}`)}</p>
      <Picker label={t("keep")} search={async (q) => (await search(kind, q)).filter((o) => o.id !== id)} onPick={setTarget} />
      {target && (
        <p role="status">
          {t("keeping")}{" "}
          <strong dir="auto" translate="no">
            {target.label}
          </strong>
        </p>
      )}
    </ActionDialog>
  );
}

/** Remove a song, artist or album (moderators), or merge a duplicate into the one that stays (administrators). */
export function RecordTools({ kind, id, version }: { kind: RecordKind; id: string; version?: number }) {
  const t = useTranslations("moderation");
  const router = useRouter();
  const { isModerator, isAdmin } = useSession();
  const [merging, setMerging] = useState(false);
  if (!isModerator) return null;
  return (
    <section className="moderator-tools" aria-label={t("tools")}>
      <h2>{t("tools")}</h2>
      <div className="actions">
        <RemoveButton kind={kind} id={id} onRemoved={() => router.push("/moderation/removed")} />
        {isAdmin && (
          <button type="button" className="button" onClick={() => setMerging(true)}>
            <Combine size={14} aria-hidden="true" />
            {t(`mergeAction.${kind}`)}
          </button>
        )}
      </div>
      {merging && <MergeDialog kind={kind} id={id} version={version} onClose={() => setMerging(false)} onMerged={(into) => router.push(`/${kind}s/${into}`)} />}
    </section>
  );
}
