import { describe, expect, it } from "vitest";
import { EMPTY_DRAFT, buildPatch, buildSubmission, contributeHref, gaps, parsePrefill, prefillFor, type Block, type Draft } from "./contribute";

describe("prefill", () => {
  it("an album page locks the album; a deity page makes it devotional with the deity locked", () => {
    const a = parsePrefill({ album: "al1", album_name: "Kireedam" });
    expect(a.values.album).toEqual([{ id: "al1", name: "Kireedam", locked: true }]);
    expect([...a.locked]).toEqual(["album"]);
    const y = parsePrefill({ year: "1989" });
    expect([y.values.year, y.locked.has("year")]).toEqual(["1989", true]);
    const o = parsePrefill({ occasions: "Vishu" });
    expect([o.values.category, o.values.occasions, o.locked.has("occasions")]).toEqual(["devotional", "Vishu", false]);
    expect(prefillFor("occasion", "vishu", "Vishu")).toBe("/contribute?occasions=Vishu");
    expect(prefillFor("source", "x-purana", "X Purana")).toBe("/contribute?source=X+Purana");
    const d = parsePrefill({ deity: "Hanuman", form: "chalisa" });
    expect(d.values.category).toBe("devotional");
    expect(d.values.deity).toEqual([{ name: "Hanuman", locked: true }]);
    expect([...d.locked].sort()).toEqual(["category", "deity", "form"]);
  });
  it("ignores half-given references and unknown types, and locks nothing without a value", () => {
    const p = parsePrefill({ singer: "x", category: "mainstream" });
    expect(p.values).toEqual({});
    expect(p.locked.size).toBe(0);
  });
  it("builds the address from what a page knows", () => {
    expect(contributeHref({ album: "a b", album_name: "Ki ree", year: undefined })).toBe("/contribute?album=a+b&album_name=Ki+ree");
    expect(contributeHref({})).toBe("/contribute");
    expect(prefillFor("category", "non_film", "Non-film")).toBe("/contribute?category=non_film");
  });
});

const block = (over: Partial<Block> = {}): Block => ({ key: "1", type: "original", language: "", followsSong: true, script: "", body: "kannum", title: "", ...over });
const draft = (over: Partial<Draft> = {}): Draft => ({
  ...EMPTY_DRAFT,
  category: "film", language: "mal", title: " Kannum ", originalTitle: "കണ്ണും", year: "1989",
  album: [{ id: "al1", name: "Kireedam" }], singers: [{ name: "Chithra" }, { name: "Johnson", createNew: true }],
  religion: "hindu", deity: [{ name: "Hanuman" }], form: "bhajan", source: "x", occasions: "a, b", tags: [{ name: "duet" }], youtube: " https://youtu.be/dQw4w9WgXcQ ",
  blocks: [block(), block({ key: "2", type: "translation", language: "eng", followsSong: false, body: "  " })],
  ...over,
});

describe("what is still missing", () => {
  it("names the required fields in form order", () => {
    expect(gaps({ ...EMPTY_DRAFT, blocks: [block({ body: "" })] }, true)).toEqual(["category", "language", "title", "lyrics"]);
    expect(gaps(draft({ originalTitle: "", category: "devotional", religion: "" }), true)).toEqual(["originalTitle", "religion"]);
  });
  it("an English song needs no second name; an added set of lyrics needs its language", () => {
    expect(gaps(draft({ language: "eng", originalTitle: "" }), true)).toEqual([]);
    expect(gaps(draft({ blocks: [block(), block({ key: "2", followsSong: false })] }), true)).toEqual(["lyricLanguage"]);
  });
  it("an edit needs no new lyrics, but saved ones cannot be emptied", () => {
    expect(gaps(draft({ blocks: [] }), false)).toEqual([]);
    expect(gaps(draft({ blocks: [block({ contributionId: "c1", body: " " })] }), false)).toEqual(["lyrics"]);
  });
});

describe("submission", () => {
  it("sends ids for chosen things and names for new ones, drops blank lyrics and devotional-only fields", () => {
    const s = buildSubmission(draft());
    expect(s).toMatchObject({
      title: "Kannum", original_title: "കണ്ണും", category: "film", language: "mal", year: 1989,
      album: { id: "al1", name: "Kireedam", create_new: false },
      singers: [{ id: null, name: "Chithra", create_new: false }, { id: null, name: "Johnson", create_new: true }],
      religion: null, deity: null, devotional_form: null, source_work: null, occasions: [], raga: null, tags: ["duet"], youtube: "https://youtu.be/dQw4w9WgXcQ", allow_duplicate: false,
    });
    expect(s.lyrics).toHaveLength(1);
    expect(s.lyrics![0]).toMatchObject({ type: "original", language: "", body: "kannum", title: "" });
  });
  it("keeps devotional fields for a devotional song", () => {
    expect(buildSubmission(draft({ category: "devotional" }), true)).toMatchObject({ religion: "hindu", deity: "Hanuman", devotional_form: "bhajan", source_work: "x", occasions: ["a", "b"], allow_duplicate: true });
  });
});

describe("changes to a saved song", () => {
  const saved = draft({ blocks: [block({ key: "c1", contributionId: "c1", revisionId: "r1", followsSong: false, language: "ml" })] });
  it("sends nothing that did not change", () => {
    expect(buildPatch(saved, saved, 3)).toEqual({ expected_version: 3 });
  });
  it("sends changed and cleared fields, new text of a saved lyric, and new lyrics", () => {
    const next = { ...saved, year: "", tags: [], blocks: [{ ...saved.blocks[0], body: "kannum 2" }, block({ key: "n", language: "eng", followsSong: false, type: "translation", body: "eyes" })] };
    const p = buildPatch(saved, next, 3);
    expect(Object.keys(p).sort()).toEqual(["expected_version", "lyrics", "tags", "year"]);
    expect(p).toMatchObject({ year: null, tags: [] });
    expect(p.lyrics).toMatchObject([
      { contribution_id: "c1", expected_parent_revision_id: "r1", body: "kannum 2" },
      { contribution_id: null, type: "translation", language: "eng", body: "eyes" },
    ]);
  });
  it("leaving 'devotional' clears the devotional details", () => {
    const was = draft({ category: "devotional", blocks: [] });
    expect(buildPatch(was, { ...was, category: "non_film" }, 1)).toMatchObject({ category: "non_film", religion: null, deity: null, devotional_form: null, source_work: null, occasions: [] });
  });
});
