/** A song's one address, made from its English name. */
export const songPath = (slug: string) => `/song/${encodeURIComponent(slug)}`;
