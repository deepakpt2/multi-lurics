"use client";

import { Camera, Pencil } from "lucide-react";
import { useTranslations } from "next-intl";
import { useEffect, useState } from "react";
import { api, call } from "@/api/client";
import type { Work } from "@/lib/library";
import { ImageDialog } from "../media/entity-image";
import { WorkCover } from "./cover";

/** The cover on a work's pages, with a button to add or change it for those who may add to the Library. */
export function CoverPicture({ work }: { work: Work }) {
  const t = useTranslations("library.cover");
  const [cover, setCover] = useState(work.cover);
  useEffect(() => setCover(work.cover), [work.cover]);
  const [may, setMay] = useState(false);
  useEffect(() => {
    let live = true;
    call(api.GET("/api/v1/library/access")).then(
      (a) => live && setMay(a.can_submit),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, []);
  const [open, setOpen] = useState(false);
  const label = cover ? t("change", { name: work.title }) : t("add", { name: work.title });
  return (
    <figure className="cover-picture">
      <WorkCover cover={cover} />
      {may && (
        <button type="button" className="song-picture-add" aria-label={label} title={label} onClick={() => setOpen(true)}>
          {cover ? <Pencil size={18} aria-hidden="true" /> : <Camera size={18} aria-hidden="true" />}
        </button>
      )}
      {open && <ImageDialog type="library_work" id={work.id} name={work.title} current={cover} onClose={() => setOpen(false)} onPublished={setCover} />}
    </figure>
  );
}
