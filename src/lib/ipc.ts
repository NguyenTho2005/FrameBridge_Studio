import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AgentProfile,
  AgentStreamEvent,
  AppInfoPayload,
  ChatMessage,
  ChatSession,
  CompositionInfo,
  ConnectionTestResult,
  DiscoveredAgent,
  EngineStatus,
  ImportReviewReport,
  MediaMetadata,
  MediaSearchSettings,
  ModelDiscoveryResult,
  Project,
  ProjectDeleteMode,
  ProjectDeleteResult,
  ProjectDeletionInspection,
  ProjectFilesChangedEvent,
  ProjectMediaItem,
  ProjectMediaLifecycleReport,
  MediaDeleteResult,
  MediaTrashUndoToken,
  ProjectSnapshot,
  ProjectTemplateInfo,
  RenderJobRecord,
  RenderStreamEvent,
  RuntimeMetricsPayload,
  ScriptDoc,
  ScriptVersion,
  SkillInfo,
  SkillSource,
  TerminalExitEvent,
  TerminalOutputEvent,
  TerminalTabInfo,
  TimelineData,
  TaskMode,
  ValidationReport,
  StudioQualityReport,
  StudioRefinementPlan,
  StudioRefinementRecord,
  StudioRefinementOutcome,
  StudioSourceDiff,
  StudioReviewCapabilitiesPayload,
  StudioReviewBudget,
  TtsCapabilities,
  TtsConnectionTestResult,
  TtsDiscoveredProvider,
  TtsProviderConfig,
  TtsSynthesisResult,
  TtsVoice,
  AudioQualityReport,
  ProjectVoiceoverSettings,
  AudioAnalysisReport,
  AudioAssetRecord,
  AudioCatalogModel,
  AudioVoiceProfile,
  CleanupReport,
  CustomAudioEngineManifest,
  DownloadPreflightReport,
  HardwareStatus,
  ModelDeletePreview,
  ModelDeleteResult,
  ModelDownloadProgress,
  StorageBreakdown,
  SttTranscriptionResult,
} from "../types";

export function isWindowsRuntime(): boolean {
  if (typeof navigator === "undefined") return false;
  return /win/i.test(navigator.userAgent) && !/darwin/i.test(navigator.userAgent);
}

export function formatFbmediaUrl(
  absPath: string,
  cacheBust?: string | number,
  windows = isWindowsRuntime()
): string {
  const normalized = absPath.replace(/\\/g, "/");
  const encoded = normalized
    .split("/")
    .map((seg, idx) => (idx === 0 && /^[A-Za-z]:$/.test(seg) ? seg : encodeURIComponent(seg)))
    .join("/");
  const pathPart = encoded.startsWith("/") ? encoded : `/${encoded}`;
  const origin = windows ? "http://fbmedia.localhost" : "fbmedia://localhost";
  const base = `${origin}${pathPart}`;
  return cacheBust !== undefined ? `${base}?v=${cacheBust}` : base;
}

export function fbmediaUrl(absPath: string, cacheBust?: string | number): string {
  return formatFbmediaUrl(absPath, cacheBust);
}

