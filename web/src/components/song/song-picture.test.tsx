import { describe, expect, it } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { json, mockFetch, renderIntl } from "@/test/utils";
import { SongPicture, type PictureSource } from "./song-picture";

const sources: PictureSource[] = [
  { type: "song", id: "s1", name: "Evening Lamp" },
  { type: "album", id: "b1", name: "Hymns" },
  { type: "artist", id: "a1", name: "Singer" },
];
const state = (current: string | null) => () => json(200, { current, mine_pending: null });
const photos = (song: string | null, album: string | null, singer: string | null) => ({
  "GET /api/v1/me": () => json(200, { id: "u1", email: "u@example.com", display_name: "U", roles: [], email_verified: true }),
  "GET /api/v1/images/limits": () => json(200, { max_bytes: 1000, min_side: 64, max_side: 8000, sizes: [96] }),
  "GET /api/v1/entities/song/s1/images": state(song),
  "GET /api/v1/entities/album/b1/images": state(album),
  "GET /api/v1/entities/artist/a1/images": state(singer),
});
const shown = (container: HTMLElement) => container.querySelector(".song-picture > img:not(.song-picture-back)")?.getAttribute("src");

describe("a song's picture", () => {
  it.each([
    ["its own first", "own", "cover", "face", "own"],
    ["then the album's", null, "cover", "face", "cover"],
    ["then a singer's", null, null, "face", "face"],
  ])("shows %s", async (_, song, album, singer, expected) => {
    mockFetch(photos(song, album, singer));
    const { container } = renderIntl(<SongPicture sources={sources} />);
    await waitFor(() => expect(shown(container)).toBe(`/api/v1/media/${expected}/640`));
  });

  it("offers a photo for this song even when the album's is showing, or one for the album", async () => {
    mockFetch(photos(null, "cover", null));
    const { container } = renderIntl(<SongPicture sources={sources} />);
    await waitFor(() => expect(shown(container)).toBeDefined());
    await userEvent.click(screen.getByRole("button", { name: "Add a photo of Evening Lamp" }));
    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByRole("radio", { name: "This song only" })).toBeChecked();
    expect(within(dialog).getByRole("heading")).toHaveTextContent("Photo of Evening Lamp");
    await userEvent.click(within(dialog).getByRole("radio", { name: /The album or film “Hymns”/ }));
    expect(within(dialog).getByRole("heading")).toHaveTextContent("Photo of Hymns");
  });

  it("without an album there is nothing to choose", async () => {
    mockFetch(photos("own", null, null));
    const { container } = renderIntl(<SongPicture sources={[sources[0]]} />);
    await waitFor(() => expect(shown(container)).toBeDefined());
    await userEvent.click(screen.getByRole("button", { name: "Suggest a different photo of Evening Lamp" }));
    expect(screen.queryByRole("radio")).not.toBeInTheDocument();
  });
});
