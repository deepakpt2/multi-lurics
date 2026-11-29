import type { Metadata } from "next";
import { notFound, permanentRedirect } from "next/navigation";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { Link } from "@/i18n/navigation";
import { routing } from "@/i18n/routing";
import { breadcrumbLd, decodeSlug, describe, fetchPage, jsonLd, pagePath, pageUrl, safeJson, siteUrl, type PublicPage, type Scope } from "@/lib/seo";
import { languageName } from "@/lib/language-name";
import { itemHref, type FacetKey } from "@/lib/browse";
import { Breadcrumbs } from "../breadcrumbs";
import { Name } from "../localization/localized";
import { ContributeButton } from "./contribute";
import { WaitingLyrics } from "../lyrics/lyrics";
import { SongMemberActions } from "../song/member-actions";
import { SongComments } from "../song/song-comments";
import { SongPicture, type PictureSource } from "../song/song-picture";
import { SongSections, type Section } from "../song/song-sections";
import { SongPassages } from "../library/passages";
import { SongEmpty, SongHero, SongInfo, SongName, type InfoRow } from "../song/song-view";
import { LyricPanes } from "./lyric-panes";
import { RecordTools } from "../moderation/record-tools";
import { parseIds } from "@/lib/lyric-panes";
import { songPath } from "@/lib/song-path";
import { PageStats } from "./page-stats";
import { VideoEmbed } from "./video-embed";

type Params = Promise<{ locale: string; slug: string }>;

/** Resolves the address, sending every non-canonical spelling to the canonical one (permanent). */
async function load(scope: Scope, params: Params, suffix = "") {
  const { locale, slug: raw } = await params;
  const slug = decodeSlug(raw);
  const r = await fetchPage(scope, locale, slug);
  if (r.kind === "missing") notFound();
  // A view of the page (such as its full-screen lyrics) keeps its tail when the address moves.
  if (r.kind === "moved") permanentRedirect(`${pagePath(r.to, scope)}${suffix}`);
  return { locale, page: r.page };
}

export function publicMetadata(scope: Scope) {
  return async function generateMetadata({ params }: { params: Params }): Promise<Metadata> {
    const { locale, slug: raw } = await params;
    const r = await fetchPage(scope, locale, decodeSlug(raw));
    if (r.kind !== "page") return { robots: { index: false, follow: false } };
    const p = r.page;
    const t = await getTranslations({ locale, namespace: "public" });
    const artist = p.credits.find((c) => ["singer", "composer"].includes(c.role))?.artist.label.text;
    const title = t(`title.${scope}`, { name: p.title.text, artist: artist ?? "" }).replace(/\s+/g, " ").trim();
    const description = describe(p) ?? t(`description.${scope}`, { name: p.title.text });
    const url = pageUrl(p.canonical, scope);
    const languages = Object.fromEntries(p.alternates.map((a) => [a.locale, pageUrl(a, scope)]));
    return {
      metadataBase: new URL(siteUrl()),
      title,
      description,
      // One address per page: query strings and slug variants all point here.
      alternates: { canonical: url, languages: { ...languages, "x-default": pageUrl(p.x_default, scope) } },
      openGraph: {
        type: scope === "artist" ? "profile" : "music.song",
        title,
        description,
        url,
        siteName: (await getTranslations({ locale, namespace: "app" }))("name"),
        locale: locale,
        alternateLocale: p.alternates.map((a) => a.locale).filter((l) => l !== locale),
      },
      robots: { index: true, follow: true },
    };
  };
}

/** `plain`: on the song's details, where a name stored as entered needs no label. */
function PageLinkItem({ link, plain }: { link: PublicPage["songs"][number]; plain?: boolean }) {
  const Shown = plain ? SongName : Name;
  return link.page ? (
    <Link href={`/${link.scope}/${link.page.slug}`} locale={link.page.locale as never}>
      <Shown display={link.label} />
    </Link>
  ) : (
    <Shown display={link.label} />
  );
}

