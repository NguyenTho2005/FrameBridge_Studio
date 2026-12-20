import { describe, expect, it } from "vitest";
import { createLatestRequest } from "./latestRequest";

describe("latest asynchronous request", () => {
  it("ignores an older result even when it resolves after the newest request", async () => {
    const start = createLatestRequest();
    let finishOld!: (value: string) => void;
    const oldResult = new Promise<string>((resolve) => { finishOld = resolve; });
    const saved: string[] = [];
    const old = start();
    const pending = oldResult.then((value) => { if (old()) saved.push(value); });
    const current = start();
    if (current()) saved.push("new project");
    finishOld("old project");
    await pending;
    expect(saved).toEqual(["new project"]);
  });
});