export const ipc = {
  mediaStreamUrl: (filePath: string) => invoke<string>("media_stream_url", { filePath }),
  // System
  getAppInfo: () => invoke<AppInfoPayload>("get_app_info"),
  getPreference: <T = unknown>(key: string) =>
    invoke<T | null>("get_preference", { key }),
  setPreference: (key: string, value: unknown) =>
    invoke<void>("set_preference", { key, value }),
  createDbBackup: (label?: string) =>
    invoke<string>("create_db_backup", { label: label ?? null }),
  sendDesktopNotification: (title: string, body: string, urgency?: "low" | "normal" | "critical") =>
    invoke<void>("send_desktop_notification", { title, body, urgency: urgency ?? null }),
  reclaimIdleMemory: () => invoke<void>("reclaim_idle_memory"),
  exportPortableProject: (projectId: string, destDir: string) =>
    invoke<{ bundlePath: string; fileCount: number; totalBytes: number; excludedCount: number }>(
      "export_portable_project",
      { projectId, destDir }
    ),
  importPortableProject: (bundleDir: string, targetParentDir?: string | null) =>
    invoke<Project>("import_portable_project", {
      bundleDir,
      targetParentDir: targetParentDir ?? null,
    }),
  getRuntimeMetrics: () => invoke<RuntimeMetricsPayload>("get_runtime_metrics"),
  reportFrameMetrics: (metrics: {
    phase?: string;
    avgMs: number;
    p95Ms: number;
    maxMs: number;
    fps: number;
    dropped: number;
    samples: number;
  }) => invoke<void>("report_frame_metrics", metrics),
  watchActiveProject: (projectId: string | null) =>
    invoke<void>("watch_active_project", { projectId }),

  // Projects
  listTemplates: () => invoke<ProjectTemplateInfo[]>("list_templates"),
  listRemovedProjects: () => invoke<Project[]>("list_removed_projects"),
  setProjectLibraryRemoved: (projectId: string, removed: boolean) =>
    invoke<void>("set_project_library_removed", { projectId, removed }),
  inspectProjectDeletion: (projectId: string) =>
    invoke<ProjectDeletionInspection>("inspect_project_deletion", { projectId }),
  deleteProject: (
    projectId: string,
    mode: ProjectDeleteMode,
    confirmName?: string,
    allowExternalDelete?: boolean
  ) =>
    invoke<ProjectDeleteResult>("delete_project", {
      projectId,
      mode,
      confirmName: confirmName ?? null,
      allowExternalDelete: allowExternalDelete ?? false,
    }),
  restoreTrashedProject: (
    project: Project,
    trashToken: import("../types").TrashUndoToken,
    allowExternalRestore?: boolean
  ) =>
    invoke<Project>("restore_trashed_project", {
      project,
      trashToken,
      allowExternalRestore: allowExternalRestore ?? false,
    }),
  batchDeleteProjects: (projectIds: string[], mode: "remove_library" | "move_to_trash") =>
    invoke<ProjectDeleteResult[]>("batch_delete_projects", { projectIds, mode }),
  listProjects: (includeArchived: boolean, query?: string) =>
    invoke<Project[]>("list_projects", {
      includeArchived,
      query: query ?? null,
    }),
  createProject: (input: {
    name: string;
    engineId: string;
    templateId?: string;
    customParentDir?: string;
  }) => invoke<Project>("create_project", { input }),
  inspectImportDirectory: (dirPath: string) =>
    invoke<ImportReviewReport>("inspect_import_directory", { dirPath }),
  importProject: (input: {
    sourceDir: string;
    name?: string;
    engineId?: string;
    copyIntoWorkspace: boolean;
  }) => invoke<Project>("import_project", input),
  openProject: (projectId: string) =>
    invoke<Project>("open_project", { projectId }),
  updateProject: (input: {
    id: string;
    name?: string;
    engineId?: string;
    agentProfileId?: string | null;
    modelId?: string | null;
    selectedSkills?: string[];
    archived?: boolean;
  }) => invoke<Project>("update_project", { input }),
  duplicateProject: (projectId: string, newName?: string) =>
    invoke<Project>("duplicate_project", {
      projectId,
      newName: newName ?? null,
    }),
  createSnapshot: (projectId: string, reason?: string) =>
    invoke<ProjectSnapshot>("create_snapshot", {
      projectId,
      reason: reason ?? null,
    }),
  listSnapshots: (projectId: string) =>
    invoke<ProjectSnapshot[]>("list_snapshots", { projectId }),
  restoreSnapshot: (projectId: string, snapshotId: string) =>
    invoke<number>("restore_snapshot", { projectId, snapshotId }),

  // Agents & Models
  discoverAgents: () => invoke<DiscoveredAgent[]>("discover_agents"),
  inspectAgentExecutable: (adapterKind: string, executablePath: string) =>
    invoke<DiscoveredAgent>("inspect_agent_executable", {
      adapterKind,
      executablePath,
    }),
  listAgentProfiles: () => invoke<AgentProfile[]>("list_agent_profiles"),
  saveAgentProfile: (input: {
    id?: string;
    name: string;
    adapterKind: string;
    executablePath?: string | null;
    args: string[];
    inputMode: string;
    modelArgFlag?: string | null;
    env: Record<string, string>;
    workingDirOverride?: string | null;
    timeoutSecs: number;
    deadlinePolicy?: import("../types").AgentDeadlinePolicy;
    endpointUrl?: string | null;
    apiKey?: string | null;
    defaultModel?: string | null;
    manualModels: string[];
    isDefault: boolean;
  }) => invoke<AgentProfile>("save_agent_profile", { input }),
  deleteAgentProfile: (profileId: string) =>
    invoke<void>("delete_agent_profile", { profileId }),
  discoverAgentModels: (profileId: string, refresh = false) =>
    invoke<ModelDiscoveryResult>("discover_agent_models", {
      profileId,
      refresh,
    }),
  testAgentConnection: (input: {
    adapterKind: string;
    executablePath?: string | null;
    endpointUrl?: string | null;
    profileId?: string | null;
    apiKey?: string | null;
  }) => invoke<ConnectionTestResult>("test_agent_connection", input),
  testAgentProjectAccess: (projectId: string) =>
    invoke<ConnectionTestResult>("test_agent_project_access", { projectId }),
  listSessions: (projectId: string) =>
    invoke<ChatSession[]>("list_sessions", { projectId }),
  createSession: (
    projectId: string,
    agentProfileId?: string | null,
    title?: string
  ) =>
    invoke<ChatSession>("create_session", {
      projectId,
      agentProfileId: agentProfileId ?? null,
      title: title ?? null,
    }),
  listMessages: (sessionId: string, before?: string) =>
    invoke<ChatMessage[]>("list_messages", { sessionId, before, paged: true }),
  runAgentPrompt: (input: {
    projectId: string;
    sessionId?: string | null;
    agentProfileId: string;
    modelId?: string | null;
    selectedSkills: string[];
    prompt: string;
    attachments: string[];
    attachmentNames?: Record<string, string>;
    mode: Exclude<TaskMode, "render">;
    reasoningEffort?: string | null;
    surface?: "script";
  }) =>
    invoke<{
      runId: string;
      sessionId: string;
      userMessageId: string;
      assistantMessageId: string;
    }>("run_agent_prompt", { input }),
  cancelAgentRun: (runId: string) =>
    invoke<boolean>("cancel_agent_run", { runId }),

  resolveAgentApproval: (approvalId: string, accept: boolean, grantSession = false) =>
    invoke<boolean>("resolve_agent_approval", { approvalId, accept, grantSession }),
  listSessionGrants: (sessionId: string) =>
    invoke<string[]>("list_session_grants", { sessionId }),
  revokeSessionGrant: (sessionId: string, scope?: string) =>
    invoke<boolean>("revoke_session_grant", { sessionId, scope: scope ?? null }),
  previewAgentAdapter: (manifest: string) => invoke<object>("preview_agent_adapter", { manifest }),
  importAgentAdapter: (manifest: string, authorized: boolean) =>
    invoke<AgentProfile>("import_agent_adapter", { manifest, authorized }),
  exportAgentAdapter: (profileId: string) => invoke<string>("export_agent_adapter", { profileId }),
  discoverAntigravityAgents: (profileId?: string) =>
    invoke<string[]>("discover_antigravity_agents", { profileId }),
  agentAdapterContract: (profileId: string) =>
    invoke<{transport: string; capabilities: Record<string, boolean>}>("agent_adapter_contract", { profileId }),
  discoverDraftModels: (adapterKind: string, executablePath: string, endpointUrl: string, apiKey: string) =>
    invoke<ModelDiscoveryResult>("discover_draft_models", { adapterKind, executablePath, endpointUrl, apiKey }),

  // Terminal
  terminalCreateTab: (input: {
    projectId?: string | null;
    tabId?: string;
    title?: string;
    rows?: number;
    cols?: number;
    initialCommand?: string;
    agentProfileId?: string;
    agentKind?: string;
  }) => invoke<TerminalTabInfo>("terminal_create_tab", input),
  terminalWrite: (tabId: string, data: string) =>
    invoke<void>("terminal_write", { tabId, data }),
  terminalResize: (tabId: string, rows: number, cols: number) =>
    invoke<void>("terminal_resize", { tabId, rows, cols }),
  terminalCloseTab: (tabId: string) =>
    invoke<void>("terminal_close_tab", { tabId }),
  terminalListTabs: () => invoke<TerminalTabInfo[]>("terminal_list_tabs"),

  // Skills
  listSkills: () => invoke<SkillInfo[]>("list_skills"),
  listDisabledSkills: () => invoke<string[]>("list_disabled_skills"),
  setSkillEnabled: (skillId: string, enabled: boolean) =>
    invoke<string[]>("set_skill_enabled", { skillId, enabled }),
  listSkillSources: () => invoke<SkillSource[]>("list_skill_sources"),
  addSkillSource: (path: string) =>
    invoke<SkillSource>("add_skill_source", { path }),
  removeSkillSource: (id: string) =>
    invoke<void>("remove_skill_source", { id }),

  // Engines & Rendering
  remotionPlan: () => invoke<{
    managed: boolean; installing: boolean; available: number; version: string;
    sizeBytes?: number | null;
    browser: string | null; node: string | null; npm: string | null;
  }>("remotion_plan"),
  manageRemotion: (action: "install" | "repair" | "remove") =>
    invoke<void>("manage_remotion", { action }),
  cancelRemotionInstall: () => invoke<void>("cancel_remotion_install"),
  listEngines: () => invoke<EngineStatus[]>("list_engines"),
  inspectComposition: (projectId: string) =>
    invoke<CompositionInfo>("inspect_composition", { projectId }),
  validateProject: (projectId: string) =>
    invoke<ValidationReport>("validate_project", { projectId }),
  startRender: (projectId: string, quality: "draft" | "final") =>
    invoke<RenderJobRecord>("start_render", { projectId, quality }),
  cancelRender: (jobId: string) =>
    invoke<boolean>("cancel_render", { jobId }),
  listRenderJobs: (projectId: string) =>
    invoke<RenderJobRecord[]>("list_render_jobs", { projectId }),
  renderPreviewFrame: (projectId: string, timeSecs: number) =>
    invoke<string>("render_preview_frame", { projectId, timeSecs }),
  openRenderedFile: (filePath: string) =>
    invoke<void>("open_rendered_file", { filePath }),
  openExternalStudio: (engineId: string, projectPath?: string) =>
    invoke<void>("open_external_studio", {
      engineId,
      projectPath: projectPath ?? null,
    }),
  hyperframesCacheStatus: () =>
    invoke<{
      cacheDir: string;
      valid: boolean;
      repaired: boolean;
      fallbackUsed: boolean;
      browserBinary: string | null;
      reason: string | null;
    }>("hyperframes_cache_status"),
  repairHyperframesCache: () =>
    invoke<{
      cacheDir: string;
      valid: boolean;
      repaired: boolean;
      fallbackUsed: boolean;
      browserBinary: string | null;
      reason: string | null;
    }>("repair_hyperframes_cache"),

  // ---- Video Studio (HyperFrames / RAEA) AI Visual Review & Source Refinement ----
  studioReviewCapabilities: (projectId?: string | null, profileId?: string | null, modelId?: string | null) =>
    invoke<StudioReviewCapabilitiesPayload>("studio_review_capabilities", {
      projectId: projectId ?? null,
      profileId: profileId ?? null,
      modelId: modelId ?? null,
    }),
  studioReviewArtifactDataUrl: (projectId: string, artifactPath: string) =>
    invoke<string>("studio_review_artifact_data_url", { projectId, artifactPath }),
  studioReviewInvokeTool: (toolName: string, args: Record<string, unknown>) =>
    invoke<unknown>("studio_review_invoke_tool", { toolName, args }),
  studioReviewRunAgent: (input: {
    projectId: string;
    agentProfileId: string;
    modelId?: string | null;
    artifactId?: string | null;
    mode?: string | null;
    budget?: Partial<StudioReviewBudget> | null;
    prompt?: string | null;
    focusTimestampUs?: number | null;
    allowTextOnly?: boolean;
    attachments?: string[];
    attachmentNames?: Record<string, string>;
  }) => invoke<StudioQualityReport>("studio_review_run_agent", input),
  studioReviewGetReport: (projectId: string, reportId?: string | null) =>
    invoke<StudioQualityReport>("studio_review_get_report", { projectId, reportId: reportId ?? null }),
  studioReviewListReports: (projectId: string) =>
    invoke<StudioQualityReport[]>("studio_review_list_reports", { projectId }),
  studioReviewListArtifacts: (projectId: string) =>
    invoke<Array<Record<string, unknown>>>("studio_review_list_artifacts", { projectId }),
  studioReviewListRevisions: (projectId: string) =>
    invoke<Array<Record<string, unknown>>>("studio_review_list_revisions", { projectId }),
  studioReviewWorkingSource: (projectId: string) =>
    invoke<Record<string, unknown>>("studio_review_working_source", { projectId }),
  studioReviewListRefinements: (projectId: string) =>
    invoke<StudioRefinementRecord[]>("studio_review_list_refinements", { projectId }),
  studioReviewCreatePlan: (input: {
    projectId: string;
    reportId?: string | null;
    findingIds?: string[] | null;
    instructions?: string | null;
  }) => invoke<StudioRefinementPlan>("studio_review_create_plan", input),
  studioReviewRunRefinement: (input: {
    projectId: string;
    planId?: string | null;
    instructions?: string | null;
    codingProfileId: string;
    codingModelId?: string | null;
    reviewerProfileId?: string | null;
    reviewerModelId?: string | null;
    mode?: string | null;
    autoRender?: boolean | null;
    budget?: Partial<StudioReviewBudget> | null;
  }) => invoke<StudioRefinementRecord>("studio_review_run_refinement", input),
  studioReviewRunAutoRefinement: (input: {
    projectId: string;
    instructions?: string | null;
    codingProfileId: string;
    codingModelId?: string | null;
    reviewerProfileId?: string | null;
    reviewerModelId?: string | null;
    mode?: string | null;
    budget?: Partial<StudioReviewBudget> | null;
  }) => invoke<StudioRefinementOutcome>("studio_review_run_auto_refinement", input),
  studioReviewRevert: (projectId: string, refinementId: string) =>
    invoke<StudioRefinementRecord>("studio_review_revert", { projectId, refinementId }),
  studioReviewAccept: (projectId: string, refinementId: string) =>
    invoke<StudioRefinementRecord>("studio_review_accept", { projectId, refinementId }),
  studioReviewSourceDiff: (input: {
    projectId: string;
    refinementId?: string | null;
    fromRevisionId?: string | null;
    toRevisionId?: string | null;
  }) => invoke<StudioSourceDiff>("studio_review_source_diff", input),
  studioReviewCancel: (projectId: string) =>
    invoke<boolean>("studio_review_cancel", { projectId }),

  // Media
  listProjectMedia: (projectId: string) =>
    invoke<ProjectMediaItem[]>("list_project_media", { projectId }),
  inspectProjectMediaLifecycle: (projectId: string) =>
    invoke<ProjectMediaLifecycleReport>("inspect_project_media_lifecycle", { projectId }),
  deleteProjectMedia: (
    projectId: string,
    relPaths: string[],
    mode: "remove_library" | "move_to_trash" | "permanent_delete",
    forceReferenced?: boolean,
    allowExternalDelete?: boolean
  ) =>
    invoke<MediaDeleteResult>("delete_project_media", {
      projectId,
      relPaths,
      mode,
      forceReferenced: forceReferenced ?? false,
      allowExternalDelete: allowExternalDelete ?? false,
    }),
  restoreProjectMedia: (projectId: string, tokens: MediaTrashUndoToken[]) =>
    invoke<number>("restore_project_media", { projectId, tokens }),
  replaceProjectMedia: (projectId: string, relPath: string, replacementPath: string) =>
    invoke<ProjectMediaItem>("replace_project_media", { projectId, relPath, replacementPath }),
  relinkMissingProjectMedia: (projectId: string, assetId: string, newSourcePath: string) =>
    invoke<import("../types").ProjectMediaAssetRecord>("relink_missing_project_media", {
      projectId,
      assetId,
      newSourcePath,
    }),
  removeMissingProjectMedia: (projectId: string, assetIds: string[]) =>
    invoke<number>("remove_missing_project_media", { projectId, assetIds }),
  getMediaSearchSettings: () =>
    invoke<MediaSearchSettings>("get_media_search_settings"),
  saveMediaSearchSettings: (input: {
    settings: MediaSearchSettings;
    openverseApiKey?: string;
    clearOpenverseKey?: boolean;
    githubToken?: string;
    clearGithubToken?: boolean;
    searxngApiKey?: string;
    clearSearxngKey?: boolean;
    customApiKeys?: Record<string, string>;
    clearCustomKeys?: string[];
  }) => invoke<MediaSearchSettings>("save_media_search_settings", { input }),
  importProjectMedia: (projectId: string, sourcePaths: string[]) =>
    invoke<ProjectMediaItem[]>("import_project_media", {
      projectId,
      sourcePaths,
    }),
  probeMediaFile: (filePath: string) =>
    invoke<MediaMetadata>("probe_media_file", { filePath }),
  getVideoThumbnail: (filePath: string) =>
    invoke<string>("get_video_thumbnail", { filePath }),
  revealInFileManager: (projectId: string, relOrAbsPath: string) =>
    invoke<void>("reveal_in_file_manager", { projectId, relOrAbsPath }),
  pickLocalPaths: (directoryOnly: boolean) =>
    invoke<string[]>("pick_local_paths", { directoryOnly }),

  // Timeline
  getProjectTimeline: (projectId: string) =>
    invoke<TimelineData>("get_project_timeline", { projectId }),
  updateTimelineClip: (input: {
    projectId: string;
    sourceFile: string;
    sourceLine: number;
    newStartSecs: number;
    newDurationSecs: number;
    fps: number;
  }) => invoke<TimelineData>("update_timeline_clip", { input }),

  // Scripts
  getScriptDoc: (projectId: string) =>
    invoke<ScriptDoc | null>("get_script_doc", { projectId }),
  saveScriptDoc: (input: Omit<ScriptDoc, "id" | "updatedAt"> & { expectedRevision?: string; snapshotLabel?: string }) =>
    invoke<ScriptDoc>("save_script_doc", { input }),
  listScriptVersions: (projectId: string, offset = 0) =>
    invoke<ScriptVersion[]>("list_script_versions", { projectId, offset }),
  getScriptVersion: (projectId: string, versionId: string) =>
    invoke<ScriptDoc>("get_script_version", { projectId, versionId }),
  prepareScriptSceneSubtitles: (projectId: string, sceneId: string, format: "srt" | "ass") =>
    invoke<{path: string; timing: string}>("prepare_script_scene_subtitles", { projectId, sceneId, format }),
  exportProductionPackage: (projectId: string) =>
    invoke<string>("export_production_package", { projectId }),

  // Universal TTS Manager
  ttsDiscoverProviders: () => invoke<TtsDiscoveredProvider[]>("tts_discover_providers"),
  ttsListProviders: () => invoke<TtsProviderConfig[]>("tts_list_providers"),
  ttsSaveProvider: (input: {
    id?: string | null;
    name: string;
    providerType: string;
    endpointUrl?: string | null;
    executablePath?: string | null;
    workingDir?: string | null;
    argsTemplate?: string[];
    voiceListArgs?: string[];
    modelPath?: string | null;
    startCommand?: string[];
    stopCommand?: string[];
    startStopApproved?: boolean;
    externalTransferApproved?: boolean;
    voiceCloneConsent?: boolean;
    timeoutSecs?: number;
    defaultVoice?: string | null;
    defaultLanguage?: string;
    outputFormat?: string;
    authHeader?: string | null;
    apiKey?: string | null;
    isDefault?: boolean;
    enabled?: boolean;
  }) => invoke<TtsProviderConfig>("tts_save_provider", { input }),
  ttsDeleteProvider: (providerId: string) => invoke<void>("tts_delete_provider", { providerId }),
  ttsImportProviderManifest: (manifestJson: string, saveToConfigDir = true) =>
    invoke<TtsProviderConfig>("tts_import_provider_manifest", { manifestJson, saveToConfigDir }),
  ttsExportProviderManifest: (providerId: string) =>
    invoke<string>("tts_export_provider_manifest", { providerId }),
  ttsTestConnection: (providerId: string) =>
    invoke<TtsConnectionTestResult>("tts_test_connection", { providerId }),
  ttsGetCapabilities: (providerId: string) =>
    invoke<TtsCapabilities>("tts_get_capabilities", { providerId }),
  ttsListVoices: (providerId: string, forceRefresh = false) =>
    invoke<TtsVoice[]>("tts_list_voices", { providerId, forceRefresh }),
  ttsListLanguages: (providerId: string) => invoke<string[]>("tts_list_languages", { providerId }),
  ttsPreviewVoice: (input: {
    providerId: string;
    voiceId?: string | null;
    language?: string | null;
    text?: string | null;
    speed?: number | null;
    pitch?: number | null;
    volume?: number | null;
  }) => invoke<TtsSynthesisResult>("tts_preview_voice", input),
  ttsGenerateProjectVoiceover: (input: {
    projectId: string;
    providerId: string;
    text: string;
    voiceId?: string | null;
    language?: string | null;
    speed?: number | null;
    pitch?: number | null;
    volume?: number | null;
    outputFormat?: string | null;
  }) => invoke<TtsSynthesisResult>("tts_generate_project_voiceover", input),
  ttsCancelJob: (jobId: string) => invoke<boolean>("tts_cancel_job", { jobId }),
  ttsValidateAudio: (path: string) => invoke<AudioQualityReport>("tts_validate_audio", { path }),
  ttsStartService: (providerId: string) => invoke<string>("tts_start_service", { providerId }),
  ttsStopService: (providerId: string) => invoke<string>("tts_stop_service", { providerId }),
  ttsGetProjectSettings: (projectId: string) =>
    invoke<ProjectVoiceoverSettings>("tts_get_project_settings", { projectId }),
  ttsSaveProjectSettings: (settings: ProjectVoiceoverSettings) =>
    invoke<ProjectVoiceoverSettings>("tts_save_project_settings", { settings }),

  // Events
  onAgentEvent: (cb: (ev: AgentStreamEvent) => void): Promise<UnlistenFn> =>
    listen<AgentStreamEvent>("agent:event", (e) => cb(e.payload)),
  onRenderEvent: (cb: (ev: RenderStreamEvent) => void): Promise<UnlistenFn> =>
    listen<RenderStreamEvent>("render:event", (e) => cb(e.payload)),
  onTerminalOutput: (
    cb: (ev: TerminalOutputEvent) => void
  ): Promise<UnlistenFn> =>
    listen<TerminalOutputEvent>("terminal:output", (e) => cb(e.payload)),
  onTerminalExit: (cb: (ev: TerminalExitEvent) => void): Promise<UnlistenFn> =>
    listen<TerminalExitEvent>("terminal:exit", (e) => cb(e.payload)),
  onProjectFilesChanged: (
    cb: (ev: ProjectFilesChangedEvent) => void
  ): Promise<UnlistenFn> =>
    listen<ProjectFilesChangedEvent>("project:files-changed", (e) =>
      cb(e.payload)
    ),

  // Audio Studio v1.5.0
  audioListCatalog: () => invoke<AudioCatalogModel[]>("audio_list_catalog"),
  audioModelDownloadPreflight: (modelId: string, installRuntime = true) =>
    invoke<DownloadPreflightReport>("audio_model_download_preflight", { modelId, installRuntime }),
  audioModelDownloadStart: (modelId: string, installRuntime = true, workspaceId = "audio-studio") =>
    invoke<unknown>("audio_model_download_start", { modelId, installRuntime, workspaceId }),
  audioModelDownloadPause: (modelId: string) =>
    invoke<boolean>("audio_model_download_pause", { modelId }),
  audioModelDownloadResume: (modelId: string) =>
    invoke<boolean>("audio_model_download_resume", { modelId }),
  audioModelDownloadCancel: (modelId: string) =>
    invoke<boolean>("audio_model_download_cancel", { modelId }),
  audioModelDeletePreview: (modelId: string, workspaceId?: string) =>
    invoke<ModelDeletePreview>("audio_model_delete_preview", { modelId, workspaceId: workspaceId ?? null }),
  audioModelDelete: (input: {
    modelId: string;
    workspaceId?: string;
    deleteExternalFiles?: boolean;
    cancelActiveJobs?: boolean;
  }) => invoke<ModelDeleteResult>("audio_model_delete", input),
  audioModelVerify: (modelId: string) =>
    invoke<{ ok: boolean; status: string; issues: string[]; sizeBytes?: number }>("audio_model_verify", { modelId }),
  audioModelImportLocal: (input: {
    sourcePath: string;
    modelId: string;
    name: string;
    engineId: string;
    modelType: string;
    copyIntoManaged?: boolean;
    workspaceId?: string;
  }) => invoke<unknown>("audio_model_import_local", input),
  audioModelLoad: (modelId: string, device?: string) =>
    invoke<Record<string, unknown>>("audio_model_load", { modelId, device: device ?? null }),
  audioModelUnload: (modelId: string) =>
    invoke<boolean>("audio_model_unload", { modelId }),
  audioHardwareStatus: (forceRefresh = false) =>
    invoke<HardwareStatus>("audio_hardware_status", { forceRefresh }),
  audioStorageBreakdown: () => invoke<StorageBreakdown>("audio_storage_breakdown"),
  audioStorageCleanup: (categories: string[], dryRun: boolean) =>
    invoke<CleanupReport>("audio_storage_cleanup", { categories, dryRun }),
  audioStorageMigrate: (targetDir: string) =>
    invoke<{ migrated: boolean; storageRoot: string; message?: string; copiedFiles?: number; copiedBytes?: number }>("audio_storage_migrate", { targetDir }),
  audioGetSettings: () => invoke<Record<string, unknown>>("audio_get_settings"),
  audioSetSetting: (key: string, value: unknown) =>
    invoke<void>("audio_set_setting", { key, value }),
  audioListVoices: () => invoke<AudioVoiceProfile[]>("audio_list_voices"),
  audioSaveVoice: (input: Record<string, unknown>) =>
    invoke<AudioVoiceProfile>("audio_save_voice", { input }),
  audioDeleteVoice: (voiceId: string) =>
    invoke<number>("audio_delete_voice", { voiceId }),
  audioZeroTtsSynthesize: (input: { modelId: string; text: string; voice: string; speed?: number }) =>
    invoke<AudioAssetRecord>("audio_zerotts_synthesize", input),
  audioZeroTtsListVoices: (modelId: string) =>
    invoke<string[]>("audio_zerotts_list_voices", { modelId }),
  audioCloneSynthesize: (input: { modelId: string; text: string; referenceAudio: string; consentConfirmed: boolean; speed?: number }) =>
    invoke<AudioAssetRecord>("audio_clone_synthesize", input),
  audioTranscribe: (input: { sourcePath: string; modelId: string; language?: string | null; wordTimestamps?: boolean }) =>
    invoke<SttTranscriptionResult>("audio_transcribe", input),
  audioExportSubtitles: (input: { result: SttTranscriptionResult; format: string; destPath?: string | null; width?: number; height?: number }) =>
    invoke<string>("audio_export_subtitles", input),
  audioAnalyze: (path: string, peaks = 160) =>
    invoke<AudioAnalysisReport>("audio_analyze", { path, peaks }),
  audioProcessEdit: (req: Record<string, unknown>) =>
    invoke<{ outputPath: string; durationSecs: number; sizeBytes: number; format: string; appliedFilters: string[] }>("audio_process_edit", { req }),
  audioMixTracks: (input: { tracks: Array<{ path: string; startSecs: number; volume: number; muted: boolean; isNarration: boolean }>; outputPath?: string | null; duckMusic?: boolean; duckRatio?: number }) =>
    invoke<{ outputPath: string; durationSecs: number; sizeBytes: number; format: string; appliedFilters: string[] }>("audio_mix_tracks", input),
  audioListAssets: (projectId?: string) =>
    invoke<AudioAssetRecord[]>("audio_list_assets", { projectId: projectId ?? null }),
  audioRegisterAsset: (input: { filePath: string; name?: string; kind?: string; engineId?: string; modelId?: string; voiceId?: string }) =>
    invoke<AudioAssetRecord>("audio_register_asset", input),
  audioDeleteAsset: (assetId: string) =>
    invoke<void>("audio_delete_asset", { assetId }),
  audioSendToProject: (projectId: string, sourcePath: string) =>
    invoke<{ projectId: string; assetPath: string; relPath: string }>("audio_send_to_project", { projectId, sourcePath }),
  audioListCustomEngines: () => invoke<CustomAudioEngineManifest[]>("audio_list_custom_engines"),
  audioImportCustomEngine: (manifestJson: string) =>
    invoke<CustomAudioEngineManifest>("audio_import_custom_engine", { manifestJson }),
  audioDeleteCustomEngine: (engineId: string) =>
    invoke<boolean>("audio_delete_custom_engine", { engineId }),
  audioListAgentTools: () => invoke<Array<Record<string, unknown>>>("audio_list_agent_tools"),
  audioInvokeAgentTool: (toolName: string, args: Record<string, unknown>) =>
    invoke<Record<string, unknown>>("audio_invoke_agent_tool", { toolName, args }),
  onAudioDownloadProgress: (cb: (ev: ModelDownloadProgress) => void): Promise<UnlistenFn> =>
    listen<ModelDownloadProgress>("audio:model-download-progress", (e) => cb(e.payload)),
};
