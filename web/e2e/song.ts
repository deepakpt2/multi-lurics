import { EMPTY_DRAFT, buildSubmission, type Draft } from "@/lib/contribute";

/** A complete new-song request (English, non-film, one set of lyrics), built the way the form builds it. */
export const newSong = (over: Partial<Draft> = {}) =>
  buildSubmission({
    ...EMPTY_DRAFT,
    category: "non_film",
    language: "eng",
    title: "Work",
    blocks: [{ key: "1", type: "original", language: "", followsSong: true, script: "", body: "first line", title: "" }],
    ...over,
  });
