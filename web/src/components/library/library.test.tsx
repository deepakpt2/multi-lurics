import { describe, expect, it, vi } from "vitest";
import { act } from "react";
import { hydrateRoot } from "react-dom/client";
import { renderToString } from "react-dom/server";
import { NextIntlClientProvider } from "next-intl";
import en from "../../../messages/en.json";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { json, mockFetch, renderIntl } from "@/test/utils";
import type { Section, Work } from "@/lib/library";
import { alignVerses } from "@/lib/library";
import { Verses } from "./chapter";
import { ChapterColumns, columnsKey } from "./columns";
import { Contents, WorkList } from "./contents";
import { CoverPicture } from "./cover-picture";
import { EditionNote } from "./edition-note";
import { LibraryImport } from "./import";
import { LibraryManager, WorkManager } from "./manage";
import { SongPassages } from "./passages";
import { ContinueReading, lastReadKey, LibraryTools, ReadingArea } from "./reader";
import { LibraryReview } from "./review";
import { ChapterEditor } from "./text-editor";
import { UsedInList } from "./used-in";
import { WorkFacts } from "./work-facts";

const push = vi.fn();
vi.mock("@/i18n/navigation", () => ({
  Link: ({ href, children, ...rest }: React.AnchorHTMLAttributes<HTMLAnchorElement> & { href: string }) => (
    <a href={href} {...rest}>
      {children}
    </a>
  ),
  useRouter: () => ({ push, replace: vi.fn() }),
  usePathname: () => "/library",
}));

const work: Work = { id: "w1", slug: "gita", title: "Bhagavad Gita", original_title: "गीता", language: "sa", levels: ["Chapter"], hidden: false, version: 1, chapters: 2, tags: [], names: [] };
const section = (n: number, extra: Partial<Section> = {}): Section => ({ id: `s${n}`, parent_id: null, depth: 1, number: n, path: `${n}`, published: true, pending: 0, ...extra });
const moderator = () => json(200, { id: "u1", email: "m@example.com", display_name: "Mod", roles: ["moderator"] });
const access = { can_manage: true, can_submit: true };
const edition = { id: "e1", type: "original", language: "sa", script: "Deva", dir: "ltr", name: "Sanskrit text", source: "A printed edition", licence: "Public domain", chapters: 2 };
const english = { ...edition, id: "e2", type: "translation", language: "en", script: "Latn", name: "A translation", source: "A translator", chapters: 1 };
const original = { edition_id: "e1", revision_id: "r", preamble: null, verses: [{ from: 1, to: 1, text: "one" }, { from: 2, to: 3, text: "two" }] };
const translated = { edition_id: "e2", revision_id: "t", preamble: null, verses: [{ from: 1, to: 1, text: "first" }, { from: 2, to: 2, text: "second" }] };
const view = (extra: object = {}) => ({ work, editions: [edition, english], trail: [section(2)], children: [], published_editions: ["e1", "e2"], texts: [original], used_in: [], access, ...extra });

