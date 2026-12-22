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

  it("queues parallel approvals in strict FIFO order without overwriting pending requests", () => {
    let runs = updateAgentRuns(new Map(), { projectId: "p", runId: "r1", status: "connected" });
    runs = updateAgentRuns(runs, { projectId: "p", runId: "r1", status: "awaiting_permission", approvalId: "a1", error: "first" });
    runs = updateAgentRuns(runs, { projectId: "p", runId: "r1", status: "awaiting_permission", approvalId: "a2", error: "second" });
    runs = updateAgentRuns(runs, { projectId: "p", runId: "r1", status: "awaiting_permission", approvalId: "a3", error: "third" });
    // Duplicate id ignored
    expect(updateAgentRuns(runs, { projectId: "p", runId: "r1", status: "awaiting_permission", approvalId: "a2", error: "dup" })).toBe(runs);
    expect(runs.get("p")?.approval).toEqual({ id: "a1", detail: "first" });
    expect(runs.get("p")?.queuedApprovals?.map((x) => x.id)).toEqual(["a2", "a3"]);

    runs = clearAgentApproval(runs, "p", "a1");
    expect(runs.get("p")?.approval).toEqual({ id: "a2", detail: "second" });
    expect(runs.get("p")?.queuedApprovals?.map((x) => x.id)).toEqual(["a3"]);

    runs = clearAgentApproval(runs, "p", "a2");
    expect(runs.get("p")?.approval).toEqual({ id: "a3", detail: "third" });
    expect(runs.get("p")?.queuedApprovals).toBeUndefined();

    runs = clearAgentApproval(runs, "p", "a3");
    expect(runs.get("p")).toEqual({ runId: "r1" });
  });
});
