import type { components } from "@/api/schema";
import type { Chosen } from "@/components/contribute/name-picker";
import { passageLabel, type Relation } from "./library";

type S = components["schemas"];

/** The three types of song; the same list is validated by the API and the database. */
export const SONG_TYPES = ["film", "non_film", "devotional"] as const satisfies readonly S["SongCategory"][];
export type SongType = (typeof SONG_TYPES)[number];
export const RELIGIONS = ["hindu", "sikh", "buddhist", "jain", "christian", "muslim", "other"] as const;
/** Kinds of devotional piece; the same list is validated by the API and the database. */
export const DEVOTIONAL_FORMS = [
  "bhajan", "kirtan", "stotra", "stuti", "aarti", "mantra", "shloka", "chalisa", "ashtakam", "sahasranamam",
  "suprabhatam", "keerthanam", "namavali", "abhang", "shabad", "qawwali", "naat", "hamd", "marsiya", "hymn",
  "psalm", "carol", "gospel", "sutta", "other",
] as const;

export const LYRIC_TYPES = ["original", "translation", "transliteration"] as const satisfies readonly S["ContributionType"][];
export type LyricType = (typeof LYRIC_TYPES)[number];

/** The language code the site treats as English. */
export const ENGLISH = "eng";

/**
 * One set of lyrics on the form. With a `contributionId` it already exists and only its text can change.
 * `title` is the song's name in this lyric's language, when that is neither English nor the song's own.
 */
export type Block = {
  key: string;
  type: LyricType;
  /** ISO 639-3 code (a saved lyric keeps the tag it was stored with). */
  language: string;
  /** While no language is chosen, the lyrics are in the song's language (the first set on a new song). */
  followsSong?: boolean;
  script: string;
  body: string;
  title: string;
  contributionId?: string;
  revisionId?: string;
};

/** A link to a passage of the Library. `work` and `path` are the chapter's address; `label` is what the form calls the link. */
export type DraftPassage = { sectionId: string; work: string; path: string; verseFrom: number | null; verseTo: number | null; relation: Relation; label: string };

/** Everything the song form holds. */
export type Draft = {
  category: SongType | "";
  /** ISO 639-3 code. */
  language: string;
  /** The name in English. */
  title: string;
  /** The name in the song's own language. */
  originalTitle: string;
  singers: Chosen[];
  composers: Chosen[];
  lyricists: Chosen[];
  album: Chosen[];
  year: string;
  religion: string;
  deity: Chosen[];
  form: string;
  source: string;
  occasions: string;
  raga: Chosen[];
  tags: Chosen[];
  youtube: string;
  passages: DraftPassage[];
  blocks: Block[];
};

export type DraftKey = keyof Draft;

export const EMPTY_DRAFT: Draft = {
  category: "",
  language: "",
  title: "",
  originalTitle: "",
  singers: [],
  composers: [],
  lyricists: [],
  album: [],
  year: "",
  religion: "",
  deity: [],
  form: "",
  source: "",
  occasions: "",
  raga: [],
  tags: [],
  youtube: "",
  passages: [],
  blocks: [],
};

export type Prefill = {
  values: Partial<Draft>;
  /** Fields that came from the page the contributor was on, so they are shown but not editable. */
  locked: ReadonlySet<DraftKey>;
};

type Query = Record<string, string | string[] | undefined>;
const one = (q: Query, k: string) => (Array.isArray(q[k]) ? q[k]![0] : q[k])?.trim() || undefined;

/**
 * What a page that links here already knows. `album=<id>&album_name=Kireedam`, `singer=<id>&singer_name=…`
 * (also composer, lyricist), or plain values for raga, deity, tag, category, form, religion, language, year,
 * source and occasions. What is given is locked: adding a song to an album means that album, not another one.
 */