/** A song: its details, lyrics, video and comments (tabs on a phone), then what else to look at. */
async function SongBody({ page: p, locale }: { page: PublicPage; locale: string }) {
  const t = await getTranslations("public");
  const tv = await getTranslations("songView");
  const tr = await getTranslations("catalogue");
  const tf = await getTranslations("fields");
  const here = songPath(p.canonical.slug);
  const by = (role: string) => p.credits.filter((c) => c.role === role);
  const verbatim = (text: string) => (
    <span dir="auto" translate="no">
      {text}
    </span>
  );
  // A value of the song leads to the page of that value.
  const pageOf = (facet: FacetKey, name?: string) => p.browse.find((b) => b.facet === facet && (name === undefined || b.name === name));
  const value = (facet: FacetKey, text: React.ReactNode, name?: string) => {
    const found = pageOf(facet, name);
    return found ? (
      <Link key={name ?? facet} href={itemHref(facet, found.slug)} dir="auto">
        {text}
      </Link>
    ) : (
      <span key={name ?? facet} dir="auto">
        {text}
      </span>
    );
  };
  const coded = (facet: "category" | "religion" | "form", code: string, text: string) => (
    <Link key={code} href={itemHref(facet, code)}>
      {text}
    </Link>
  );
  const rows: InfoRow[] = [
    ...(["singer", "lyricist", "composer"] as const).map((role) => ({
      label: tr(`roles.${role}`),
      values: by(role).map((c) => <PageLinkItem key={c.artist.id} link={c.artist} plain />),
    })),
    {
      label: p.category === "film" ? tf("film") : tf("album"),
      values: p.album ? [value("album", <SongName display={p.album.label} />)] : [],
    },
    { label: tf("year"), values: p.year != null ? [value("year", p.year)] : [] },
    { label: tf("category"), values: p.category ? [coded("category", p.category, tr(`songCategories.${p.category as "film"}`))] : [] },
    { label: tf("religion"), values: p.religion ? [coded("religion", p.religion, tr(`religions.${p.religion as "hindu"}`))] : [] },
    { label: tf("deity"), values: p.deity ? [value("deity", verbatim(p.deity))] : [] },
    { label: tf("devotional_form"), values: p.devotional_form ? [coded("form", p.devotional_form, tr(`devotionalForms.${p.devotional_form as "bhajan"}`))] : [] },
    { label: tf("source_work"), values: p.source_work ? [value("source", verbatim(p.source_work))] : [] },
    { label: tf("occasions"), values: p.occasions.map((o) => value("occasion", verbatim(o), o)) },
    { label: tf("raga"), values: p.raga ? [value("raga", verbatim(p.raga))] : [] },
    { label: tf("tags"), values: p.tags.map((tag) => value("tag", verbatim(tag), tag)) },
  ];
  const lead = by("lyricist")[0] ?? by("singer")[0] ?? by("composer")[0];
  const sources: PictureSource[] = [
    { type: "song" as const, id: p.id, name: p.title.text },
    ...(p.album ? [{ type: "album" as const, id: p.album.id, name: p.album.label.text }] : []),
    ...by("singer").map((c) => ({ type: "artist" as const, id: c.artist.id, name: c.artist.label.text })),
  ];
  const others = p.alternates.filter((a) => a.locale !== p.locale);
  const sections: Section[] = [
    {
      key: "info",
      tab: "info",
      node: (
        <SongInfo
          heading={tv("infoTitle")}
          picture={<SongPicture sources={sources} />}
          title={<SongName display={p.title} />}
          names={
            p.original_title && p.original_title !== p.title.text ? (
              <p className="original-title" lang={p.language ?? undefined} dir="auto" translate="no">
                {p.original_title}
              </p>
            ) : undefined
          }
          language={{ label: tv("originalLanguage"), name: p.language ? value("language", languageName(p.language, locale)) : undefined }}
          rows={rows}
          hint={tv("hint")}
        >
          <PageStats kind="song" id={p.id} lyricIds={p.lyrics.map((l) => l.id)} />
          <p className="page-actions">
            <SongMemberActions songId={p.id} slug={p.canonical.slug} />
            <ContributeButton target={{ kind: "song", id: p.id, slug: p.canonical.slug, title: p.title.text }} />
          </p>
        </SongInfo>
      ),
    },
    ...(p.passages.length > 0 ? [{ key: "passages", tab: "info" as const, node: <SongPassages passages={p.passages} /> }] : []),
    p.lyrics.length > 0
      ? {
          key: "lyrics",
          tab: "lyrics",
          node: (
            <section aria-labelledby="lyrics-title">
              <h2 id="lyrics-title">{t("lyrics")}</h2>
              <LyricPanes lyrics={p.lyrics} songPath={here} pageLocale={p.locale} songId={p.id} title={p.title.text} />
              <WaitingLyrics songId={p.id} />
            </section>
          ),
        }
      : {
          key: "lyrics",
          tab: "lyrics",
          phoneOnly: true,
          node: (
            <SongEmpty
              heading={t("lyrics")}
              text={tv("noLyrics")}
              action={
                <Link className="button" href={`${here}/lyrics/new`}>
                  {tv("addLyrics")}
                </Link>
              }
            />
          ),
        },
    p.youtube_id
      ? { key: "video", tab: "video", node: <VideoEmbed id={p.youtube_id} title={p.title.text} /> }
      : {
          key: "video",
          tab: "video",
          phoneOnly: true,
          node: (
            <SongEmpty
              heading={t("video.title")}
              text={tv("noVideo")}
              action={
                <Link className="button" href={`${here}/edit`}>
                  {tv("addVideo")}
                </Link>
              }
            />
          ),
        },
    // On a wide screen each column of lyrics carries its own ratings and comments.
    { key: "comments", tab: "comments", phoneOnly: true, lazy: true, node: <SongComments lyrics={p.lyrics.map(({ id, type, language }) => ({ id, type, language }))} /> },
    {
      key: "more",
      tab: "info",
      node: (
        <>
          {p.related.length > 0 && (
            <section aria-labelledby="related-title">
              <h2 id="related-title">{t("related.title")}</h2>
              <ul className="related-songs">
                {p.related.map((r) => (
                  <li key={r.song.id}>
                    <PageLinkItem link={r.song} />
                    <span className="muted small">
                      {" "}
                      {r.reasons.map((x) => t(`related.reasons.${x as "album"}`)).join(" · ")}
                    </span>
                  </li>
                ))}
              </ul>
            </section>
          )}
          {others.length > 0 && <OtherLanguages scope="song" alternates={others} />}
        </>
      ),
    },
  ];
  const album = p.album ? pageOf("album") : undefined;
  const tc = await getTranslations("breadcrumbs");
  const tb = await getTranslations("browse.facets");
  const crumbs = [
    { label: tc("browse"), href: "/browse" },
    ...(p.album && album
      ? [
          { label: tb("album"), href: "/browse/album" },
          { label: <SongName display={p.album.label} />, href: itemHref("album", album.slug) },
        ]
      : []),
    { label: <SongName display={p.title} /> },
  ];
  return (
    <>
      <Breadcrumbs items={crumbs} />
      <SongHero
        title={<Name display={p.title} />}
        subtitle={[lead && <SongName key="by" display={lead.artist.label} />, p.category && tr(`songCategories.${p.category as "film"}`)]}
      />
      <SongSections sections={sections} />
      <RecordTools kind="song" id={p.id} />
    </>
  );
}

