import { describe, expect, it } from "vitest";
import {
  computeVirtualWindow,
  formatBytes,
  formatTimecode,
  groupModelsByProvider,
} from "./format";

describe("format helpers", () => {
  it("formats timecodes accurately", () => {
    expect(formatTimecode(0, 30)).toBe("00:00.00");
    expect(formatTimecode(65.5, 30)).toBe("01:05.15");
  });

  it("formats file sizes cleanly", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(5 * 1024 * 1024)).toBe("5.0 MB");
  });

  it("groups and filters models by provider", () => {
    const groups = groupModelsByProvider(
      [
        {
          id: "openai/gpt-4.1",
          name: "gpt-4.1",
          provider: "openai",
          isDefault: false,
          contextWindow: null,
          source: "cli",
        },
        {
          id: "anthropic/claude-sonnet-4-5",
          name: "claude-sonnet-4-5",
          provider: "anthropic",
          isDefault: true,
          contextWindow: null,
          source: "cli",
        },
      ],
      "claude"
    );
    expect(groups).toHaveLength(1);
    expect(groups[0].provider).toBe("anthropic");
  });

  it("computes bounded virtual list window", () => {
    const win = computeVirtualWindow(500, 1000, 400, 50, 2);
    expect(win.totalHeight).toBe(25000);
    expect(win.startIndex).toBe(18);
    expect(win.endIndex).toBeLessThanOrEqual(32);
  });
});
