import { attachmentError, finishAttachmentSubmission, useAttachmentDraft, type AttachmentDraft } from "./components/attachments/attachmentState";
import { enableAttachmentTiming } from "./components/attachments/attachmentTiming";
import type { TerminalAgentLaunch } from "./components/terminal/TerminalDrawer";
import { AnimatedPresence } from "./components/ui/AnimatedPresence";
import { TooltipLayer } from "./components/ui/TooltipLayer";
import { AboutDialog } from "./components/ui/AboutDialog";
import React, {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import {
  AudioLines,
  Clapperboard,
  FileText,
  Globe,
  Info,
  LayoutGrid,
  Monitor,
  Moon,
  PanelLeftOpen,
  Bot,
  PanelRightOpen,
  Scissors,
  Settings,
  Sun,
  TerminalSquare,
} from "lucide-react";
import { AgentPanel } from "./components/agent/AgentPanel";
import { BrandStampMark } from "./components/illustrations/StudioIllustrations";
import { ResizeHandle } from "./components/layout/ResizeHandle";
import { MediaPanel } from "./components/media/MediaPanel";
import { ProjectSidebar } from "./components/sidebar/ProjectSidebar";
import { StudioStage } from "./components/studio/StudioStage";
import { I18nProvider, useI18n } from "./i18n/I18nContext";
import { ipc } from "./lib/ipc";
import { createLatestRequest } from "./lib/latestRequest";
import { clearAgentApproval, isFinalAgentStatus, updateAgentRuns } from "./lib/agentRuns";
import type {
  AgentProfile,
  AgentStreamEvent,
  AppInfoPayload,
  ChatMessage,
  ChatSession,
  CompositionInfo,
  DiscoveredAgent,
  EngineStatus,
  LayoutPreferences,
  MediaMetadata,
  MotionMode,
  ModelDiscoveryResult,
  Project,
  ProjectMediaItem,
  ProjectTemplateInfo,
  RenderJobRecord,
  SkillInfo,
  ThemeMode,
  TaskMode,
  TimelineClip,
  TimelineData,
} from "./types";

const StudioDashboard = lazy(() =>
  import("./components/dashboard/StudioDashboard").then((m) => ({
    default: m.StudioDashboard,
  }))
);

const TerminalDrawer = lazy(() =>
  import("./components/terminal/TerminalDrawer").then((m) => ({
    default: m.TerminalDrawer,
  }))
);

const ScriptStudio = lazy(() =>
  import("./components/script/ScriptStudio").then((m) => ({
    default: m.ScriptStudio,
  }))
);

const VideoEditorWorkspace = lazy(() =>
  import("./features/video-editor/pages/VideoEditorWorkspace").then((m) => ({
    default: m.VideoEditorWorkspace,
  }))
);

const AudioStudioWorkspace = lazy(() =>
  import("./features/audio-studio/AudioStudioWorkspace").then((m) => ({
    default: m.AudioStudioWorkspace,
  }))
);

const AddAgentWizard = lazy(() => import("./components/agent/AddAgentWizard").then(
  ({ AddAgentWizard }) => ({ default: AddAgentWizard })
));
const SettingsModal = lazy(() => import("./components/settings/SettingsModal").then(
  ({ SettingsModal }) => ({ default: SettingsModal })
));

const DEFAULT_LAYOUT: LayoutPreferences = {
  sidebarOpen: true,
  sidebarWidth: 252,
  agentWidth: 350,
  agentOpen: true,
  mediaOpen: true,
  mediaWidth: 276,
  timelineHeight: 208,
  terminalOpen: false,
  terminalHeight: 224,
  reducedMotion: false,
  motionMode: "full",
  language: "en",
  themeMode: "dark",
};

function resolveTheme(mode: ThemeMode, sysLight: boolean): "light" | "dark" {
  if (mode === "system") return sysLight ? "light" : "dark";
  return mode;
}

const StudioWorkspace: React.FC<{
  layout: LayoutPreferences;
  resolvedTheme: "light" | "dark";
  updateLayout: (patch: Partial<LayoutPreferences>) => void;
}> = ({ layout, resolvedTheme, updateLayout }) => {
  const { t } = useI18n();
  const shellRef = useRef<HTMLDivElement>(null);
  const liveDimsRef = useRef({
    sidebarWidth: layout.sidebarWidth,
    agentWidth: layout.agentWidth,
    mediaWidth: layout.mediaWidth,
    timelineHeight: layout.timelineHeight,
    terminalHeight: layout.terminalHeight,
  });

  const [workspaceTab, setWorkspaceTab] = useState<
    "dashboard" | "studio" | "script" | "editor" | "audio"
  >("studio");
  const [audioInitialText, setAudioInitialText] = useState<string>("");
  const [editorHandoff, setEditorHandoff] = useState<{
    id: string;
    kind: "asset" | "script";
    assetPath?: string;
    title?: string;
    scriptText?: string;
    scenes?: Array<{ title: string; durationSecs: number; narration: string }>;
  } | null>(null);
  const [nleExportCount, setNleExportCount] = useState(0);
  const [beginProjectSelection] = useState(createLatestRequest);
  const [beginProjectLoad] = useState(createLatestRequest);
  const [beginVideoProbe] = useState(createLatestRequest);
  const [beginModelDiscovery] = useState(createLatestRequest);
  const [beginSessionLoad] = useState(createLatestRequest);
  const projectIdRef = useRef<string | null>(null);
  const [projectLoadError, setProjectLoadError] = useState(false);
  const [importRequested, setImportRequested] = useState(false);
  const clearImportRequest = useCallback(() => setImportRequested(false), []);
  const clearNewRequest = useCallback(() => setExternalNewTemplate(null), []);
  const [terminalMounted, setTerminalMounted] = useState(layout.terminalOpen);

  const [projects, setProjects] = useState<Project[]>([]);
  const [templates, setTemplates] = useState<ProjectTemplateInfo[]>([]);
  const [activeProject, setActiveProject] = useState<Project | null>(null);
  const [externalNewTemplate, setExternalNewTemplate] =
    useState<ProjectTemplateInfo | null>(null);

  const [engines, setEngines] = useState<EngineStatus[]>([]);
  const [discoveredAgents, setDiscoveredAgents] = useState<DiscoveredAgent[]>(
    []
  );
  const [profiles, setProfiles] = useState<AgentProfile[]>([]);
  const [activeProfileId, setActiveProfileId] = useState<string | null>(null);
  const [modelDiscovery, setModelDiscovery] =
    useState<ModelDiscoveryResult | null>(null);
  const [modelsLoading, setModelsLoading] = useState(false);
  const [selectedModel, setSelectedModel] = useState("");
  const [skills, setSkills] = useState<SkillInfo[]>([]);

  const [sessions, setSessions] = useState<ChatSession[]>([]);
  const [activeSessionId, setActiveSessionId] = useState<string | null>(null);
  const [agentRuns, setAgentRuns] = useState<Parameters<typeof updateAgentRuns>[0]>(() => new Map());
  const [agentLaunch, setAgentLaunch] = useState<TerminalAgentLaunch | null>(null);
  const [agentError, setAgentError] = useState("");
  const [sessionGrants, setSessionGrants] = useState<string[]>([]);
  const activeSessionRef = useRef<string | null>(null);
  useEffect(() => {
    activeSessionRef.current = activeSessionId;
    if (!activeSessionId) {
      setSessionGrants([]);
      return;
    }
    void ipc.listSessionGrants(activeSessionId).then(setSessionGrants).catch(() => setSessionGrants([]));
  }, [activeSessionId]);

  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const activeRun = activeProject ? agentRuns.get(activeProject.id) : undefined;
  const activeRunId = activeRun?.runId ?? null;
  const approval = activeRun?.approval ?? null;
  const [activeStatus, setActiveStatus] = useState<string | null>(null);
  const pendingDraftRuns = useRef(new Map<string, { key: string; prompt: string; paths: string[]; runId?: string; completion?: AgentStreamEvent }>());
  const [prefillPrompt, setPrefillPrompt] = useState<string | null>(null);

  const [composition, setComposition] = useState<CompositionInfo | null>(null);
  const [mediaItems, setMediaItems] = useState<ProjectMediaItem[]>([]);
  const refreshAttachmentMedia = useCallback((id: string) => {
    if (projectIdRef.current !== id) return;
    void ipc.listProjectMedia(id).then((items) => {
      if (projectIdRef.current === id) setMediaItems(items);
    }).catch(() => {});
  }, []);
  const studioDraft = useAttachmentDraft({
    projectId: workspaceTab === "studio" ? activeProject?.id ?? null : null,
    projectKind: "studio", surface: "video",
  }, refreshAttachmentMedia);

  const [previewVideoPath, setPreviewVideoPath] = useState<string | null>(null);
  const previewPathRef = useRef<string | null>(null);
  const [previewMeta, setPreviewMeta] = useState<MediaMetadata | null>(null);
  const [previewCacheBust, setPreviewCacheBust] = useState(1);
  const [timeline, setTimeline] = useState<TimelineData | null>(null);
  const [activeRenderJob, setActiveRenderJob] =
    useState<RenderJobRecord | null>(null);
  const [renderLogs, setRenderLogs] = useState<string[]>([]);

  const [showWizard, setShowWizard] = useState(false);
  const [editingProfile, setEditingProfile] = useState<AgentProfile | null>(
    null
  );
  const [showSettings, setShowSettings] = useState(false);
  const [showAbout, setShowAbout] = useState(false);
  const [appInfo, setAppInfo] = useState<AppInfoPayload | null>(null);
  const [settingsTab, setSettingsTab] = useState<
    "agents" | "skills" | "engines" | "voice" | "storage" | "telemetry"
  >("agents");

  // Sync CSS layout variables from persisted layout
  useEffect(() => {
    liveDimsRef.current = {
      sidebarWidth: layout.sidebarWidth,
      agentWidth: layout.agentWidth,
      mediaWidth: layout.mediaWidth,
      timelineHeight: layout.timelineHeight,
      terminalHeight: layout.terminalHeight,
    };
    const el = shellRef.current;
    if (!el) return;
    el.style.setProperty("--sidebar-w", `${layout.sidebarWidth}px`);
    el.style.setProperty("--agent-w", `${layout.agentWidth}px`);
    el.style.setProperty("--media-w", `${layout.mediaWidth}px`);
    el.style.setProperty("--timeline-h", `${layout.timelineHeight}px`);
    el.style.setProperty("--terminal-h", `${layout.terminalHeight}px`);
  }, [
    layout.sidebarWidth,
    layout.agentWidth,
    layout.mediaWidth,
    layout.timelineHeight,
    layout.terminalHeight,
  ]);

  useEffect(() => {
    if (layout.terminalOpen && !terminalMounted) {
      setTerminalMounted(true);
    }
  }, [layout.terminalOpen, terminalMounted]);

  const mutateDimVar = useCallback(
    (
      key: keyof typeof liveDimsRef.current,
      cssVar: string,
      delta: number,
      min: number,
      max: number
    ) => {
      const next = Math.max(min, Math.min(max, liveDimsRef.current[key] + delta));
      liveDimsRef.current[key] = next;
      shellRef.current?.style.setProperty(cssVar, `${next}px`);
    },
    []
  );

  const commitDims = useCallback(() => {
    updateLayout({ ...liveDimsRef.current });
  }, [updateLayout]);

  const refreshModels = useCallback(
    async (profileId: string, forceRefresh: boolean) => {
      const current = beginModelDiscovery();
      setModelDiscovery(null);
      setModelsLoading(true);
      try {
        const res = await ipc.discoverAgentModels(profileId, forceRefresh);
        if (current()) setModelDiscovery(res);
      } catch {
        if (current()) setModelDiscovery(null);
      } finally {
        if (current()) setModelsLoading(false);
      }
    },
    [beginModelDiscovery]
  );

  const selectPreview = useCallback(async (path: string | null) => {
    const current = beginVideoProbe();
    previewPathRef.current = path;
    setPreviewVideoPath(path);
    setPreviewMeta(null);
    setPreviewCacheBust((version) => version + 1);
    if (!path) return;
    const metadata = await ipc.probeMediaFile(path).catch(() => null);
    if (current()) setPreviewMeta(metadata);
  }, [beginVideoProbe]);

  const loadProjectData = useCallback(
    async (proj: Project) => {
      const current = beginProjectLoad();
      const sessionCurrent = beginSessionLoad();
      const ownsProject = () => current() && projectIdRef.current === proj.id;

      const [sessList, media, tl, comp, renders] = await Promise.all([
        ipc.listSessions(proj.id),
        ipc.listProjectMedia(proj.id),
        ipc.getProjectTimeline(proj.id).catch(() => null),
        ipc.inspectComposition(proj.id).catch(() => null),
        ipc.listRenderJobs(proj.id).catch(() => []),
      ]);

      if (!ownsProject()) return;
      setSessions(sessList);
      if (sessionCurrent()) {
        const first = sessList[0]?.id ?? null;
        setActiveSessionId(first);
        setMessages([]);
        if (first) {
          void ipc.listMessages(first).then((list) => {
            if (ownsProject() && sessionCurrent()) setMessages(list);
          }).catch(() => {});
        }
      }

      setMediaItems(media);
      setTimeline(tl);
      setComposition(comp);
      setActiveRenderJob(renders[0] ?? null);

      const latestOut =
        comp?.latestOutputPath ??
        media.find((m) => m.category === "output")?.absPath ??
        media.find((m) => m.category === "video")?.absPath ??
        null;
      void selectPreview(latestOut);

      if (proj.agentProfileId) {
        setActiveProfileId(proj.agentProfileId);
        setSelectedModel(proj.modelId ?? "");
        void refreshModels(proj.agentProfileId, false);
      } else if (proj.modelId) {
        setSelectedModel(proj.modelId);
      }
    },
    [beginProjectLoad, beginSessionLoad, refreshModels, selectPreview]
  );

  // Fast startup boot: load essential DB state first, defer heavy CLI/skill probes
  useEffect(() => {
    const boot = async () => {
      void ipc.getAppInfo().then(setAppInfo).catch(() => {});
      void ipc.listEngines().then(setEngines).catch(() => {});
      const [tplList, projList, profList] = await Promise.all([
        ipc.listTemplates(),
        ipc.listProjects(true),
        ipc.listAgentProfiles(),
      ]);

      setTemplates(tplList);
      setProjects(projList);
      setProfiles(profList);

      const recent = projList.find((p) => !p.archived) ?? projList[0] ?? null;
      const defProf = profList.find((p) => p.isDefault) ?? profList[0] ?? null;
      if (defProf && !recent?.agentProfileId) {
        setActiveProfileId(defProf.id);
        setSelectedModel(defProf.lastUsedModel ?? defProf.defaultModel ?? "");
        void refreshModels(defProf.id, false);
      }

      if (recent) {
        projectIdRef.current = recent.id;
        setActiveProject(recent);
        void loadProjectData(recent).catch(() => setProjectLoadError(true));
      }

      // Non-blocking background discovery after first paint
      window.setTimeout(() => {
        void Promise.all([ipc.discoverAgents(), ipc.listSkills()]).then(
          async ([discAgents, skillList]) => {
            setDiscoveredAgents(discAgents);
            setSkills(skillList);

            if (profList.length === 0) {
              const firstInstalled = discAgents.find(
                (a) =>
                  a.installed &&
                  a.adapterKind !== "custom_cli" &&
                  a.adapterKind !== "custom_http"
              );
              if (firstInstalled) {
                const created = await ipc.saveAgentProfile({
                  name: firstInstalled.displayName,
                  adapterKind: firstInstalled.adapterKind,
                  executablePath: firstInstalled.executablePath,
                  args: [],
                  inputMode: "arg",
                  modelArgFlag: firstInstalled.defaultModelFlag,
                  env: {},
                  workingDirOverride: null,
                  timeoutSecs: 900,
                  endpointUrl: null,
                  apiKey: null,
                  defaultModel: null,
                  manualModels: [],
                  isDefault: true,
                });
                setProfiles([created]);
                setActiveProfileId(created.id);
                void refreshModels(created.id, false);
              }
            }
          }
        ).catch(() => {});
      }, 60);
    };
    void boot().catch(() => setProjectLoadError(true));
  }, [loadProjectData, refreshModels]);

  const activeProjectId = activeProject?.id ?? null;
  useEffect(() => {
    void ipc.watchActiveProject(activeProjectId).catch(() => {});
  }, [activeProjectId]);

  // Optional zero-overhead rAF frame timing benchmark (active only with FRAMEBRIDGE_BENCH_RAF=1)
  useEffect(() => {
    let cancelled = false;
    let rafId = 0;
    let timerId = 0;
    void ipc
      .getAppInfo()
      .then((info) => {
        if (cancelled || !info.benchRaf) return;
        enableAttachmentTiming();
        timerId = window.setTimeout(() => {
          const deltas: number[] = [];
          let last = performance.now();
          const step = (now: number) => {
            if (cancelled) return;
            deltas.push(now - last);
            last = now;
            if (deltas.length < 90) {
              rafId = requestAnimationFrame(step);
            } else {
              const sorted = [...deltas].sort((a, b) => a - b);
              const avg = deltas.reduce((a, b) => a + b, 0) / deltas.length;
              const p95 = sorted[Math.floor(sorted.length * 0.95)] ?? avg;
              const max = sorted[sorted.length - 1] ?? avg;
              const dropped = deltas.filter((d) => d > 20).length;
              void ipc.reportFrameMetrics({
                avgMs: avg,
                p95Ms: p95,
                maxMs: max,
                fps: avg > 0 ? 1000 / avg : 0,
                dropped,
                samples: deltas.length,
              });
            }
          };
          rafId = requestAnimationFrame(step);
        }, 1200);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      window.clearTimeout(timerId);
      cancelAnimationFrame(rafId);
    };
  }, []);

  // Global keyboard shortcut: Ctrl+` toggles terminal
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.ctrlKey && e.key === "`") {
        e.preventDefault();
        updateLayout({ terminalOpen: !layout.terminalOpen });
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [layout.terminalOpen, updateLayout]);

  // Backend event listeners
  useEffect(() => {
    const unlisteners: Array<() => void> = [];
    let disposed = false;
    let frame = 0;
    let events: AgentStreamEvent[] = [];
    const keep = (unlisten: () => void) => {
      if (disposed) unlisten();
      else unlisteners.push(unlisten);
    };
    const ownsProject = (id: string) => !disposed && projectIdRef.current === id;
    const refreshAssets = (id: string) => {
      const previousPath = previewPathRef.current;
      void ipc.listProjectMedia(id).then((items) => {
        if (!ownsProject(id)) return;
        setMediaItems(items);
        if (previousPath && previousPath === previewPathRef.current &&
            !items.some((item) => item.absPath === previousPath)) {
          void selectPreview(null);
        }
      }).catch(() => {});
    };
    const refreshTimeline = (id: string) => {
      void ipc.getProjectTimeline(id).then((data) => {
        if (ownsProject(id)) setTimeline(data);
      }).catch(() => {});
    };
    const flushAgentEvents = () => {
      frame = 0;
      const batch = events.filter((event) => ownsProject(event.projectId));
      events = [];
      if (batch.length === 0) return;
      const byMessage = new Map<string, AgentStreamEvent[]>();
      for (const event of batch) {
        const messages = byMessage.get(event.messageId) ?? [];
        messages.push(event);
        byMessage.set(event.messageId, messages);
      }
      setActiveStatus(batch.at(-1)?.status ?? null);
      setMessages((previous) => previous.map((message) => {
        const updates = byMessage.get(message.id);
        if (!updates) return message;
        let { status, changedFiles } = message;
        const text: string[] = [];
        const logs = message.logs.slice(-149);
        for (const update of updates) {
          status = update.status;
          changedFiles = update.changedFiles ?? changedFiles;
          if (update.textDelta) text.push(update.textDelta);
          if (update.logLine) logs.push(update.logLine);
        }
        return { ...message, status, changedFiles, content: message.content + text.join(""), logs: logs.slice(-150) };
      }));
    };

    void ipc.onAgentEvent((event) => {
      if (disposed) return;
      if (event.status === "connected" || event.approvalId || isFinalAgentStatus(event.status)) {
        setAgentRuns((runs) => updateAgentRuns(runs, event));
      }
      const pending = pendingDraftRuns.current.get(event.projectId);
      if (pending && event.status === "connected" && !pending.runId) pending.runId = event.runId;
      if (pending && isFinalAgentStatus(event.status)) {
        if (!pending.runId) pending.completion = event;
        if (pending.runId === event.runId) {
          const success = event.status === "completed";
          finishAttachmentSubmission(pending.key, success, pending.prompt, pending.paths);
          pendingDraftRuns.current.delete(event.projectId);
          if (!success && ownsProject(event.projectId)) setAgentError(event.error ?? event.status);
        }
      }
      if (!ownsProject(event.projectId)) return;
      events.push(event);
      if (!frame) frame = requestAnimationFrame(flushAgentEvents);
      if (events.length >= 256) {
        cancelAnimationFrame(frame);
        flushAgentEvents();
      }
      if (isFinalAgentStatus(event.status)) {
        if (event.sessionId === activeSessionRef.current) {
          void ipc.listMessages(event.sessionId).then((list) => {
            if (ownsProject(event.projectId) && event.sessionId === activeSessionRef.current) setMessages(list);
          }).catch(() => {});
        }
        refreshAssets(event.projectId);
        refreshTimeline(event.projectId);
      }
    }).then(keep).catch(() => {});

    void ipc.onRenderEvent((event) => {
      if (!ownsProject(event.projectId)) return;
      setActiveRenderJob((previous) =>
        (previous?.id === event.jobId || previous?.id === "pending")
          ? { ...previous, id: event.jobId, status: event.status, outputPath: event.outputPath ?? previous.outputPath, error: event.error ?? previous.error }
          : previous
      );
      const line = event.logLine;
      if (line) setRenderLogs((previous) => [...previous.slice(-79), line]);
      if (event.status === "completed" && event.outputPath) {
        void selectPreview(event.outputPath);
        refreshAssets(event.projectId);
        refreshTimeline(event.projectId);
      }
    }).then(keep).catch(() => {});

    void ipc.onProjectFilesChanged((event) => {
      if (!ownsProject(event.projectId)) return;
      refreshAssets(event.projectId);
      if (event.hasMediaChange) {
        void ipc.inspectComposition(event.projectId).then((comp) => {
          if (!ownsProject(event.projectId)) return;
          setComposition(comp);
          if (comp.latestOutputPath) void selectPreview(comp.latestOutputPath);
        }).catch(() => {});
        refreshTimeline(event.projectId);
      }
    }).then(keep).catch(() => {});

    return () => {
      disposed = true;
      cancelAnimationFrame(frame);
      for (const unlisten of unlisteners) unlisten();
    };
  }, [selectPreview]);

  const refreshProjects = useCallback(async (includeArchived = true) => {
    setProjects(await ipc.listProjects(includeArchived));
  }, []);

  const handleSelectProject = useCallback(
    async (proj: Project) => {
      const current = beginProjectSelection();
      setProjectLoadError(false);
      setWorkspaceTab("studio");
      try {
        const opened = await ipc.openProject(proj.id);
        if (!current()) return;
        if (projectIdRef.current !== opened.id) {
          projectIdRef.current = opened.id;
          setActiveSessionId(null);
          setSessions([]);
          setMessages([]);
          setActiveStatus(null);
          setAgentError("");
          setRenderLogs([]);
          setActiveRenderJob(null);
          setComposition(null);
          setMediaItems([]);
          setTimeline(null);
          void selectPreview(null);
        }
        setActiveProject(opened);
        await loadProjectData(opened);
        if (current()) await refreshProjects(true);
      } catch {
        if (current()) setProjectLoadError(true);
      }
    },
    [beginProjectSelection, loadProjectData, refreshProjects, selectPreview]
  );

  const handleChangeEngine = useCallback(
    async (engineId: string) => {
      if (!activeProject) return;
      const updated = await ipc.updateProject({
        id: activeProject.id,
        engineId,
      });
      if (projectIdRef.current !== updated.id) return;
      setActiveProject(updated);
      await refreshProjects(true);
      await loadProjectData(updated);
    },
    [activeProject, loadProjectData, refreshProjects]
  );

  const handleSelectProfile = useCallback(
    async (profileId: string, saved?: AgentProfile) => {
      setActiveProfileId(profileId);
      const prof = saved ?? profiles.find((p) => p.id === profileId);
      const prefModel = prof?.lastUsedModel ?? prof?.defaultModel ?? "";
      setSelectedModel(prefModel);
      if (activeProject) {
        const updated = await ipc.updateProject({
          id: activeProject.id,
          agentProfileId: profileId,
          modelId: prefModel || null,
        });
        if (projectIdRef.current !== updated.id) return;
        setActiveProject(updated);
      }
      void refreshModels(profileId, false);
    },
    [activeProject, profiles, refreshModels]
  );

  const handleSelectModel = useCallback(
    async (modelId: string) => {
      setSelectedModel(modelId);
      if (activeProject) {
        const updated = await ipc.updateProject({
          id: activeProject.id,
          modelId: modelId || null,
        });
        if (projectIdRef.current !== updated.id) return;
      setActiveProject(updated);
      }
    },
    [activeProject]
  );

  const handleAddManualModel = useCallback(
    async (modelId: string) => {
      const prof = profiles.find((p) => p.id === activeProfileId);
      if (!prof) return;
      const merged = Array.from(new Set([...prof.manualModels, modelId]));
      const saved = await ipc.saveAgentProfile({
        id: prof.id,
        name: prof.name,
        adapterKind: prof.adapterKind,
        executablePath: prof.executablePath,
        args: prof.args,
        inputMode: prof.inputMode,
        modelArgFlag: prof.modelArgFlag,
        env: prof.env,
        workingDirOverride: prof.workingDirOverride,
        timeoutSecs: prof.timeoutSecs,
        endpointUrl: prof.endpointUrl,
        apiKey: null,
        defaultModel: prof.defaultModel,
        manualModels: merged,
        isDefault: prof.isDefault,
      });
      setProfiles((prev) => prev.map((p) => (p.id === saved.id ? saved : p)));
      void refreshModels(saved.id, false);
    },
    [activeProfileId, profiles, refreshModels]
  );

  const handleToggleSkill = useCallback(
    async (skillId: string) => {
      if (!activeProject) return;
      const exists = activeProject.selectedSkills.includes(skillId);
      const next = exists
        ? activeProject.selectedSkills.filter((s) => s !== skillId)
        : [...activeProject.selectedSkills, skillId];
      const updated = await ipc.updateProject({
        id: activeProject.id,
        selectedSkills: next,
      });
      if (projectIdRef.current !== updated.id) return;
      setActiveProject(updated);
    },
    [activeProject]
  );

  const handleSendPrompt = async (
    prompt: string,
    mode: Exclude<TaskMode, "render">,
    reasoningEffort?: string,
    draft: AttachmentDraft = studioDraft,
    retryPaths?: string[],
  ) => {
    if (!activeProject || !activeProfileId || pendingDraftRuns.current.has(activeProject.id)) return false;
    if (!retryPaths && !draft.beginSubmission()) return false;
    const id = activeProject.id;
    const pending = { key: retryPaths ? "" : draft.key, prompt, paths: retryPaths ?? draft.paths, runId: undefined as string | undefined, completion: undefined as AgentStreamEvent | undefined };
    pendingDraftRuns.current.set(id, pending);
    setActiveStatus("connected");
    setAgentError("");
    try {
      const res = await ipc.runAgentPrompt({
        projectId: id,
        sessionId: activeSessionId,
        agentProfileId: activeProfileId,
        modelId: selectedModel || null,
        selectedSkills: activeProject.selectedSkills,
        prompt,
        attachments: pending.paths,
        attachmentNames: retryPaths ? undefined : draft.originalNames,
        mode,
        reasoningEffort,
      });
      pending.runId = res.runId;
      if (pending.completion?.runId === res.runId) {
        const success = pending.completion.status === "completed";
        finishAttachmentSubmission(pending.key, success, prompt, pending.paths);
        pendingDraftRuns.current.delete(id);
        if (!success && projectIdRef.current === id) setAgentError(pending.completion.error ?? pending.completion.status);
      }
      if (projectIdRef.current === id) {
        activeSessionRef.current = res.sessionId;
        setActiveSessionId(res.sessionId);
        void Promise.all([ipc.listSessions(id), ipc.listMessages(res.sessionId)]).then(([sessList, msgList]) => {
          if (projectIdRef.current !== id || activeSessionRef.current !== res.sessionId) return;
          setSessions(sessList);
          setMessages(msgList);
        }).catch(() => {});
      }
      return true;
    } catch (error) {
      pendingDraftRuns.current.delete(id);
      if (!retryPaths) {
        draft.finishSubmission(false, prompt, pending.paths);
        draft.setError(attachmentError(error));
      }
      if (projectIdRef.current === id) {
        setActiveStatus("failed");
        setAgentError(attachmentError(error));
      }
      return false;
    }
  };

  const handleStartRender = useCallback(
    async (quality: "draft" | "final") => {
      if (!activeProject) return;
      setRenderLogs([]);
      setActiveRenderJob({
        id: "pending",
        projectId: activeProject.id,
        engineId: activeProject.engineId,
        quality,
        entryFile: null,
        outputPath: null,
        status: "running",
        error: null,
        startedAt: new Date().toISOString(),
        finishedAt: null,
      });
      try {
        const job = await ipc.startRender(activeProject.id, quality);
        if (projectIdRef.current === activeProject.id) {
          setActiveRenderJob((previous) =>
            previous?.id === job.id && previous.status !== "running" ? previous : job
          );
        }
      } catch (err: unknown) {
        if (projectIdRef.current !== activeProject.id) return;
        setActiveRenderJob({
          id: "err",
          projectId: activeProject.id,
          engineId: activeProject.engineId,
          quality,
          entryFile: null,
          outputPath: null,
          status: "failed",
          error: err instanceof Error ? err.message : JSON.stringify(err),
          startedAt: new Date().toISOString(),
          finishedAt: new Date().toISOString(),
        });
      }
    },
    [activeProject]
  );

  const handleRefreshPreview = useCallback(() => {
    if (activeProject) void loadProjectData(activeProject);
  }, [activeProject, loadProjectData]);

  const handleApplyClipTiming = useCallback(
    async (clip: TimelineClip, newStart: number, newDuration: number) => {
      if (!activeProject || !clip.sourceFile || !clip.sourceLine) return;
      const updatedTl = await ipc.updateTimelineClip({
        projectId: activeProject.id,
        sourceFile: clip.sourceFile,
        sourceLine: clip.sourceLine,
        newStartSecs: newStart,
        newDurationSecs: newDuration,
        fps: timeline?.fps ?? 30,
      });
      setTimeline(updatedTl);
    },
    [activeProject, timeline?.fps]
  );

  const cycleTheme = () => {
    const order: ThemeMode[] = ["dark", "light", "system"];
    const next = order[(order.indexOf(layout.themeMode) + 1) % order.length];
    updateLayout({ themeMode: next });
  };

  const toggleLanguage = () => {
    updateLayout({ language: layout.language === "en" ? "vi" : "en" });
  };

  const motionMode: MotionMode =
    layout.motionMode ?? (layout.reducedMotion ? "reduced" : "full");

  return (
    <div
      ref={shellRef}
      className={`studio-shell motion-${motionMode} ${motionMode !== "full" ? "reduced-motion" : ""}`}
      data-motion={motionMode}
      data-workspace={workspaceTab}
    >
      {/* Top Editorial Header */}
      <header className="topbar">
        <div className="topbar-left">
          {!layout.sidebarOpen && (
            <button
              className="icon-btn ghost-btn"
              title={t("showSidebar")}
              aria-label={t("showSidebar")}
              onClick={() => updateLayout({ sidebarOpen: true })}
            >
              <PanelLeftOpen size={14} />
            </button>
          )}
          <div className="brand-chip">
            <BrandStampMark size={20} />
            <span>{t("appTitle")}</span>
          </div>
          {activeProject && (
            <span className="muted ellipsis topbar-project" title={activeProject.name}>
              / {activeProject.name}
            </span>
          )}
        </div>

        <div className="topbar-center">
          <div className="workspace-tabs">
            <button
              data-tab="dashboard"
              className={`workspace-tab ${
                workspaceTab === "dashboard" ? "active" : ""
              }`}
              aria-pressed={workspaceTab === "dashboard"}
              onClick={() => setWorkspaceTab("dashboard")}
            >
              <LayoutGrid size={13} /> {t("tabDashboard")}
            </button>
            <button
              data-tab="studio"
              className={`workspace-tab ${
                workspaceTab === "studio" ? "active" : ""
              }`}
              aria-pressed={workspaceTab === "studio"}
              onClick={() => setWorkspaceTab("studio")}
            >
              <Clapperboard size={13} /> {t("tabVideoStudio")}
            </button>
            <button
              data-tab="script"
              className={`workspace-tab ${
                workspaceTab === "script" ? "active" : ""
              }`}
              aria-pressed={workspaceTab === "script"}
              onClick={() => setWorkspaceTab("script")}
            >
              <FileText size={13} /> {t("tabScriptStudio")}
            </button>
            {appInfo?.videoEditorEnabled !== false && (
              <button
                data-tab="editor"
                className={`workspace-tab ${
                  workspaceTab === "editor" ? "active" : ""
                }`}
                aria-pressed={workspaceTab === "editor"}
                onClick={() => setWorkspaceTab("editor")}
              >
                <Scissors size={13} /> {t("tabVideoEditor")}
                {nleExportCount > 0 && (
                  <span className="badge info" style={{ marginLeft: 4, padding: "0 4px", fontSize: 9 }}>
                    {nleExportCount}
                  </span>
                )}
              </button>
            )}
            <button
              data-tab="audio"
              className={`workspace-tab ${
                workspaceTab === "audio" ? "active" : ""
              }`}
              aria-pressed={workspaceTab === "audio"}
              onClick={() => setWorkspaceTab("audio")}
            >
              <AudioLines size={13} /> {t("tabAudioStudio")}
            </button>
          </div>
        </div>

        <div className="topbar-right">
          <button
            className="ghost-btn"
            onClick={cycleTheme}
            title={t("themeCycleHint")}
            aria-label={t("themeCycleHint")}
          >
            {layout.themeMode === "light" ? (
              <Sun size={13} />
            ) : layout.themeMode === "dark" ? (
              <Moon size={13} />
            ) : (
              <Monitor size={13} />
            )}
            <span className="topbar-btn-label">
              {layout.themeMode === "light"
                ? t("themeLight")
                : layout.themeMode === "dark"
                ? t("themeDark")
                : t("themeSystem")}
            </span>
          </button>

          <button
            className="ghost-btn"
            onClick={toggleLanguage}
            title={t("langSwitchHint")}
            aria-label={t("langSwitchHint")}
          >
            <Globe size={13} />
            <span>{layout.language.toUpperCase()}</span>
          </button>

          <button
            className={`ghost-btn ${layout.terminalOpen ? "active" : ""}`}
            onClick={() =>
              updateLayout({ terminalOpen: !layout.terminalOpen })
            }
            title={t("terminalShortcutHint")}
            aria-pressed={layout.terminalOpen}
          >
            <TerminalSquare size={14} /> <span className="topbar-btn-label">{t("terminalBtn")}</span>
          </button>

          <button
            className="icon-btn ghost-btn"
            title={t("aboutBtn")}
            aria-label={t("aboutBtn")}
            onClick={() => setShowAbout(true)}
          >
            <Info size={14} />
          </button>

          <button
            className="icon-btn ghost-btn"
            title={t("settingsBtn")}
            aria-label={t("settingsBtn")}
            onClick={() => {
              setSettingsTab("agents");
              setShowSettings(true);
            }}
          >
            <Settings size={14} />
          </button>

          {workspaceTab === "studio" && (
            <button className="icon-btn ghost-btn"
              title={t(layout.agentOpen ? "hideAgentPanel" : "showAgentPanel")}
              aria-label={t(layout.agentOpen ? "hideAgentPanel" : "showAgentPanel")}
              aria-pressed={layout.agentOpen}
              onClick={() => updateLayout({ agentOpen: !layout.agentOpen })}
            >
              <Bot size={14} />
            </button>
          )}
          {!layout.mediaOpen && workspaceTab === "studio" && (
            <button
              className="icon-btn ghost-btn"
              title={t("showMediaPanel")}
              aria-label={t("showMediaPanel")}
              onClick={() => updateLayout({ mediaOpen: true })}
            >
              <PanelRightOpen size={14} />
            </button>
          )}
        </div>
      </header>

      {projectLoadError && <div className="project-load-error" role="alert">{t("projectLoadError")}</div>}
      {/* Main Content */}
      <div className={`studio-body workspace-${workspaceTab} ${workspaceTab === "studio" ? "video-workspace" : "secondary-workspace"}`}>
        <AnimatedPresence open={layout.sidebarOpen && workspaceTab !== "editor" && workspaceTab !== "audio"}>
            <ProjectSidebar
              projects={projects}
              activeProjectId={activeProject?.id ?? null}
              templates={templates}
              externalNewRequest={externalNewTemplate}
              onClearExternalNew={clearNewRequest}
              externalImportRequest={importRequested}
              onClearExternalImport={clearImportRequest}
              onSelectProject={(p) => void handleSelectProject(p)}
              onRefreshProjects={refreshProjects}
              onOpenSettings={() => {
                setSettingsTab("agents");
                setShowSettings(true);
              }}
              onCollapse={() => updateLayout({ sidebarOpen: false })}
            />
            <ResizeHandle
              direction="vertical"
              onDragDelta={(d) =>
                mutateDimVar("sidebarWidth", "--sidebar-w", d, 210, 420)
              }
              onDragEnd={commitDims}
            />
        </AnimatedPresence>

        {workspaceTab === "dashboard" ? (
          <Suspense
            fallback={
              <div style={{ flex: 1, padding: 24 }} className="workspace-loading muted">
                {t("workspaceLoading")}
              </div>
            }
          >
            <StudioDashboard
              projects={projects}
              templates={templates}
              engines={engines}
              skills={skills}
              onSelectProject={(p) => void handleSelectProject(p)}
              onCreateFromTemplate={(tpl) => {
                setExternalNewTemplate(tpl);
                if (!layout.sidebarOpen) updateLayout({ sidebarOpen: true });
              }}
              onOpenNewProject={() => {
                if (!layout.sidebarOpen) updateLayout({ sidebarOpen: true });
                if (templates[0]) setExternalNewTemplate(templates[0]);
              }}
              onImportProject={() => {
                setImportRequested(true);
                if (!layout.sidebarOpen) updateLayout({ sidebarOpen: true });
              }}
              onOpenStudio={() => setWorkspaceTab("studio")}
              onOpenScript={() => setWorkspaceTab("script")}
              onOpenAudio={() => setWorkspaceTab("audio")}
              onOpenSettings={(tab) => {
                setSettingsTab(tab ?? "agents");
                setShowSettings(true);
              }}
            />
          </Suspense>
        ) : workspaceTab === "script" ? (
          <Suspense
            fallback={
              <div style={{ flex: 1, padding: 20 }} className="workspace-loading muted">
                {t("workspaceLoading")}
              </div>
            }
          >
            <ScriptStudio
              project={activeProject}
              language={layout.language}
              hasActiveAgent={!!activeProfileId}
              onChangeLanguage={(language) => updateLayout({ language })}
              onGenerateScriptWithAgent={async (p, draft) => {
                if (await handleSendPrompt(p, "plan", undefined, draft)) setWorkspaceTab("studio");
              }}
              onAttachmentImported={refreshAttachmentMedia}
              onTransferToVideoAgent={(approved) => {
                setPrefillPrompt(approved);
                setWorkspaceTab("studio");
              }}
              onOpenInVideoEditor={
                appInfo?.videoEditorEnabled !== false
                  ? (payload) => {
                      setEditorHandoff({ id: crypto.randomUUID(), kind: "script", ...payload });
                      setWorkspaceTab("editor");
                    }
                  : undefined
              }
              onSendToAudioStudio={(text) => {
                setAudioInitialText(text);
                setWorkspaceTab("audio");
              }}
            />
          </Suspense>
        ) : workspaceTab === "audio" ? (
          <Suspense
            fallback={
              <div style={{ flex: 1, padding: 24 }} className="workspace-loading muted">
                {t("workspaceLoading")}
              </div>
            }
          >
            <AudioStudioWorkspace
              activeProject={activeProject}
              initialText={audioInitialText}
              onClearInitialText={() => setAudioInitialText("")}
              onSendAudioToVideoEditor={
                appInfo?.videoEditorEnabled !== false
                  ? (audioPath) => {
                      setEditorHandoff({
                        id: crypto.randomUUID(),
                        kind: "asset",
                        assetPath: audioPath,
                      });
                      setWorkspaceTab("editor");
                    }
                  : undefined
              }
            />
          </Suspense>
        ) : workspaceTab === "editor" && appInfo?.videoEditorEnabled !== false ? (
          <Suspense
            fallback={
              <div style={{ flex: 1, padding: 24 }} className="workspace-loading muted">
                {t("workspaceLoading")}
              </div>
            }
          >
            <VideoEditorWorkspace
              language={layout.language}
              handoff={editorHandoff}
              onClearHandoff={() => setEditorHandoff(null)}
              onBackgroundExportCount={setNleExportCount}
            />
          </Suspense>
        ) : (
          <>
            <div className="panel panel-agent agent-host" hidden={!layout.agentOpen}>
            {agentError && <p role="alert">{agentError}</p>}
            <AgentPanel
              project={activeProject}
              engines={engines}
              profiles={profiles}
              activeProfileId={activeProfileId}
              modelDiscovery={modelDiscovery}
              modelsLoading={modelsLoading}
              selectedModel={selectedModel}
              skills={skills}
              sessions={sessions}
              activeSessionId={activeSessionId}
              messages={messages}
              activeRunId={activeRunId}
              activeStatus={activeStatus}
              attachmentDraft={studioDraft}
              language={layout.language}
              composerVisible={layout.agentOpen}
              prefillPrompt={prefillPrompt}
              onClearPrefill={() => setPrefillPrompt(null)}
              onChangeEngine={(e) => void handleChangeEngine(e)}
              onSelectProfile={(id) => void handleSelectProfile(id)}
              onOpenAddWizard={() => {
                setEditingProfile(null);
                setShowWizard(true);
              }}
              onEditActiveProfile={() => {
                const prof = profiles.find((p) => p.id === activeProfileId);
                if (prof) {
                  setEditingProfile(prof);
                  setShowWizard(true);
                }
              }}
              onNewProject={() => {
                if (!layout.sidebarOpen) updateLayout({ sidebarOpen: true });
                if (templates[0]) setExternalNewTemplate(templates[0]);
              }}
              onRefreshModels={(refresh) => {
                if (activeProfileId) void refreshModels(activeProfileId, refresh);
              }}
              onSelectModel={(m) => void handleSelectModel(m)}
              onAddManualModel={(m) => void handleAddManualModel(m)}
              onToggleSkill={(id) => void handleToggleSkill(id)}
              onSelectSession={async (sid) => {
                const current = beginSessionLoad();
                setActiveSessionId(sid);
                setMessages([]);
                const list = await ipc.listMessages(sid).catch(() => []);
                if (current() && projectIdRef.current === activeProjectId) setMessages(list);
              }}
              onNewSession={async () => {
                if (!activeProject) return;
                const current = beginSessionLoad();
                const s = await ipc.createSession(
                  activeProject.id,
                  activeProfileId
                );
                if (!current() || projectIdRef.current !== activeProject.id) return;
                setSessions((prev) => [s, ...prev]);
                setActiveSessionId(s.id);
                setMessages([]);
              }}
              taskMode={(studioDraft.preferences.mode as TaskMode | undefined) ?? "chat"}
              onSelectTaskMode={(mode) => studioDraft.setPreference("mode", mode)}
              approval={approval}
              pendingApprovalCount={approval ? 1 + (activeRun?.queuedApprovals?.length ?? 0) : 0}
              sessionGrants={sessionGrants}
              onRevokeGrant={(scope) => {
                if (!activeSessionId) return;
                void ipc.revokeSessionGrant(activeSessionId, scope).then(() =>
                  ipc.listSessionGrants(activeSessionId).then(setSessionGrants)
                ).catch((error) => {
                  if (projectIdRef.current === activeProjectId) setAgentError(String(error));
                });
              }}
              onApproval={(accept, grantSession = false) => {
                if (approval && activeProjectId) {
                  void ipc.resolveAgentApproval(approval.id, accept, grantSession).then(() => {
                    setAgentRuns((runs) => clearAgentApproval(runs, activeProjectId, approval.id));
                    if (accept && grantSession && activeSessionId) {
                      void ipc.listSessionGrants(activeSessionId).then(setSessionGrants).catch(() => {});
                    }
                  }).catch((error) => {
                    if (projectIdRef.current === activeProjectId) setAgentError(String(error));
                  });
                }
              }}
              onSendPrompt={(prompt, mode, effort) => mode === "render"
                ? void handleStartRender("draft")
                : void handleSendPrompt(prompt, mode, effort)}
              onStopRun={() => {
                if (activeRunId) void ipc.cancelAgentRun(activeRunId);
              }}
              onRetryLast={() => {
                const lastUser = [...messages]
                  .reverse()
                  .find((m) => m.role === "user");
                const mode = (studioDraft.preferences.mode as TaskMode | undefined) ?? "chat";
                if (lastUser && mode !== "render") void handleSendPrompt(lastUser.content, mode, undefined, studioDraft, lastUser.attachments);
              }}
              onOpenTerminal={() => {
                const profile = profiles.find((p) => p.id === activeProfileId);
                if (profile && activeProject && profile.adapterKind !== "custom_http") {
                  setAgentLaunch({ id: crypto.randomUUID(), projectId: activeProject.id, title: profile.name, agentProfileId: profile.id });
                }
                updateLayout({ terminalOpen: true });
              }}
            />

            </div>
            {layout.agentOpen && (
            <ResizeHandle
              direction="vertical"
              onDragDelta={(d) =>
                mutateDimVar("agentWidth", "--agent-w", d, 290, 640)
              }
              onDragEnd={commitDims}
            />
            )}

            <StudioStage
              key={activeProjectId ?? "empty"}
              projectId={activeProject?.id ?? null}
              engineId={activeProject?.engineId ?? null}
              language={layout.language}
              profiles={profiles}
              activeProfileId={activeProfileId}
              selectedModel={selectedModel}
              resolvedTheme={resolvedTheme}
              composition={composition}
              previewVideoPath={previewVideoPath}
              previewMeta={previewMeta}
              activeRenderJob={activeRenderJob}
              renderLogs={renderLogs}
              previewCacheBust={previewCacheBust}
              timeline={timeline}
              onRefreshPreview={handleRefreshPreview}
              onStartRender={(q) => void handleStartRender(q)}
              onCancelRender={() => {
                if (activeRenderJob && activeRenderJob.id !== "pending") {
                  void ipc.cancelRender(activeRenderJob.id);
                }
              }}
              onOpenRenderedFile={(p) => void ipc.openRenderedFile(p)}
              onOpenTerminal={() => {
                const profile = profiles.find((p) => p.id === activeProfileId);
                if (profile && activeProject && profile.adapterKind !== "custom_http") {
                  setAgentLaunch({ id: crypto.randomUUID(), projectId: activeProject.id, title: profile.name, agentProfileId: profile.id });
                }
                updateLayout({ terminalOpen: true });
              }}
              onNewProject={() => {
                if (!layout.sidebarOpen) updateLayout({ sidebarOpen: true });
                if (templates[0]) setExternalNewTemplate(templates[0]);
              }}
              onApplyClipTiming={handleApplyClipTiming}
              onSendEditToAgent={(instr) => setPrefillPrompt(instr)}
              onTimelineDragDelta={(d) =>
                mutateDimVar("timelineHeight", "--timeline-h", -d, 145, 420)
              }
              onTimelineDragEnd={commitDims}
            />

            <AnimatedPresence open={layout.mediaOpen}>
                <ResizeHandle
                  direction="vertical"
                  onDragDelta={(d) =>
                    mutateDimVar("mediaWidth", "--media-w", -d, 220, 440)
                  }
                  onDragEnd={commitDims}
                />
                <MediaPanel
                  projectId={activeProject?.id ?? null}
                  items={mediaItems}
                  previewVideoPath={previewVideoPath}
                  onImportFiles={async (paths) => {
                    if (!activeProject) return;
                    await ipc.importProjectMedia(activeProject.id, paths);
                    setMediaItems(await ipc.listProjectMedia(activeProject.id));
                  }}
                  onSelectVideoForPreview={selectPreview}
                  onAttachToAgent={(absPath) => studioDraft.addPaths([absPath])}
                  onOpenInVideoEditor={
                    appInfo?.videoEditorEnabled !== false
                      ? (absPath) => {
                          setEditorHandoff({ id: crypto.randomUUID(), kind: "asset", assetPath: absPath });
                          setWorkspaceTab("editor");
                        }
                      : undefined
                  }
                  onCollapse={() => updateLayout({ mediaOpen: false })}
                />
            </AnimatedPresence>
          </>
        )}
      </div>

      {/* Collapsible Lazy-Loaded PTY Terminal (kept mounted when hidden so shells survive collapse) */}
      {layout.terminalOpen && (
        <ResizeHandle
          direction="horizontal"
          onDragDelta={(d) =>
            mutateDimVar("terminalHeight", "--terminal-h", -d, 160, 520)
          }
          onDragEnd={commitDims}
        />
      )}
      {terminalMounted && (
        <Suspense
          fallback={
            <div
              style={{
                height: "var(--terminal-h)",
                background: "var(--bg-input)",
                padding: 12,
                display: layout.terminalOpen ? "block" : "none",
              }}
              className="workspace-loading muted"
            >
              {t("workspaceLoading")}
            </div>
          }
        >
          <TerminalDrawer
            visible={layout.terminalOpen}
            resolvedTheme={resolvedTheme}
            projectId={activeProject?.id ?? null}
            projectRoot={activeProject?.rootPath ?? null}
            discoveredAgents={discoveredAgents}
            agentLaunch={agentLaunch}
            onCollapse={() => updateLayout({ terminalOpen: false })}
          />
        </Suspense>
      )}

      <Suspense fallback={null}>
      <AnimatedPresence open={showWizard}>
        <AddAgentWizard
          discoveredAgents={discoveredAgents}
          onDetect={async () => {
            const detected = await ipc.discoverAgents();
            setDiscoveredAgents(detected);
            return detected;
          }}
          onOpenTerminal={(kind, title, profileId) => {
            if (!activeProject) return;
            setAgentLaunch({ id: crypto.randomUUID(), projectId: activeProject.id, title, agentKind: kind, agentProfileId: profileId });
            updateLayout({ terminalOpen: true });
            setShowWizard(false);
          }}
          editingProfile={editingProfile}
          onSaved={async (saved) => {
            const list = await ipc.listAgentProfiles();
            setProfiles(list);
            await handleSelectProfile(saved.id, saved);
            setShowWizard(false);
            setEditingProfile(null);
            void refreshModels(saved.id, true);
          }}
          onClose={() => {
            setShowWizard(false);
            setEditingProfile(null);
          }}
        />
      </AnimatedPresence>

      <AnimatedPresence open={showSettings}>
        <SettingsModal
          initialTab={settingsTab}
          activeProject={activeProject}
          profiles={profiles}
          engines={engines}
          skills={skills}
          layout={layout}
          onUpdateLayout={updateLayout}
          onOpenWizard={(editing) => {
            setShowSettings(false);
            setEditingProfile(editing ?? null);
            setShowWizard(true);
          }}
          onProfilesChanged={async () => {
            setProfiles(await ipc.listAgentProfiles());
          }}
          onSkillsChanged={async () => {
            setSkills(await ipc.listSkills());
          }}
          onRestoredSnapshot={async () => {
            if (activeProject) await loadProjectData(activeProject);
          }}
          onOpenAbout={() => {
            setShowSettings(false);
            setShowAbout(true);
          }}
          onClose={() => setShowSettings(false)}
        />
      </AnimatedPresence>

      <AnimatedPresence open={showAbout}>
        <AboutDialog
          appInfo={appInfo}
          engines={engines}
          onClose={() => setShowAbout(false)}
        />
      </AnimatedPresence>
      </Suspense>
      <TooltipLayer />
    </div>
  );
};

export const App: React.FC = () => {
  const [layout, setLayout] = useState<LayoutPreferences>(DEFAULT_LAYOUT);
  const [sysPrefersLight, setSysPrefersLight] = useState(() =>
    window.matchMedia?.("(prefers-color-scheme: light)").matches ?? false
  );
  const saveTimerRef = useRef<number | null>(null);

  useEffect(() => {
    void ipc
      .getPreference<LayoutPreferences>("layout")
      .then((saved) => {
        if (saved) {
          const mode: MotionMode =
            saved.motionMode ?? (saved.reducedMotion ? "reduced" : "full");
          setLayout({
            ...DEFAULT_LAYOUT,
            ...saved,
            motionMode: mode,
            reducedMotion: mode !== "full",
          });
        }
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    const mq = window.matchMedia?.("(prefers-color-scheme: light)");
    if (!mq) return;
    const onChange = (e: MediaQueryListEvent) => setSysPrefersLight(e.matches);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);

  const resolvedTheme = resolveTheme(layout.themeMode, sysPrefersLight);

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", resolvedTheme);
  }, [resolvedTheme]);

  const updateLayout = useCallback((patch: Partial<LayoutPreferences>) => {
    setLayout((prev) => {
      const next = { ...prev, ...patch };
      if (saveTimerRef.current) {
        window.clearTimeout(saveTimerRef.current);
      }
      saveTimerRef.current = window.setTimeout(() => {
        void ipc.setPreference("layout", next);
      }, 220);
      return next;
    });
  }, []);

  return (
    <I18nProvider lang={layout.language}>
      <StudioWorkspace
        layout={layout}
        resolvedTheme={resolvedTheme}
        updateLayout={updateLayout}
      />
    </I18nProvider>
  );
};
