"use client";

import { useId, useState } from "react";
import { useFormatter, useTranslations } from "next-intl";
import { api, call } from "@/api/client";
import { Loaded, useLoad } from "../catalogue/common";
import { EmptyState } from "../states";

const RANGES = [7, 30, 90] as const;

/** Daily search totals. No query text, account or address is recorded. */
export function SearchStats() {
  const t = useTranslations("searchStats");
  const format = useFormatter();
  const id = useId();
  const [days, setDays] = useState<(typeof RANGES)[number]>(7);
  const load = useLoad(`metrics:${days}`, async () => (await call(api.GET("/api/v1/admin/search/metrics", { params: { query: { days } } }))).items);
  const percent = (n: number) => format.number(n, { style: "percent", maximumFractionDigits: 1 });
  return (
    <section>
      <p className="lead">{t("intro")}</p>
      <div className="filters">
        <div className="field">
          <label htmlFor={id}>{t("range")}</label>
          <select id={id} value={days} onChange={(e) => setDays(Number(e.target.value) as (typeof RANGES)[number])}>
            {RANGES.map((n) => (
              <option key={n} value={n}>
                {t("days", { count: n })}
              </option>
            ))}
          </select>
        </div>
      </div>
      <Loaded load={load}>
        {(items) =>
          items.length === 0 ? (
            <EmptyState title={t("none")} />
          ) : (
            <div className="table-scroll">
              <table className="data">
                <thead>
                  <tr>
                    {(["day", "endpoint", "requests", "empty", "latency", "accepted"] as const).map((h) => (
                      <th key={h} scope="col">
                        {t(h)}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {items.map((m) => (
                    <tr key={`${m.day}-${m.endpoint}`}>
                      <td>{format.dateTime(new Date(`${m.day}T00:00:00Z`), { dateStyle: "medium" })}</td>
                      <td>{t(`endpoints.${m.endpoint as "search"}`)}</td>
                      <td>{format.number(m.requests)}</td>
                      <td>{percent(m.empty_rate)}</td>
                      <td>{t("ms", { value: Math.round(m.avg_latency_ms) })}</td>
                      <td>{m.endpoint === "suggest" ? percent(m.acceptance_rate) : t("notApplicable")}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )
        }
      </Loaded>
    </section>
  );
}
