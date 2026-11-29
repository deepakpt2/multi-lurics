"use client";

import { useEffect, useState } from "react";
import { useLocale, useTranslations } from "next-intl";
import { api, call } from "@/api/client";
import { Link, useRouter } from "@/i18n/navigation";
import { DEVOTIONAL_FORMS, RELIGIONS, SONG_TYPES, parsePrefill, type SongType } from "@/lib/contribute";
import { songPath } from "@/lib/song-path";
import { SongForm } from "../contribute/song-form";
import { Name, languageName } from "../localization/localized";
import { NamesLink } from "../localization/names";
import { LyricsSection, WaitingLyrics } from "../lyrics/lyrics";
import { ContributeButton } from "../public/contribute";
import { VideoEmbed } from "../public/video-embed";
import { useSession } from "../session";
import { PublishedComments } from "../song/song-comments";
import { SongPicture, type PictureSource } from "../song/song-picture";
import { SongSections } from "../song/song-sections";
import { SongEmpty, SongHero, SongInfo, SongName, type InfoRow } from "../song/song-view";
import { ListShell, Loaded, Verbatim, str, useLoad, usePaged, type S } from "./common";
import { RecordTools } from "../moderation/record-tools";

type Query = Record<string, string>;
type Filter = { prefix: string; artist_id: string; album_id: string; language: string; category: string; raga: string; deity: string; tag: string };

export function SongList({ query }: { query: Query }) {
  const t = useTranslations();
  const [filter, setFilter] = useState<Filter>({
    prefix: query.prefix ?? "",
    artist_id: query.artist_id ?? "",
    album_id: query.album_id ?? "",
    language: query.language ?? "",
    category: query.category ?? "",
    raga: query.raga ?? "",
    deity: query.deity ?? "",
    tag: query.tag ?? "",
  });
  const list = usePaged<S["Song"]>(JSON.stringify(filter), (cursor) =>
    call(api.GET("/api/v1/songs", { params: { query: { cursor, ...Object.fromEntries(Object.entries(filter).filter(([, v]) => v !== "")) } } })),
  );
  return (
    <>
      <form
        className="filters"
        aria-label={t("catalogue.songFilters")}
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          const fd = new FormData(e.currentTarget);
          setFilter((f) => ({ ...f, category: str(fd, "category"), raga: str(fd, "raga").trim(), deity: str(fd, "deity").trim(), tag: str(fd, "tag").trim() }));
        }}
      >
        <div className="field">
          <label htmlFor="f-category">{t("fields.category")}</label>
          <select id="f-category" name="category" defaultValue={filter.category}>
            <option value="">{t("catalogue.anyType")}</option>
            {SONG_TYPES.map((c) => (
              <option key={c} value={c}>
                {t(`catalogue.songCategories.${c}`)}
              </option>
            ))}
          </select>
        </div>
        {(["raga", "deity", "tag"] as const).map((k) => (
          <div className="field" key={k}>
            <label htmlFor={`f-${k}`}>{t(`fields.${k === "tag" ? "tags" : k}`)}</label>
            <input id={`f-${k}`} name={k} dir="auto" defaultValue={filter[k]} />
          </div>
        ))}
        <button type="submit" className="button">
          {t("catalogue.applyFilters")}
        </button>
      </form>
      <ListShell
        kind="songs"
        list={list}
        prefix={filter.prefix}
        newHref="/contribute"
        onFilter={(fd) => setFilter((f) => ({ ...f, prefix: str(fd, "prefix") }))}
        renderItem={(s) => (
          <>
            <Link href={songPath(s.slug)}>
              <Name display={s.display} />
            </Link>
            <span className="muted small">
              {" "}
              {t(`catalogue.songCategories.${s.category}`)}
              {s.year != null && ` · ${s.year}`}
            </span>
          </>
        )}
      />
    </>
  );
}

/** By id or by address: the server takes either. */
const loadSong = (key: string) => call(api.GET("/api/v1/songs/{id}", { params: { path: { id: key } } }));

