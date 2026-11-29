import type { components } from "@/api/schema";
import { parseCsv, toCsv } from "./csv";
import { apiOrigin } from "./seo";

type S = components["schemas"];
export type Work = S["LibraryWork"];
export type Section = S["LibrarySection"];
export type Edition = S["LibraryEdition"];
export type WorkView = S["LibraryWorkView"];
export type SectionView = S["LibrarySectionView"];
export type Verse = S["LibraryVerse"];
export type ChapterText = S["LibraryText"];
export type ImportEntry = S["LibraryImportEntry"];
export type ImportResult = S["LibraryImportResult"];
export type Passage = S["LibraryPassage"];
export type UsedIn = S["LibraryUsedIn"];

export const workPath = (work: string) => `/library/${work}`;
export const sectionPath = (work: string, path: string) => `/library/${work}/${path}`;

/** "Sarga 3": the level's own name and the section's number. */
export const sectionName = (levels: string[], s: Pick<Section, "depth" | "number">) => `${levels[s.depth - 1] ?? ""} ${s.number}`.trim();
/** "Kanda 1, Sarga 3" for a chapter with the sections above it. */
export const placeName = (levels: string[], trail: Section[]) => trail.map((s) => sectionName(levels, s)).join(", ");

export const isChapter = (work: Work, s: Pick<Section, "depth">) => s.depth === work.levels.length;

// ---------- links from songs ----------

/** How a song relates to a passage; the same list is validated by the API and the database. */
export const RELATIONS = ["uses", "based_on", "retells"] as const;
export type Relation = (typeof RELATIONS)[number];

/** "47", or "47–48" for a run of verses; empty for a whole chapter. */
export const verseRange = (from: number | null | undefined, to: number | null | undefined) =>
  from == null ? "" : to == null || to === from ? `${from}` : `${from}–${to}`;

/** "Bhagavad Gita 2.47": the work, the numbers down to the chapter, and the verses. */
export function passageLabel(p: Pick<Passage, "work" | "trail" | "verse_from" | "verse_to">) {
  const numbers = [...p.trail.map((s) => `${s.number}`), verseRange(p.verse_from, p.verse_to)].filter(Boolean);
  return `${p.work.title} ${numbers.join(".")}`;
}

/** The chapter, at the first linked verse when it is still there. */
export function passageHref(p: Pick<Passage, "work" | "trail" | "verse_from" | "status">) {
  const chapter = sectionPath(p.work.slug, p.trail[p.trail.length - 1]?.path ?? "");
  return p.status === "ok" && p.verse_from != null ? `${chapter}#v${p.verse_from}` : chapter;
}

/** The verses a link covers, verses printed together included; all of them for a whole chapter. */
export const versesIn = (verses: Verse[], from: number | null | undefined, to: number | null | undefined) =>
  from == null ? verses : verses.filter((v) => v.to >= from && v.from <= (to ?? from));

export type Loaded<T> = { ok: true; data: T } | { ok: false; status: number };

/** Server-side only. Always fresh: a publish or a take-down shows at once. */
export async function fetchLibrary<T>(path: string): Promise<Loaded<T>> {
  try {
    const res = await fetch(`${apiOrigin()}/api/v1/library${path}`, { cache: "no-store" });
    if (!res.ok) return { ok: false, status: res.status };
    return { ok: true, data: (await res.json()) as T };
  } catch {
    return { ok: false, status: 0 };
  }
}

/** The work's name as a reader of `locale` knows it; the English name when none is given for it. */
export const workName = (w: Pick<Work, "title" | "names">, locale: string) => w.names.find((n) => n.language === locale)?.name ?? w.title;

export const WORK_CATEGORIES = ["scripture", "epic", "purana", "hymns", "poetry", "commentary", "other"] as const;

export const fetchWork = (work: string) => fetchLibrary<WorkView>(`/works/${encodeURIComponent(work)}`);
/** `editions`: ids joined with ",", to read those texts instead of the usual one. */
export const fetchSection = (work: string, path: string, editions?: string) =>
  fetchLibrary<SectionView>(
    `/works/${encodeURIComponent(work)}/section?path=${encodeURIComponent(path)}${editions ? `&editions=${encodeURIComponent(editions)}` : ""}`,
  );

