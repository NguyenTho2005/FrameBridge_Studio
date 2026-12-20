import { describe, expect, it } from "vitest";
import { clearAgentApproval, updateAgentRuns } from "./agentRuns";

describe("agent runs shown per project", () => {
  it("retains an offscreen run and isolates its approval from the selected project", () => {
    const first = updateAgentRuns(new Map(), { projectId: "a", runId: "one", status: "connected" });
    const waiting = updateAgentRuns(first, {
      projectId: "a", runId: "one", status: "awaiting_permission", approvalId: "permit", error: "Write file",
    });
    expect(waiting.get("b")).toBeUndefined();
    expect(waiting.get("a")).toEqual({ runId: "one", approval: { id: "permit", detail: "Write file" } });
    const both = updateAgentRuns(waiting, { projectId: "b", runId: "two", status: "running" });
    const cancelled = updateAgentRuns(both, { projectId: "a", runId: "one", status: "cancelled" });
    expect(cancelled.has("a")).toBe(false);
    expect(cancelled.get("b")?.runId).toBe("two");
  });

  it("only clears the approval that the user responded to", () => {
    const pending = updateAgentRuns(new Map(), {
      projectId: "a", runId: "one", status: "awaiting_permission", approvalId: "new",
    });
    expect(clearAgentApproval(pending, "a", "old")).toBe(pending);
    expect(clearAgentApproval(pending, "a", "new").get("a")).toEqual({ runId: "one" });
  });
});
