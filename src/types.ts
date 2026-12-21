export type TaskMode = "chat" | "plan" | "generate" | "edit" | "review" | "render";

export interface Project {
  id: string;
  name: string;
  rootPath: string;
  engineId: string;
  agentProfileId: string | null;
  modelId: string | null;
  selectedSkills: string[];
  archived: boolean;
  templateId: string | null;
  createdAt: string;
  updatedAt: string;
  lastOpenedAt: string;
}

export interface ProjectTemplateInfo {
  id: string;
  name: string;
  engineId: string;
  aspect: string;
  description: string;
}

export interface ImportReviewReport {
  path: string;
  detectedEngine: string;
  fileCount: number;
  hasIndexHtml: boolean;
  hasRaeaFiles: boolean;
  hasLegacyFramebridgeMeta: boolean;
  mediaFiles: string[];
  notes: string;
}

export interface ProjectSnapshot {
  id: string;
  projectId: string;
  reason: string;
  fileCount: number;
  snapshotDir: string;
  createdAt: string;
}

export interface AgentCapabilities {
  supportsModelDiscovery: boolean;
  supportsSessions: boolean;
  supportsStreaming: boolean;
  supportsPermissionEvents: boolean;
  supportsProjectDirFlag: boolean;
  supportsPromptFile: boolean;
  supportsStdin: boolean;
}

export interface DiscoveredAgent {
  adapterKind: string;
  displayName: string;
  executableName: string;
  executablePath: string | null;
  installed: boolean;
  version: string | null;
  authStatus: string;
  authDetail: string | null;
  integrationModes: string[];
  capabilities: AgentCapabilities;
  defaultModelFlag: string | null;
  notes: string;
}

