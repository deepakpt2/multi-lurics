import { describe, expect, it } from "vitest";
import { LONG, PAGE, pageFromHash, paginate, withoutMarkers } from "./lyric-pages";

/** `count` stanzas of `lines` lines each. */
const verses = (count: number, lines = 4, word = "v") =>
  Array.from({ length: count }, (_, s) => Array.from({ length: lines }, (_, l) => `${word}${s + 1}.${l + 1}`).join("\n")).join("\n\n");
const lines = (text: string) => text.split("\n").filter((l) => l.trim());

describe("pages of a lyric", () => {
  it("leaves an ordinary song exactly as written", () => {
    const body = "\n  first line  \n\nsecond = line\n=\n== not closed\n";
    expect(paginate(body)).toEqual([{ name: null, text: body }]);
    expect(paginate(verses(LONG / 4))).toHaveLength(1);
  });

  it("starts a page at a named line, and at a bare line of equals signs", () => {
    expect(paginate("== Suprabhatam ==\n\nkausalya\n\n  ==Stotram==  \nkamala\n====\nlast")).toEqual([
      { name: "Suprabhatam", text: "kausalya" },
      { name: "Stotram", text: "kamala" },
      { name: null, text: "last" },
    ]);
    // Text before the first named line is a page of its own; a name with nothing under it is not a page.
    expect(paginate("opening\n== One ==\na\n== Empty ==\n").map((p) => p.name)).toEqual([null, "One"]);
    // One named part is shown under its name.
    expect(paginate("== Only ==\na")).toEqual([{ name: "Only", text: "a" }]);
    expect(paginate("== ==")).toEqual([{ name: null, text: "== ==" }]);
  });

  it("splits a very long text between stanzas, losing nothing", () => {
    const body = verses(30);
    const pages = paginate(body);
    expect(pages).toHaveLength(3);
    for (const p of pages) expect(lines(p.text).length).toBeLessThanOrEqual(PAGE);
    expect(pages.flatMap((p) => lines(p.text))).toEqual(lines(body));
    expect(pages[1].text.startsWith("v11.1")).toBe(true);
  });

  it("splits a long named part and keeps its name on each page", () => {
    const pages = paginate(`== Long ==\n${verses(25)}\n== Short ==\nend`);
    expect(pages.map((p) => p.name)).toEqual(["Long", "Long", "Long", "Short"]);
  });

  it("does not leave a few lines alone on a last page", () => {
    const pages = paginate(`${verses(20)}\n\nA\nB`);
    expect(pages).toHaveLength(2);
    expect(pages[1].text.endsWith("A\nB")).toBe(true);
  });

  it("cuts a text that has no blank lines", () => {
    const body = verses(1, 129);
    const pages = paginate(body);
    expect(pages.map((p) => lines(p.text).length)).toEqual([PAGE, PAGE, 49]);
    expect(pages.map((p) => p.text).join("\n")).toBe(body);
  });

  it("breaks a translation with the same stanzas where the main lyric breaks", () => {
    const main = `== One ==\n${verses(2)}\n\n== Two ==\n${verses(3, 4, "w")}`;
    const other = verses(5, 2, "t");
    const pages = paginate(other, main);
    expect(pages.map((p) => lines(p.text).length)).toEqual([4, 6]);
    expect(pages[1].text.startsWith("t3.1")).toBe(true);
    // A different number of stanzas: nothing to go by.
    expect(paginate(verses(4, 2, "t"), main)).toHaveLength(1);
    // Its own page lines win.
    expect(paginate("a\n====\nb", main)).toHaveLength(2);
    // A main lyric cut in the middle of a stanza cannot be matched.
    expect(paginate("t", verses(1, 130))).toHaveLength(1);
  });

  it("shows names plainly where text is not paged", () => {
    expect(withoutMarkers("== Stotram ==\nkamala\n====\nend")).toBe("Stotram\nkamala\n\nend");
  });

  it("reads the page from an address", () => {
    expect(pageFromHash("#page-3")).toBe(2);
    for (const no of ["", "#page-0", "#page-x", "#lyrics", "#page-99999"]) expect(pageFromHash(no)).toBeNull();
  });
});