describe("reading", () => {
  it("makes every verse number something a link can point to", () => {
    const { container } = renderIntl(<Verses preamble="अथ" verses={[{ from: 1, to: 1, text: "a" }, { from: 2, to: 4, text: "b" }]} lang="sa" />);
    expect(["v1", "v2", "v3", "v4"].every((id) => container.querySelector(`#${id}`))).toBe(true);
    expect(screen.getByRole("link", { name: "Verse 2–4" })).toHaveAttribute("href", "#v2");
    expect(screen.getByText("अथ")).toHaveAttribute("lang", "sa");
  });

  it("lists chapters under the sections they belong to", () => {
    const books: Work = { ...work, levels: ["Kanda", "Sarga"] };
    const sections = [section(1, { id: "k", path: "bala", title: "Bala Kanda", published: false }), section(1, { id: "c", parent_id: "k", depth: 2, path: "bala/1", title: "Narada" })];
    renderIntl(<Contents work={books} sections={sections} />);
    expect(screen.getByRole("heading", { name: /Kanda 1.*Bala Kanda/ })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /Sarga 1.*Narada/ })).toHaveAttribute("href", "/library/gita/bala/1");
  });

  it("remembers the chapter, offers it again, and jumps to another", async () => {
    window.localStorage.clear();
    renderIntl(
      <ReadingArea work="gita" here={{ path: "2", label: "Chapter 2" }} chapters={[{ path: "1", label: "Chapter 1" }, { path: "2", label: "Chapter 2" }]}>
        <p>text</p>
      </ReadingArea>,
    );
    expect(JSON.parse(window.localStorage.getItem(lastReadKey("gita"))!)).toEqual({ path: "2", label: "Chapter 2" });
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Go to" }), "1");
    expect(push).toHaveBeenCalledWith("/library/gita/1");
    const text = screen.getByText("text").parentElement!;
    const before = text.style.fontSize;
    await userEvent.click(screen.getByRole("button", { name: "Larger text" }));
    expect(text.style.fontSize).not.toBe(before);

    renderIntl(<ContinueReading work="gita" paths={["1", "2"]} />);
    expect(await screen.findByRole("link", { name: "Continue reading: Chapter 2" })).toHaveAttribute("href", "/library/gita/2");
  });

  it("shows editing links only to those the server allows", async () => {
    const { calls } = mockFetch({ "GET /api/v1/library/access": () => json(200, { can_manage: false, can_submit: true }) });
    renderIntl(<LibraryTools work="gita" chapterId="s1" />);
    expect(await screen.findByRole("link", { name: "Edit text" })).toHaveAttribute("href", "/library-manage/section/s1");
    expect(screen.queryByRole("link", { name: "Manage this work" })).not.toBeInTheDocument();
    expect(calls).toHaveLength(1);
  });
});