// ---------- several texts side by side ----------

/** Columns one request can fill. */
export const MAX_COLUMNS = 6;

export type Row = { from: number; to: number; cells: Verse[][] };

/**
 * Verses of several texts lined up by number: one row for each run of numbers that any of them prints
 * together. A cell holds that text's verses in the row, none when it lacks them.
 */
export function alignVerses(columns: (Verse[] | undefined)[]): Row[] {
  const ranges = columns.flatMap((c) => c ?? []).sort((a, b) => a.from - b.from || a.to - b.to);
  const rows: Row[] = [];
  for (const v of ranges) {
    const last = rows[rows.length - 1];
    if (last && v.from <= last.to) last.to = Math.max(last.to, v.to);
    else rows.push({ from: v.from, to: v.to, cells: [] });
  }
  for (const row of rows) row.cells = columns.map((c) => (c ?? []).filter((v) => v.from <= row.to && v.to >= row.from));
  return rows;
}

export async function fetchLibrarySitemap(page: number): Promise<S["LibrarySitemap"]> {
  const res = await fetch(`${apiOrigin()}/api/v1/library/sitemap?page=${page}`, { next: { revalidate: 300, tags: ["sitemap"] } });
  if (!res.ok) throw new Error(`library sitemap API answered ${res.status}`);
  return (await res.json()) as S["LibrarySitemap"];
}

// ---------- verses ----------

export type VerseProblem = { code: "no_verses" | "verse_order" | "empty_verse" | "verse_out_of_range"; verse?: number };
export type ParsedChapter = { preamble: string | null; verses: Verse[] };

const MARKER = /^\s*\[\s*(\d+)\s*(?:[-–]\s*(\d+)\s*)?\]\s*(.*)$/;
const MAX_VERSE = 100_000;

const block = (lines: string[]) => lines.join("\n").replace(/^(?:[ \t]*\n)+/, "").trimEnd();

/** The verses of a chapter's text, as the server reads them; used to preview what is being typed. */
export function parseVerses(body: string): ParsedChapter | VerseProblem {
  const out: ParsedChapter = { preamble: null, verses: [] };
  let open: { from: number; to: number } | null = null;
  let lines: string[] = [];
  let last = 0;
  const close = (): VerseProblem | null => {
    const text = block(lines.map((l) => l.trimEnd()));
    lines = [];
    if (!open) out.preamble = text || null;
    else if (!text) return { code: "empty_verse", verse: open.from };
    else out.verses.push({ ...open, text });
    return null;
  };
  for (const line of body.replace(/\r\n?/g, "\n").split("\n")) {
    const m = MARKER.exec(line);
    if (!m) {
      lines.push(line);
      continue;
    }
    const from = Number(m[1]);
    const to = m[2] === undefined ? from : Number(m[2]);
    if (from < 1 || from > MAX_VERSE || to < 1 || to > MAX_VERSE) return { code: "verse_out_of_range" };
    const problem = close();
    if (problem) return problem;
    if (from <= last || to < from) return { code: "verse_order", verse: from };
    last = to;
    open = { from, to };
    if (m[3]) lines.push(m[3]);
  }
  const problem = close();
  if (problem) return problem;
  return out.verses.length > 0 ? out : { code: "no_verses" };
}

// ---------- import files ----------

const FIXED = ["verse", "text", "title", "original_title"] as const;

/** One column per level, named after it ("kanda", "sarga"); `level1`… where a name cannot be a column. */
export function levelColumns(levels: string[]): string[] {
  const names = levels.map((l) => l.trim().toLowerCase().replace(/\s+/g, "_"));
  return names.map((n, i) => ((FIXED as readonly string[]).includes(n) || names.indexOf(n) !== names.lastIndexOf(n) || !n ? `level${i + 1}` : n));
}

export const importColumns = (levels: string[]) => [...levelColumns(levels), ...FIXED];

