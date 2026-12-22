import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

describe("Audio Studio module isolation boundary", () => {
  it("keeps existing workspaces free of eager audio-studio imports", () => {
    const root = resolve(process.cwd());
    const mediaPanel = readFileSync(resolve(root, "src/components/media/MediaPanel.tsx"), "utf8");
    const scriptStudio = readFileSync(resolve(root, "src/components/script/ScriptStudio.tsx"), "utf8");
    const appTsx = readFileSync(resolve(root, "src/App.tsx"), "utf8");
    expect(mediaPanel).not.toContain("features/audio-studio");
    expect(scriptStudio).not.toContain("features/audio-studio");
    expect(appTsx).toContain('import("./features/audio-studio/AudioStudioWorkspace")');
    expect(appTsx).not.toMatch(/^import .*features\/audio-studio/m);
  });
});
