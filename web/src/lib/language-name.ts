/**
 * The app's own languages (see the migrations that seed them): tag → [ISO 639-3, English name]. Browsers
 * differ in which languages they can name (many phones print "sa" for Sanskrit), so names never rest on
 * the browser alone.
 */
export const APP_LANGUAGES: Record<string, readonly [iso3: string, name: string]> = {
  en: ["eng", "English"], ar: ["ara", "Arabic"], ml: ["mal", "Malayalam"], ta: ["tam", "Tamil"], hi: ["hin", "Hindi"], te: ["tel", "Telugu"],
  kn: ["kan", "Kannada"], bn: ["ben", "Bengali"], ur: ["urd", "Urdu"], fa: ["fas", "Persian"], he: ["heb", "Hebrew"], fr: ["fra", "French"],
  es: ["spa", "Spanish"], de: ["deu", "German"], ja: ["jpn", "Japanese"], ko: ["kor", "Korean"], zh: ["zho", "Chinese"], ru: ["rus", "Russian"],
  pt: ["por", "Portuguese"], it: ["ita", "Italian"], tr: ["tur", "Turkish"], sa: ["san", "Sanskrit"], pa: ["pan", "Punjabi"], mr: ["mar", "Marathi"],
  gu: ["guj", "Gujarati"], si: ["sin", "Sinhala"], el: ["ell", "Greek"], hy: ["hye", "Armenian"], ka: ["kat", "Georgian"], am: ["amh", "Amharic"],
  th: ["tha", "Thai"], ne: ["nep", "Nepali"], sw: ["swa", "Swahili"], sr: ["srp", "Serbian"], or: ["ory", "Odia"], as: ["asm", "Assamese"],
  kok: ["kok", "Konkani"], sd: ["snd", "Sindhi"], ks: ["kas", "Kashmiri"], mai: ["mai", "Maithili"], bho: ["bho", "Bhojpuri"], doi: ["doi", "Dogri"],
  mni: ["mni", "Meitei"], sat: ["sat", "Santali"], brx: ["brx", "Bodo"], tcy: ["tcy", "Tulu"], raj: ["raj", "Rajasthani"],
  hne: ["hne", "Chhattisgarhi"], awa: ["awa", "Awadhi"], bra: ["bra", "Braj"], pi: ["pli", "Pali"], id: ["ind", "Indonesian"], ms: ["msa", "Malay"],
  vi: ["vie", "Vietnamese"], nl: ["nld", "Dutch"], pl: ["pol", "Polish"], uk: ["ukr", "Ukrainian"], ro: ["ron", "Romanian"], cs: ["ces", "Czech"],
  hu: ["hun", "Hungarian"], sv: ["swe", "Swedish"], fil: ["fil", "Filipino"], km: ["khm", "Khmer"], my: ["mya", "Burmese"], bo: ["bod", "Tibetan"],
  la: ["lat", "Latin"],
};

const byIso3 = new Map(Object.values(APP_LANGUAGES).map(([iso3, name]) => [iso3, name]));

function intlName(tag: string, uiLocale: string, type: "language" | "script"): string | undefined {
  try {
    return new Intl.DisplayNames([uiLocale], { type, fallback: "none" }).of(tag);
  } catch {
    return undefined;
  }
}

/**
 * The name of a language tag in the reader's UI language, or the tag itself when unknown. English uses
 * the app's own names; other UI languages use the browser's, and the English name when it has none.
 */
export function languageName(tag: string, uiLocale: string): string {
  const [base, ...rest] = tag.split("-");
  const own = APP_LANGUAGES[base]?.[1] ?? byIso3.get(base);
  // A browser that does not know the language may answer nothing, or the code again.
  const found = intlName(base, uiLocale, "language");
  const known = found && found.toLowerCase() !== base.toLowerCase() ? found : undefined;
  const english = uiLocale.split("-")[0] === "en";
  if (own && (english || !known)) return rest.length ? `${own} (${rest.map((s) => scriptName(s, uiLocale)).join(", ")})` : own;
  return (known && intlName(tag, uiLocale, "language")) || tag;
}

/** The name of a script code in the reader's UI language, or the code itself when unknown. */
export function scriptName(code: string, uiLocale: string): string {
  return intlName(code, uiLocale, "script") ?? code;
}
