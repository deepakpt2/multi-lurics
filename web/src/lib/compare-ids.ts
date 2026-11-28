/** Shared by the compare page (server) and its panels (browser), so it cannot live in a "use client" file. */
export const MAX_PANELS = 4;

/** The URL carries contribution ids and nothing else; lyric text never goes into an address. */
export function parseIds(raw: string | null | undefined): string[] {
  return (raw ?? "")
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean)
    .slice(0, MAX_PANELS);
}
