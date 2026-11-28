"use client";

import { AlbumDetail, AlbumEdit, AlbumForm, AlbumList } from "./albums";
import { ArtistDetail, ArtistEdit, ArtistForm, ArtistList } from "./artists";
import type { Kind } from "./common";
import { SongDetail, SongEdit, SongList, SongNew } from "./songs";

export type View = "list" | "new" | "detail" | "edit" | "complete";
type Props = { id: string; query: Record<string, string> };

const VIEWS: Record<Kind, Record<View, (p: Props) => React.ReactNode>> = {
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
    detail: ({ id }) => <SongDetail id={id} />,
    // One page: what the viewer may change is decided by who they are.
    edit: ({ id }) => <SongEdit id={id} />,
    complete: ({ id }) => <SongEdit id={id} />,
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
  return <>{VIEWS[kind][view](props)}</>;
}
