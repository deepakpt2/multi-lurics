"use client";

import { useId, useState } from "react";
import { useSearchParams } from "next/navigation";
import { useFormatter, useTranslations } from "next-intl";
import { api, call } from "@/api/client";
import type { components } from "@/api/schema";
import { Link } from "@/i18n/navigation";
import { usePaged } from "../catalogue/common";
import { EmptyState, LoadingState, ProblemAlert } from "../states";

type Event = components["schemas"]["AuditEvent"];

const AREAS = ["", "admin.", "contribution.", "comment.", "song.", "artist.", "album.", "report.", "appeal.", "legal.", "settings.", "moderation.denied", "auth.", "user."] as const;

const LINKS: Record<string, string> = { user: "/admin/users", contribution: "/contributions", song: "/songs", artist: "/artists", album: "/albums" };

/** What was done, by whom, newest first. Entries cannot be changed or deleted. */
export function AuditLog() {
  const t = useTranslations("audit");
  const format = useFormatter();
  const id = useId();
  const actorParam = useSearchParams().get("actor") ?? "";
  const [actor, setActor] = useState(actorParam);
  const [area, setArea] = useState<string>("");
  const list = usePaged<Event>(`audit:${actor}:${area}`, (cursor) =>
    call(api.GET("/api/v1/admin/audit-events", { params: { query: { actor_id: actor || undefined, action: area || undefined, cursor, limit: 50 } } })),
  );
  return (
    <section>
      <p className="lead">{t("intro")}</p>
      <div className="filters">
        <div className="field">
          <label htmlFor={`${id}-a`}>{t("area")}</label>
          <select id={`${id}-a`} value={area} onChange={(e) => setArea(e.target.value)}>
            {AREAS.map((a) => (
              <option key={a} value={a}>
                {a === "" ? t("allAreas") : t(`areas.${a.split(".")[0] as "admin"}`)}
              </option>
            ))}
          </select>
        </div>
        {actor && (
          <button type="button" className="button" onClick={() => setActor("")}>
            {t("everyone")}
          </button>
        )}
      </div>
      {list.status === "loading" ? (
        <LoadingState />
      ) : list.status === "error" && list.items.length === 0 ? (
        <ProblemAlert error={list.error} onReload={list.retry} />
      ) : list.items.length === 0 ? (
        <EmptyState title={t("none")} />
      ) : (
        <div className="table-scroll">
          <table className="data stack">
            <thead>
              <tr>
                <th scope="col">{t("when")}</th>
                <th scope="col">{t("who")}</th>
                <th scope="col">{t("action")}</th>
                <th scope="col">{t("target")}</th>
              </tr>
            </thead>
            <tbody>
              {list.items.map((e) => (
                <tr key={e.id}>
                  <td>{format.dateTime(new Date(e.occurred_at), { dateStyle: "short", timeStyle: "medium" })}</td>
                  <td>
                    {e.actor_id ? (
                      <button type="button" className="link-button" onClick={() => setActor(e.actor_id!)}>
                        <bdi translate="no">{e.actor_name ?? e.actor_id.slice(0, 8)}</bdi>
                      </button>
                    ) : (
                      t("system")
                    )}
                  </td>
                  <td dir="ltr">{e.action}</td>
                  <td dir="ltr">
                    {e.target_id && LINKS[e.target_type] ? (
                      <Link href={`${LINKS[e.target_type]}/${e.target_id}`}>
                        {e.target_type} {e.target_id.slice(0, 8)}
                      </Link>
                    ) : (
                      `${e.target_type} ${e.target_id?.slice(0, 8) ?? ""}`
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {list.hasMore && (
        <button type="button" className="button" onClick={list.loadMore} disabled={list.status === "more"}>
          {t("more")}
        </button>
      )}
    </section>
  );
}
