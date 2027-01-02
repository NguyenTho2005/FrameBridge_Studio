import { describe, expect, it } from "vitest";
import type { ScriptScene } from "../../types";
import { parseScriptProposal, projectRelativePath, scheduleScenes, updateSceneOrder } from "./scriptModel";

describe("Script Studio pre-production", () => {
  it("preserves IDs and recalculates scene timings when reordered", () => {
    const make = (id: string, index: number, durationSecs: number): ScriptScene =>
      ({ id, index, title: id, durationSecs, narration: "", visualCue: "", cameraMotion: "" });
    const reordered = updateSceneOrder([make("a", 1, 8), make("b", 2, 2)], 1, 0);
    expect(scheduleScenes(reordered).map(({ scene, start, end }) => [scene.id, scene.index, start, end]))
      .toEqual([["b", 1, 0, 2], ["a", 2, 2, 10]]);
  });

  it("checks the selected project boundary for voice references", () => {
    expect(projectRelativePath("C:\\Project Space", "c:\\Project Space\\assets\\tiếng.wav")).toBe("assets/tiếng.wav");
    expect(projectRelativePath("/tmp/p", "/tmp/pp/a.wav")).toBeNull();
    expect(projectRelativePath("/tmp/p", "/tmp/p/../a.wav")).toBeNull();
  });

  it("accepts safe proposed scene data and discards incorrect timing or output shape", () => {
    expect(parseScriptProposal("draft", JSON.stringify({
      text: "Nội dung tiếng Việt",
      scenes: [{ title: "Hook", durationSecs: 4 }, { title: "Bad", durationSecs: -1 }],
    }))).toMatchObject({ text: "Nội dung tiếng Việt", scenes: [{ title: "Hook", durationSecs: 4 }] });
    expect(parseScriptProposal("hooks", '{"text":"response without hooks"}')).toBeNull();
    expect(parseScriptProposal("review", "I cannot access the source")).toBeNull();
  });
});
