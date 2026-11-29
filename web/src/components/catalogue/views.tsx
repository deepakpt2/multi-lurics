"use client";

import { AlbumDetail, AlbumEdit, AlbumForm, AlbumList } from "./albums";
import { ArtistDetail, ArtistEdit, ArtistForm, ArtistList } from "./artists";
import type { Kind } from "./common";
import { SongList, SongNew } from "./songs";

export type View = "list" | "new" | "detail" | "edit" | "complete";
type Props = { id: string; query: Record<string, string> };
/** A song's own pages live under its address (`/song/{slug}`), not here. */
type Views = { artists: Record<View, Render>; albums: Record<View, Render>; songs: Record<"list" | "new", Render> };
type Render = (p: Props) => React.ReactNode;

const VIEWS: Views = {
  artists: {
    list: ({ query }) => <ArtistList query={query} />,
    new: () => <ArtistForm />,
    detail: ({ id }) => <ArtistDetail id={id} />,
    edit: ({ id }) => <ArtistEdit id={id} />,
    complete: ({ id }) => <ArtistEdit id={id} fillOnly />,
  },
  songs: {
    list: ({ query }) => <SongList query={query} />,
    new: ({ query }) => <SongNew query={query} />,
  },
  albums: {
    list: ({ query }) => <AlbumList query={query} />,
    new: () => <AlbumForm />,
    detail: ({ id }) => <AlbumDetail id={id} />,
    edit: ({ id }) => <AlbumEdit id={id} />,
    complete: ({ id }) => <AlbumEdit id={id} fillOnly />,
  },
};

export function CatalogueView({ kind, view, ...props }: { kind: Kind; view: View } & Props) {
  return <>{(VIEWS[kind] as Partial<Record<View, Render>>)[view]?.(props)}</>;
}
