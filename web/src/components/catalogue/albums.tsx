"use client";

import { useState } from "react";
import { useTranslations } from "next-intl";
import { api, call } from "@/api/client";
import { songPath } from "@/lib/song-path";
import { Link, useRouter } from "@/i18n/navigation";
import { Name } from "../localization/localized";
import { NamesLink } from "../localization/names";
import { Field, SelectField, formValues, useSubmit } from "../form";
import { ProblemAlert } from "../states";
import { ALBUM_KINDS, FormActions, KindFilter, ListShell, Loaded, int, str, useLoad, usePaged, type S } from "./common";
import { RecordTools } from "../moderation/record-tools";

type Query = Record<string, string>;

export function AlbumList({ query }: { query: Query }) {
  const t = useTranslations("catalogue");
  const [filter, setFilter] = useState({ prefix: query.prefix ?? "", kind: query.kind ?? "", artist_id: query.artist_id ?? "" });
  const list = usePaged<S["Album"]>(JSON.stringify(filter), (cursor) =>
    call(
      api.GET("/api/v1/albums", {
        params: {
          query: {
            cursor,
            prefix: filter.prefix || undefined,
            kind: (filter.kind || undefined) as S["AlbumKind"] | undefined,
            artist_id: filter.artist_id || undefined,
          },
        },
      }),
    ),
  );
  return (
    <ListShell
      kind="albums"
      list={list}
      prefix={filter.prefix}
      onFilter={(fd) => setFilter((f) => ({ ...f, prefix: str(fd, "prefix"), kind: str(fd, "kind") }))}
      renderItem={(a) => (
        <>
          <Link href={`/albums/${a.id}`}>
            <Name display={a.display} />
          </Link>
          <span className="muted small">
            {" "}
            {t(`albumKinds.${a.kind}`)}
            {a.release_year != null && ` · ${a.release_year}`}
          </span>
        </>
      )}
    >
      <KindFilter value={filter.kind} options={ALBUM_KINDS} labels="catalogue.albumKinds" />
    </ListShell>
  );
}

const loadAlbum = (id: string) => call(api.GET("/api/v1/albums/{id}", { params: { path: { id } } }));

export function AlbumDetail({ id }: { id: string }) {
  const t = useTranslations("catalogue");
  const tf = useTranslations("fields");
  const load = useLoad(id, () => loadAlbum(id));
  return (
    <Loaded load={load}>
      {(a) => (
        <article>
          <h1>
            <Name display={a.display} />
          </h1>
          <dl className="details">
            <dt>{tf("kind")}</dt>
            <dd>{t(`albumKinds.${a.kind}`)}</dd>
            {a.release_year != null && (
              <>
                <dt>{tf("release_year")}</dt>
                <dd>{a.release_year}</dd>
              </>
            )}
          </dl>
          <p className="actions">
            <Link className="button" href={`/albums/${id}/edit`}>
              {t("edit")}
            </Link>
            <NamesLink entityType="album" entityId={id} />
          </p>
          <h2>{t("albumSongs")}</h2>
          {a.songs.length === 0 ? (
            <p className="muted">{t("noSongs")}</p>
          ) : (
            <ul className="entity-list">
              {a.songs.map((song) => (
                <li key={song.id}>
                  <Link href={songPath(song.slug)}>
                    <Name display={song.display} />
                  </Link>
                </li>
              ))}
            </ul>
          )}
          <RecordTools kind="album" id={id} version={a.version} />
        </article>
      )}
    </Loaded>
  );
}

export function AlbumForm({ initial, onReload, fillOnly }: { initial?: S["AlbumDetail"]; onReload?: () => void; fillOnly?: boolean }) {
  const t = useTranslations();
  const router = useRouter();
  // "Add missing details": only what is still empty is shown and sent (the server enforces the same rule).
  const fill = !!fillOnly && !!initial;
  const showYear = !fill || initial?.release_year == null;
  const s = useSubmit(async (v: Record<string, string>) => {
    const body = {
      title: fill ? undefined : v.title,
      kind: fill ? undefined : (v.kind as S["AlbumKind"]),
      release_year: showYear ? int(v.release_year) : undefined,
    };
    const saved = initial
      ? await call(api.PATCH("/api/v1/albums/{id}", { params: { path: { id: initial.id } }, body: { ...body, expected_version: initial.version } }))
      : await call(api.POST("/api/v1/albums", { body: { ...body, title: v.title, kind: v.kind as S["AlbumKind"] } }));
    if (fill) router.back();
    else router.push(`/albums/${saved.id}`);
  });
  return (
    <form noValidate onSubmit={(e) => (e.preventDefault(), s.submit(formValues(e.currentTarget)))}>
      {s.error !== undefined && <ProblemAlert error={s.error} onReload={onReload} />}
      {fill && <p className="muted">{showYear ? t("catalogue.fillHint") : t("catalogue.nothingMissing")}</p>}
      {!fill && <Field name="title" dir="auto" verbatim required defaultValue={initial?.title} hint={t("hints.title")} fieldErrors={s.fieldErrors} />}
      {!fill && <SelectField name="kind" options={ALBUM_KINDS} labels="catalogue.albumKinds" defaultValue={initial?.kind} fieldErrors={s.fieldErrors} />}
      {showYear && <Field name="release_year" type="number" defaultValue={initial?.release_year} fieldErrors={s.fieldErrors} />}
      <FormActions submitting={s.submitting} disabled={fill && !showYear} cancelHref={initial ? (fill ? "/" : `/albums/${initial.id}`) : "/albums"} />
    </form>
  );
}

export function AlbumEdit({ id, fillOnly }: { id: string; fillOnly?: boolean }) {
  const load = useLoad(id, () => loadAlbum(id));
  return <Loaded load={load}>{(a) => <AlbumForm key={a.version} initial={a} onReload={load.reload} fillOnly={fillOnly} />}</Loaded>;
}