export function parsePrefill(q: Query): Prefill {
  const ref = (k: string): Chosen[] => {
    const id = one(q, k);
    const name = one(q, `${k}_name`);
    return id && name ? [{ id, name, locked: true }] : [];
  };
  const text = (k: string): Chosen[] => {
    const v = one(q, k);
    return v ? [{ name: v, locked: true }] : [];
  };
  const asked = one(q, "category");
  const devotional = ["form", "religion", "deity", "source", "occasions"].some((k) => one(q, k));
  const category = devotional ? "devotional" : SONG_TYPES.find((c) => c === asked);
  const found: Partial<Draft> = {
    category,
    language: one(q, "language"),
    album: ref("album"),
    singers: ref("singer"),
    composers: ref("composer"),
    lyricists: ref("lyricist"),
    raga: text("raga"),
    deity: text("deity"),
    tags: text("tag"),
    form: one(q, "form"),
    religion: one(q, "religion"),
    year: one(q, "year"),
    source: one(q, "source"),
    occasions: one(q, "occasions"),
  };
  const values = Object.fromEntries(Object.entries(found).filter(([, v]) => v !== undefined && v.length > 0)) as Partial<Draft>;
  // Occasions are a list typed in one box: the page's one is filled in, and others can be added.
  return { values, locked: new Set((Object.keys(values) as DraftKey[]).filter((k) => k !== "occasions")) };
}

/** The address of the contribution form, pre-filled from a page's own metadata. */
export function contributeHref(params: Record<string, string | undefined>) {
  const q = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) if (v) q.set(k, v);
  const s = q.toString();
  return s ? `/contribute?${s}` : "/contribute";
}

/** The form filled with a saved song and the lyrics the caller may revise. */
export function draftOf(song: S["SongDetail"], lyrics: S["SongLyric"][] = []): Draft {
  const people = (role: S["CreditRole"]) => song.credits.filter((c) => c.role === role).map((c) => ({ id: c.artist_id, name: c.artist_name }));
  const named = (name: string | null | undefined) => (name ? [{ name, saved: true }] : []);
  return {
    category: song.category,
    language: song.language,
    title: song.title,
    originalTitle: song.original_title ?? "",
    singers: people("singer"),
    composers: people("composer"),
    lyricists: people("lyricist"),
    album: song.album ? [{ id: song.album.id, name: song.album.title }] : [],
    year: song.year != null ? String(song.year) : "",
    religion: song.religion ?? "",
    deity: named(song.deity),
    form: song.devotional_form ?? "",
    source: song.source_work ?? "",
    occasions: song.occasions.join(", "),
    raga: named(song.raga),
    tags: song.tags.map((name) => ({ name, saved: true })),
    youtube: song.youtube_id ? `https://youtu.be/${song.youtube_id}` : "",
    passages: song.passages.map((p) => ({
      sectionId: p.section_id,
      work: p.work.slug,
      path: p.trail[p.trail.length - 1]?.path ?? "",
      verseFrom: p.verse_from ?? null,
      verseTo: p.verse_to ?? null,
      relation: p.relation as Relation,
      label: passageLabel(p),
    })),
    blocks: lyrics
      .filter((l) => l.revision_id)
      .map((l) => ({
        key: l.contribution.id,
        contributionId: l.contribution.id,
        revisionId: l.revision_id!,
        type: l.contribution.type,
        language: l.contribution.language,
        script: l.contribution.script,
        body: l.body,
        title: "",
      })),
  };
}

const ref = (c: Chosen) => ({ id: c.id ?? null, name: c.name, create_new: c.createNew ?? false });
const list = (s: string) => s.split(/[,;،]/).map((x) => x.trim()).filter(Boolean);
const year = (s: string) => (s.trim() === "" ? null : Number(s));
const optional = (s: string) => s.trim() || null;

/** A new lyric as the API takes it. A blank language means the song's. */
export const buildLyric = (b: Block): S["LyricBlock"] => ({
  contribution_id: null,
  expected_parent_revision_id: null,
  note: null,
  type: b.type,
  language: b.language,
  script: b.script,
  body: b.body,
  title: b.language && b.language !== ENGLISH ? b.title.trim() : "",
});

/** New text for a saved lyric: only the text counts; the server ignores the rest. */
const revision = (b: Block): S["LyricBlock"] => ({ ...buildLyric(b), contribution_id: b.contributionId ?? null, expected_parent_revision_id: b.revisionId ?? null });