describe("managing", () => {
  it("previews what is typed, says what is wrong, and saves against the published text", async () => {
    const { calls } = mockFetch({
      "GET /api/v1/me": moderator,
      "GET /api/v1/library/sections/s1/text": () =>
        json(200, { work, editions: [edition], edition, trail: [section(1)], published: { id: "r1", body: "[1]\nold", status: "published", is_current: true, created_by_name: "Mod", created_at: "2026-01-01T00:00:00Z" }, history: [], access }),
      "POST /api/v1/library/sections/s1/text": () => json(201, { revision_id: "r2", published: true }),
    });
    renderIntl(<ChapterEditor id="s1" />);
    const box = await screen.findByRole("textbox", { name: "Text" });
    expect(box).toHaveValue("[1]\nold");
    await userEvent.clear(box);
    await userEvent.type(box, "[[2]\nb\n[[1]\na");
    expect(screen.getByText("Verse numbers must go up, with none repeated. (verse 1)")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Publish" })).toBeDisabled();
    await userEvent.clear(box);
    await userEvent.type(box, "[[1]\nnew");
    expect(screen.getByText("1 verse")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Publish" }));
    await screen.findByText("Published.");
    const sent = calls.find((c) => c.method === "POST")!;
    expect(await sent.clone().json()).toEqual({ edition_id: "e1", body: "[1]\nnew", base_revision_id: "r1", note: null });
  });

  it("starts a translation from the original's verse numbers, in the chosen text", async () => {
    const { calls } = mockFetch({
      "GET /api/v1/me": moderator,
      "GET /api/v1/library/sections/s2/text": () => json(200, { work, editions: [edition, english], edition: english, reference: original, trail: [section(2)], history: [], access }),
      "POST /api/v1/library/sections/s2/text": () => json(201, { revision_id: "r2", published: true }),
    });
    renderIntl(<ChapterEditor id="s2" edition="e2" />);
    expect(await screen.findByRole("complementary", { name: "Original · Sanskrit, to work from" })).toHaveTextContent("two");
    expect(screen.getByLabelText("Text being written")).toHaveValue("e2");
    await userEvent.click(screen.getByRole("button", { name: "Start with the same verse numbers" }));
    const box = screen.getByRole("textbox", { name: "Text" });
    expect(box).toHaveValue("[1]\n\n[2-3]\n");
    await userEvent.clear(box);
    await userEvent.type(box, "[[1]\nfirst");
    const reads = () => calls.filter((c) => c.method === "GET" && c.url.includes("/text")).length;
    const before = reads();
    await userEvent.click(screen.getByRole("button", { name: "Publish" }));
    await screen.findByText("Published.");
    // The chapter is read again, and the confirmation is still there once it has been.
    await waitFor(() => expect(reads()).toBe(before + 1));
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.getByText("Published.")).toBeInTheDocument();
    expect(calls.filter((c) => c.url.includes("/text?")).every((c) => c.url.includes("edition=e2"))).toBe(true);
    expect(await calls.find((c) => c.method === "POST")!.clone().json()).toMatchObject({ edition_id: "e2", body: "[1]\nfirst" });
  });

  it("keeps a panel open, with its confirmation, after saving it", async () => {
    const saved: (typeof edition)[] = [];
    mockFetch({
      "GET /api/v1/me": moderator,
      "GET /api/v1/library/works/gita": () => json(200, { work, editions: saved, sections: [], access }),
      "POST /api/v1/library/works/w1/editions": () => {
        saved.push({ ...edition, chapters: 0 });
        return json(201, saved[0]);
      },
    });
    renderIntl(<WorkManager slug="gita" />);
    const add = await screen.findByRole("button", { name: "Add" });
    const panel = add.closest("details")!;
    expect(panel).toHaveAttribute("open");
    await userEvent.click(add);
    // The new text has its own panel, which can be removed while it has no chapters.
    expect(await screen.findByRole("button", { name: "Remove this text" })).toBeInTheDocument();
    expect(screen.queryByText("Add a text, with its source and licence, before adding chapters.")).not.toBeInTheDocument();
    expect(panel).toHaveAttribute("open");
  });

  it("checks a file before it can be imported", async () => {
    let dry = true;
    const { calls } = mockFetch({
      "GET /api/v1/me": moderator,
      "GET /api/v1/library/works/gita": () => json(200, { work, editions: [edition], sections: [], access }),
      "POST /api/v1/library/works/w1/import": () => {
        const results = dry
          ? [{ path: [1], status: "would_create", verses: 1, problems: [] }, { path: [2], status: "failed", verses: 1, problems: [{ code: "bad_verse_number", verse: "x" }] }]
          : [{ path: [1], status: "published", verses: 1, problems: [] }, { path: [2], status: "failed", verses: 1, problems: [{ code: "bad_verse_number", verse: "x" }] }];
        dry = false;
        return json(200, { dry_run: true, results });
      },
    });
    renderIntl(<LibraryImport slug="gita" />);
    const file = new File(["chapter,verse,text\n1,1,a\n2,x,b"], "gita.csv", { type: "text/csv" });
    await userEvent.upload(await screen.findByLabelText("Choose a file"), file);
    expect(await screen.findByText("2 sections, 2 verses")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Import and publish" })).toBeDisabled();
    await userEvent.click(screen.getByRole("button", { name: "Check the file" }));
    expect(await screen.findByText("1 new chapter")).toBeInTheDocument();
    expect(screen.getByRole("cell", { name: "Not a verse number. (verse x)" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Import and publish" }));
    expect(await screen.findByText("1 published")).toBeInTheDocument();
    const bodies = await Promise.all(calls.filter((c) => c.method === "POST").map((c) => c.clone().json()));
    expect(bodies.map((b) => [b.dry_run, b.publish])).toEqual([[true, false], [false, true]]);
  });

  it("publishes several waiting chapters and reports the one that is out of date", async () => {
    const waiting = (n: number, stale = false) => ({ revision_id: `r${n}`, work, trail: [section(n)], edition, created_by_name: "Asha", created_at: "2026-01-01T00:00:00Z", replaces: false, stale });
    let posts = 0;
    const { calls } = mockFetch({
      "GET /api/v1/me": moderator,
      "GET /api/v1/library/review": () => json(200, { items: [waiting(1), waiting(2), waiting(3, true)], total: 3 }),
      "POST /api/v1/library/review": () => json(200, { results: [{ revision_id: "r", outcome: ++posts === 2 ? "stale" : "done" }] }),
    });
    renderIntl(<LibraryReview />);
    await userEvent.click(await screen.findByRole("checkbox", { name: "Select all shown" }));
    // What is out of date can only be rejected.
    expect(screen.getByRole("button", { name: "Reject selected (3)" })).toBeEnabled();
    await userEvent.click(screen.getByRole("button", { name: "Publish selected (2)" }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Confirm" }));
    const outcome = await screen.findByText("Done: 1 of 2.");
    expect(outcome.parentElement).toHaveTextContent("Bhagavad Gita, Chapter 2");
    const bodies = await Promise.all(calls.filter((c) => c.method === "POST").map((c) => c.clone().json()));
    expect(bodies.map((b) => [b.revision_ids, b.action])).toEqual([[["r1"], "publish"], [["r2"], "publish"]]);
    await waitFor(() => expect(calls.filter((c) => c.method === "GET" && c.url.includes("review")).length).toBeGreaterThan(1));
  });
});

describe("songs and passages", () => {
  const used = (song_id: string, verse_from: number | null, verse_to: number | null) => ({ song_id, slug: song_id, title: `Song ${song_id}`, original_title: null, verse_from, verse_to, relation: "uses" });
  const linked = { section_id: "s2", verse_from: 2, verse_to: 2, relation: "based_on", status: "ok", work, trail: [section(2)] };
  const chapter = () => json(200, view({ editions: [edition], published_editions: ["e1"] }));

  it("marks the verses songs use and lists the songs", () => {
    const songs = [used("a", 2, 2), used("b", 3, 4), used("c", null, null)];
    renderIntl(
      <>
        <Verses preamble={null} verses={[{ from: 1, to: 1, text: "one" }, { from: 2, to: 3, text: "two" }]} usedIn={songs} />
        <UsedInList songs={songs} />
      </>,
    );
    expect(screen.getAllByRole("link", { name: /use.* verse/ })).toHaveLength(1);
    expect(screen.getByRole("link", { name: "2 songs use verse 2–3" })).toHaveAttribute("href", "#used-in");
    expect(screen.getByRole("link", { name: "Song a" })).toHaveAttribute("href", "/song/a");
    expect(screen.getByRole("link", { name: "Verse 3–4" })).toHaveAttribute("href", "#v3");
    expect(screen.getByText(/Whole chapter/)).toBeInTheDocument();
  });

  it("opens the verse a song comes from, and fetches the passage only when asked", async () => {
    const { calls } = mockFetch({ "GET /api/v1/library/works/gita/section": chapter });
    renderIntl(<SongPassages passages={[linked]} />);
    expect(screen.getByRole("link", { name: "Bhagavad Gita 2.2" })).toHaveAttribute("href", "/library/gita/2#v2");
    expect(calls).toHaveLength(0);
    await userEvent.click(screen.getByText("Show the passage"));
    expect(await screen.findByText("two")).toHaveAttribute("lang", "sa");
    expect(screen.queryByText("one")).not.toBeInTheDocument();
  });

  it("shows the passage in another of the chapter's texts when asked", async () => {
    let reads = 0;
    mockFetch({ "GET /api/v1/library/works/gita/section": () => json(200, view({ texts: [++reads === 1 ? original : translated] })) });
    renderIntl(<SongPassages passages={[linked]} />);
    await userEvent.click(screen.getByText("Show the passage"));
    await screen.findByText("two");
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Text to show" }), "e2");
    expect(await screen.findByText("second")).toHaveAttribute("lang", "en");
  });

  it("shows a passage that was opened before the page's scripts were ready", async () => {
    mockFetch({ "GET /api/v1/library/works/gita/section": chapter });
    const ui = (
      <NextIntlClientProvider locale="en" messages={en} timeZone="UTC">
        <SongPassages passages={[linked]} />
      </NextIntlClientProvider>
    );
    const served = document.body.appendChild(document.createElement("div"));
    served.innerHTML = renderToString(ui);
    served.querySelector("details")!.open = true;
    // The browser's own event comes and goes with nothing listening.
    await new Promise((r) => setTimeout(r, 20));
    const root = await act(async () => hydrateRoot(served, ui));
    expect(await screen.findByText("two")).toBeInTheDocument();
    act(() => root.unmount());
    served.remove();
  });

  it("leads to the chapter when the verses are gone", () => {
    renderIntl(<SongPassages passages={[{ ...linked, status: "verses_missing" }]} />);
    expect(screen.getByRole("link", { name: "Bhagavad Gita 2.2" })).toHaveAttribute("href", "/library/gita/2");
    expect(screen.getByText("These verses are no longer in the chapter.")).toBeInTheDocument();
    expect(screen.queryByText("Show the passage")).not.toBeInTheDocument();
  });

  it("shows moderators the links that need attention", async () => {
    mockFetch({
      "GET /api/v1/me": moderator,
      "GET /api/v1/library": () => json(200, { items: [work], access }),
      "GET /api/v1/library/review": () => json(200, { items: [], total: 0 }),
      "GET /api/v1/library/links": () => json(200, { items: [{ song_id: "a", slug: "a", title: "Song a", passage: { ...linked, status: "verses_missing" } }], total: 1 }),
    });
    renderIntl(<LibraryManager />);
    expect(await screen.findByRole("heading", { name: "1 song link needs attention" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Edit the song Song a" })).toHaveAttribute("href", "/song/a/edit");
    expect(screen.getByText("Verses gone")).toBeInTheDocument();
  });
});

describe("several texts side by side", () => {
  const columns = (props: Partial<React.ComponentProps<typeof ChapterColumns>> = {}) => (
    <ChapterColumns work="gita" path="2" sectionId="s2" editions={[edition, english]} published={["e1", "e2"]} texts={[original]} asked={[]} {...props} />
  );

  it("lines verses up by number, joining what any text prints together", () => {
    const rows = alignVerses([original.verses, translated.verses, [{ from: 5, to: 5, text: "five" }]]);
    expect(rows.map((r) => [r.from, r.to, r.cells.map((c) => c.length)])).toEqual([
      [1, 1, [1, 1, 0]],
      [2, 3, [1, 1, 0]],
      [5, 5, [0, 0, 1]],
    ]);
  });

  it("adds a column, fetches its text, and keeps the choice", async () => {
    window.localStorage.clear();
    window.history.replaceState(null, "", "/library/gita/2");
    const { calls } = mockFetch({ "GET /api/v1/library/works/gita/section": () => json(200, view({ texts: [translated] })) });
    const { container } = renderIntl(columns());
    expect(screen.getByText("two")).toHaveAttribute("lang", "sa");
    expect(calls).toHaveLength(0);
    await userEvent.click(screen.getByRole("button", { name: "Add a column" }));
    const second = screen.getByRole("group", { name: "Column 2" });
    expect(within(second).getByLabelText("Type")).toHaveValue("translation");
    await userEvent.selectOptions(within(second).getByLabelText("Language"), "e2");
    expect(await screen.findByText("second")).toHaveAttribute("lang", "en");
    // Verses 2–3 are one in the original: the translation's verse 2 stands beside them, and #v3 leads there.
    expect(container.querySelector("#v3")!.closest("li")).toHaveTextContent("second");
    expect(screen.getByText(/A translator/)).toBeInTheDocument();
    expect(new URL(window.location.href).searchParams.get("e")).toBe("e1,e2");
    expect(window.localStorage.getItem(columnsKey("gita"))).toBe("e1,e2");
    await userEvent.click(screen.getByRole("button", { name: "Close column 1" }));
    expect(screen.queryByText("two")).not.toBeInTheDocument();
    expect(window.localStorage.getItem(columnsKey("gita"))).toBe("e2");
  });

  it("opens the columns last read in the work", async () => {
    window.localStorage.setItem(columnsKey("gita"), "e1,e2");
    mockFetch({ "GET /api/v1/library/works/gita/section": () => json(200, view({ texts: [translated] })) });
    renderIntl(columns());
    expect(await screen.findByText("second")).toBeInTheDocument();
    expect(screen.getByText("two")).toBeInTheDocument();
  });

  it("offers to add what is missing only to those who may send text", async () => {
    window.localStorage.clear();
    mockFetch({ "GET /api/v1/library/access": () => json(200, access) });
    renderIntl(columns({ editions: [edition], published: ["e1"] }));
    await userEvent.click(screen.getByRole("button", { name: "Add a column" }));
    expect(screen.getByText(/no translation of this work yet/)).toBeInTheDocument();
    expect(await screen.findByRole("link", { name: "Add one" })).toHaveAttribute("href", "/library-manage/section/s2?add=translation");
  });

  it("says when a chapter has no text in an edition", async () => {
    window.localStorage.clear();
    mockFetch({ "GET /api/v1/library/access": () => json(200, { can_manage: false, can_submit: false }) });
    renderIntl(columns({ published: ["e1"], asked: ["e2"], texts: [] }));
    expect(screen.getByText(/no text in this one yet/)).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Add it" })).not.toBeInTheDocument();
  });
});

describe("what a work is", () => {
  const full: Work = {
    ...work,
    author: "Vyasa",
    category: "scripture",
    religion: "hindu",
    deity: { name: "Krishna", slug: "krishna" },
    tags: [{ name: "Yoga", slug: "yoga" }, { name: "New", slug: null }],
    names: [{ language: "en", name: "The Gita" }, { language: "ml", name: "ഭഗവദ്ഗീത" }],
    cover: "c1",
  };

  it("lists it under the reader's name for it, with its cover and author", () => {
    const { container } = renderIntl(<WorkList works={[full, { ...work, id: "w2", slug: "other", title: "Other" }]} />);
    expect(screen.getByRole("link", { name: /The Gita.*Vyasa/ })).toHaveAttribute("href", "/library/gita");
    expect(container.querySelector("img")).toHaveAttribute("src", "/api/v1/media/c1/240");
    // A work without a cover is drawn as a book.
    expect(screen.getByRole("link", { name: /Other/ }).querySelector("svg")).toBeInTheDocument();
  });

  it("leads from its religion, deity and tags to their Browse pages", () => {
    renderIntl(<WorkFacts work={full} />);
    expect(screen.getByText("Scripture")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Hindu" })).toHaveAttribute("href", "/browse/religion/hindu");
    expect(screen.getByRole("link", { name: "Krishna" })).toHaveAttribute("href", "/browse/deity/krishna");
    expect(screen.getByRole("link", { name: "Yoga" })).toHaveAttribute("href", "/browse/tag/yoga");
    expect(screen.queryByRole("link", { name: "New" })).not.toBeInTheDocument();
  });

  it("offers a cover only to those who may add to the Library", async () => {
    mockFetch({ "GET /api/v1/library/access": () => json(200, { can_manage: false, can_submit: false }) });
    const first = renderIntl(<CoverPicture work={full} />);
    await waitFor(() => expect(screen.queryByRole("button")).not.toBeInTheDocument());
    first.unmount();
    mockFetch({ "GET /api/v1/library/access": () => json(200, access) });
    renderIntl(<CoverPicture work={{ ...full, cover: null }} />);
    expect(await screen.findByRole("button", { name: "Add a cover for Bhagavad Gita" })).toBeInTheDocument();
  });

  it("saves the author, kind, deity, tags and names", async () => {
    const { calls } = mockFetch({
      "GET /api/v1/me": moderator,
      "GET /api/v1/library/access": () => json(200, access),
      "GET /api/v1/library/works/gita": () => json(200, { work: full, editions: [edition], sections: [], access }),
      "PATCH /api/v1/library/works/w1": () => json(200, full),
    });
    renderIntl(<WorkManager slug="gita" />);
    const author = await screen.findByLabelText("Author");
    expect(author).toHaveValue("Vyasa");
    await userEvent.clear(author);
    await userEvent.type(author, "Veda Vyasa");
    await userEvent.selectOptions(screen.getByLabelText("Kind of work"), "epic");
    await userEvent.click(screen.getByRole("button", { name: "Remove New" }));
    await userEvent.click(screen.getByRole("button", { name: "Remove name 1" }));
    await userEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(calls.some((c) => c.method === "PATCH")).toBe(true));
    expect(await calls.find((c) => c.method === "PATCH")!.clone().json()).toMatchObject({
      author: "Veda Vyasa",
      category: "epic",
      deity: "Krishna",
      tags: ["Yoga"],
      names: [{ language: "ml", name: "ഭഗവദ്ഗീത" }],
    });
  });

  it("credits the translator and year with the text", () => {
    renderIntl(<EditionNote edition={{ ...english, translator: "A. Writer", year: 1893 }} />);
    expect(screen.getByText("A. Writer").closest("p")).toHaveTextContent("Translator: A. Writer");
    expect(screen.getByText("Published 1893")).toBeInTheDocument();
  });
});
