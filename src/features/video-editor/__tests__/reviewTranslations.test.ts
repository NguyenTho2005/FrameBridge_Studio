import { describe, expect, it } from "vitest";
import { NLE_TRANSLATIONS } from "../i18n/nleTranslations";

describe("NLE AI Review translations", () => {
  it("provides complete EN/VI review dictionary parity", () => {
    const en = NLE_TRANSLATIONS.en as Record<string, string>;
    const vi = NLE_TRANSLATIONS.vi as Record<string, string>;
    const reviewKeys = Object.keys(en).filter((k) => k.startsWith("review"));
    expect(reviewKeys.length).toBeGreaterThan(35);
    for (const key of reviewKeys) {
      expect(vi[key], `missing VI key ${key}`).toBeTruthy();
      expect(en[key].trim().length).toBeGreaterThan(0);
      expect(vi[key].trim().length).toBeGreaterThan(0);
    }
    // No review key may exist only in VI
    for (const key of Object.keys(vi).filter((k) => k.startsWith("review"))) {
      expect(en[key], `missing EN key ${key}`).toBeTruthy();
    }
  });
});
