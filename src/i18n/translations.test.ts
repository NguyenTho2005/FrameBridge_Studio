import { describe, expect, it } from "vitest";
import { TRANSLATIONS } from "./translations";

describe("bilingual translations parity", () => {
  it("contains identical keys and non-empty strings for EN and VI", () => {
    const enKeys = Object.keys(TRANSLATIONS.en).sort();
    const viKeys = Object.keys(TRANSLATIONS.vi).sort();
    expect(viKeys).toEqual(enKeys);

    for (const k of enKeys as Array<keyof typeof TRANSLATIONS.en>) {
      expect(TRANSLATIONS.en[k].trim().length).toBeGreaterThan(0);
      expect(TRANSLATIONS.vi[k].trim().length).toBeGreaterThan(0);
    }
  });
});