export interface AgentProfile {
  id: string;
  name: string;
  adapterKind: string;
  executablePath: string | null;
  args: string[];
  inputMode: string;
  modelArgFlag: string | null;
  env: Record<string, string>;
  workingDirOverride: string | null;
  timeoutSecs: number;
  endpointUrl: string | null;
  secretRef: string | null;
  hasSecret: boolean;
  defaultModel: string | null;
  lastUsedModel: string | null;
  manualModels: string[];
  isDefault: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface DiscoveredModel {
  id: string;
  name: string;
  provider: string | null;
  isDefault: boolean;
  contextWindow: number | null;
  source: "cli" | "api" | "config" | "manual" | "rpc";
  reasoningEfforts?: string[];
}

export interface ModelDiscoveryResult {
  status: "ok" | "auth_required" | "unsupported" | "error";
  models: DiscoveredModel[];
  defaultModel: string | null;
  message: string | null;
  fetchedAt: string;
}

export interface ConnectionTestResult {
  ok: boolean;
  message: string;
  version: string | null;
}

export interface ChatSession {
  id: string;
  projectId: string;
  agentProfileId: string | null;
  externalSessionId: string | null;
  title: string;
  createdAt: string;
  updatedAt: string;
}

export interface ChatMessage {
  id: string;
  sessionId: string;
  role: "user" | "assistant" | string;
  content: string;
  attachments: string[];
  status: string;
  logs: string[];
  changedFiles: string[];
  outputPath: string | null;
  createdAt: string;
}

export interface AgentStreamEvent {
  approvalId?: string | null;
  runId: string;
  projectId: string;
  sessionId: string;
  messageId: string;
  status: string;
  textDelta: string | null;
  logLine: string | null;
  changedFiles: string[] | null;
  externalSessionId: string | null;
  error: string | null;
}

export interface SkillDependencyStatus {
  name: string;
  available: boolean;
}

export interface SkillInfo {
  id: string;
  name: string;
  description: string;
  location: string;
  sourceLabel: string;
  compatibleAgents: string[];
  supportedEngines: string[];
  available: boolean;
  dependencies: SkillDependencyStatus[];
  estimatedTokens: number;
  isMechPixel: boolean;
  bodyPreview: string;
}

export interface SkillSource {
  id: string;
  path: string;
  kind: string;
  enabled: boolean;
  createdAt: string;
}

export interface EngineStatus {
  id: string;
  displayName: string;
  installed: boolean;
  cliPath: string | null;
  version: string | null;
  studioGuiPath: string | null;
  notes: string;
}

export interface CompositionInfo {
  engineId: string;
  entryFile: string | null;
  compositionId: string;
  width: number;
  height: number;
  fps: number;
  durationSecs: number;
  livePreviewUrl: string | null;
  latestOutputPath: string | null;
}

export interface ValidationReport {
  valid: boolean;
  checks: string[];
  errors: string[];
  warnings: string[];
}

export interface RenderJobRecord {
  id: string;
  projectId: string;
  engineId: string;
  quality: string;
  entryFile: string | null;
  outputPath: string | null;
  status: string;
  error: string | null;
  startedAt: string;
  finishedAt: string | null;
}

export interface RenderStreamEvent {
  jobId: string;
  projectId: string;
  status: string;
  logLine: string | null;
  outputPath: string | null;
  error: string | null;
}

export interface ProjectMediaItem {
  id: string;
  name: string;
  relPath: string;
  absPath: string;
  category: "video" | "image" | "audio" | "output" | "source";
  sizeBytes: number;
  modifiedMs: number;
}

export interface MediaMetadata {
  path: string;
  durationSecs: number;
  width: number | null;
  height: number | null;
  aspectRatio: string | null;
  fps: number | null;
  videoCodec: string | null;
  audioCodec: string | null;
  sampleRate: number | null;
  audioChannels: number | null;
  bitrate: number | null;
  fileSize: number;
}

export interface TimelineClip {
  id: string;
  trackId: string;
  label: string;
  startSecs: number;
  durationSecs: number;
  kind: "video" | "scene" | "text" | "audio";
  sourceFile: string | null;
  sourceLine: number | null;
  editable: boolean;
}

export interface TimelineTrack {
  id: string;
  label: string;
  kind: string;
  clips: TimelineClip[];
}

export interface SceneMarker {
  id: string;
  label: string;
  timeSecs: number;
}

export interface TimelineData {
  sourceKind: "composition" | "media_only";
  editable: boolean;
  editNote: string | null;
  durationSecs: number;
  fps: number;
  width: number;
  height: number;
  tracks: TimelineTrack[];
  markers: SceneMarker[];
  audioPeaks: number[];
  activeVideoPath: string | null;
}

export interface TerminalTabInfo {
  tabId: string;
  title: string;
  cwd: string;
  shell: string;
  alive: boolean;
}

export interface TerminalOutputEvent {
  tabId: string;
  dataB64: string;
}

export interface TerminalExitEvent {
  tabId: string;
  exitCode: number | null;
}

export interface ProjectFilesChangedEvent {
  projectId: string;
  paths: string[];
  hasMediaChange: boolean;
}

export interface AppInfoPayload {
  name: string;
  version: string;
  appId: string;
  executableName: string;
  dataDir: string;
  configDir: string;
  projectsDir: string;
  dbPath: string;
  benchRaf?: boolean;
  videoEditorEnabled?: boolean;
}

export interface RuntimeMetricsPayload {
  startupMs: number;
  uptimeSecs: number;
  rssMb: number;
  pssMb: number;
  totalTreePssMb: number;
  totalTreeRssMb: number;
  webkitPssMb: number;
  threads: number;
  pid: number;
}

export interface ScriptScene {
  id: string;
  index: number;
  title: string;
  durationSecs: number;
  narration: string;
  visualCue: string;
  cameraMotion: string;
}

export interface StoryboardCard {
  id: string;
  sceneId: string;
  shotType: string;
  compositionNotes: string;
  audioNotes: string;
}

export interface ScriptDoc {
  id: string;
  projectId: string;
  title: string;
  language: "en" | "vi" | string;
  idea: string;
  scriptText: string;
  scenes: ScriptScene[];
  storyboard: StoryboardCard[];
  notes: string;
  updatedAt: string;
}

export type ThemeMode = "light" | "dark" | "system";

export interface LayoutPreferences {
  sidebarOpen: boolean;
  sidebarWidth: number;
  agentWidth: number;
  agentOpen: boolean;
  mediaOpen: boolean;
  mediaWidth: number;
  timelineHeight: number;
  terminalOpen: boolean;
  terminalHeight: number;
  reducedMotion: boolean;
  language: "en" | "vi";
  themeMode: ThemeMode;
}

// ---- Video Studio (HyperFrames / RAEA) AI Visual Review & Source Refinement ----
export type StudioSeverity = "CRITICAL" | "MAJOR" | "MINOR" | "SUGGESTION";

export interface StudioReviewBudget {
  maxRefinementIterations: number;
  maxAgentCalls: number;
  maxObservedFrames: number;
  maxReviewMaxEdge: number;
  maxRuntimeMs: number;
  maxTempDiskMb: number;
  maxTokens?: number | null;
}

export interface StudioObservation {
  id: string;
  projectId: string;
  engineId: string;
  sourceRevision: string;
  sourceDigest: string;
  renderJobId: string | null;
  renderArtifactId: string;
  timestampUs: number;
  rangeEndUs: number | null;
  resolution: string;
  frameWidth: number;
  frameHeight: number;
  observationType: string;
  captureStatus: string;
  observationSource: string;
  artifactPath: string;
  artifactSha256: string;
  previewQuality: string;
  stale: boolean;
  observedAt: string;
  frameTimesUs: number[];
  frameCount: number;
  metadata: Record<string, unknown>;
}

export interface StudioFinding {
  id: string;
  key: string | null;
  projectId: string;
  engineId: string;
  sourceRevision: string;
  renderArtifactId: string;
  category: string;
  severity: StudioSeverity;
  confidence: number | null;
  classification: string;
  timestampUs: number | null;
  rangeStartUs: number | null;
  rangeEndUs: number | null;
  observationRefs: string[];
  description: string;
  evidence: string[];
  affectedScene: string | null;
  sourceFiles: string[];
  suggestedCorrection: string | null;
  expectedImpact: string | null;
  requiredCapabilities: string[];
  status: string;
  source: string;
}

export interface StudioResourceUsage {
  observedFrames: number;
  agentCalls: number;
  rendersRequested: number;
  elapsedMs: number;
  tempDiskBytes: number;
}

export interface StudioQualityReport {
  reportId: string;
  schemaVersion: string;
  projectId: string;
  engineId: string;
  sourceRevisionId: string;
  sourceDigest: string;
  renderArtifactId: string;
  createdAt: string;
  mode: string;
  visualReviewStatus: string;
  reviewerProfileId: string | null;
  reviewerModelId: string | null;
  observations: StudioObservation[];
  findings: StudioFinding[];
  measurements: Record<string, unknown>;
  limitations: string[];
  budget: StudioReviewBudget;
  resourceUsage: StudioResourceUsage;
  status: string;
}

export interface StudioImprovementCheck {
  name: string;
  before: unknown;
  after: unknown;
  improved: boolean;
  note: string;
}

export interface StudioVerificationSummary {
  targetedFindingIds: string[];
  targetedFindingKeys: string[];
  resolvedKeys: string[];
  remainingKeys: string[];
  newFindingIds: string[];
  improvementChecks: StudioImprovementCheck[];
  objectiveVerified: boolean;
  improvementDetected: boolean;
  notes: string[];
}

export interface StudioRefinementPlan {
  planId: string;
  projectId: string;
  engineId: string;
  baseRevisionId: string;
  reportId: string;
  targetFindingIds: string[];
  targetFindingKeys: string[];
  correctiveInstructions: string;
  expectedImpact: string;
  status: string;
  createdAt: string;
}

export interface StudioRefinementRecord {
  id: string;
  projectId: string;
  engineId: string;
  planId: string;
  baseRevisionId: string;
  resultRevisionId: string | null;
  baseArtifactId: string | null;
  resultArtifactId: string | null;
  beforeReportId: string | null;
  afterReportId: string | null;
  codingProfileId: string | null;
  codingModelId: string | null;
  reviewerProfileId: string | null;
  reviewerModelId: string | null;
  changedFiles: string[];
  sourceDiff: string;
  validationBefore: Record<string, unknown> | null;
  validationAfter: Record<string, unknown> | null;
  verification: StudioVerificationSummary | null;
  status: string;
  error: string | null;
  agentSummary: string | null;
  createdAt: string;
  updatedAt: string;
  revertedAt: string | null;
  acceptedAt: string | null;
  automatic: boolean;
}

export interface StudioRefinementOutcome {
  projectId: string;
  engineId: string;
  mode: string;
  iterations: number;
  refinements: StudioRefinementRecord[];
  stoppedReason: string;
  finalSourceRevisionId: string | null;
  finalReportId: string | null;
  cancelled: boolean;
}

export interface StudioSourceRevision {
  id: string;
  projectId: string;
  parentId: string | null;
  label: string;
  sourceDigest: string;
  manifest: {
    snapshotDir?: string;
    files?: Array<{ path: string; sha256: string; size: number }>;
    fileCount?: number;
    totalBytes?: number;
  };
  createdAt: string;
}

export interface StudioRenderArtifactInfo {
  id: string;
  projectId: string;
  engineId: string;
  quality: string;
  renderJobId: string | null;
  outputPath: string | null;
  sourceRevisionId: string | null;
  sourceDigest: string;
  status: string;
  error: string | null;
  createdAt: string;
  finishedAt: string | null;
}

export interface StudioSourceDiff {
  fromRevision: string;
  toRevision: string;
  changedFiles: Array<{ path: string; change: string; beforeSha256: string | null; afterSha256: string | null }>;
  diff: string;
  truncated: boolean;
}

export interface StudioModelModality {
  profileId: string;
  adapterKind: string;
  modelId: string;
  textInput: boolean;
  imageInput: boolean;
  multipleImages: boolean;
  videoInput: boolean;
  audioInput: boolean;
  toolCalling: boolean;
  structuredOutput: boolean;
  localFileAttachments: boolean;
  contextWindow: number | null;
  modelImageSupport: string;
  imageDelivery: string;
  deliveryNote: string;
  source: string;
  liveVerified: boolean;
  notes: string[];
}

export interface StudioReviewCapabilitiesPayload {
  studio: {
    schemaVersion: string;
    toolApiVersion: string;
    engineId: string;
    engineInstalled: boolean;
    engineVersion: string | null;
    ffmpegAvailable: boolean;
    ffprobeAvailable: boolean;
    ocrAvailable: boolean;
    partialRenderSupported: boolean;
    notes: string[];
  };
  model: StudioModelModality | null;
}

// ---------- Universal TTS Manager ----------

export interface TtsCapabilities {
  installed: boolean;
  running: boolean;
  supportsVoiceDiscovery: boolean;
  supportsLanguageDiscovery: boolean;
  supportsModelDiscovery: boolean;
  supportsVietnamese: boolean;
  supportsSpeed: boolean;
  supportsPitch: boolean;
  supportsVolume: boolean;
  supportsTimestamps: boolean;
  timestampSource: string;
  supportsStreaming: boolean;
  supportsCancellation: boolean;
  supportsServiceControl: boolean;
  requiresNetwork: boolean;
  outputFormats: string[];
  notes: string[];
}

export interface TtsProviderConfig {
  id: string;
  name: string;
  providerType: string;
  schemaVersion: string;
  endpointUrl: string | null;
  executablePath: string | null;
  workingDir: string | null;
  argsTemplate: string[];
  voiceListArgs: string[];
  modelPath: string | null;
  startCommand: string[];
  stopCommand: string[];
  startStopApproved: boolean;
  externalTransferApproved: boolean;
  voiceCloneConsent: boolean;
  timeoutSecs: number;
  defaultVoice: string | null;
  defaultLanguage: string;
  outputFormat: string;
  extraHeaders: Record<string, string>;
  authHeader: string | null;
  secretRef: string | null;
  hasSecret: boolean;
  isDefault: boolean;
  enabled: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface TtsDiscoveredProvider {
  id: string;
  name: string;
  providerType: string;
  status: string;
  executablePath: string | null;
  endpointUrl: string | null;
  workingDir: string | null;
  modelPath: string | null;
  detail: string;
  capabilities: TtsCapabilities;
}

export interface TtsVoice {
  id: string;
  name: string;
  language: string;
  gender: string | null;
  style: string | null;
  local: boolean;
}

export interface TtsConnectionTestResult {
  ok: boolean;
  status: string;
  message: string;
  latencyMs: number;
  capabilities: TtsCapabilities;
  voicesCount: number;
}

export interface TtsWordTiming {
  word: string;
  startMs: number;
  endMs: number;
  timingSource: string;
}

export interface AudioQualityReport {
  path: string;
  exists: boolean;
  sizeBytes: number;
  validFormat: boolean;
  codec: string | null;
  sampleRate: number | null;
  channels: number | null;
  durationSecs: number;
  meanVolumeDb: number | null;
  maxVolumeDb: number | null;
  isSilent: boolean;
  isClipped: boolean;
  startTimeSecs: number;
  ok: boolean;
  issues: string[];
}

export interface TtsSynthesisResult {
  jobId: string;
  providerId: string;
  providerName: string;
  voiceId: string;
  audioPath: string;
  format: string;
  durationMs: number;
  cached: boolean;
  timingSource: string;
  words: TtsWordTiming[];
  quality: AudioQualityReport;
}

export interface ProjectVoiceoverSettings {
  projectId: string;
  enabled: boolean;
  providerId: string | null;
  voiceId: string | null;
  language: string;
  speed: number;
  pitch: number;
  volume: number;
  targetDurationSecs: number | null;
  autoSubtitles: boolean;
  syncAnimations: boolean;
  timingMode: "preserve_subtitle" | "voice_driven" | "hybrid";
  outputFormat: string;
  updatedAt: string;
}
