import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AgentEditingCompatibility,
  AgentOnboardingTestReport,
  CollaborationConfig,
  DiscoveredHostAgent,
  EditorTransaction,
  GeneratedEditorSkill,
  NleAgentEditPlan,
  NleAgentMessage,
  NleAgentMode,
  NleAgentSession,
  NleAgentStreamEvent,
  NleAiModelStatus,
  NleCacheUsage,
  NleCapabilities,
  NleCheckpoint,
  NleEditOperation,
  NleLoudnessReport,
  NleMediaAsset,
  NlePerformanceSettings,
  NlePermissionPolicy,
  NlePluginRecord,
  NleProject,
  NleProjectSummary,
  NleRenderJob,
  NleRenderProgressEvent,
  NleRenderRequest,
  NleSilenceSegment,
  NleTemplate,
  NleTimeline,
  SubtitleCue,
  TimeUs,
  ToolDefinition,
  TransactionCommitResult,
  TransactionPreview,
  UniversalCapabilityRegistry,
  QualityReport,
  RefinementPlan,
  RefinementRecord,
  RefinementOutcome,
  ReportSummary,
  ReviewCapabilities,
  ReviewMode,
  ReviewObservation,
  ModelModalityCapability,
  VerificationSummary,
} from "../types";

export const nleIpc = {
  getCapabilities: () => invoke<NleCapabilities>("nle_get_capabilities"),
  suspendWorkspace: () => invoke<boolean>("nle_suspend_workspace"),
  listProjects: (includeArchived = false) =>
    invoke<NleProjectSummary[]>("nle_list_projects", { includeArchived }),
  createProject: (input: {
    name: string;
    aspect?: string;
    width?: number;
    height?: number;
    fpsNum?: number;
    fpsDen?: number;
    templateId?: string;
  }) => invoke<NleProject>("nle_create_project", input),
  openProject: (projectId: string) => invoke<NleProject>("nle_open_project", { projectId }),
  saveProject: (input: {
    projectId: string;
    name?: string;
    timeline: NleTimeline;
    isAutosave?: boolean;
    expectedRevision?: number;
  }) => invoke<NleProject>("nle_save_project", input),
  recoverProject: (projectId: string) => invoke<NleProject>("nle_recover_project", { projectId }),
  duplicateProject: (projectId: string, newName?: string) =>
    invoke<NleProject>("nle_duplicate_project", { projectId, newName: newName ?? null }),
  archiveProject: (projectId: string, archived: boolean) =>
    invoke<void>("nle_archive_project", { projectId, archived }),
  deleteProject: (projectId: string) => invoke<void>("nle_delete_project", { projectId }),
  exportProjectBundle: (projectId: string, destPath: string) =>
    invoke<string>("nle_export_project_bundle", { projectId, destPath }),
  importProjectBundle: (srcPath: string) =>
    invoke<NleProject>("nle_import_project_bundle", { srcPath }),

  mediaUrl: (filePath: string) => invoke<string>("nle_media_url", { filePath }),
  listAssets: (projectId: string) => invoke<NleMediaAsset[]>("nle_list_assets", { projectId }),
  importMedia: (input: {
    projectId: string;
    sourcePaths: string[];
    copyManaged?: boolean;
    folder?: string;
  }) => invoke<NleMediaAsset[]>("nle_import_media", input),
  relinkAsset: (assetId: string, newPath: string) =>
    invoke<NleMediaAsset>("nle_relink_asset", { assetId, newPath }),
  deleteAsset: (assetId: string) => invoke<void>("nle_delete_asset", { assetId }),
  inspectMediaLifecycle: (projectId: string) =>
    invoke<import("../types").NleMediaLifecycleReport>("nle_inspect_media_lifecycle", { projectId }),
  deleteAssets: (
    projectId: string,
    assetIds: string[],
    mode: "remove_library" | "move_to_trash" | "permanent_delete",
    removeTimelineClips?: boolean,
    allowExternalDelete?: boolean
  ) =>
    invoke<import("../types").NleDeleteAssetsResult>("nle_delete_assets", {
      projectId,
      assetIds,
      mode,
      removeTimelineClips: removeTimelineClips ?? false,
      allowExternalDelete: allowExternalDelete ?? false,
    }),
  restoreAssets: (projectId: string, tokens: import("../types").NleMediaTrashUndoToken[]) =>
    invoke<number>("nle_restore_assets", { projectId, tokens }),
  replaceAsset: (projectId: string, assetId: string, newPath: string) =>
    invoke<NleMediaAsset>("nle_replace_asset", { projectId, assetId, newPath }),
  getWaveform: (waveformPath: string) => invoke<number[]>("nle_get_waveform", { waveformPath }),
  generateProxy: (assetId: string, targetHeight?: number) =>
    invoke<NleMediaAsset>("nle_generate_proxy", { assetId, targetHeight: targetHeight ?? null }),
  generateReverseClip: (assetId: string) =>
    invoke<string>("nle_generate_reverse_clip", { assetId }),
  extractAudio: (assetId: string, destPath: string) =>
    invoke<string>("nle_extract_audio", { assetId, destPath }),
  extractFrame: (assetId: string, timeUs: TimeUs, destPath: string) =>
    invoke<string>("nle_extract_frame", { assetId, timeUs, destPath }),
  transcodeMedia: (assetId: string, destPath: string, maxHeight?: number) =>
    invoke<string>("nle_transcode_media", { assetId, destPath, maxHeight: maxHeight ?? null }),

  parseSubtitleFile: (filePath: string) =>
    invoke<SubtitleCue[]>("nle_parse_subtitle_file", { filePath }),
  importSubtitleFile: (filePath: string) =>
    invoke<import("../types").SubtitleParseReport>("nle_import_subtitle_file", { filePath }),
  importSubtitleText: (text: string, filenameHint?: string) =>
    invoke<import("../types").SubtitleParseReport>("nle_import_subtitle_text", {
      text,
      filenameHint: filenameHint ?? null,
    }),
  readClipboardSubtitle: () =>
    invoke<
      | { kind: "files"; items: Array<{ sourcePath: string; filename: string; report: import("../types").SubtitleParseReport }>; errors: string[] }
      | { kind: "text"; report: import("../types").SubtitleParseReport }
      | { kind: "empty" }
    >("nle_read_clipboard_subtitle"),
  generateVoiceFromSubtitles: (input: {
    projectId: string;
    providerId: string;
    voiceId?: string | null;
    language?: string | null;
    speed?: number | null;
    pitch?: number | null;
    volume?: number | null;
    timingMode: "preserve_subtitle" | "voice_driven" | "hybrid";
    minGapMs?: number;
    selectedCueIds?: string[];
    includeDuplicateLayers?: boolean;
    outputFormat?: "wav" | "mp3";
    cues: SubtitleCue[];
    assMeta?: import("../types").AssDocumentMeta | null;
    bypassCache?: boolean;
  }) =>
    invoke<{
      result: {
        jobId: string;
        providerId: string;
        voiceId: string;
        timingMode: string;
        alignmentMode: string;
        combinedAudioPath: string;
        synchronizedSrtPath: string;
        synchronizedAssPath: string;
        totalDurationMs: number;
        segments: Array<{
          cueId: string;
          index: number;
          spokenText: string;
          audioPath: string;
          alignedStartUs: TimeUs;
          alignedEndUs: TimeUs;
          finalDurationMs: number;
          appliedSpeedRatio: number;
          cached: boolean;
          timingSource: string;
          warning: string | null;
        }>;
        updatedCues: SubtitleCue[];
        skippedEventIds: string[];
        warnings: string[];
        audioQuality: { ok: boolean; isSilent: boolean; isClipped: boolean; durationSecs: number; issues: string[] };
      };
      combinedAsset: NleMediaAsset;
      segmentAssets: NleMediaAsset[];
    }>("nle_generate_voice_from_subtitles", input),
  burnSubtitlesAndVoice: (projectId: string, outputPath: string, burnSubtitles = true) =>
    invoke<{ job: NleRenderJob; validation: Record<string, unknown> }>("nle_burn_subtitles_and_voice", {
      projectId,
      outputPath,
      burnSubtitles,
    }),
  exportSubtitleFile: (
    cues: SubtitleCue[],
    format: "srt" | "vtt" | "ass",
    destPath: string,
    assMeta?: import("../types").AssDocumentMeta | null,
    width?: number,
    height?: number,
    useVerifiedKaraoke = false
  ) =>
    invoke<string>("nle_export_subtitle_file", {
      cues,
      format,
      destPath,
      assMeta: assMeta ?? null,
      width: width ?? null,
      height: height ?? null,
      useVerifiedKaraoke,
    }),
  validateLut: (filePath: string) =>
    invoke<[string | null, number]>("nle_validate_lut", { filePath }),

  detectSilence: (assetId: string, noiseDb = -32, minDurationSecs = 0.5) =>
    invoke<NleSilenceSegment[]>("nle_detect_silence", { assetId, noiseDb, minDurationSecs }),
  measureLoudness: (assetId: string) =>
    invoke<NleLoudnessReport>("nle_measure_loudness", { assetId }),
  detectBeats: (assetId: string, sensitivity = 0.5) =>
    invoke<TimeUs[]>("nle_detect_beats", { assetId, sensitivity }),
  detectScenes: (assetId: string, threshold = 0.35) =>
    invoke<TimeUs[]>("nle_detect_scenes", { assetId, threshold }),

  estimateExportSize: (req: NleRenderRequest, durationUs: number) =>
    invoke<number>("nle_estimate_export_size", { req, durationUs }),
  startExport: (req: NleRenderRequest) => invoke<NleRenderJob>("nle_start_export", { req }),
  cancelExport: (jobId: string) => invoke<boolean>("nle_cancel_export", { jobId }),
  listRenderJobs: (projectId?: string) =>
    invoke<NleRenderJob[]>("nle_list_render_jobs", { projectId: projectId ?? null }),

  listTemplates: () => invoke<NleTemplate[]>("nle_list_templates"),
  saveTemplate: (input: {
    name: string;
    category: string;
    description: string;
    timeline: NleTimeline;
  }) => invoke<NleTemplate>("nle_save_template", input),
  deleteTemplate: (templateId: string) => invoke<void>("nle_delete_template", { templateId }),

  getPerformanceSettings: () => invoke<NlePerformanceSettings>("nle_get_performance_settings"),
  setPerformanceSettings: (settings: NlePerformanceSettings) =>
    invoke<void>("nle_set_performance_settings", { settings }),
  getCacheUsage: () => invoke<NleCacheUsage>("nle_get_cache_usage"),
  clearCache: (bucket: "thumbnails" | "waveforms" | "previews" | "proxies" | "staging") =>
    invoke<number>("nle_clear_cache", { bucket }),

  listAiModels: () => invoke<NleAiModelStatus[]>("nle_list_ai_models"),
  planAgentEdit: (projectId: string, instruction: string, timeline: NleTimeline) =>
    invoke<NleAgentEditPlan>("nle_plan_agent_edit", { projectId, instruction, timeline }),
  applyAgentOperations: (
    timeline: NleTimeline,
    operations: NleEditOperation[],
    confirmedDestructive: boolean
  ) =>
    invoke<NleTimeline>("nle_apply_agent_operations", {
      timeline,
      operations,
      confirmedDestructive,
    }),

  listPlugins: () => invoke<NlePluginRecord[]>("nle_list_plugins"),
  installPlugin: (sourceDir: string) => invoke<NlePluginRecord>("nle_install_plugin", { sourceDir }),
  setPluginEnabled: (pluginId: string, enabled: boolean) =>
    invoke<void>("nle_set_plugin_enabled", { pluginId, enabled }),
  removePlugin: (pluginId: string) => invoke<void>("nle_remove_plugin", { pluginId }),

  onRenderProgress: (cb: (event: NleRenderProgressEvent) => void): Promise<UnlistenFn> =>
    listen<NleRenderProgressEvent>("nle:render-progress", (e) => cb(e.payload)),

  onAgentStream: (cb: (event: NleAgentStreamEvent) => void): Promise<UnlistenFn> =>
    listen<NleAgentStreamEvent>("nle:agent-stream", (e) => cb(e.payload)),

  listTools: () => invoke<ToolDefinition[]>("nle_list_tools"),
  invokeTool: (toolName: string, args: Record<string, unknown>) =>
    invoke<unknown>("nle_invoke_tool", { toolName, args }),
  validateTransaction: (transaction: EditorTransaction) =>
    invoke<TransactionPreview>("nle_validate_transaction", { transaction }),
  previewTransaction: (transaction: EditorTransaction, policy?: NlePermissionPolicy) =>
    invoke<TransactionPreview>("nle_preview_transaction", { transaction, policy: policy ?? null }),
  applyTransaction: (
    transaction: EditorTransaction,
    policy: NlePermissionPolicy,
    confirmed: boolean
  ) => invoke<TransactionCommitResult>("nle_apply_transaction", { transaction, policy, confirmed }),
  listCheckpoints: (projectId: string) =>
    invoke<NleCheckpoint[]>("nle_list_checkpoints", { projectId }),
  createCheckpoint: (projectId: string, label: string) =>
    invoke<NleCheckpoint>("nle_create_checkpoint", { projectId, label }),
  restoreCheckpoint: (projectId: string, checkpointId: string) =>
    invoke<NleProject>("nle_restore_checkpoint", { projectId, checkpointId }),
  listAgentSessions: (projectId: string) =>
    invoke<NleAgentSession[]>("nle_list_agent_sessions", { projectId }),
  listAgentMessages: (sessionId: string) =>
    invoke<NleAgentMessage[]>("nle_list_agent_messages", { sessionId }),
  runAgentEdit: (input: {
    projectId: string;
    sessionId?: string | null;
    agentProfileId?: string | null;
    modelId?: string | null;
    mode: NleAgentMode;
    policy: NlePermissionPolicy;
    prompt: string;
    includeTimeline: boolean;
    selectedClipIds: string[];
    includeMedia: boolean;
    includeMarkers: boolean;
    attachments: string[];
    attachmentNames?: Record<string, string>;
  }) => invoke<[string, string]>("nle_run_agent_edit", input),
  cancelAgentEdit: (runId: string) => invoke<boolean>("nle_cancel_agent_edit", { runId }),
  getShortcuts: () => invoke<Record<string, string>>("nle_get_shortcuts"),
  setShortcuts: (shortcuts: Record<string, string>) =>
    invoke<void>("nle_set_shortcuts", { shortcuts }),
  getCollaborationStatus: () => invoke<CollaborationConfig>("nle_get_collaboration_status"),
  getEditorSkill: (input?: {
    tier?: "minimal" | "contextual" | "full";
    mode?: NleAgentMode | null;
    promptHint?: string | null;
    policy?: NlePermissionPolicy | null;
  }) =>
    invoke<GeneratedEditorSkill>("nle_get_editor_skill", {
      tier: input?.tier ?? "minimal",
      mode: input?.mode ?? null,
      promptHint: input?.promptHint ?? null,
      policy: input?.policy ?? null,
    }),
  getCapabilityRegistry: (policy?: NlePermissionPolicy | null) =>
    invoke<UniversalCapabilityRegistry>("nle_get_capability_registry", {
      policy: policy ?? null,
    }),
  detectAgentProtocols: (profileId: string) =>
    invoke<AgentEditingCompatibility>("nle_detect_agent_protocols", { profileId }),
  runAgentOnboardingTest: (profileId: string, modelId?: string | null) =>
    invoke<AgentOnboardingTestReport>("nle_run_agent_onboarding_test", {
      profileId,
      modelId: modelId ?? null,
    }),

  // Read-only / existing narrow bridge to Universal Agent Manager (zero duplicate configs)
  discoverHostAgents: () => invoke<DiscoveredHostAgent[]>("discover_agents"),
  saveHostAgentProfile: (input: {
    id?: string | null;
    name: string;
    adapterKind: string;
    executablePath?: string | null;
    args: string[];
    inputMode: string;
    modelArgFlag?: string | null;
    env: Record<string, string>;
    workingDirOverride?: string | null;
    timeoutSecs: number;
    endpointUrl?: string | null;
    apiKey?: string | null;
    defaultModel?: string | null;
    manualModels: string[];
    isDefault: boolean;
  }) =>
    invoke<{ id: string; name: string; adapterKind: string; defaultModel: string | null }>(
      "save_agent_profile",
      { input }
    ),
  listHostAgentProfiles: () =>
    invoke<Array<{ id: string; name: string; adapterKind: string; defaultModel: string | null }>>("list_agent_profiles"),
  discoverHostAgentModels: (profileId: string) =>
    invoke<{ models: Array<{ id: string; name: string }> }>("discover_agent_models", {
      profileId,
      refresh: false,
    }),

  pickPaths: (directoryOnly: boolean) => invoke<string[]>("pick_local_paths", { directoryOnly }),

  // ---- AI Visual Review, QA & Self-Refinement ----
  reviewCapabilities: (profileId?: string | null, modelId?: string | null) =>
    invoke<{ review: ReviewCapabilities; model: ModelModalityCapability | null }>("nle_review_capabilities", {
      profileId: profileId ?? null,
      modelId: modelId ?? null,
    }),
  reviewArtifactDataUrl: (projectId: string, artifactPath: string) =>
    invoke<string>("nle_review_artifact_data_url", { projectId, artifactPath }),
  reviewInvokeTool: (toolName: string, args: Record<string, unknown>) =>
    invoke<unknown>("nle_review_invoke_tool", { toolName, args }),
  reviewRunTechnical: (projectId: string, mode: ReviewMode, budget?: Partial<ReviewBudgetInput>) =>
    invoke<QualityReport>("nle_review_run_technical", { projectId, mode, budget: budget ?? null }),
  reviewRunAgent: (input: {
    projectId: string;
    agentProfileId: string;
    modelId?: string | null;
    mode: ReviewMode;
    budget?: Partial<ReviewBudgetInput> | null;
    prompt?: string | null;
    focusTimestampUs?: number | null;
    allowTextOnly?: boolean;
    attachments?: string[];
    attachmentNames?: Record<string, string>;
  }) => invoke<QualityReport>("nle_review_run_agent", input),
  reviewListReports: (projectId: string) =>
    invoke<ReportSummary[]>("nle_review_list_reports", { projectId }),
  reviewGetReport: (projectId: string, reportId?: string | null) =>
    invoke<QualityReport>("nle_review_get_report", { projectId, reportId: reportId ?? null }),
  reviewCreatePlan: (projectId: string, reportId?: string | null, findingIds?: string[] | null) =>
    invoke<RefinementPlan>("nle_review_create_plan", {
      projectId,
      reportId: reportId ?? null,
      findingIds: findingIds ?? null,
    }),
  reviewValidatePlan: (projectId: string, planId: string) =>
    invoke<{
      planId: string;
      projectId: string;
      valid: boolean;
      stale: boolean;
      status: string;
      currentRevision: number;
      planBaseRevision: number;
      preview: TransactionPreview | null;
      errors: string[];
    }>("nle_review_validate_plan", { projectId, planId }),
  reviewApplyPlan: (
    projectId: string,
    planId: string,
    mode: ReviewMode,
    confirmed = false,
    automatic = true
  ) =>
    invoke<RefinementRecord>("nle_review_apply_plan", {
      projectId,
      planId,
      mode,
      confirmed,
      automatic,
    }),
  reviewVerifyRefinement: (
    projectId: string,
    refinementId: string,
    budget?: Partial<ReviewBudgetInput> | null
  ) =>
    invoke<RefinementRecord>("nle_review_verify_refinement", {
      projectId,
      refinementId,
      budget: budget ?? null,
    }),
  reviewRevertRefinement: (projectId: string, refinementId: string) =>
    invoke<RefinementRecord>("nle_review_revert_refinement", { projectId, refinementId }),
  reviewAcceptRevision: (projectId: string, refinementId: string) =>
    invoke<RefinementRecord>("nle_review_accept_revision", { projectId, refinementId }),
  reviewListHistory: (projectId: string) =>
    invoke<RefinementRecord[]>("nle_review_list_history", { projectId }),
  reviewRunController: (
    projectId: string,
    mode: ReviewMode,
    confirmed = false,
    budget?: Partial<ReviewBudgetInput> | null
  ) =>
    invoke<RefinementOutcome>("nle_review_run_controller", {
      projectId,
      mode,
      confirmed,
      budget: budget ?? null,
    }),
  reviewCancel: (projectId: string) =>
    invoke<boolean>("nle_review_cancel", { projectId }),
  reviewCompareRevisions: (input: {
    projectId: string;
    beforeRevision?: number | null;
    afterRevision?: number | null;
    timeUs?: number | null;
    refinementId?: string | null;
  }) =>
    invoke<{
      projectId: string;
      refinementId?: string;
      beforeRevision: number | null;
      afterRevision: number | null;
      currentRevision: number;
      stale: boolean;
      beforeObservation: ReviewObservation | null;
      afterObservation: ReviewObservation | null;
      frameComparison: {
        meanAbsolutePixelDiff: number;
        maxChannelDiff: number;
        changedPixelRatio: number;
      } | null;
      verification?: VerificationSummary | null;
      status?: string;
    }>("nle_review_compare_revisions", {
      projectId: input.projectId,
      beforeRevision: input.beforeRevision ?? null,
      afterRevision: input.afterRevision ?? null,
      timeUs: input.timeUs ?? null,
      refinementId: input.refinementId ?? null,
    }),
};

export interface ReviewBudgetInput {
  maxIterations: number;
  maxAgentRequests: number;
  maxSampledFrames: number;
  maxPreviewMaxEdge: number;
  maxRuntimeMs: number;
  maxTokens?: number | null;
  maxTempDiskMb: number;
}
