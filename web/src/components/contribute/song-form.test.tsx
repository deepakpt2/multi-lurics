import { describe, expect, it } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { json, mockFetch, pickLanguage, problem, renderIntl } from "@/test/utils";
import { push } from "@/test/setup";
import { parsePrefill } from "@/lib/contribute";
import { SongEdit } from "../catalogue/songs";
import { SongForm } from "./song-form";

const T = "2026-01-01T00:00:00Z";
const me = { id: "u1", email: "u@example.com", display_name: "U", roles: [], email_verified: true };
const lang = (iso: string, short: string, name: string, endonym: string, script: string) => ({ id: iso, iso639_3: iso, iso639_1: short, name_en: name, endonym, is_rtl: false, default_script: script });
const languages = [lang("mal", "ml", "Malayalam", "മലയാളം", "Mlym"), lang("eng", "en", "English", "English", "Latn")];
const disp = (text: string) => ({ text, dir: "ltr", resolution: "primary", fallback: false, language: null, script: null, description: null });
const suggestion = (id: string, text: string, type = "album") => ({ id, type, display: disp(text), localized_names: [], matched_via: "name", related: [], score: 1, detail: null });

const routes = (extra: Record<string, () => Response> = {}) => ({
  "GET /api/v1/me": () => json(200, me),
  "GET /api/v1/languages": () => json(200, { items: languages, next_cursor: null }),
  "GET /api/v1/scripts": () => json(200, { items: [{ id: "s1", iso15924: "Mlym", name_en: "Malayalam", is_rtl: false }], next_cursor: null }),
  "GET /api/v1/search": () => json(200, { groups: [{ type: "songs", items: [{ id: "s9", slug: "kannum-existing", type: "song", display: disp("Kannum Kannum Existing"), match: { text: "x", via: "name" }, year: 1989 }] }] }),
  "GET /api/v1/entities/suggest": () => json(200, { items: [suggestion("al1", "Kireedam")] }),
  "GET /api/v1/library": () => json(200, { items: [], access: { can_manage: false, can_submit: false } }),
  ...extra,
});

/** The smallest complete English song. */
async function fillRequired() {
  await userEvent.selectOptions(await screen.findByLabelText("Type"), "non_film");
  await pickLanguage(screen, "eng", /English/);
  await userEvent.type(screen.getByLabelText("Name in English"), "T");
  await userEvent.type(screen.getByLabelText("Lyrics"), "words");
}
const submit = () => userEvent.click(screen.getByRole("button", { name: "Submit" }));
const sentBody = async (calls: Request[], method: string) => JSON.parse(await calls.filter((c) => c.method === method).at(-1)!.clone().text());

