"use client";

import { useLocale, useTranslations } from "next-intl";
import { useId, useState } from "react";
import { api, call } from "@/api/client";
import { languageName } from "@/lib/language-name";
import { Loaded, useLoad } from "../catalogue/common";
import { CommunitySection } from "../community/community";

type Version = { id: string; type: string; language: string };

/** Ratings, reactions and comments, which belong to one set of lyrics each: choose which. */
export function SongComments({ lyrics }: { lyrics: Version[] }) {
  const t = useTranslations("songView");
  const tl = useTranslations("lyrics");
  const locale = useLocale();
  const id = useId();
  const [chosen, setChosen] = useState(lyrics[0]?.id);
  return (
    <section className="song-feedback" aria-labelledby={`${id}-h`}>
      <h2 id={`${id}-h`}>{t("feedbackTitle")}</h2>
      {!chosen ? (
        <p className="muted">{t("noFeedback")}</p>
      ) : (
        <>
          {lyrics.length > 1 && (
            <div className="field">
              <label htmlFor={`${id}-v`}>{t("version")}</label>
              <select id={`${id}-v`} value={chosen} onChange={(e) => setChosen(e.target.value)}>
                {lyrics.map((l) => (
                  <option key={l.id} value={l.id}>
                    {tl(`types.${l.type as "original"}`)}
                    {tl("separator")}
                    {languageName(l.language, locale)}
                  </option>
                ))}
              </select>
            </div>
          )}
          <CommunitySection key={chosen} contributionId={chosen} />
        </>
      )}
    </section>
  );
}

/** The same for the in-app page, which first has to ask which lyrics are published. */
export function PublishedComments({ songId }: { songId: string }) {
  const load = useLoad(songId, () => call(api.GET("/api/v1/songs/{id}/contributions", { params: { path: { id: songId }, query: { limit: 100 } } })));
  return <Loaded load={load}>{(page) => <SongComments lyrics={page.items.filter((c) => c.status === "published")} />}</Loaded>;
}
