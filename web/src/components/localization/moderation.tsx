"use client";

import { useState } from "react";
import { useTranslations } from "next-intl";
import { api, call } from "@/api/client";
import type { components } from "@/api/schema";
import { Link } from "@/i18n/navigation";
import { usePaged } from "../catalogue/common";
import { useBulk } from "../moderation/bulk";
import { EmptyState, ErrorState, LoadingState, ProblemAlert } from "../states";
import { useSubmit } from "../form";

type Loc = components["schemas"]["Localization"];

const PATHS: Record<string, string> = {
  song: "songs",
  artist: "artists",
  album: "albums",
};

function QueueItem({ item, onDone, check }: { item: Loc; onDone: (id: string) => void; check: React.ReactNode }) {
  const t = useTranslations("localization");
  const decide = useSubmit(async (verb: "verify" | "reject") => {
    const path = { id: item.id };
    const body = { expected_parent_revision_id: item.current_revision_id };
    await call(
      verb === "verify"
        ? api.POST("/api/v1/localizations/{id}/verify", { params: { path }, body })
        : api.POST("/api/v1/localizations/{id}/reject", { params: { path }, body }),
    );
    onDone(item.id);
  });
  const section = PATHS[item.entity_type];
  const tag = item.script ? `${item.language}-${item.script}` : item.language;
  const meta = [t(`entityTypes.${item.entity_type}`), tag, t(`provenance.${item.provenance}`)];
  if (item.source) meta.push(t("sourceLabel", { source: item.source }));
  return (
    <li className="queue-item">
      {check}
      <p>
        <span lang={item.language} dir={item.dir} translate="no">
          {item.name}
        </span>
      </p>
      <p className="muted small">{meta.join(t("separator"))}</p>
      {section && (
        <p>
          <Link href={`/${section}/${item.entity_id}`}>{t("openEntity")}</Link>
        </p>
      )}
      {decide.error !== undefined && <ProblemAlert error={decide.error} onReload={() => onDone(item.id)} />}
      <p className="actions">
        <button className="button primary" type="button" disabled={decide.submitting} onClick={() => decide.submit("verify")}>
          {t("approve")}
        </button>
        <button className="button" type="button" disabled={decide.submitting} onClick={() => decide.submit("reject")}>
          {t("reject")}
        </button>
      </p>
    </li>
  );
}

/** Pending metadata awaiting a moderator. A stale decision shows the conflict and reloads the queue. */
export function ModerationQueue() {
  const t = useTranslations("localization");
  const tb = useTranslations("bulk");
  const list = usePaged<Loc>("pending", (cursor) => call(api.GET("/api/v1/moderation/localizations", { params: { query: { cursor } } })));
  const [done, setDone] = useState<Set<string>>(new Set());
  const items = list.items.filter((i) => !done.has(i.id));
  const bulk = useBulk<Loc>({
    items,
    idOf: (i) => i.id,
    nameOf: (i) => i.name,
    actions: [{ key: "approve", label: tb("approve"), run: (i) => call(api.POST("/api/v1/localizations/{id}/verify", { params: { path: { id: i.id } }, body: { expected_parent_revision_id: i.current_revision_id } })) }],
    onFinished: () => {
      setDone(new Set());
      list.retry();
    },
  });
  let queue;
  if (list.status === "loading") queue = <LoadingState />;
  else if (list.status === "error" && list.items.length === 0) queue = <ErrorState error={list.error} onRetry={list.retry} />;
  else if (items.length === 0 && !list.hasMore) queue = <EmptyState title={t("queueEmpty")} />;
  else
    queue = (
      <>
        <ul className="queue">
          {items.map((i) => (
            <QueueItem key={i.id} item={i} check={bulk.check(i)} onDone={(id) => setDone((d) => new Set(d).add(id))} />
          ))}
        </ul>
        {list.hasMore && (
          <button className="button" type="button" onClick={list.loadMore}>
            {t("loadMore")}
          </button>
        )}
      </>
    );
  return (
    <>
      {bulk.bar}
      {queue}
    </>
  );
}

type Alias = components["schemas"]["Alias"];

function AliasItem({ item, onDone, check }: { item: Alias; onDone: (id: string) => void; check: React.ReactNode }) {
  const t = useTranslations("localization");
  const decide = useSubmit(async (verb: "verify" | "reject") => {
    const params = { params: { path: { id: item.id } } };
    await call(verb === "verify" ? api.POST("/api/v1/aliases/{id}/verify", params) : api.POST("/api/v1/aliases/{id}/reject", params));
    onDone(item.id);
  });
  const section = PATHS[item.entity_type];
  return (
    <li className="queue-item" data-testid="alias">
      {check}
      <p>
        <span lang={item.language ?? undefined} dir={item.dir} translate="no">
          {item.alias}
        </span>
      </p>
      <p className="muted small">
        {[t(`entityTypes.${item.entity_type as "song"}`), item.entity_label, t("sourceLabel", { source: item.source })].filter(Boolean).join(t("separator"))}
      </p>
      {section && (
        <p>
          <Link href={`/${section}/${item.entity_id}`}>{t("openEntity")}</Link>
        </p>
      )}
      {decide.error !== undefined && <ProblemAlert error={decide.error} onReload={() => onDone(item.id)} />}
      <p className="actions">
        <button className="button primary" type="button" disabled={decide.submitting} onClick={() => decide.submit("verify")}>
          {t("approve")}
        </button>
        <button className="button" type="button" disabled={decide.submitting} onClick={() => decide.submit("reject")}>
          {t("reject")}
        </button>
      </p>
    </li>
  );
}

/** Alternative names awaiting a moderator. */
export function AliasQueue() {
  const t = useTranslations("localization");
  const tb = useTranslations("bulk");
  const list = usePaged<Alias>("pending-aliases", (cursor) => call(api.GET("/api/v1/moderation/aliases", { params: { query: { cursor } } })));
  const [done, setDone] = useState<Set<string>>(new Set());
  const items = list.items.filter((i) => !done.has(i.id));
  const bulk = useBulk<Alias>({
    items,
    idOf: (i) => i.id,
    nameOf: (i) => i.alias,
    actions: [{ key: "approve", label: tb("approve"), run: (i) => call(api.POST("/api/v1/aliases/{id}/verify", { params: { path: { id: i.id } } })) }],
    onFinished: () => {
      setDone(new Set());
      list.retry();
    },
  });
  let queue;
  if (list.status === "loading") queue = <LoadingState />;
  else if (list.status === "error" && list.items.length === 0) queue = <ErrorState error={list.error} onRetry={list.retry} />;
  else if (items.length === 0 && !list.hasMore) queue = <EmptyState title={t("aliasQueueEmpty")} />;
  else
    queue = (
      <>
        <ul className="queue">
          {items.map((i) => (
            <AliasItem key={i.id} item={i} check={bulk.check(i)} onDone={(id) => setDone((d) => new Set(d).add(id))} />
          ))}
        </ul>
        {list.hasMore && (
          <button className="button" type="button" onClick={list.loadMore}>
            {t("loadMore")}
          </button>
        )}
      </>
    );
  return (
    <>
      {bulk.bar}
      {queue}
    </>
  );
}
