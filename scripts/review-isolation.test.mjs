import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const root = resolve(process.cwd());
const read = (rel) => readFileSync(resolve(root, rel), "utf8");

describe("AI review workspace isolation", () => {
  it("keeps review panels lazy-loaded and workspace-scoped", () => {
    const app = read("src/App.tsx");
    const stage = read("src/components/studio/StudioStage.tsx");
    const nleWorkspace = read("src/features/video-editor/pages/VideoEditorWorkspace.tsx");
    const studioPanel = read("src/components/studio/StudioReviewPanel.tsx");
    const nlePanel = read("src/features/video-editor/review/ReviewPanel.tsx");

    expect(stage).toContain('import("./StudioReviewPanel")');
    expect(stage).not.toMatch(/^import .*StudioReviewPanel/m);
    expect(nleWorkspace).toContain('import("../review/ReviewPanel")');
    expect(nleWorkspace).not.toMatch(/^import .*review\/ReviewPanel/m);
    expect(app).not.toContain("StudioReviewPanel");
    // Studio review UI must not import NLE workspace code and vice versa.
    expect(studioPanel).not.toContain("features/video-editor");
    expect(nlePanel).not.toContain("StudioReviewPanel");
    expect(nlePanel).not.toContain("studioReview");
  });

  it("keeps Video Studio refinement free of NLE timeline mutation commands", () => {
    const studioRefine = read("src-tauri/src/studio_review/refine.rs");
    const studioTools = read("src-tauri/src/studio_review/tools.rs");
    expect(studioRefine).not.toContain("commit_transaction");
    expect(studioRefine).not.toContain("EditorTransaction");
    expect(studioTools).not.toContain("video_editor::transactions");
    expect(studioTools).not.toContain("nle_");
    // NLE review must not call Studio source revision storage.
    const nleReview = read("src-tauri/src/video_editor/review/refine.rs");
    expect(nleReview).not.toContain("studio_review");
  });
});
