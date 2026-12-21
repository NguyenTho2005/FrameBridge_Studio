import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

describe("NLE module isolation boundary", () => {
  it("keeps existing workspace components free of NLE imports", () => {
    const root = resolve(process.cwd());
    const mediaPanel = readFileSync(resolve(root, "src/components/media/MediaPanel.tsx"), "utf8");
    const scriptStudio = readFileSync(resolve(root, "src/components/script/ScriptStudio.tsx"), "utf8");
    const appTsx = readFileSync(resolve(root, "src/App.tsx"), "utf8");
    expect(mediaPanel).not.toContain("features/video-editor");
    expect(scriptStudio).not.toContain("features/video-editor");
    // Only lazy import allowed in App.tsx
    expect(appTsx).toContain('import("./features/video-editor/pages/VideoEditorWorkspace")');
    expect(appTsx).not.toMatch(/^import .*features\/video-editor/m);
  });
});
