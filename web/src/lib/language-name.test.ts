// @vitest-environment node
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, describe, expect, it, vi } from "vitest";
import { APP_LANGUAGES, languageName } from "./language-name";

/** Every language the migrations seed, as the API tags it. */
function seeded() {
  const dir = join(__dirname, "../../../migrations");
  const out: Record<string, [string, string]> = {};
  for (const file of readdirSync(dir).filter((f) => f.endsWith(".sql")).sort()) {
    const blocks = readFileSync(join(dir, file), "utf8").matchAll(/INSERT INTO languages \([^)]*\) VALUES([^;]*);/g);
    for (const [, block] of blocks)
      for (const [, iso3, iso1, name] of block.matchAll(/\('([a-z]{3})',\s*(NULL|'[a-z]{2}'),\s*(?:NULL|'[a-z]{3}'),\s*'([^']+)'/g))
        out[iso1 === "NULL" ? iso3 : iso1.slice(1, -1)] = [iso3, name];
  }
  return out;
}

describe("language names", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("has every language the database has", () => {
    expect(Object.keys(seeded()).length).toBeGreaterThan(50);
    expect(APP_LANGUAGES).toEqual(seeded());
  });

  it("names a language even when the browser cannot", () => {
    // What a browser with little language data does: it knows nothing, or repeats the code.
    for (const answer of [undefined, "sa"]) {
      vi.stubGlobal("Intl", { ...Intl, DisplayNames: class { of = () => answer; } });
      expect(languageName("sa", "en")).toBe("Sanskrit");
      expect(languageName("san", "en")).toBe("Sanskrit");
      expect(languageName("sa", "ml")).toBe("Sanskrit");
    }
    vi.stubGlobal("Intl", { ...Intl, DisplayNames: class { of = () => undefined; } });
    expect(languageName("tcy", "en")).toBe("Tulu");
    expect(languageName("sa-Deva", "en")).toBe("Sanskrit (Deva)");
    expect(languageName("zz", "en")).toBe("zz");
  });

  it("uses the browser's name in other UI languages", () => {
    expect(languageName("sa", "ml")).toBe("സംസ്‌കൃതം");
    expect(languageName("ar-EG", "en")).toContain("Arabic");
  });
});