describe("a new song", () => {
  it("asks a signed-out visitor to sign in", async () => {
    mockFetch({ ...routes(), "GET /api/v1/me": () => problem(401, "unauthenticated") });
    renderIntl(<SongForm prefill={parsePrefill({})} />);
    expect(await screen.findByRole("link", { name: "Sign in" })).toHaveAttribute("href", "/login");
  });

  it("shows the fields in order and says which required ones are missing", async () => {
    const { calls } = mockFetch(routes());
    const { container } = renderIntl(<SongForm prefill={parsePrefill({})} />);
    await screen.findByLabelText("Type");
    const labels = [...container.querySelectorAll("label, .field-label")].map((l) => l.textContent);
    const order = ["Type", "Language", "Name in English", "Singers", "Music director", "Lyricist", "Album", "Year", "Raga", "Tags", "YouTube link", "Lyrics"];
    expect(labels.filter((l) => order.includes(l!))).toEqual(order);
    // Devotional details appear only for devotional songs.
    expect(screen.queryByLabelText("Religion")).not.toBeInTheDocument();
    await submit();
    const alert = await screen.findByRole("alert");
    for (const m of ["Choose the type of song.", "Choose the song's language.", "Enter the name in English.", "Add the lyrics."]) expect(alert).toHaveTextContent(m);
    expect(calls.some((c) => c.method === "POST")).toBe(false);
  });

  it("saves the details, people, album and lyrics typed on the page, in one request", async () => {
    const { calls } = mockFetch(routes({ "POST /api/v1/songs": () => json(201, { id: "s1", slug: "kannum-kannum", statuses: ["pending", "pending"], kept_titles: [] }) }));
    renderIntl(<SongForm prefill={parsePrefill({})} />);
    await userEvent.selectOptions(await screen.findByLabelText("Type"), "film");
    expect(screen.getByLabelText("Film")).toBeInTheDocument();
    await pickLanguage(screen, "mal", /Malayalam/);
    // The first lyrics are in the song's language without choosing it again.
    await waitFor(() => expect(screen.getByLabelText("Language of this text")).toHaveValue("മലയാളം (Malayalam)"));
    await userEvent.type(screen.getByLabelText("Name in English"), "Kannum Kannum");
    expect(await screen.findByRole("link", { name: "Kannum Kannum Existing" })).toHaveAttribute("href", "/song/kannum-existing");
    await userEvent.type(screen.getByLabelText(/^Name in മലയാളം/), "കണ്ണും");
    await userEvent.type(screen.getByLabelText("Singers"), "Somebody New{Enter}");
    await userEvent.type(screen.getByLabelText("Film"), "Kire");
    await userEvent.click(await screen.findByRole("button", { name: "Kireedam" }));
    await userEvent.type(screen.getByLabelText("Lyrics"), "kannum");

    await userEvent.click(screen.getByRole("button", { name: "Add a translation or transliteration" }));
    const second = screen.getByRole("group", { name: "Lyrics 2" });
    expect(within(second).getByRole("radio", { name: "Translation" })).toBeChecked();
    expect(within(second).getByLabelText("Language of this text")).toHaveValue("");
    await userEvent.type(within(second).getByLabelText("Lyrics"), "eyes");
    await submit();
    expect(await screen.findByRole("alert")).toHaveTextContent("Choose the language of every set of lyrics.");
    await pickLanguage(within(second), "eng", /English/, "Language of this text");
    await submit();

    expect(await screen.findByText("Thank you!")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Open the song" })).toHaveAttribute("href", "/song/kannum-kannum");
    expect(await sentBody(calls, "POST")).toMatchObject({
      category: "film",
      language: "mal",
      title: "Kannum Kannum",
      original_title: "കണ്ണും",
      singers: [{ id: null, name: "Somebody New" }],
      album: { id: "al1", name: "Kireedam" },
      lyrics: [
        { type: "original", language: "", body: "kannum" },
        { type: "translation", language: "eng", body: "eyes" },
      ],
    });
  });

  it("a devotional prefill (deity page) fixes the type and the deity and asks for the religion", async () => {
    mockFetch(routes());
    renderIntl(<SongForm prefill={parsePrefill({ deity: "Hanuman" })} />);
    expect(await screen.findByLabelText("Type")).toBeDisabled();
    expect(screen.getByText("Hanuman")).toBeInTheDocument();
    expect(screen.getByLabelText("Religion")).toBeInTheDocument();
    expect(screen.getByLabelText("Form")).toBeInTheDocument();
    await submit();
    expect(await screen.findByRole("alert")).toHaveTextContent("Choose the religion.");
  });

  it("offers 'add anyway' for a duplicate on the album", async () => {
    let n = 0;
    const { calls } = mockFetch(routes({ "POST /api/v1/songs": () => (n++ === 0 ? problem(409, "possible_duplicate", { candidate_ids: ["s7"] }) : json(201, { id: "s8", statuses: ["published"], kept_titles: [] })) }));
    renderIntl(<SongForm prefill={parsePrefill({ album: "al1", album_name: "Kireedam" })} />);
    await fillRequired();
    await submit();
    expect(await screen.findByRole("link", { name: "Open the existing song" })).toHaveAttribute("href", "/songs/s7");
    await userEvent.click(screen.getByRole("button", { name: "Add it anyway" }));
    expect(await screen.findByText("Your song is published.")).toBeInTheDocument();
    expect(await sentBody(calls, "POST")).toMatchObject({ allow_duplicate: true });
  });

  it("asks which person is meant when a typed name is shared", async () => {
    let n = 0;
    const person = (id: string, disambiguation: string) => ({ id, name: "Johnson", disambiguation, kind: "person", display: disp("Johnson"), version: 1, created_by: "u1", created_at: T, updated_at: T, credits: [] });
    const { calls } = mockFetch(
      routes({
        "GET /api/v1/entities/suggest": () => json(200, { items: [] }),
        "POST /api/v1/songs": () =>
          n++ === 0
            ? problem(409, "ambiguous_name", { detail: "Johnson", candidate_ids: ["a1", "a2"], errors: [{ field: "composers", code: "ambiguous" }] })
            : json(201, { id: "s8", statuses: ["published"], kept_titles: [] }),
        "GET /api/v1/artists/a1": () => json(200, person("a1", "composer")),
        "GET /api/v1/artists/a2": () => json(200, person("a2", "drummer")),
      }),
    );
    renderIntl(<SongForm prefill={parsePrefill({})} />);
    await fillRequired();
    await userEvent.type(screen.getByLabelText("Music director"), "Johnson{Enter}");
    await submit();
    expect(await screen.findByRole("button", { name: "Use Johnson (drummer)" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Use Johnson (composer)" }));
    expect(await screen.findByText("Thank you!")).toBeInTheDocument();
    expect((await sentBody(calls, "POST")).composers).toEqual([{ id: "a1", name: "Johnson", create_new: false }]);
  });

  it("shows a server field error beside its field", async () => {
    mockFetch(routes({ "POST /api/v1/songs": () => problem(422, "validation_failed", { errors: [{ field: "youtube", code: "invalid_video_link" }] }) }));
    renderIntl(<SongForm prefill={parsePrefill({})} />);
    await fillRequired();
    await submit();
    expect(await screen.findByText("That is not a YouTube video link.")).toBeInTheDocument();
    expect(screen.getByLabelText("YouTube link")).toHaveAttribute("aria-invalid", "true");
  });
});

const song = (over: Record<string, unknown> = {}) => ({
  id: "s1", slug: "kaatrin-mozhi", display: disp("Kaatrin Mozhi"), title: "Kaatrin Mozhi", original_title: "കാറ്റിൻ മൊഴി", category: "film", language: "ml",
  album_id: null, album_title: null, album: null, year: null, raga: "Mohanam", religion: null, deity: null, devotional_form: null,
  source_work: null, occasions: [], tags: [], youtube_id: null, version: 4, created_by: "u1", created_at: T, updated_at: T,
  credits: [{ artist_id: "a1", artist_name: "Chithra", artist_display: disp("Chithra"), role: "singer", role_id: "r", role_category: "performance", role_display: disp("Singer") }],
  can_edit: true, passages: [], passages_open: true, ...over,
});
const lyric = {
  contribution: { id: "c1", song_id: "s1", type: "original", language: "ml", script: "Mlym", dir: "ltr", status: "published", is_primary: true, created_by: "u1", created_at: T, updated_at: T, source_contribution_id: null },
  body: "ആദ്യ വരി", revision_id: "r1", review_note: null,
};
const editRoutes = (over: Record<string, unknown> = {}, extra: Record<string, () => Response> = {}) =>
  routes({ "GET /api/v1/songs/s1": () => json(200, song(over)), "GET /api/v1/songs/s1/lyrics": () => json(200, { items: [lyric] }), ...extra });

describe("the list of what is missing", () => {
  it("shrinks as the form is filled in", async () => {
    mockFetch(routes());
    renderIntl(<SongForm prefill={parsePrefill({})} />);
    await userEvent.click(await screen.findByRole("button", { name: "Submit" }));
    expect(screen.getByText("Choose the type of song.")).toBeInTheDocument();
    await userEvent.selectOptions(screen.getByLabelText("Type"), "film");
    expect(screen.queryByText("Choose the type of song.")).not.toBeInTheDocument();
    expect(screen.getByText("Enter the name in English.")).toBeInTheDocument();
  });
});

describe("changing a chosen language", () => {
  it("typing over it replaces the name", async () => {
    mockFetch(routes());
    renderIntl(<SongForm prefill={parsePrefill({})} />);
    await screen.findByLabelText("Type");
    await pickLanguage(screen, "eng", /English/);
    await pickLanguage(screen, "mal", /Malayalam/);
    await waitFor(() => expect(screen.getByLabelText("Language")).toHaveValue("മലയാളം (Malayalam)"));
    // The box now holds exactly what was typed last, not the old name with the new letters after it.
    await userEvent.type(screen.getByLabelText("Language"), "en");
    expect(screen.getByLabelText("Language")).toHaveValue("en");
  });
});

describe("editing a song", () => {
  it("shows the same form filled in and sends only what changed", async () => {
    const { calls } = mockFetch(editRoutes({}, { "PATCH /api/v1/songs/s1": () => json(200, { id: "s1", slug: "kaatrin-mozhi", statuses: ["published"], kept_titles: [] }) }));
    renderIntl(<SongEdit songKey="s1" />);
    expect(await screen.findByLabelText("Name in English")).toHaveValue("Kaatrin Mozhi");
    expect(screen.getByLabelText("Type")).toHaveValue("film");
    expect(screen.getByText("Chithra")).toBeInTheDocument();
    // What the song already has is not marked as new.
    expect(screen.getByText("Mohanam")).toBeInTheDocument();
    expect(screen.queryByText("new")).not.toBeInTheDocument();
    // Nothing changed yet.
    await userEvent.click(screen.getByRole("button", { name: "Save changes" }));
    expect(await screen.findByText("Nothing has changed.")).toBeInTheDocument();

    await userEvent.type(screen.getByLabelText("Year"), "2007");
    await userEvent.type(screen.getByLabelText("Lyrics"), " 2");
    await userEvent.click(screen.getByRole("button", { name: "Save changes" }));
    await waitFor(() => expect(push).toHaveBeenCalledWith("/song/kaatrin-mozhi"));
    const sent = await sentBody(calls, "PATCH");
    expect(Object.keys(sent).sort()).toEqual(["expected_version", "lyrics", "year"]);
    expect(sent).toMatchObject({ expected_version: 4, year: 2007, lyrics: [{ contribution_id: "c1", expected_parent_revision_id: "r1", body: "ആദ്യ വരി 2" }] });
  });

  it("someone who did not create the song can only fill what is empty", async () => {
    mockFetch(editRoutes({ can_edit: false }));
    renderIntl(<SongEdit songKey="s1" />);
    expect(await screen.findByLabelText("Name in English")).toBeDisabled();
    expect(screen.getByLabelText("Type")).toBeDisabled();
    expect(await screen.findByLabelText(/^Name in മലയാളം/)).toBeDisabled();
    expect(screen.queryByLabelText("Singers")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Remove Chithra" })).not.toBeInTheDocument();
    expect(screen.getByLabelText("Music director")).toBeEnabled();
    expect(screen.getByLabelText("Year")).toBeEnabled();
  });

  it("adding to a song whose lyrics someone else wrote starts a translation, not a second original", async () => {
    mockFetch(editRoutes({ can_edit: false }, { "GET /api/v1/songs/s1/lyrics": () => json(200, { items: [{ ...lyric, revision_id: null }] }) }));
    renderIntl(<SongEdit songKey="s1" />);
    await userEvent.click(await screen.findByRole("button", { name: "Add a translation or transliteration" }));
    const added = screen.getByRole("group", { name: "Lyrics 1" });
    expect(within(added).getByRole("radio", { name: "Translation" })).toBeChecked();
    expect(within(added).getByLabelText("Language of this text")).toHaveValue("");
  });

  it("a stale version shows the conflict and reloads", async () => {
    mockFetch(editRoutes({}, { "PATCH /api/v1/songs/s1": () => problem(409, "version_conflict", { current_version: 5 }) }));
    renderIntl(<SongEdit songKey="s1" />);
    await userEvent.type(await screen.findByLabelText("Year"), "2007");
    await userEvent.click(screen.getByRole("button", { name: "Save changes" }));
    expect(await screen.findByText("Someone else changed this")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Load latest version" }));
    expect(await screen.findByLabelText("Year")).toHaveValue(null);
  });
});

const gita = { id: "w1", slug: "gita", title: "Bhagavad Gita", original_title: null, language: "ml", levels: ["Chapter"], hidden: false, version: 1, chapters: 1, tags: [], names: [] };
const two = { id: "c2", parent_id: null, depth: 1, number: 2, path: "2", title: "Sankhya", published: true, pending: 0 };
const libraryAccess = { can_manage: false, can_submit: false };
const chapterRoutes = {
  "GET /api/v1/library": () => json(200, { items: [gita], access: libraryAccess }),
  "GET /api/v1/library/works/gita": () => json(200, { work: gita, editions: [], sections: [two], access: libraryAccess }),
  "GET /api/v1/library/works/gita/section": () =>
    json(200, {
      work: gita,
      editions: [{ id: "e1", type: "original", language: "ml", script: "Mlym", dir: "ltr", name: "Text", source: "s", licence: "l", chapters: 1 }],
      trail: [two],
      children: [],
      published_editions: ["e1"],
      texts: [{ edition_id: "e1", revision_id: "r", preamble: null, verses: [{ from: 46, to: 46, text: "a" }, { from: 47, to: 48, text: "karma" }, { from: 49, to: 49, text: "yoga" }, { from: 50, to: 50, text: "z" }] }],
      used_in: [],
      access: libraryAccess,
    }),
};

describe("links to the Library", () => {
  it("are not mentioned while there is nothing to link to", async () => {
    mockFetch(routes());
    renderIntl(<SongForm prefill={parsePrefill({})} />);
    await screen.findByLabelText("Type");
    expect(screen.queryByRole("group", { name: "From the Library" })).not.toBeInTheDocument();
  });

  it("chooses verses, copies them into the lyrics and sends the link", async () => {
    const { calls } = mockFetch(routes({ ...chapterRoutes, "POST /api/v1/songs": () => json(201, { id: "s1", slug: "t", statuses: ["published"], kept_titles: [] }) }));
    renderIntl(<SongForm prefill={parsePrefill({})} />);
    await userEvent.selectOptions(await screen.findByLabelText("Type"), "non_film");
    await pickLanguage(screen, "eng", /English/);
    await userEvent.type(screen.getByLabelText("Name in English"), "T");
    const box = await screen.findByRole("group", { name: "From the Library" });
    await userEvent.selectOptions(within(box).getByLabelText("Work"), "gita");
    await userEvent.selectOptions(await within(box).findByLabelText("Chapter"), "2");
    await userEvent.selectOptions(await within(box).findByLabelText("First verse"), "47");
    await userEvent.selectOptions(within(box).getByLabelText("Last verse"), "49");
    await userEvent.selectOptions(within(box).getByLabelText("How the song uses it"), "based_on");
    await userEvent.click(within(box).getByRole("button", { name: "Add link" }));
    await userEvent.click(within(box).getByRole("button", { name: "Copy Bhagavad Gita 2.47–49 into the lyrics" }));
    // The verses fill the empty first set, in the passage's language.
    await waitFor(() => expect(screen.getByLabelText("Lyrics")).toHaveValue("karma\n\nyoga"));
    await submit();
    await screen.findByText("Your song is published.");
    expect(await sentBody(calls, "POST")).toMatchObject({
      passages: [{ section_id: "c2", verse_from: 47, verse_to: 49, relation: "based_on" }],
      lyrics: [{ type: "original", language: "mal", script: "Mlym", body: "karma\n\nyoga" }],
    });
  });

  it("asks which text to copy when a chapter has a translation too", async () => {
    const editions = [
      { id: "e1", type: "original", language: "ml", script: "Mlym", dir: "ltr", name: "Text", source: "s", licence: "l", chapters: 1 },
      { id: "e2", type: "translation", language: "en", script: "Latn", dir: "ltr", name: "Meaning", source: "s", licence: "l", chapters: 1 },
    ];
    const text = (edition_id: string, body: string) => ({ edition_id, revision_id: edition_id, preamble: null, verses: [{ from: 47, to: 47, text: body }] });
    mockFetch(
      routes({
        ...chapterRoutes,
        "GET /api/v1/library/works/gita/section": () =>
          json(200, { work: gita, editions, trail: [two], children: [], published_editions: ["e1", "e2"], texts: [text("e1", "karma"), text("e2", "Action")], used_in: [], access: libraryAccess }),
      }),
    );
    renderIntl(<SongForm prefill={parsePrefill({})} />);
    const box = await screen.findByRole("group", { name: "From the Library" });
    await userEvent.selectOptions(within(box).getByLabelText("Work"), "gita");
    await userEvent.selectOptions(await within(box).findByLabelText("Chapter"), "2");
    await userEvent.selectOptions(await within(box).findByLabelText("First verse"), "47");
    await userEvent.click(within(box).getByRole("button", { name: "Add link" }));
    await userEvent.click(within(box).getByRole("button", { name: "Copy Bhagavad Gita 2.47 into the lyrics" }));
    expect(screen.getByLabelText("Lyrics")).toHaveValue("");
    await userEvent.click(await within(box).findByRole("button", { name: "Translation · English" }));
    await waitFor(() => expect(screen.getByLabelText("Lyrics")).toHaveValue("Action"));
  });

  const linked = { section_id: "c2", verse_from: 47, verse_to: 47, relation: "uses", status: "ok", work: gita, trail: [two] };

  it("removes a link on the edit page, and sends nothing about links left alone", async () => {
    const { calls } = mockFetch(
      editRoutes({ passages: [linked] }, { ...chapterRoutes, "PATCH /api/v1/songs/s1": () => json(200, { id: "s1", slug: "kaatrin-mozhi", statuses: [], kept_titles: [] }) }),
    );
    renderIntl(<SongEdit songKey="s1" />);
    await userEvent.type(await screen.findByLabelText("Year"), "2007");
    await userEvent.click(screen.getByRole("button", { name: "Save changes" }));
    await waitFor(() => expect(push).toHaveBeenCalled());
    expect(await sentBody(calls, "PATCH")).not.toHaveProperty("passages");
    await userEvent.click(screen.getByRole("button", { name: "Remove the link to Bhagavad Gita 2.47" }));
    await userEvent.click(screen.getByRole("button", { name: "Save changes" }));
    await waitFor(async () => expect((await sentBody(calls, "PATCH")).passages).toEqual([]));
  });

  it("are fixed for someone who may not change them", async () => {
    mockFetch(editRoutes({ can_edit: false, passages: [linked], passages_open: false }, chapterRoutes));
    renderIntl(<SongEdit songKey="s1" />);
    const box = await screen.findByRole("group", { name: "From the Library" });
    expect(within(box).getByText("Bhagavad Gita 2.47")).toBeInTheDocument();
    expect(within(box).queryByRole("button", { name: /Remove the link/ })).not.toBeInTheDocument();
    expect(within(box).queryByLabelText("Work")).not.toBeInTheDocument();
  });
});