/** Every detail in the shape the API takes. Devotional-only fields only go with devotional songs. */
function details(d: Draft) {
  const devotional = d.category === "devotional";
  return {
    category: d.category as SongType,
    language: d.language,
    title: d.title.trim(),
    original_title: optional(d.originalTitle),
    singers: d.singers.map(ref),
    composers: d.composers.map(ref),
    lyricists: d.lyricists.map(ref),
    album: d.album[0] ? ref(d.album[0]) : null,
    year: year(d.year),
    religion: devotional ? optional(d.religion) : null,
    deity: devotional ? (d.deity[0]?.name ?? null) : null,
    devotional_form: devotional ? optional(d.form) : null,
    source_work: devotional ? optional(d.source) : null,
    occasions: devotional ? list(d.occasions) : [],
    raga: d.raga[0]?.name ?? null,
    tags: d.tags.map((t) => t.name),
    youtube: optional(d.youtube),
    passages: d.passages.map((p) => ({ section_id: p.sectionId, verse_from: p.verseFrom, verse_to: p.verseTo, relation: p.relation })),
  };
}

/** The request that makes a new song. Lyrics without text are left out. */
export function buildSubmission(d: Draft, allowDuplicate = false): S["SongCreate"] {
  return { ...details(d), lyrics: d.blocks.filter((b) => b.body.trim() !== "").map(buildLyric), allow_duplicate: allowDuplicate };
}

/**
 * The request that saves changes: only what differs from `before`, so a field nobody touched is never
 * overwritten (and filling in blanks is never refused because of something that stayed the same).
 */
export function buildPatch(before: Draft, d: Draft, version: number): S["SongPatch"] {
  const was = details(before);
  const now = details(d);
  const changed = Object.fromEntries(
    (Object.keys(now) as (keyof typeof now)[]).filter((k) => JSON.stringify(was[k]) !== JSON.stringify(now[k])).map((k) => [k, now[k]]),
  ) as S["SongPatch"];
  const lyrics = d.blocks.flatMap((b): S["LyricBlock"][] => {
    if (!b.contributionId) return b.body.trim() === "" ? [] : [buildLyric(b)];
    const old = before.blocks.find((x) => x.contributionId === b.contributionId);
    return old && old.body === b.body ? [] : [revision(b)];
  });
  return { ...changed, expected_version: version, ...(lyrics.length > 0 ? { lyrics } : {}) };
}

/** Required fields that are still blank, in the order they appear on the form. */
export type Gap = "category" | "language" | "title" | "originalTitle" | "religion" | "lyrics" | "lyricLanguage";
export function gaps(d: Draft, isNew: boolean): Gap[] {
  const out: Gap[] = [];
  if (!d.category) out.push("category");
  if (!d.language) out.push("language");
  if (!d.title.trim()) out.push("title");
  if (d.language && d.language !== ENGLISH && d.language !== "en" && !d.originalTitle.trim()) out.push("originalTitle");
  if (d.category === "devotional" && !d.religion) out.push("religion");
  const written = d.blocks.filter((b) => b.body.trim() !== "");
  if ((isNew && written.length === 0) || d.blocks.some((b) => b.contributionId && !b.body.trim())) out.push("lyrics");
  if (written.some((b) => !b.language && !b.followsSong)) out.push("lyricLanguage");
  return out;
}

/**
 * Where "add a song here" goes from the page of one value (a film, a singer, a raga…): the same form,
 * with that value filled in and fixed.
 */
export function prefillFor(facet: string, slug: string, name: string, id?: string | null) {
  const person = (k: string) => (id ? { [k]: id, [`${k}_name`]: name } : {});
  switch (facet) {
    case "album":
      return contributeHref(person("album"));
    case "singer":
    case "artist":
      return contributeHref(person("singer"));
    case "composer":
    case "lyricist":
      return contributeHref(person(facet));
    case "raga":
    case "deity":
    case "tag":
      return contributeHref({ [facet]: name });
    case "form":
    case "religion":
      return contributeHref({ [facet]: slug });
    case "category":
      return contributeHref({ category: slug });
    case "language":
      return contributeHref({ language: slug });
    case "year":
    case "source":
      return contributeHref({ [facet]: name });
    case "occasion":
      return contributeHref({ occasions: name });
    default:
      return contributeHref({});
  }
}
