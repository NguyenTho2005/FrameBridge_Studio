import { describe, expect, it } from "vitest";
import { filterSelectOptions, stepHighlightIndex } from "./selectHelpers";

describe("custom select helpers", () => {
  it("wraps keyboard highlight index cleanly", () => {
    expect(stepHighlightIndex(-1, 1, 5)).toBe(0);
    expect(stepHighlightIndex(-1, -1, 5)).toBe(4);
    expect(stepHighlightIndex(4, 1, 5)).toBe(0);
    expect(stepHighlightIndex(0, -1, 5)).toBe(4);
    expect(stepHighlightIndex(0, 1, 0)).toBe(-1);
  });

  it("filters options by label, value, group, or meta", () => {
    const opts = [
      { value: "anthropic/claude-sonnet-4-5", label: "claude-sonnet-4-5", group: "anthropic", meta: "cli" },
      { value: "openai/gpt-4.1", label: "gpt-4.1", group: "openai", meta: "cli" },
    ];
    expect(filterSelectOptions(opts, "anth")).toHaveLength(1);
    expect(filterSelectOptions(opts, "gpt")).toHaveLength(1);
    expect(filterSelectOptions(opts, "")).toHaveLength(2);
  });
});