async function OtherLanguages({ scope, alternates }: { scope: Scope; alternates: PublicPage["alternates"] }) {
  const t = await getTranslations("public");
  return (
    <nav aria-label={t("otherLanguages")}>
      <h2>{t("otherLanguages")}</h2>
      <ul className="entity-list">
        {alternates.map((a) => (
          <li key={a.locale}>
            <Link href={`/${scope}/${a.slug}`} locale={a.locale as never} lang={a.locale} hrefLang={a.locale}>
              {t(`localeNames.${a.locale as "en"}`)}
            </Link>
          </li>
        ))}
      </ul>
    </nav>
  );
}

async function ArtistBody({ page: p }: { page: PublicPage }) {
  const t = await getTranslations("public");
  const tr = await getTranslations("catalogue");
  const others = p.alternates.filter((a) => a.locale !== p.locale);
  const tc = await getTranslations("breadcrumbs");
  const tb = await getTranslations("browse.facets");
  return (
    <>
      <Breadcrumbs items={[{ label: tc("browse"), href: "/browse" }, { label: tb("artist"), href: "/browse/artist" }, { label: <SongName display={p.title} /> }]} />
      <SongHero title={<SongName display={p.title} />} subtitle={[p.year, p.detail]} />
      <PageStats kind="artist" id={p.id} lyricIds={[]} />
      <p className="page-actions">
        <ContributeButton target={{ kind: "artist", id: p.id }} />
      </p>
      {p.credits.length > 0 && (
        <>
          <h2>{t("credits")}</h2>
          <ul className="entity-list">
            {p.credits.map((c) => (
              <li key={`${c.artist.id}-${c.role}`}>
                <PageLinkItem link={c.artist} /> <span className="muted small">{tr(`roles.${c.role as "singer"}`)}</span>
              </li>
            ))}
          </ul>
        </>
      )}
      {p.songs.length > 0 && (
        <>
          <h2>{t("songs")}</h2>
          <ul className="entity-list">
            {p.songs.map((s) => (
              <li key={s.id}>
                <PageLinkItem link={s} />
              </li>
            ))}
          </ul>
        </>
      )}
      {others.length > 0 && <OtherLanguages scope="artist" alternates={others} />}
      <RecordTools kind="artist" id={p.id} />
    </>
  );
}

