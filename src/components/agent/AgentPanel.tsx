import { ipc } from "../../lib/ipc";
import { AttachmentComposer, pickChatAttachments } from "../attachments/AttachmentComposer";
import type { AttachmentDraft } from "../attachments/attachmentState";
import { AgentMarkdown } from "./AgentMarkdown";
import { agentDisplayStatus, deriveAgentActivityKey, extractLatestContextUsage, extractUsedSkills, formatElapsedTimer } from "../../lib/agentRuns";
import { inferSessionPreviousMode, studioIntent } from "../../lib/studioIntent";
import { FloatingMenu } from "../ui/FloatingMenu";
import { useExitPresence } from "../ui/AnimatedPresence";
import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Bot,
  ChevronDown,
  ChevronRight,
  Cpu,
  FileCode2,
  FolderPlus,
  Gauge,
  History,
  Layers,
  Paperclip,
  Pencil,
  Plus,
  RefreshCw,
  RotateCcw,
  Send,
  Sparkles,
  Square,
  TerminalSquare,
  Wrench,
} from "lucide-react";
import { useI18n } from "../../i18n/I18nContext";
import type { TranslationKey } from "../../i18n/translations";
import type {
  AgentProfile,
  ChatMessage,
  ChatSession,
  EngineStatus,
  ModelDiscoveryResult,
  Project,
  SkillInfo,
  TaskMode,
} from "../../types";
import { EmptyAgentIllustration } from "../illustrations/StudioIllustrations";
import { FlatSelect, SearchableSelect, type FlatSelectOption } from "../ui/Select";

interface AgentPanelProps {
  project: Project | null;
  engines: EngineStatus[];
  profiles: AgentProfile[];
  activeProfileId: string | null;
  modelDiscovery: ModelDiscoveryResult | null;
  modelsLoading: boolean;
  selectedModel: string;
  skills: SkillInfo[];
  sessions: ChatSession[];
  activeSessionId: string | null;
  messages: ChatMessage[];
  activeRunId: string | null;
  runStartedAt?: number;
  activeStatus: string | null;
  attachmentDraft: AttachmentDraft;
  language: "en" | "vi";
  composerVisible: boolean;
  fullAccess?: boolean;
  onToggleFullAccess?: (next: boolean) => void;
  prefillPrompt?: string | null;
  onClearPrefill?: () => void;
  onChangeEngine: (engineId: string) => void;
  onSelectProfile: (profileId: string) => void;
  onOpenAddWizard: () => void;
  onEditActiveProfile: () => void;
  onNewProject: () => void;
  onRefreshModels: (refresh: boolean) => void;
  onSelectModel: (modelId: string) => void;
  onAddManualModel: (modelId: string) => void;
  onToggleSkill: (skillId: string) => void;
  onSelectSession: (sessionId: string) => void;
  onNewSession: () => void;
  onSendPrompt: (prompt: string, effort?: string, modeOverride?: Exclude<TaskMode, "render">) => void;
  approval: { id: string; detail: string } | null;
  pendingApprovalCount?: number;
  onApproval: (accept: boolean, grantSession?: boolean) => void;
  sessionGrants?: string[];
  onRevokeGrant?: (scope?: string) => void;
  onStopRun: () => void;
  onRetryLast: () => void;
  onOpenTerminal: () => void;
}

const TASK_MODE_LABELS = [
  { value: "", label: "autoModelShort" },
  { value: "edit", label: "taskEdit" },
  { value: "generate", label: "taskGenerate" },
  { value: "plan", label: "taskPlan" },
  { value: "chat", label: "taskChat" },
] satisfies Array<{ value: string; label: TranslationKey }>;

const EFFORT_LABELS = new Map<string, TranslationKey>([
  ["none", "effortNone"],
  ["minimal", "effortMinimal"],
  ["low", "effortLow"],
  ["medium", "effortMedium"],
  ["high", "effortHigh"],
  ["xhigh", "effortExtraHigh"],
  ["max", "effortMax"],
]);

const STATUS_BADGE_MAP: Record<string, { key: TranslationKey; cls: string }> = {
  queued: { key: "statusQueued", cls: "warn" },
  connecting: { key: "statusConnecting", cls: "info" },
  reconnecting: { key: "statusReconnecting", cls: "warn" },
  recovering: { key: "statusRecovering", cls: "info" },
  waiting_tool: { key: "statusWaitingTool", cls: "info" },
  connected: { key: "statusConnected", cls: "info" },
  running: { key: "statusRunning", cls: "info" },
  awaiting_permission: { key: "statusAwaitingPermission", cls: "warn" },
  permission_denied: { key: "statusPermissionDenied", cls: "err" },
  source_modified: { key: "statusSourceModified", cls: "ok" },
  source_unchanged: { key: "statusSourceUnchanged", cls: "warn" },
  validation_failed: { key: "statusValidationFailed", cls: "err" },
  rendering: { key: "statusRendering", cls: "info" },
  preview_ready: { key: "statusPreviewReady", cls: "ok" },
  completed: { key: "statusAgentReplied", cls: "info" },
  incomplete: { key: "statusAgentIncomplete", cls: "warn" },
  login_required: { key: "statusLoginRequired", cls: "warn" },
  quota_exhausted: { key: "statusQuotaExhausted", cls: "warn" },
  rate_limited: { key: "statusRateLimited", cls: "warn" },
  plan_required: { key: "statusPlanRequired", cls: "warn" },
  disconnected: { key: "statusDisconnected", cls: "warn" },
  failed: { key: "statusFailed", cls: "err" },
  cancelled: { key: "statusCancelled", cls: "warn" },
  interrupted: { key: "statusInterrupted", cls: "warn" },
};

