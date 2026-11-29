/**
 * Long lyrics (a suprabhatam, a stotram) are read a page at a time. A line such as `== Stotram ==` starts a
 * new page with that name; a line of four or more "=" starts one without a name. A long stretch without
 * such lines is split between stanzas. Only reading views use this: the stored text is never changed.
 */

export type LyricPage = { name: string | null; text: string };

/** A stretch with more lines of text than this is split. */
export const LONG = 80;
/** About how many lines of text a split page holds. */
export const PAGE = 40;
/** A stanza longer than this is cut, so a text without blank lines still has pages. */
const LONG_STANZA = 60;
/** A last page shorter than this joins the one before it. */
const SHORT_END = 10;

const MARKER = /^\s*={2,}\s*(.*?)\s*={2,}\s*$/;

/** Whether the text says where its pages start. */
export const hasPageLines = (body: string) => body.split("\n").some((line) => MARKER.test(line));

/** The text with each page line replaced by its name (a blank line when it has none). */
export const withoutMarkers = (body: string) =>
  body
    .split("\n")
    .map((line) => {
      const m = MARKER.exec(line);
      return m ? m[1] : line;
    })
    .join("\n");

type Part = { name: string | null; lines: string[] };
/** Lines `start` up to `end` of a part, and how many of them have text. */
type Span = { start: number; end: number; size: number };
/** One page: a run of a part's lines, and the stanzas (by number in the whole text) it holds. */
type Cut = { part: Part; spans: Span[]; stanzas: number[] };

function partsOf(body: string): { parts: Part[]; marked: boolean } {
  const parts: Part[] = [{ name: null, lines: [] }];
  let marked = false;
  for (const line of body.split("\n")) {
    const m = MARKER.exec(line);
    if (m) {
      marked = true;
      parts.push({ name: m[1] || null, lines: [] });
    } else parts[parts.length - 1].lines.push(line);
  }
  return { parts: parts.filter((p) => p.lines.some((l) => l.trim())), marked };
}

/** Runs of lines with text between blank lines. */
function stanzasOf(lines: string[]): Span[] {
  const out: Span[] = [];
  let start = -1;
  for (let i = 0; i <= lines.length; i++) {
    const text = i < lines.length && lines[i].trim() !== "";
    if (text && start < 0) start = i;
    if (!text && start >= 0) {
      out.push({ start, end: i, size: i - start });
      start = -1;
    }
  }
  return out;
}

const sizeOf = (c: Cut) => c.spans.reduce((n, s) => n + s.size, 0);
const textOf = (c: Cut) => c.part.lines.slice(c.spans[0].start, c.spans[c.spans.length - 1].end).join("\n");
const pageOf = (c: Cut, name: string | null): LyricPage => ({ name, text: textOf(c) });

/** The pages of one part; `first` numbers its first stanza. */
function cutsOf(part: Part, first: number): Cut[] {
  const stanzas = stanzasOf(part.lines);
  const long = stanzas.reduce((n, s) => n + s.size, 0) > LONG;
  const out: Cut[] = [];
  let open: Cut | null = null;
  stanzas.forEach((s, i) => {
    const spans: Span[] = [];
    if (long && s.size > LONG_STANZA) {
      for (let at = s.start; at < s.end; at += PAGE) {
        const end = Math.min(s.end, at + PAGE);
        spans.push({ start: at, end, size: end - at });
      }
    } else spans.push(s);
    for (const span of spans) {
      if (!open || (long && sizeOf(open) + span.size > PAGE)) {
        open = { part, spans: [], stanzas: [] };
        out.push(open);
      }
      open.spans.push(span);
      if (!open.stanzas.includes(first + i)) open.stanzas.push(first + i);
    }
  });
  const last = out[out.length - 1];
  if (out.length > 1 && sizeOf(last) < SHORT_END) {
    out.pop();
    const before = out[out.length - 1];
    before.spans.push(...last.spans);
    before.stanzas.push(...last.stanzas.filter((n) => !before.stanzas.includes(n)));
  }
  return out;
}

function layout(body: string) {
  const { parts, marked } = partsOf(body);
  const cuts: Cut[] = [];
  const stanzas: { part: Part; span: Span }[] = [];
  for (const part of parts) {
    cuts.push(...cutsOf(part, stanzas.length));
    stanzas.push(...stanzasOf(part.lines).map((span) => ({ part, span })));
  }
  return { cuts, stanzas, marked };
}

/**
 * The pages of a lyric. One page means "show it as it is". `lead` is the song's main lyric: a translation
 * or transliteration without page lines of its own, with the same number of stanzas, breaks where the lead
 * does, so columns read side by side stay together.
 */
export function paginate(body: string, lead?: string): LyricPage[] {
  const own = layout(body);
  if (!own.marked && lead !== undefined && lead !== body) {
    const main = layout(lead);
    const counts = main.cuts.map((c) => c.stanzas.length);
    // A stanza cut across two pages cannot be matched.
    const whole = counts.reduce((a, b) => a + b, 0) === main.stanzas.length;
    if (main.cuts.length > 1 && whole && own.stanzas.length === main.stanzas.length) {
      const lines = body.split("\n");
      let at = 0;
      return counts.map((n) => {
        const from = own.stanzas[at].span.start;
        at += n;
        return { name: null, text: lines.slice(from, own.stanzas[at - 1].span.end).join("\n") };
      });
    }
  }
  if (own.cuts.length === 0 || (own.cuts.length === 1 && !own.marked)) return [{ name: null, text: body }];
  return own.cuts.map((c) => pageOf(c, c.part.name));
}

/** The page named by an address ending `#page-3`, counted from 0; `null` when it names none. */
export function pageFromHash(hash: string): number | null {
  const m = /^#page-([1-9]\d{0,3})$/.exec(hash);
  return m ? Number(m[1]) - 1 : null;
}
