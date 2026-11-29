import { describe, expect, it } from "vitest";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { json, mockFetch, problem, renderIntl } from "@/test/utils";
import { push } from "@/test/setup";
import { SearchResults } from "./search";

const disp = (text: string, over: Record<string, unknown> = {}) => ({
  text, description: null, language: null, script: null, dir: "ltr", fallback: false, resolution: "base", ...over,
});
const item = (type: string, id: string, text: string, over: Record<string, unknown> = {}) => ({
  type, id, slug: type === "song" ? "kaatrin-mozhi" : null, display: disp(text), match: { text, kind: "exact", via: "name" }, sub_kind: null, detail: null, year: null, ...over,
});

describe("results page", () => {
  const groups = () => [
    { type: "songs", items: [item("song", "s1", "Kaatrin Mozhi")], next_cursor: null },
    { type: "artists", items: [item("artist", "a1", "Mozhi Band", { sub_kind: "group" })], next_cursor: "cur1" },
    { type: "albums", items: [], next_cursor: null },
    { type: "contributors", items: [], next_cursor: null },
  ];

  it("renders typed groups with links, hides empty groups, and pages one group by cursor", async () => {
    const { calls } = mockFetch({
      "GET /api/v1/search": () => {
        const p = new URL(calls.at(-1)!.url).searchParams;
        return p.get("cursor")
          ? json(200, { groups: [{ type: "artists", items: [item("artist", "a2", "Second Band")], next_cursor: null }] })
          : json(200, { groups: groups() });
      },
    });
    renderIntl(<SearchResults initialQuery="mozhi" />);
    expect(screen.getByRole("status")).toHaveTextContent("Loading…");
    const songs = (await screen.findByRole("heading", { name: "Songs" })).closest("section")!;
    expect(within(songs).getByRole("link", { name: "Kaatrin Mozhi" })).toHaveAttribute("href", "/song/kaatrin-mozhi");
    expect(screen.queryByRole("heading", { name: "Albums" })).not.toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "Load more" }));
    expect(await screen.findByRole("link", { name: "Second Band" })).toHaveAttribute("href", "/artists/a2");
    const last = new URL(calls.at(-1)!.url).searchParams;
    expect([last.get("type"), last.get("cursor")]).toEqual(["artists", "cur1"]);
    expect(screen.queryByRole("button", { name: "Load more" })).not.toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Mozhi Band" })).toBeInTheDocument();
  });

  it("shows Library works and chapters; a match in the text opens that text at the verse", async () => {
    const gita = { slug: "bhagavad-gita", detail: "Chapter 2: Sankhya Yoga", path: "2", edition: "e1" };
    mockFetch({
      "GET /api/v1/search": () =>
        json(200, {
          groups: [
            {
              type: "works",
              items: [item("work", "w1", "Bhagavad Gita", { display: disp("Bhagavad Gita", { fallback: true }), slug: "bhagavad-gita", sub_kind: "scripture", detail: "Veda Vyasa", match: { text: "Vyasa", kind: "fuzzy", via: "metadata" } })],
              next_cursor: null,
            },
            {
              type: "passages",
              items: [
                item("chapter", "c1", "Bhagavad Gita", { ...gita, verses: { from: 2, to: 3 }, match: { text: "a line of the verse", kind: "prefix", via: "text" } }),
                item("chapter", "c2", "Bhagavad Gita", { ...gita, path: "3", detail: "Chapter 3", verses: null, match: { text: "an opening line", kind: "fuzzy", via: "text" } }),
              ],
              next_cursor: null,
            },
          ],
        }),
    });
    renderIntl(<SearchResults initialQuery="line" />);
    const works = (await screen.findByRole("heading", { name: "Library works" })).closest("section")!;
    expect(within(works).getByRole("link", { name: "Bhagavad Gita" })).toHaveAttribute("href", "/library/bhagavad-gita");
    expect(within(works).getByText("Author, deity or tag")).toBeInTheDocument();
    expect(within(works).getByText("Scripture · Veda Vyasa")).toBeInTheDocument();
    expect(within(works).queryByText("Original name")).not.toBeInTheDocument();

    const chapters = screen.getByRole("heading", { name: "Library chapters" }).closest("section")!;
    expect(within(chapters).getByRole("link", { name: "Bhagavad Gita · Chapter 2: Sankhya Yoga" })).toHaveAttribute("href", "/library/bhagavad-gita/2?e=e1#v2");
    expect(within(chapters).getByRole("link", { name: "Bhagavad Gita · Chapter 3" })).toHaveAttribute("href", "/library/bhagavad-gita/3?e=e1");
    expect(within(chapters).getByText("Verse 2–3")).toBeInTheDocument();
    expect(within(chapters).getByText("a line of the verse")).toBeInTheDocument();
    expect(within(chapters).getAllByText("In the text")).toHaveLength(2);
  });

  it("empty and failure states; the form searches again", async () => {
    let n = 0;
    mockFetch({
      "GET /api/v1/search": () => (n++ === 0 ? problem(503, "unavailable") : json(200, { groups: [{ type: "songs", items: [], next_cursor: null }] })),
    });
    renderIntl(<SearchResults initialQuery="zzz" />);
    await userEvent.click(await screen.findByRole("button", { name: "Try again" }));
    expect(await screen.findByText("Nothing found for “zzz”.")).toBeInTheDocument();
    const field = screen.getByLabelText("Search lyrics, songs, artists, albums and the Library");
    await userEvent.clear(field);
    await userEvent.type(field, "new{Enter}");
    expect(push).toHaveBeenCalledWith("/search?q=new");
  });

  it("no query asks for one without calling the server; Arabic renders", async () => {
    const { calls } = mockFetch({});
    renderIntl(<SearchResults initialQuery="" />, "ar");
    expect(screen.getByText("اكتب عنوانًا أو اسمًا أو تهجئة للبحث.")).toBeInTheDocument();
    expect(calls).toHaveLength(0);
  });
});