/** A small file that shows the shape: names for the outer sections, an opening line and two verses. */
export function importTemplate(levels: string[]): string {
  const at = (depth: number, rest: string[]) => [...levels.map((_, i) => (i < depth ? "1" : "")), ...rest];
  const rows = [
    importColumns(levels),
    ...levels.slice(0, -1).map((name, i) => at(i + 1, ["", "", `Name of ${name} 1`, ""])),
    at(levels.length, ["", "Opening line (optional)", `Name of ${levels[levels.length - 1]} 1`, ""]),
    at(levels.length, ["1", "Text of the first verse", "", ""]),
    at(levels.length, ["2-3", "Verses printed together", "", ""]),
  ];
  return toCsv(rows);
}

export type ParsedImport = {
  /** Sections in reading order, each after the one it belongs to. */
  entries: ImportEntry[];
  verses: number;
  /** Rows that could not be placed, by their line in the file (the header is line 1). */
  badRows: number[];
  missing: string[];
  ignored: string[];
};

const comparePaths = (a: number[], b: number[]) => {
  for (let i = 0; i < Math.min(a.length, b.length); i++) if (a[i] !== b[i]) return a[i] - b[i];
  return a.length - b.length;
};

export function parseLibraryImport(text: string, levels: string[]): ParsedImport {
  const [header = [], ...rows] = parseCsv(text);
  const names = header.map((h) => h.trim().toLowerCase().replace(/\s+/g, "_"));
  const wanted = levelColumns(levels);
  const at = wanted.map((w, i) => (names.includes(w) ? names.indexOf(w) : names.indexOf(`level${i + 1}`)));
  const column = (n: (typeof FIXED)[number]) => names.indexOf(n);
  const used = new Set([...at, ...FIXED.map(column)]);
  const out: ParsedImport = {
    entries: [],
    verses: 0,
    badRows: [],
    missing: [...wanted.filter((_, i) => at[i] < 0), ...(["verse", "text"] as const).filter((n) => column(n) < 0)],
    ignored: header.filter((_, i) => !used.has(i)).map((h) => h.trim()).filter(Boolean),
  };
  if (out.missing.length > 0) return out;
  const found = new Map<string, ImportEntry>();
  rows.forEach((row, index) => {
    const cell = (i: number) => (i < 0 ? "" : (row[i] ?? "").trim());
    const numbers = at.map(cell);
    const depth = numbers.findIndex((n) => n === "");
    const path = depth < 0 ? numbers : numbers.slice(0, depth);
    const gap = depth >= 0 && numbers.slice(depth).some((n) => n !== "");
    if (path.length === 0 || gap || !path.every((n) => /^\d{1,6}$/.test(n))) {
      out.badRows.push(index + 2);
      return;
    }
    const key = path.map(Number).join(".");
    let entry = found.get(key);
    if (!entry) {
      entry = { path: path.map(Number), verses: [] };
      found.set(key, entry);
    }
    const verse = cell(column("verse"));
    // The text keeps its own line breaks; only the ends are trimmed.
    const body = (row[column("text")] ?? "").trim();
    entry.title ||= cell(column("title")) || undefined;
    entry.original_title ||= cell(column("original_title")) || undefined;
    if (verse) {
      entry.verses!.push({ number: verse, text: body });
      out.verses += 1;
    } else if (body) entry.preamble = entry.preamble ? `${entry.preamble}\n${body}` : body;
  });
  out.entries = [...found.values()].sort((a, b) => comparePaths(a.path, b.path));
  return out;
}

/** Splits an import into requests the server accepts: at most 100 sections and about 2 million characters. */
export function importBatches(entries: ImportEntry[], max = 100, size = 2_000_000): ImportEntry[][] {
  const batches: ImportEntry[][] = [];
  let batch: ImportEntry[] = [];
  let length = 0;
  for (const e of entries) {
    const n = JSON.stringify(e).length;
    if (batch.length > 0 && (batch.length >= max || length + n > size)) {
      batches.push(batch);
      batch = [];
      length = 0;
    }
    batch.push(e);
    length += n;
  }
  if (batch.length > 0) batches.push(batch);
  return batches;
}