function messageBadge(msg: ChatMessage) {
  const lastLog = msg.logs[msg.logs.length - 1];
  const status = agentDisplayStatus(msg.status, lastLog ?? "");
  return STATUS_BADGE_MAP[status === msg.status ? agentDisplayStatus(status, msg.content) : status];
}

function shortModelLabel(id: string): string {
  const parts = id.split("/");
  return parts[parts.length - 1] || id;
}

export const AgentPanel: React.FC<AgentPanelProps> = React.memo(({
  project,
  engines,
  profiles,
  activeProfileId,
  modelDiscovery,
  modelsLoading,
  selectedModel,
  skills,
  sessions,
  activeSessionId,
  messages,
  activeRunId,
  runStartedAt,
  activeStatus,
  attachmentDraft,
  language,
  composerVisible,
  fullAccess = true,
  onToggleFullAccess,
  prefillPrompt,
  onClearPrefill,
  onChangeEngine,
  onSelectProfile,
  onOpenAddWizard,
  onEditActiveProfile,
  onNewProject,
  onRefreshModels,
  onSelectModel,
  onAddManualModel,
  onToggleSkill,
  onSelectSession,
  onNewSession,
  onSendPrompt,
  approval,
  pendingApprovalCount = 0,
  onApproval,
  sessionGrants,
  onRevokeGrant,
  onStopRun,
  onRetryLast,
  onOpenTerminal,
}) => {
  const { t } = useI18n();
  const { prompt, setPrompt } = attachmentDraft;
  const effort = attachmentDraft.preferences.effort ?? "";
  const setEffort = (value: string) => attachmentDraft.setPreference("effort", value);
  const rawModeOverride = attachmentDraft.preferences.modeOverride ?? "";
  const modeOverride = (["edit", "generate", "plan", "chat"].includes(rawModeOverride)
    ? rawModeOverride
    : "") as "" | "edit" | "generate" | "plan" | "chat";
  const setModeOverride = (value: string) => attachmentDraft.setPreference("modeOverride", value);
  const [manualModelInput, setManualModelInput] = useState("");
  const [skillsOpen, setSkillsOpen] = useState(false);
  const skillsPresent = useExitPresence(skillsOpen, 160);
  const [skillQuery, setSkillQuery] = useState("");
  const [expandedLogs, setExpandedLogs] = useState<Record<string, boolean>>({});
  const [showSessions, setShowSessions] = useState(false);
  const listRef = useRef<HTMLDivElement>(null);
  const stickToBottomRef = useRef(true);
  const skillsWrapRef = useRef<HTMLDivElement>(null);
  const [historyPage, setHistoryPage] = useState<ChatMessage[] | null>(null);
  const [paging, setPaging] = useState(false);
  const [pageError, setPageError] = useState("");
  const pageRequest = useRef(0);
  useEffect(() => {
    pageRequest.current++;
    setHistoryPage(null);
    setPaging(false);
    setPageError("");
    setExpandedLogs({});
    stickToBottomRef.current = true;
  }, [activeSessionId]);
  const [elapsedSecs, setElapsedSecs] = useState(0);

  useEffect(() => {
    if (!activeRunId) {
      setElapsedSecs(0);
      return;
    }
    const started = runStartedAt ?? Date.now();
    setElapsedSecs(Math.floor((Date.now() - started) / 1000));
    const id = window.setInterval(() => {
      setElapsedSecs(Math.floor((Date.now() - started) / 1000));
    }, 1000);
    return () => window.clearInterval(id);
  }, [activeRunId, runStartedAt]);

  useEffect(() => {
    if (prefillPrompt) {
      setPrompt(prefillPrompt);
      onClearPrefill?.();
    }
  }, [prefillPrompt, onClearPrefill, setPrompt]);

  useEffect(() => {
    const el = listRef.current;
    if (el && stickToBottomRef.current) {
      el.scrollTop = el.scrollHeight;
    }
  }, [messages.length, activeStatus]);

  useEffect(() => {
    if (!skillsOpen) return;
    const onDocDown = (e: MouseEvent) => {
      if (skillsWrapRef.current && !skillsWrapRef.current.contains(e.target as Node)) {
        setSkillsOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setSkillsOpen(false);
    };
    document.addEventListener("mousedown", onDocDown);
    window.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDocDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [skillsOpen]);

  const engineOptions = useMemo<FlatSelectOption[]>(
    () =>
      engines.map((eng) => ({
        value: eng.id,
        label: eng.displayName,
        meta: eng.installed ? "CLI ✓" : "No CLI",
      })),
    [engines]
  );

  const profileOptions = useMemo<FlatSelectOption[]>(
    () =>
      profiles.map((p) => ({
        value: p.id,
        label: p.name,
        group: p.adapterKind,
        meta: p.isDefault ? "default" : undefined,
      })),
    [profiles]
  );

  const modelOptions = useMemo<FlatSelectOption[]>(() => {
    const defLabel = modelDiscovery?.defaultModel
      ? `${t("useDefaultModel")} (${shortModelLabel(modelDiscovery.defaultModel)})`
      : t("useDefaultModel");
    const opts: FlatSelectOption[] = [
      { value: "", label: defLabel, group: "default", meta: "auto" },
    ];
    for (const m of modelDiscovery?.models ?? []) {
      opts.push({
        value: m.id,
        label: m.name === m.id ? m.name : `${m.name} · ${m.id}`,
        group: m.provider ?? "other",
        meta: `${m.isDefault ? "★ " : ""}${m.source}${m.reasoningEfforts?.length ? ` · ${m.reasoningEfforts.join("/")}` : ""}`,
      });
    }
    return opts;
  }, [modelDiscovery, t]);

  const activeModelTriggerLabel = useMemo(() => {
    if (selectedModel) return shortModelLabel(selectedModel);
    if (modelDiscovery?.defaultModel) {
      return `${t("autoModelShort")} · ${shortModelLabel(modelDiscovery.defaultModel)}`;
    }
    return t("autoModelShort");
  }, [selectedModel, modelDiscovery?.defaultModel, t]);

  const profileKind = profiles.find((profile) => profile.id === activeProfileId)?.adapterKind;
  const viewedSession = sessions.find((session) => session.id === activeSessionId);
  const handoffPending = viewedSession && (messages.length > 0 || !!activeRunId)
    && activeProfileId && viewedSession.agentProfileId !== activeProfileId;
  const availableEfforts = profileKind === "agy" ? ["none", "low", "medium", "high", "xhigh", "max"] :
    modelDiscovery?.models.find((model) => model.id === (selectedModel || modelDiscovery.defaultModel))?.reasoningEfforts ?? [];
  const terminalOnly = profileKind === "custom_pty";

  const selectedSkillsSet = useMemo(
    () => new Set(project?.selectedSkills ?? []),
    [project?.selectedSkills]
  );

  const filteredSkills = useMemo(() => {
    const q = skillQuery.trim().toLowerCase();
    const base = skills.slice(0, 200);
    if (!q) return base;
    return base.filter(
      (s) =>
        s.name.toLowerCase().includes(q) ||
        s.description.toLowerCase().includes(q)
    );
  }, [skills, skillQuery]);

  const selectedTokenEstimate = useMemo(() => {
    return skills
      .filter((s) => selectedSkillsSet.has(s.id) || selectedSkillsSet.has(s.name))
      .reduce((acc, s) => acc + s.estimatedTokens, 0);
  }, [skills, selectedSkillsSet]);

  // The extra row indicates another page. Only keep the latest and viewed pages.
  const page = historyPage?.[0]?.sessionId === activeSessionId && historyPage ? historyPage : messages;
  const renderedMessages = useMemo(() => page.slice(-40), [page]);
  const loadEarlier = async () => {
    if (!activeSessionId || paging || page.length <= 40) return;
    const request = ++pageRequest.current;
    setPaging(true);
    setPageError("");
    try {
      const older = await ipc.listMessages(activeSessionId, renderedMessages[0].id);
      if (request !== pageRequest.current) return;
      stickToBottomRef.current = false;
      setHistoryPage(older.length ? older : null);
      requestAnimationFrame(() => {
        if (request === pageRequest.current && listRef.current) listRef.current.scrollTop = listRef.current.scrollHeight;
      });
    } catch (error) {
      if (request === pageRequest.current) setPageError(String(error));
    } finally {
      if (request === pageRequest.current) setPaging(false);
    }
  };

  const sessionPrevMode = useMemo(
    () =>
      inferSessionPreviousMode(
        messages.filter((m) => m.role === "user").map((m) => m.content)
      ),
    [messages]
  );
  const intent = modeOverride || studioIntent(prompt, { previousMode: sessionPrevMode });
  const localRender = !modeOverride && (intent === "render" || intent === "final");
  const sendDisabled = !project || !!activeRunId || !prompt.trim() || attachmentDraft.blocked ||
    attachmentDraft.busy || (!localRender && (!activeProfileId || terminalOnly));

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (sendDisabled) return;
    onSendPrompt(
      prompt.trim(),
      availableEfforts.includes(effort) ? effort : undefined,
      modeOverride || undefined
    );
  };

  const latest = messages[messages.length - 1];
  const dynamicActivityKey = activeRunId ? deriveAgentActivityKey(activeStatus, latest?.logs ?? []) : null;
  const statusMeta = latest?.role === "assistant" && latest.status === activeStatus
    ? messageBadge(latest)
    : STATUS_BADGE_MAP[activeStatus ?? ""];
  const headerBadgeKey: TranslationKey | null = dynamicActivityKey ?? statusMeta?.key ?? null;
  const showHeaderStatus =
    activeStatus &&
    activeStatus !== "completed" &&
    activeStatus !== "source_modified" &&
    activeStatus !== "preview_ready";

  return (
    <section className="panel panel-agent">
      <div className="panel-header">
        <span className="row agent-heading">
          <Bot size={14} color="var(--accent)" />
          <span className="ellipsis agent-heading-label" title={t("agentPanelTitle")}>{t("agentPanelTitle")}</span>
          {onToggleFullAccess && (
            <button
              type="button"
              className="full-access-pill"
              data-enabled={fullAccess ? "true" : "false"}
              aria-pressed={fullAccess}
              title={t("fullAccessToggleTip")}
              onClick={() => onToggleFullAccess(!fullAccess)}
            >
              <span className="full-access-dot" aria-hidden="true" />
              {fullAccess ? "Full" : "Safe"}
            </button>
          )}
        </span>
        <div className="row" style={{ gap: 3 }}>
          {showHeaderStatus && statusMeta && headerBadgeKey ? (
            <span className={`badge ${statusMeta.cls}`} style={{ fontSize: 10 }}>
              {t(headerBadgeKey)}
              {activeRunId ? ` ${formatElapsedTimer(elapsedSecs)}` : ""}
            </span>
          ) : project && !activeRunId ? (
            <FlatSelect
              triggerClassName="agent-choice task-mode-select"
              menuClassName="agent-choice-menu"
              minMenuWidth={144}
              alignRight
              ariaLabel={t("taskMode")}
              title={`${t("taskMode")} · ${t(TASK_MODE_LABELS.find(({ value }) => value === modeOverride)?.label ?? "autoModelShort")}`}
              value={modeOverride}
              options={TASK_MODE_LABELS.map(({ value, label }) => ({ value, label: t(label) }))}
              onChange={setModeOverride}
            />
          ) : null}
          <button
            className="icon-btn ghost-btn"
            title={t("sessionHistoryTip")}
            aria-label={t("sessionHistoryTip")}
            onClick={() => setShowSessions((v) => !v)}
          >
            <History size={13} />
          </button>
          <button
            className="icon-btn ghost-btn"
            title={t("newSessionTip")}
            aria-label={t("newSessionTip")}
            onClick={onNewSession}
            disabled={!project || !!activeRunId}
          >
            <Plus size={13} />
          </button>
        </div>
      </div>

      {/* Collapsible Session History */}
      {showSessions && (
        <div
          style={{
            borderBottom: "2px solid var(--border)",
            background: "var(--bg-elevated)",
            padding: 8,
            maxHeight: 150,
            overflowY: "auto",
          }}
        >
          <div className="muted" style={{ fontSize: 11, marginBottom: 4 }}>
            {t("sessionsHeading")} ({sessions.length})
          </div>
          {sessions.map((s) => (
            <button
              type="button"
              key={s.id}
              disabled={!!activeRunId && s.id !== activeSessionId}
              aria-pressed={s.id === activeSessionId}
              onClick={() => {
                onSelectSession(s.id);
                setShowSessions(false);
              }}
              style={{
                padding: "6px 9px",
                borderRadius: 8,
                cursor: "pointer",
                width: "100%",
                display: "block",
                textAlign: "start",
                background:
                  s.id === activeSessionId
                    ? "var(--item-selected)"
                    : "var(--bg-panel)",
                color: "var(--text-primary)",
                border: "2px solid var(--editorial-outline)",
                boxShadow: "2px 2px 0 var(--shadow-ink)",
                fontSize: 12,
              }}
              className="ellipsis"
            >
              <span className="agent-session-label">
                <span className="ellipsis" title={s.title}>{s.title}</span>
                <span className="muted">{profiles.find((profile) => profile.id === s.agentProfileId)?.name}</span>
              </span>
            </button>
          ))}
        </div>
      )}

      {/* Chat-First Conversation Feed */}
      <div
        ref={listRef}
        onScroll={(e) => {
          const el = e.currentTarget;
          stickToBottomRef.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
        }}
        style={{
          flex: 1,
          overflowY: "auto",
          padding: 12,
          display: "flex",
          flexDirection: "column",
          gap: 10,
        }}
      >
        {pageError && <div role="alert">{pageError}</div>}
        {page.length > 40 && (
          <button
            className="secondary"
            style={{ alignSelf: "center", fontSize: 11 }}
            disabled={paging} onClick={loadEarlier}
          >
            {t("loadEarlierMessages")}
          </button>
        )}

        {historyPage && (
          <button className="secondary" onClick={() => {
            pageRequest.current++;
            setHistoryPage(null);
            setPaging(false);
            setPageError("");
            stickToBottomRef.current = true;
            requestAnimationFrame(() => {
              if (listRef.current) listRef.current.scrollTop = listRef.current.scrollHeight;
            });
          }}>{t("latestMessages")}</button>
        )}
        {!project || renderedMessages.length === 0 ? (
          <div className="empty-state" style={{ margin: "auto 0", padding: "24px 12px" }}>
            <EmptyAgentIllustration />
            <div className="empty-state-title">{t("emptyAgentTitle")}</div>
            <div className="muted" style={{ maxWidth: 270, fontSize: 12 }}>
              {t("emptyAgentDesc")}
            </div>
            {!project ? (
              <div className="row" style={{ gap: 6, marginTop: 4 }}>
                <button className="secondary" onClick={onNewProject}>
                  <FolderPlus size={13} /> {t("emptyProjectsCta")}
                </button>
                <button className="ghost-btn" onClick={onOpenTerminal}>
                  <TerminalSquare size={13} /> {t("openTerminalBtn")}
                </button>
              </div>
            ) : (
              <div
                style={{
                  display: "flex",
                  flexDirection: "column",
                  alignItems: "stretch",
                  gap: 6,
                  width: "100%",
                  maxWidth: 270,
                  marginTop: 6,
                }}
              >
                <button
                  type="button"
                  className="manga-chip"
                  onClick={() => setPrompt(t("starterPrompt1"))}
                >
                  ↗ {t("starterPrompt1Label")}
                </button>
                <button
                  type="button"
                  className="manga-chip"
                  onClick={() => setPrompt(t("starterPrompt2"))}
                >
                  ↗ {t("starterPrompt2Label")}
                </button>
                <button
                  type="button"
                  className="ghost-btn"
                  style={{ alignSelf: "center", marginTop: 2 }}
                  onClick={onOpenTerminal}
                >
                  <TerminalSquare size={13} /> {t("openTerminalBtn")}
                </button>
              </div>
            )}
          </div>
        ) : (
          renderedMessages.map((msg) => {
            const isUser = msg.role === "user";
            const badge = messageBadge(msg);
            const usedSkills = isUser ? [] : extractUsedSkills(msg.logs);
            const ctxUsage = isUser ? null : extractLatestContextUsage(msg.logs);
            const logsExpanded = !!expandedLogs[msg.id];
            return (
              <div
                key={msg.id}
                className="chat-message"
                data-role={msg.role}
              >
                <div className="row" style={{ justifyContent: "space-between" }}>
                  <strong
                    style={{
                      fontSize: 10.5,
                      letterSpacing: "0.05em",
                      color: "var(--text-muted)",
                    }}
                  >
                    {isUser ? t("youLabel") : t("agentLabel")}
                  </strong>
                  <div className="row" style={{ gap: 4 }}>
                    {ctxUsage && ctxUsage.percent !== undefined && (
                      <span
                        className={`badge ${ctxUsage.percent >= 90 ? "err" : ctxUsage.percent >= 75 ? "warn" : "info"}`}
                        style={{ fontSize: 9.5, padding: "0 5px" }}
                        title={
                          ctxUsage.size
                            ? `${ctxUsage.used.toLocaleString()} / ${ctxUsage.size.toLocaleString()} tokens`
                            : `${ctxUsage.used.toLocaleString()} tokens`
                        }
                      >
                        {ctxUsage.percent}% ctx
                      </span>
                    )}
                    {!isUser && msg.status !== "completed" && (
                      <span
                        className={`badge ${badge?.cls ?? "info"}`}
                        style={{ fontSize: 10 }}
                      >
                        {badge ? t(badge.key) : msg.status}
                      </span>
                    )}
                    {!isUser && msg.status === "completed" && (
                      <span
                        style={{
                          fontSize: 10.5,
                          color: "var(--sage-text)",
                          fontWeight: 500,
                        }}
                      >
                        {t("statusAgentReplied")}
                      </span>
                    )}
                  </div>
                </div>

                <div
                  style={{
                    whiteSpace: "pre-wrap",
                    wordBreak: "break-word",
                    fontSize: 12.5,
                    lineHeight: 1.5,
                  }}
                >
                  {msg.content && !isUser ? <AgentMarkdown text={msg.content} />
                    : msg.content || (msg.status === "running" ? t("thinkingPlaceholder") : "")}
                </div>

                {!isUser && msg.status === "incomplete" && (
                  <div
                    role="status"
                    style={{
                      display: "flex",
                      flexWrap: "wrap",
                      alignItems: "center",
                      gap: 8,
                      fontSize: 12,
                      lineHeight: 1.5,
                    }}
                  >
                    <span>{t("agentIncompleteHint")}</span>
                    {latest?.id === msg.id && msg.sessionId === activeSessionId &&
                      !activeRunId && activeProfileId && !terminalOnly && !attachmentDraft.busy &&
                      !prompt.trim() && !attachmentDraft.rows.length && (
                        <button
                          type="button"
                          className="secondary"
                          onClick={() =>
                            onSendPrompt(
                              t("agentContinuePrompt"),
                              availableEfforts.includes(effort) ? effort : undefined,
                              "edit"
                            )
                          }
                        >
                          {t("agentContinueVideo")}
                        </button>
                    )}
                  </div>
                )}

                {msg.changedFiles.length > 0 && (
                  <div className="row" style={{ flexWrap: "wrap", gap: 4 }}>
                    <FileCode2 size={12} color="var(--sage)" />
                    {msg.changedFiles.slice(0, 8).map((f) => (
                      <span
                        key={f}
                        className="mono"
                        style={{
                          fontSize: 10.5,
                          padding: "1px 6px",
                          borderRadius: 4,
                          background: "var(--sage-tint)",
                          color: "var(--sage-text)",
                        }}
                      >
                        {f}
                      </span>
                    ))}
                    {msg.changedFiles.length > 8 && (
                      <span className="muted">
                        +{msg.changedFiles.length - 8}
                      </span>
                    )}
                  </div>
                )}

                {usedSkills.length > 0 && (
                  <div className="row" style={{ flexWrap: "wrap", gap: 4 }}>
                    <span className="muted" style={{ fontSize: 10 }}>{t("usedSkillsLabel")}:</span>
                    {usedSkills.map((sk) => (
                      <span key={sk} className="badge info" style={{ fontSize: 9.5 }}>{sk}</span>
                    ))}
                  </div>
                )}

                {msg.logs.length > 0 && (
                  <div>
                    <button
                      type="button"
                      className="ghost-btn"
                      onClick={() =>
                        setExpandedLogs((prev) => ({
                          ...prev,
                          [msg.id]: !prev[msg.id],
                        }))
                      }
                      style={{
                        padding: "2px 4px",
                        minHeight: 22,
                        fontSize: 11,
                        color: "var(--text-muted)",
                      }}
                    >
                      {logsExpanded ? (
                        <ChevronDown size={12} />
                      ) : (
                        <ChevronRight size={12} />
                      )}
                      <Wrench size={11} />
                      {t("executionLogsLabel")} ({msg.logs.length})
                    </button>
                    {logsExpanded && (
                      <pre
                        className="mono"
                        style={{
                          margin: "4px 0 0",
                          padding: 8,
                          background: "var(--bg-root)",
                          border: "1px solid var(--border)",
                          borderRadius: 6,
                          fontSize: 11,
                          maxHeight: 160,
                          overflow: "auto",
                          whiteSpace: "pre-wrap",
                        }}
                      >
                        {msg.logs.slice(-150).join("\n")}
                      </pre>
                    )}
                  </div>
                )}

                {!isUser &&
                  (msg.status === "permission_denied" ||
                    msg.status === "awaiting_permission") && (
                    <div className="row">
                      <button className="secondary" onClick={onOpenTerminal}>
                        <TerminalSquare size={12} /> {t("resolveInTerminalBtn")}
                      </button>
                    </div>
                  )}
              </div>
            );
          })
        )}
      </div>

      {/* Unified Chat-First Bottom Composer with Docked Selectors */}
      <div className="agent-composer-wrap" style={{ padding: "10px", borderTop: "2px solid var(--border)" }}>
        {sessionGrants && sessionGrants.length > 0 && (
          <div className="row" style={{ gap: 6, flexWrap: "wrap", marginBottom: 6, fontSize: 11 }}>
            <span className="muted">{t("agentSessionGrants")}:</span>
            {sessionGrants.map((scope) => (
              <button
                key={scope}
                type="button"
                className="secondary"
                style={{ padding: "2px 6px", fontSize: 10 }}
                onClick={() => onRevokeGrant?.(scope)}
                title={t("agentRevokeGrants")}
              >
                {scope} ×
              </button>
            ))}
          </div>
        )}
        {approval && <div className="agent-approval" role="alert">
        <strong>{t("agentApproval")}{pendingApprovalCount > 1 ? ` (+${pendingApprovalCount - 1})` : ""}</strong>
        <pre>{approval.detail}</pre>
        <div className="row" style={{ flexWrap: "wrap", gap: 6 }}>
          <button type="button" style={{ whiteSpace: "nowrap" }} onClick={() => onApproval(true, false)}>{t("agentApprove")}</button>
          <button type="button" className="secondary" style={{ whiteSpace: "nowrap" }} onClick={() => onApproval(true, true)}>{t("agentApproveSession")}</button>
          <button type="button" style={{ whiteSpace: "nowrap" }} onClick={() => onApproval(false, false)}>{t("agentDecline")}</button>
        </div>
      </div>}
      <AttachmentComposer draft={attachmentDraft} lang={language} enabled={Boolean(project) && composerVisible}
        className="composer-card" onSubmit={handleSubmit}>
          <textarea
            rows={2}
            className="composer-textarea"
            disabled={!project}
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
                handleSubmit(e);
              }
            }}
            placeholder={
              project
                ? t("promptPlaceholderActive")
                : t("promptPlaceholderNoProject")
            }
          />

          {/* Compact Selector Strip — row 1: Engine & Agent, row 2: Model & Skills */}
          <div className="composer-selectors">
            <div style={{ flex: "1 1 122px", minWidth: 118 }}>
              <FlatSelect
                compact
                openUp
                disabled={!project || !!activeRunId}
                triggerClassName="pill"
                leadingIcon={<Layers size={11} />}
                value={project?.engineId ?? "hyperframes"}
                options={engineOptions}
                onChange={onChangeEngine}
                ariaLabel={t("engineField")}
                title={activeRunId ? t("stopRunToSwitchEngine") : t("engineField")}
              />
            </div>

            <div style={{ flex: "1 1 118px", minWidth: 112 }}>
              <SearchableSelect
                openUp
                triggerClassName="pill"
                leadingIcon={<Bot size={11} />}
                value={activeProfileId ?? ""}
                options={profileOptions}
                onChange={onSelectProfile}
                placeholder={t("noAgentConfigured")}
                searchPlaceholder={t("searchAgentPlaceholder")}
                ariaLabel={t("agentField")}
                minMenuWidth={250}
                footer={(close) => (
                  <div
                    className="row"
                    style={{
                      borderTop: "1px solid var(--border)",
                      paddingTop: 6,
                      justifyContent: "space-between",
                    }}
                  >
                    <button
                      type="button"
                      className="ghost-btn"
                      style={{ color: "var(--accent)", fontSize: 11.5 }}
                      onClick={() => { close(); onOpenAddWizard(); }}
                    >
                      <Plus size={12} /> {t("addSetupBtn").replace(/^\+\s*/, "")}
                    </button>
                    {activeProfileId && (
                      <button
                        type="button"
                        className="ghost-btn"
                        style={{ fontSize: 11.5 }}
                        onClick={() => { close(); onEditActiveProfile(); }}
                      >
                        <Pencil size={11} /> {t("editProfileBtn")}
                      </button>
                    )}
                  </div>
                )}
              />
            </div>

            <div style={{ flex: 1, minWidth: 120 }}>
              <SearchableSelect
                openUp
                alignRight
                disabled={!activeProfileId || terminalOnly || profileKind === "xkiro"}
                triggerClassName="pill"
                leadingIcon={<Cpu size={11} />}
                value={selectedModel}
                triggerLabel={activeModelTriggerLabel}
                options={modelOptions}
                onChange={onSelectModel}
                placeholder={t("autoModelShort")}
                searchPlaceholder={t("searchModelsPlaceholder")}
                ariaLabel={t("modelField")}
                minMenuWidth={310}
                menuHeader={
                  <button
                    type="button"
                    className="icon-btn ghost-btn"
                    title={t("refreshModelsBtn")}
                    aria-label={t("refreshModelsBtn")}
                    disabled={!activeProfileId || modelsLoading}
                    onClick={() => onRefreshModels(true)}
                  >
                    <RefreshCw size={12} />
                  </button>
                }
                banner={
                  modelDiscovery ? (
                    <div
                      className={`badge ${
                        modelDiscovery.status === "auth_required" ? "warn" : "info"
                      }`}
                      style={{ padding: "6px 8px", whiteSpace: "normal" }}
                    >
                      {modelDiscovery.status !== "ok" && <AlertTriangle size={13} style={{ flexShrink: 0 }} />}
                      <span>{modelDiscovery.message || t("adapterCatalogNote")} · {new Date(modelDiscovery.fetchedAt).toLocaleString()}</span>
                    </div>
                  ) : undefined
                }
                footer={
                  <div
                    className="row"
                    style={{ borderTop: "1px solid var(--border)", paddingTop: 6 }}
                  >
                    <input
                      type="text"
                      value={manualModelInput}
                      onChange={(e) => setManualModelInput(e.target.value)}
                      placeholder={t("manualModelPlaceholder")}
                      style={{ flex: 1 }}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" && manualModelInput.trim()) {
                          e.preventDefault();
                          onAddManualModel(manualModelInput.trim());
                          onSelectModel(manualModelInput.trim());
                          setManualModelInput("");
                        }
                      }}
                    />
                    <button
                      type="button"
                      className="secondary"
                      onClick={() => {
                        if (manualModelInput.trim()) {
                          onAddManualModel(manualModelInput.trim());
                          onSelectModel(manualModelInput.trim());
                          setManualModelInput("");
                        }
                      }}
                    >
                      {t("useManualBtn")}
                    </button>
                  </div>
                }
              />
            </div>

            {/* Skills upward popover */}
            <div ref={skillsWrapRef} style={{ position: "relative" }}>
              <button
                type="button"
                disabled={!project}
                className="flat-select-trigger pill"
                style={{
                  gap: 4,
                  color:
                    (project?.selectedSkills.length ?? 0) > 0
                      ? "var(--ochre-text)"
                      : "var(--text-secondary)",
                }}
                title={`${t("engineSkillsAutoTip")}${project?.engineId ? ` (${project.engineId})` : ""} · ${t("skillsBtnLabel")} (~${selectedTokenEstimate} tok)`}
                aria-expanded={skillsOpen}
                onClick={() => setSkillsOpen((v) => !v)}
              >
                <Sparkles size={11} color="var(--ochre)" />
                <span className="mono">{(project?.selectedSkills.length ?? 0) > 0 ? project?.selectedSkills.length : "Auto"}</span>
              </button>

              {skillsPresent && (
                <FloatingMenu open={skillsOpen} alignRight openUp
                  style={{ width: 296, maxHeight: 280, overflowY: "auto" }}
                >
                  <div className="row" style={{ justifyContent: "space-between", padding: "0 2px" }}>
                    <strong style={{ fontSize: 11.5 }}>{t("engineSkillsAutoTip")}{project?.engineId ? ` (${project.engineId})` : ""}</strong>
                    <span className="muted mono" style={{ fontSize: 10.5 }}>
                      ~{selectedTokenEstimate} tok
                    </span>
                  </div>
                  <input
                    type="search"
                    value={skillQuery}
                    onChange={(e) => setSkillQuery(e.target.value)}
                    placeholder={t("searchSkillsPlaceholder")}
                    style={{ width: "100%" }}
                  />
                  {filteredSkills.length === 0 ? (
                    <div className="muted" style={{ padding: 6, fontSize: 11.5 }}>
                      {t("noSkillsFound")}
                    </div>
                  ) : (
                    <div style={{ maxHeight: 190, overflowY: "auto", display: "flex", flexDirection: "column", gap: 2 }}>
                      {filteredSkills.map((s) => {
                        const checked =
                          selectedSkillsSet.has(s.id) || selectedSkillsSet.has(s.name);
                        return (
                          <label
                            key={s.id}
                            style={{
                              display: "flex",
                              alignItems: "flex-start",
                              gap: 7,
                              padding: "5px 6px",
                              borderRadius: 5,
                              cursor: "pointer",
                              background: checked ? "var(--accent-tint)" : "transparent",
                            }}
                          >
                            <input
                              type="checkbox"
                              checked={checked}
                              onChange={() => onToggleSkill(s.id)}
                            />
                            <div style={{ flex: 1, minWidth: 0 }}>
                              <div className="row" style={{ justifyContent: "space-between" }}>
                                <strong className="ellipsis" style={{ fontSize: 12 }}>
                                  {s.name}
                                </strong>
                                {s.isMechPixel && (
                                  <span className="badge info" style={{ fontSize: 9.5 }}>
                                    Mech Pixel
                                  </span>
                                )}
                              </div>
                              <div className="muted ellipsis" style={{ fontSize: 11 }} title={s.description}>
                                {s.description}
                              </div>
                            </div>
                          </label>
                        );
                      })}
                    </div>
                  )}
                </FloatingMenu>
              )}
            </div>
          </div>

          {handoffPending && !terminalOnly && (
            <p className="muted agent-handoff-hint" role="status">
              {t(activeRunId ? "agentHandoffBusy" : "agentHandoffReady")}
            </p>
          )}
          {/* Action Footer */}
          <div className="row composer-actions" style={{ justifyContent: "space-between", gap: 6 }}>
            <div className="row" style={{ gap: 2 }}>
              <button
                type="button"
                className="icon-btn ghost-btn"
                disabled={!project || attachmentDraft.busy}
                onClick={() => void pickChatAttachments(attachmentDraft)}
                title={t("attachFileTip")}
                aria-label={t("attachFileTip")}
              >
                <Paperclip size={13} />
              </button>
              <button
                type="button"
                className="icon-btn ghost-btn"
                disabled={!project || !!activeRunId || messages.length === 0}
                onClick={onRetryLast}
                title={t("retryLastTip")}
                aria-label={t("retryLastTip")}
              >
                <RotateCcw size={13} />
              </button>
              {availableEfforts.length > 0 && (
                <FlatSelect
                  triggerClassName="agent-choice reasoning-effort-select"
                  menuClassName="agent-choice-menu"
                  minMenuWidth={144}
                  openUp
                  ariaLabel={t("reasoningEffort")}
                  title={t("reasoningEffort")}
                  leadingIcon={<Gauge size={13} aria-hidden="true" />}
                  value={availableEfforts.includes(effort) ? effort : ""}
                  onChange={setEffort}
                  options={[
                    { value: "", label: t("autoModelShort") },
                    ...availableEfforts.map((value) => {
                      const label = EFFORT_LABELS.get(value);
                      return { value, label: label ? t(label) : value };
                    }),
                  ]}
                />
              )}
            </div>

            {activeRunId ? (
              <button
                type="button"
                className="danger"
                style={{ minHeight: 28, padding: "3px 10px", fontSize: 12 }}
                onClick={onStopRun}
              >
                <Square size={12} /> {t("stopRunBtn")}
              </button>
            ) : (
              <button
                type="submit"
                className="primary"
                style={{ minHeight: 28, padding: "3px 11px", fontSize: 12 }}
                disabled={sendDisabled}
              >
                <Send size={12} /> {t("sendAgentPrompt")}
              </button>
            )}
          </div>
        </AttachmentComposer>
      </div>
    </section>
  );
});
