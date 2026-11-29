"use client";

import { Camera, Pencil } from "lucide-react";
import { useTranslations } from "next-intl";
import { useEffect, useState } from "react";
import { api, call } from "@/api/client";
import { mediaUrl, type ImageEntity } from "@/lib/images";
import { ImageDialog } from "../media/entity-image";

export type PictureSource = { type: Extract<ImageEntity, "song" | "album" | "artist">; id: string; name: string };
const TRIED = 4;
const keyOf = (s: { type: string; id: string }) => `${s.type}:${s.id}`;

/**
 * A song's picture: its own, else its album's (or film's), else a singer's, else a drawing of a record.
 * `sources` come in that order. A photo can be added or changed for the song itself or for its album.
 */
export function SongPicture({ sources }: { sources: PictureSource[] }) {
  const t = useTranslations("images");
  /** The public photo of each source that has one. */
  const [photos, setPhotos] = useState<Record<string, string | null>>({});
  const [adding, setAdding] = useState<string | null>(null);
  const tried = sources.slice(0, TRIED);
  const key = tried.map(keyOf).join(",");
  useEffect(() => {
    let live = true;
    setPhotos({});
    Promise.all(
      key
        .split(",")
        .filter(Boolean)
        .map(async (source) => {
          const [entity_type, entity_id] = source.split(":");
          const state = await call(api.GET("/api/v1/entities/{entity_type}/{entity_id}/images", { params: { path: { entity_type, entity_id } } })).catch(() => null);
          return [source, state?.current ?? null] as const;
        }),
    ).then((found) => live && setPhotos(Object.fromEntries(found)));
    return () => {
      live = false;
    };
  }, [key]);
  const image = tried.map((s) => photos[keyOf(s)]).find(Boolean);
  const own = sources.find((s) => s.type === "song");
  const album = sources.find((s) => s.type === "album");
  /** What a photo can be given to here, the song first. */
  const targets = [own, album].filter((s): s is PictureSource => !!s);
  const target = targets.find((s) => keyOf(s) === adding);
  const first = targets[0];
  const label = first && (own && photos[keyOf(own)] ? t("change", { name: first.name }) : t("add", { name: first.name }));
  return (
    <figure className="song-picture">
      {image ? (
        <>
          {/* Uploads are square: the whole picture, over a soft enlargement of itself. */}
          {/* eslint-disable-next-line @next/next/no-img-element */}
          <img className="song-picture-back" src={mediaUrl(image, 240)} alt="" />
          {/* eslint-disable-next-line @next/next/no-img-element */}
          <img src={mediaUrl(image, 640)} alt="" />
        </>
      ) : (
        <RecordArt />
      )}
      {first && (
        <button type="button" className="song-picture-add" aria-label={label} title={label} onClick={() => setAdding(keyOf(first))}>
          {own && photos[keyOf(own)] ? <Pencil size={18} aria-hidden="true" /> : <Camera size={18} aria-hidden="true" />}
        </button>
      )}
      {target && (
        <ImageDialog
          type={target.type}
          id={target.id}
          name={target.name}
          current={photos[keyOf(target)]}
          onClose={() => setAdding(null)}
          onPublished={(id) => setPhotos((p) => ({ ...p, [keyOf(target)]: id }))}
          choice={
            targets.length > 1 ? (
              <fieldset className="photo-target">
                <legend>{t("target")}</legend>
                {targets.map((s) => (
                  <label key={keyOf(s)} className="check">
                    <input type="radio" name="photo-target" checked={s === target} onChange={() => setAdding(keyOf(s))} />
                    <span>{s.type === "song" ? t("forSong") : t("forAlbum", { name: s.name })}</span>
                  </label>
                ))}
              </fieldset>
            ) : undefined
          }
        />
      )}
    </figure>
  );
}

/** A record half out of its sleeve, on linen. */
function RecordArt() {
  return (
    <svg viewBox="0 0 640 360" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
      <rect width="640" height="360" fill="#d8cfbd" />
      <path d="M0 0H640V120L0 300Z" fill="#e6dece" />
      <ellipse cx="338" cy="298" rx="270" ry="26" fill="#000" opacity="0.1" />
      <g transform="translate(420 175)">
        <circle r="138" fill="#1c1d1c" />
        {[122, 106, 90, 74, 60].map((r) => (
          <circle key={r} r={r} fill="none" stroke="#fff" strokeOpacity="0.08" strokeWidth="1.5" />
        ))}
        <circle r="46" fill="#eae3d2" />
        <circle r="5" fill="#1c1d1c" />
      </g>
      <g transform="rotate(-5 230 185)">
        <rect x="95" y="52" width="270" height="262" rx="4" fill="#efe7d5" stroke="#c9bda3" strokeOpacity="0.6" />
        <circle cx="230" cy="183" r="104" fill="none" stroke="#cfc3a8" strokeWidth="1.5" />
        <g stroke="#1f3a38" strokeLinecap="round" strokeWidth="5" opacity="0.7">
          <path d="M172 190V132L262 116V174" fill="none" />
          <ellipse cx="156" cy="192" rx="17" ry="12" fill="#1f3a38" />
          <ellipse cx="246" cy="176" rx="17" ry="12" fill="#1f3a38" />
        </g>
        <path d="M150 238H310M168 258H292" stroke="#a99c80" strokeWidth="3" strokeLinecap="round" />
      </g>
    </svg>
  );
}