export function publicPage(scope: Scope) {
  return async function Page({ params }: { params: Params }) {
    const { locale, page: p } = await load(scope, params);
    setRequestLocale(locale);
    const tc = await getTranslations("breadcrumbs");
    const tb = await getTranslations("browse.facets");
    const album = scope === "song" ? p.browse.find((b) => b.facet === "album") : undefined;
    // The same trail the page shows, for search engines.
    const trail: [string, string][] = [
      [tc("home"), ""],
      [tc("browse"), "/browse"],
      ...(p.album && album
        ? ([
            [tb("album"), "/browse/album"],
            [p.album.label.text, itemHref("album", album.slug)],
          ] as [string, string][])
        : []),
      ...(scope === "artist" ? ([[tb("artist"), "/browse/artist"]] as [string, string][]) : []),
      [p.title.text, pagePath(p.canonical, scope).slice(p.canonical.locale.length + 1)],
    ];
    return (
      <article className="song-page">
        <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: safeJson(jsonLd(p)) }} />
        <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: safeJson(breadcrumbLd(p.canonical.locale, trail)) }} />
        {scope === "song" ? <SongBody page={p} locale={locale} /> : <ArtistBody page={p} />}
      </article>
    );
  };
}

/**
 * A song's lyrics on a page of their own: wide, with the same columns, reading mode and "+" as the song
 * page. `?l=id,id` names the columns that are open, so a full-screen view can be shared as it stands.
 */
export function publicLyricsPage(scope: "song") {
  return async function Page({ params, searchParams }: { params: Params; searchParams: Promise<Record<string, string | string[] | undefined>> }) {
    const sp = await searchParams;
    const l = parseIds(sp.l).join(",");
    const { locale, page: p } = await load(scope, params, `/lyrics${l ? `?l=${encodeURIComponent(l)}` : ""}`);
    setRequestLocale(locale);
    const t = await getTranslations("public");
    if (p.lyrics.length === 0) notFound();
    const here = songPath(p.canonical.slug);
    return (
      <article className="full-lyrics">
        <p>
          <Link href={here} locale={p.locale as never}>
            {t("panes.backToSong")}
          </Link>
        </p>
        <h1>
          <Name display={p.title} />
        </h1>
        <LyricPanes
          lyrics={p.lyrics}
          songPath={here}
          pageLocale={p.locale}
          songId={p.id}
          title={p.title.text}
          initial={parseIds(sp.l)}
          fullScreen
        />
      </article>
    );
  };
}

export function publicLyricsMetadata(scope: "song") {
  return async function generateMetadata({ params }: { params: Params }): Promise<Metadata> {
    const { locale, slug: raw } = await params;
    const r = await fetchPage(scope, locale, decodeSlug(raw));
    const t = await getTranslations({ locale, namespace: "public.panes" });
    if (r.kind !== "page") return { robots: { index: false, follow: false } };
    return {
      title: t("pageTitle", { name: r.page.title.text }),
      // The song's own page is the one to index; this is a view of it.
      alternates: { canonical: pageUrl(r.page.canonical, scope) },
      robots: { index: false, follow: true },
    };
  };
}

export const supportedLocales = routing.locales;
