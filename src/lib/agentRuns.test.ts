import { describe, expect, it } from "vitest";
import { clearAgentApproval, extractApprovalScope, extractLatestContextUsage, formatElapsedTimer, updateAgentRuns, agentDisplayStatus, deriveAgentActivityKey, extractUsedSkills } from "./agentRuns";

describe("agent runs shown per project", () => {
  it("retains an offscreen run and isolates its approval from the selected project", () => {
    const first = updateAgentRuns(new Map(), { projectId: "a", runId: "one", status: "connected" });
    const waiting = updateAgentRuns(first, {
      projectId: "a", runId: "one", status: "awaiting_permission", approvalId: "permit", error: "Write file",
    });
    expect(waiting.get("b")).toBeUndefined();
    expect(waiting.get("a")).toMatchObject({ runId: "one", approval: { id: "permit", detail: "Write file" } });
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
    expect(clearAgentApproval(pending, "a", "new").get("a")).toMatchObject({ runId: "one" });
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
    expect(runs.get("p")).toMatchObject({ runId: "r1" });
  });

  it("extracts scope and clears queued approvals sharing a granted session scope", () => {
    expect(extractApprovalScope("Antigravity · Agent action\nread_file: /a\n[scope: agent_read]")).toBe("agent_read");
    expect(extractApprovalScope("No scope marker")).toBeUndefined();

    let runs = updateAgentRuns(new Map(), { projectId: "p", runId: "r1", status: "connected" });
    runs = updateAgentRuns(runs, { projectId: "p", runId: "r1", status: "awaiting_permission", approvalId: "a1", error: "f1\n[scope: agent_read]" });
    runs = updateAgentRuns(runs, { projectId: "p", runId: "r1", status: "awaiting_permission", approvalId: "a2", error: "f2\n[scope: agent_read]" });
    runs = updateAgentRuns(runs, { projectId: "p", runId: "r1", status: "awaiting_permission", approvalId: "a3", error: "cmd\n[scope: agent_execute]" });
    runs = updateAgentRuns(runs, { projectId: "p", runId: "r1", status: "awaiting_permission", approvalId: "a4", error: "f3\n[scope: agent_read]" });

    runs = clearAgentApproval(runs, "p", "a1", "agent_read");
    expect(runs.get("p")?.approval).toEqual({ id: "a3", detail: "cmd\n[scope: agent_execute]" });
    expect(runs.get("p")?.queuedApprovals).toBeUndefined();
  });
});

it("preserves offscreen progress and elapsed time without updates per token", () => {
  const projectId = "project";
  const runId = "task";
  const initial = updateAgentRuns(new Map(), { projectId, runId, status: "connecting" }, 500);
  const busy = updateAgentRuns(initial, { projectId, runId, status: "running" }, 800);
  expect(updateAgentRuns(busy, { projectId, runId, status: "running" })).toBe(busy);
  const waiting = updateAgentRuns(busy, { projectId, runId, status: "waiting_tool" });
  expect(waiting.get(projectId)).toEqual({ runId, startedAt: 500, status: "waiting_tool" });
  expect(updateAgentRuns(waiting, { projectId, runId: "old", status: "running" })).toBe(waiting);
});

it.each([
  ["failed", "Not logged in · Please run /login", "login_required"],
  ["permission_denied", "HTTP 401 Unauthorized", "login_required"],
  ["permission_denied", "HTTP 403 Forbidden", "permission_denied"],
  ["failed", "HTTP 429 rate or quota limit. Retry-After: 60", "rate_limited"],
  ["failed", "⚠ Individual quota reached.", "quota_exhausted"],
  ["failed", "Your workspace is out of credits.", "quota_exhausted"],
  ["failed", "Internal error: Free usage limit reached. Connect a provider.", "quota_exhausted"],
  ["failed", "insufficient_quota", "quota_exhausted"],
  ["failed", "This premium model requires an active paid plan", "plan_required"],
  ["failed", "connection reset by peer", "disconnected"],
  ["failed", "Invalid request", "failed"],
  ["running", "HTTP 401 Unauthorized", "running"],
  ["completed", "HTTP 429", "completed"],
])("displays %s with %s as %s", (status, detail, expected) => {
  expect(agentDisplayStatus(status, detail)).toBe(expected);
});

it("derives truthful dynamic status and loaded skills from live log lines", () => {
  expect(deriveAgentActivityKey("running", ["[skill] engine=hyperframes loaded=hyperframes,mech-pixel est_tokens=400 ms=2"]))
    .toBe("statusDiscoveringSkills");
  expect(deriveAgentActivityKey("waiting_tool", ["[tool] framebridge:framebridge_media_search"]))
    .toBe("statusSearchingMedia");
  expect(deriveAgentActivityKey("waiting_tool", ["[tool] framebridge:framebridge_media_download"]))
    .toBe("statusDownloadingAssets");
  expect(deriveAgentActivityKey("waiting_tool", ["[tool] framebridge:framebridge_generate_speech"]))
    .toBe("statusGeneratingSpeech");
  expect(deriveAgentActivityKey("waiting_tool", ["[tool] framebridge:framebridge_render_video"]))
    .toBe("statusRenderingDraft");
  expect(deriveAgentActivityKey("waiting_tool", ["[tool] framebridge:framebridge_inspect_preview"]))
    .toBe("statusReviewingPreview");
  expect(deriveAgentActivityKey("completed", ["[tool] framebridge:framebridge_render_video"]))
    .toBeNull();
  expect(extractUsedSkills([
    "[skill] engine=hyperframes loaded=hyperframes,mech-pixel est_tokens=500 ms=3",
    '[tool] framebridge:framebridge_load_skill {"skill":"media-use"}',
  ])).toEqual(["hyperframes", "mech-pixel", "media-use"]);
});

it("formats multi-hour elapsed timers and parses latest context usage", () => {
  expect(formatElapsedTimer(42)).toBe("0:42");
  expect(formatElapsedTimer(3725)).toBe("1:02:05");
  expect(
    extractLatestContextUsage([
      '[agent usage] {"sessionUpdate":"usage_update","used":507582,"size":1048576}',
    ])
  ).toEqual({ used: 507582, size: 1048576, percent: 48 });
  expect(
    extractLatestContextUsage([
      '[agent usage] {"last_token_usage":{"input_tokens":20000},"model_context_window":200000}',
    ])
  ).toEqual({ used: 20000, size: 200000, percent: 10 });
  expect(extractLatestContextUsage(["no usage here"])).toBeNull();
});

it("unfinished production releases its run and leaves other projects running", () => {
  let runs = updateAgentRuns(new Map(), { projectId: "A", runId: "1", status: "running" });
  runs = updateAgentRuns(runs, { projectId: "B", runId: "2", status: "running" });
  runs = updateAgentRuns(runs, { projectId: "A", runId: "1", status: "incomplete" });
  expect([...runs.keys()]).toEqual(["B"]);
});
