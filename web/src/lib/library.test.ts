import { describe, expect, it } from "vitest";
import { importBatches, importColumns, importTemplate, levelColumns, parseLibraryImport, parseVerses } from "./library";

describe("verses as typed", () => {
  it("are divided like the server divides them", () => {
    expect(parseVerses("अथ\r\n\r\n[1]\r\nतपः\r\nस्वाध्याय\r\n[2-3] नारदं\n\n[see below]\n")).toEqual({
      preamble: "अथ",
      verses: [
        { from: 1, to: 1, text: "तपः\nस्वाध्याय" },
        { from: 2, to: 3, text: "नारदं\n\n[see below]" },
      ],
    });
  });

  it("say what is wrong, and where", () => {
    expect(parseVerses("plain words")).toEqual({ code: "no_verses" });
    expect(parseVerses("[2]\nb\n[1]\na")).toEqual({ code: "verse_order", verse: 1 });
    expect(parseVerses("[4-2]\na")).toEqual({ code: "verse_order", verse: 4 });
    expect(parseVerses("[1]\n\n[2]\nb")).toEqual({ code: "empty_verse", verse: 1 });
    expect(parseVerses("[1]\na\n[2]")).toEqual({ code: "empty_verse", verse: 2 });
    expect(parseVerses("[0]\na")).toEqual({ code: "verse_out_of_range" });
  });
});

describe("an import file", () => {
  const levels = ["Kanda", "Sarga"];

  it("has a column per level, named after it where it can be", () => {
    expect(importColumns(levels)).toEqual(["kanda", "sarga", "verse", "text", "title", "original_title"]);
    expect(levelColumns(["Text", "Part", "Part", "Verse"])).toEqual(["level1", "level2", "level3", "level4"]);
  });

  it("becomes sections in reading order, each with its verses", () => {
    const file = [
      "Kanda,Sarga,Verse,Text,Title,Notes",
      '1,2,1,"two\nlines",,x',
      "1,,,,Bala Kanda,",
      "1,1,,Opening,Narada,",
      "1,1,1,a,,",
      "1,1,2-3,b,,",
    ].join("\r\n");
    const p = parseLibraryImport(file, levels);
    expect(p).toMatchObject({ verses: 3, badRows: [], missing: [], ignored: ["Notes"] });
    expect(p.entries).toEqual([
      { path: [1], verses: [], title: "Bala Kanda" },
      { path: [1, 1], title: "Narada", preamble: "Opening", verses: [{ number: "1", text: "a" }, { number: "2-3", text: "b" }] },
      { path: [1, 2], verses: [{ number: "1", text: "two\nlines" }] },
    ]);
  });

  it("names the rows it cannot place and the columns it lacks", () => {
    expect(parseLibraryImport("chapter,verse\n1,1", ["Chapter"]).missing).toEqual(["text"]);
    expect(parseLibraryImport("kanda,verse,text\n1,1,a", levels).missing).toEqual(["sarga"]);
    const p = parseLibraryImport("kanda,sarga,verse,text\n,1,1,a\none,1,1,a\n,,1,a\n2,1,1,ok", levels);
    expect(p.badRows).toEqual([2, 3, 4]);
    expect(p.entries.map((e) => e.path)).toEqual([[2, 1]]);
  });

  it("is offered as a template that reads back", () => {
    for (const l of [["Chapter"], ["Kanda", "Sarga"]]) {
      const p = parseLibraryImport(importTemplate(l), l);
      expect(p).toMatchObject({ badRows: [], missing: [], ignored: [], verses: 2 });
      expect(p.entries).toHaveLength(l.length);
      expect(p.entries.at(-1)).toMatchObject({ preamble: "Opening line (optional)" });
    }
  });

  it("is sent in requests the server accepts", () => {
    const entries = Array.from({ length: 250 }, (_, i) => ({ path: [i + 1], verses: [{ number: "1", text: "a" }] }));
    expect(importBatches(entries).map((b) => b.length)).toEqual([100, 100, 50]);
    expect(importBatches(entries.slice(0, 3), 100, 10).map((b) => b.length)).toEqual([1, 1, 1]);
  });
});