/** Every detail the song form holds. */
function SongInformation({ song }: { song: S["SongDetail"] }) {
  const t = useTranslations("catalogue");
  const tf = useTranslations("fields");
  const tv = useTranslations("songView");
  const locale = useLocale();
  const religion = RELIGIONS.find((r) => r === song.religion);
  const form = DEVOTIONAL_FORMS.find((f) => f === song.devotional_form);
  const by = (role: string) => song.credits.filter((c) => c.role === role);
  const explore = (href: string, text: string) => (
    <Link href={href}>
      <Verbatim>{text}</Verbatim>
    </Link>
  );
  const rows: InfoRow[] = [
    ...(["singer", "lyricist", "composer"] as const).map((role) => ({
      label: t(`roles.${role}`),
      values: by(role).map((c) => (
        <Link key={c.artist_id} href={`/artists/${c.artist_id}`}>
          <SongName display={c.artist_display} />
        </Link>
      )),
    })),
    {
      label: song.category === "film" ? tf("film") : tf("album"),
      values: song.album
        ? [
            <Link key="album" href={`/albums/${song.album.id}`}>
              <SongName display={song.album.display} />
            </Link>,
          ]
        : [],
    },
    { label: tf("year"), values: song.year != null ? [song.year] : [] },
    { label: tf("category"), values: [explore(`/songs?category=${song.category}`, t(`songCategories.${song.category as SongType}`))] },
    { label: tf("religion"), values: religion ? [t(`religions.${religion}`)] : [] },
    { label: tf("deity"), values: song.deity ? [explore(`/songs?deity=${encodeURIComponent(song.deity)}`, song.deity)] : [] },
    { label: tf("devotional_form"), values: form ? [t(`devotionalForms.${form}`)] : [] },
    { label: tf("source_work"), values: song.source_work ? [<Verbatim key="s">{song.source_work}</Verbatim>] : [] },
    { label: tf("occasions"), values: song.occasions.map((o) => <Verbatim key={o}>{o}</Verbatim>) },
    { label: tf("raga"), values: song.raga ? [explore(`/songs?raga=${encodeURIComponent(song.raga)}`, song.raga)] : [] },
    { label: tf("tags"), values: song.tags.map((tag) => <span key={tag}>{explore(`/songs?tag=${encodeURIComponent(tag)}`, tag)}</span>) },
  ];
  const sources: PictureSource[] = [
    { type: "song" as const, id: song.id, name: song.display.text },
    ...(song.album ? [{ type: "album" as const, id: song.album.id, name: song.album.display.text }] : []),
    ...by("singer").map((c) => ({ type: "artist" as const, id: c.artist_id, name: c.artist_display.text })),
  ];
  return (
    <SongInfo
      heading={tv("infoTitle")}
      picture={<SongPicture sources={sources} />}
      title={<SongName display={song.display} />}
      names={
        <>
          {song.display.text !== song.title && (
            <p className="original-title" dir="ltr" lang="en" translate="no">
              {song.title}
            </p>
          )}
          {song.original_title && song.original_title !== song.display.text && (
            <p className="original-title" lang={song.language} dir="auto" translate="no">
              {song.original_title}
            </p>
          )}
        </>
      }
      language={{ label: tv("originalLanguage"), name: languageName(song.language, locale) }}
      rows={rows}
      hint={tv("hint")}
    >
      <p className="page-actions">
        <Link className="button" href={`${songPath(song.slug)}/edit`}>
          {t("edit")}
        </Link>
        <NamesLink entityType="song" entityId={song.id} />
        <ContributeButton target={{ kind: "song", id: song.id, slug: song.slug, title: song.title }} />
      </p>
    </SongInfo>
  );
}

/** Moves an id on to the song's address. */
export function SongById({ id }: { id: string }) {
  const router = useRouter();
  const load = useLoad(id, () => loadSong(id));
  const slug = load.state.status === "ready" ? load.state.data.slug : undefined;
  useEffect(() => {
    if (slug) router.replace(songPath(slug));
  }, [slug, router]);
  return <Loaded load={load}>{(song) => <Link href={songPath(song.slug)}>{song.title}</Link>}</Loaded>;
}

/** The song as signed-in people work on it, at its address, before it has a public page. */
export function SongDetail({ songKey }: { songKey: string }) {
  const t = useTranslations("catalogue");
  const tv = useTranslations("songView");
  const tp = useTranslations("public.video");
  const load = useLoad(songKey, () => loadSong(songKey));
  const router = useRouter();
  // An earlier name's address moves on to the current one.
  const slug = load.state.status === "ready" ? load.state.data.slug : undefined;
  useEffect(() => {
    if (slug && slug !== songKey) router.replace(songPath(slug));
  }, [slug, songKey, router]);
  return (
    <Loaded load={load}>
      {(song) => {
        const lead = ["lyricist", "singer", "composer"].map((role) => song.credits.find((c) => c.role === role)).find(Boolean);
        return (
          <article className="song-page">
            <SongHero
              title={<Name display={song.display} />}
              subtitle={[lead && <SongName key="by" display={lead.artist_display} />, t(`songCategories.${song.category as SongType}`)]}
            />
            <SongSections
              sections={[
                { key: "info", tab: "info", node: <SongInformation song={song} /> },
                {
                  key: "lyrics",
                  tab: "lyrics",
                  node: (
                    <>
                      <LyricsSection songId={song.id} slug={song.slug} />
                      <WaitingLyrics songId={song.id} />
                    </>
                  ),
                },
                song.youtube_id
                  ? { key: "video", tab: "video", node: <VideoEmbed id={song.youtube_id} title={song.title} /> }
                  : {
                      key: "video",
                      tab: "video",
                      phoneOnly: true,
                      node: (
                        <SongEmpty
                          heading={tp("title")}
                          text={tv("noVideo")}
                          action={
                            <Link className="button" href={`${songPath(song.slug)}/edit`}>
                              {tv("addVideo")}
                            </Link>
                          }
                        />
                      ),
                    },
                { key: "comments", tab: "comments", phoneOnly: true, lazy: true, node: <PublishedComments songId={song.id} /> },
              ]}
            />
            <RecordTools kind="song" id={song.id} version={song.version} />
          </article>
        );
      }}
    </Loaded>
  );
}

/** A new song, for the catalogue's own "new" view (the contribution page uses the same form). */
export function SongNew({ query }: { query: Query }) {
  return <SongForm prefill={parsePrefill(query)} />;
}

function SongEditor({ songKey }: { songKey: string }) {
  const load = useLoad(songKey, async () => {
    const song = await loadSong(songKey);
    const lyrics = await call(api.GET("/api/v1/songs/{id}/lyrics", { params: { path: { id: song.id } } }));
    return { song, lyrics: lyrics.items };
  });
  return (
    <Loaded load={load}>
      {(saved) => <SongForm key={[saved.song.version, ...saved.lyrics.map((l) => l.revision_id)].join()} saved={saved} onReload={load.reload} />}
    </Loaded>
  );
}

/** The edit page: the same form, filled in. Signed out, the form asks to sign in. */
export function SongEdit({ songKey }: { songKey: string }) {
  const { user } = useSession();
  if (user === undefined) return null;
  return user === null ? <SongForm /> : <SongEditor songKey={songKey} />;
}
