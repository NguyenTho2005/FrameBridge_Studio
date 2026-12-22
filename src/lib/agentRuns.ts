import type { AgentStreamEvent } from "../types";

type PendingApproval = { id: string; detail: string };
type AgentRun = { runId: string; approval?: PendingApproval; queuedApprovals?: PendingApproval[] };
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
  if (!event.approvalId) {
    return new Map(runs).set(event.projectId, { runId: event.runId });
  }
  const incoming: PendingApproval = { id: event.approvalId, detail: event.error ?? "" };
  if (current?.runId !== event.runId) {
    return new Map(runs).set(event.projectId, { runId: event.runId, approval: incoming });
  }
  if (!current.approval) {
    return new Map(runs).set(event.projectId, { runId: event.runId, approval: incoming });
  }
  if (
    current.approval.id === incoming.id ||
    current.queuedApprovals?.some((item) => item.id === incoming.id)
  ) {
    return runs;
  }
  const queuedApprovals = [...(current.queuedApprovals ?? []), incoming];
  return new Map(runs).set(event.projectId, {
    runId: event.runId,
    approval: current.approval,
    queuedApprovals,
  });
}

export function clearAgentApproval(runs: ProjectRuns, projectId: string, approvalId: string): ProjectRuns {
  const current = runs.get(projectId);
  if (!current) return runs;
  if (current.approval?.id === approvalId) {
    const queue = current.queuedApprovals ?? [];
    if (queue.length === 0) {
      return new Map(runs).set(projectId, { runId: current.runId });
    }
    const [nextApproval, ...rest] = queue;
    const updated: AgentRun = { runId: current.runId, approval: nextApproval };
    if (rest.length > 0) updated.queuedApprovals = rest;
    return new Map(runs).set(projectId, updated);
  }
  if (!current.queuedApprovals?.some((item) => item.id === approvalId)) return runs;
  const rest = current.queuedApprovals.filter((item) => item.id !== approvalId);
  const updated: AgentRun = { runId: current.runId, approval: current.approval };
  if (rest.length > 0) updated.queuedApprovals = rest;
  return new Map(runs).set(projectId, updated);
}
