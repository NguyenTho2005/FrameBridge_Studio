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
