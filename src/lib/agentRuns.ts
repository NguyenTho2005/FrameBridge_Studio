import type { AgentStreamEvent } from "../types";

type PendingApproval = { id: string; detail: string };
type AgentRun = { runId: string; startedAt: number; status: string; approval?: PendingApproval; queuedApprovals?: PendingApproval[] };
type ProjectRuns = ReadonlyMap<string, AgentRun>;
type LifecycleEvent = Pick<AgentStreamEvent, "projectId" | "runId" | "status"> & {
  approvalId?: string | null;
  error?: string | null;
};

const finalStatuses = new Set(["completed", "failed", "cancelled", "permission_denied", "source_unchanged", "interrupted"]);

export function isFinalAgentStatus(status: string) {
  return finalStatuses.has(status);
}

export function updateAgentRuns(runs: ProjectRuns, event: LifecycleEvent, now = Date.now()): ProjectRuns {
  const current = runs.get(event.projectId);
  if (isFinalAgentStatus(event.status)) {
    if (current?.runId !== event.runId) return runs;
    const next = new Map(runs);
    next.delete(event.projectId);
    return next;
  }
  if (current && current.runId !== event.runId && !["connecting", "connected"].includes(event.status)) return runs;
  const run = current?.runId === event.runId
    ? current
    : { runId: event.runId, startedAt: now, status: event.status };
  if (!event.approvalId) {
    if (run === current && (current.approval || current.status === event.status)) return runs;
    return new Map(runs).set(event.projectId, { ...run, status: event.status });
  }
  const incoming: PendingApproval = { id: event.approvalId, detail: event.error ?? "" };
  if (!current?.approval || run !== current) {
    return new Map(runs).set(event.projectId, { ...run, status: event.status, approval: incoming });
  }
  if (
    current.approval.id === incoming.id ||
    current.queuedApprovals?.some((item) => item.id === incoming.id)
  ) {
    return runs;
  }
  const queuedApprovals = [...(current.queuedApprovals ?? []), incoming];
  return new Map(runs).set(event.projectId, {
    ...current,
    queuedApprovals,
  });
}

export function clearAgentApproval(runs: ProjectRuns, projectId: string, approvalId: string): ProjectRuns {
  const current = runs.get(projectId);
  if (!current) return runs;
  if (current.approval?.id === approvalId) {
    const { approval: _, queuedApprovals: queue = [], ...run } = current;
    if (queue.length === 0) {
      return new Map(runs).set(projectId, { ...run, status: "running" });
    }
    const [nextApproval, ...rest] = queue;
    const updated: AgentRun = { ...run, approval: nextApproval };
    if (rest.length > 0) updated.queuedApprovals = rest;
    return new Map(runs).set(projectId, updated);
  }
  if (!current.queuedApprovals?.some((item) => item.id === approvalId)) return runs;
  const rest = current.queuedApprovals.filter((item) => item.id !== approvalId);
  const { queuedApprovals: _, ...remaining } = current;
  const updated: AgentRun = remaining;
  if (rest.length > 0) updated.queuedApprovals = rest;
  return new Map(runs).set(projectId, updated);
}

// Presentation only. Never use a provider's free-text error to authorize retries.
export function agentDisplayStatus(status: string, detail: string): string {
  if (status !== "failed" && status !== "permission_denied") return status;
  const reason = detail.slice(0, 1024);
  if (/\bHTTP 401\b|not logged in|authentication required|invalid[_ ]api[_ ]key/i.test(reason)) return "login_required";
  if (/insufficient_quota|quota (exceeded|exhausted|reached)|workspace is out of credits|free usage limit reached/i.test(reason)) return "quota_exhausted";
  if (/\bHTTP 429\b|rate limit exceeded/i.test(reason)) return "rate_limited";
  if (/requires an active paid plan/i.test(reason)) return "plan_required";
  if (/connection (reset|closed|refused)|network is unreachable|ECONNRESET/i.test(reason)) return "disconnected";
  return status;
}

export type AgentActivityKey =
  | "statusDiscoveringSkills"
  | "statusSearchingWeb"
  | "statusSearchingMedia"
  | "statusDownloadingAssets"
  | "statusGeneratingSpeech"
  | "statusAligningSubtitles"
  | "statusReviewingPreview"
  | "statusRenderingDraft"
  | "statusEditingVideo";

// Truthful status label derived strictly from live backend log entries (never fake progress).
export function deriveAgentActivityKey(status: string | null, logs: string[]): AgentActivityKey | null {
  if (!status || isFinalAgentStatus(status) || status === "awaiting_permission") return null;
  for (let i = logs.length - 1; i >= 0; i--) {
    const line = logs[i];
    if (/framebridge_render_video/i.test(line)) return "statusRenderingDraft";
    if (/framebridge_(validate_composition|inspect_preview)/i.test(line)) return "statusReviewingPreview";
    if (/framebridge_(transcribe_audio|analyze_audio)/i.test(line)) return "statusAligningSubtitles";
    if (/framebridge_(generate_speech|audio_models)/i.test(line)) return "statusGeneratingSpeech";
    if (/framebridge_media_download/i.test(line)) return "statusDownloadingAssets";
    if (/framebridge_media_search/i.test(line)) return "statusSearchingMedia";
    if (/framebridge_(web_search|web_read|github_read|read_pdf)/i.test(line)) return "statusSearchingWeb";
    if (/framebridge_(discover_skills|load_skill)|^\[skill\]/i.test(line)) return "statusDiscoveringSkills";
    if (/^\[tool\]/i.test(line)) return "statusEditingVideo";
  }
  return null;
}

export function extractUsedSkills(logs: string[]): string[] {
  const skills = new Set<string>();
  for (const line of logs) {
    const m = /^\[skill\].*\bloaded=([^\s]+)/i.exec(line);
    if (m && m[1] !== "none") {
      for (const name of m[1].split(",")) {
        if (name.trim()) skills.add(name.trim());
      }
    }
    const call = /framebridge_load_skill/i.exec(line);
    if (call) {
      const sm = /"skill"\s*:\s*"([^"]+)"/.exec(line);
      if (sm?.[1]) skills.add(sm[1]);
    }
  }
  return [...skills];
}
