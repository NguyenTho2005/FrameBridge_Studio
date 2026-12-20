import type { AgentStreamEvent } from "../types";

type PendingApproval = { id: string; detail: string };
type AgentRun = { runId: string; approval?: PendingApproval };
type ProjectRuns = ReadonlyMap<string, AgentRun>;
type LifecycleEvent = Pick<AgentStreamEvent, "projectId" | "runId" | "status"> & {
  approvalId?: string | null;
  error?: string | null;
};

const finalStatuses = new Set(["completed", "failed", "cancelled", "permission_denied", "source_unchanged", "interrupted"]);

export function isFinalAgentStatus(status: string) {
  return finalStatuses.has(status);
}

export function updateAgentRuns(runs: ProjectRuns, event: LifecycleEvent): ProjectRuns {
  const current = runs.get(event.projectId);
  if (isFinalAgentStatus(event.status)) {
    if (current?.runId !== event.runId) return runs;
    const next = new Map(runs);
    next.delete(event.projectId);
    return next;
  }
  if (current?.runId === event.runId && !event.approvalId) return runs;
  const run: AgentRun = { runId: event.runId };
  if (event.approvalId) run.approval = { id: event.approvalId, detail: event.error ?? "" };
  return new Map(runs).set(event.projectId, run);
}

export function clearAgentApproval(runs: ProjectRuns, projectId: string, approvalId: string): ProjectRuns {
  const current = runs.get(projectId);
  if (current?.approval?.id !== approvalId) return runs;
  return new Map(runs).set(projectId, { runId: current.runId });
}
