export type TimeUs = number; // integer microseconds (1_000_000 = 1s)
export const US_PER_SEC = 1_000_000;

export interface RationalFps {
  num: number;
  den: number;
}

export type TrackKind =
  | "video"
  | "audio"
  | "overlay"
  | "text"
  | "subtitle"
  | "sticker"
  | "adjustment"
  | "effect";

export type ClipKind =
  | "video"
  | "audio"
  | "image"
  | "gif"
  | "text"
  | "subtitle"
  | "sticker"
  | "graphic"
  | "adjustment"
  | "effect"
  | "compound";

export type BlendMode =
  | "normal"
  | "multiply"
  | "screen"
  | "overlay"
  | "darken"
  | "lighten"
  | "add"
  | "softLight";

export interface ClipTransform {
  x: number;
  y: number;
  scaleX: number;
  scaleY: number;
  rotationDeg: number;
  anchorX: number;
  anchorY: number;
}

export interface ClipCrop {
  top: number;
  bottom: number;
  left: number;
  right: number;
}

export interface ColorWheel {
  r: number;
  g: number;
  b: number;
  luma: number;
}

export interface RgbCurves {
  master: Array<[number, number]>;
  r: Array<[number, number]>;
  g: Array<[number, number]>;
  b: Array<[number, number]>;
}

export interface ClipColorGrade {
  enabled: boolean;
  exposure: number;
  brightness: number;
  contrast: number;
  saturation: number;
  temperature: number;
  tint: number;
  highlights: number;
  shadows: number;
  whites: number;
  blacks: number;
  sharpen: number;
  vignette: number;
  hueShiftDeg: number;
  lift: ColorWheel;
  gamma: ColorWheel;
  gain: ColorWheel;
  curves: RgbCurves;
  lutPath: string | null;
  lutIntensity: number;
}

export type MaskShape = "rectangle" | "circle" | "linear" | "polygon" | "bezier";

export interface MaskPoint {
  x: number;
  y: number;
  cp1X: number | null;
  cp1Y: number | null;
  cp2X: number | null;
  cp2Y: number | null;
}

export interface NleAssetLifecycleInfo {
  assetId: string;
  referenceCount: number;
  referenceLocations: string[];
  usedByOtherProject: boolean;
  isUnused: boolean;
  isMissing: boolean;
  duplicateGroup: string | null;
}

export interface NleMediaLifecycleReport {
  items: Record<string, NleAssetLifecycleInfo>;
  unusedAssetIds: string[];
  missingAssetIds: string[];
  duplicateGroups: string[][];
  reclaimableUnusedBytes: number;
}

export interface NleMediaTrashUndoToken {
  asset: NleMediaAsset;
  trashToken: import("../../../types").TrashUndoToken | null;
}

export interface NleDeleteAssetsResult {
  deletedIds: string[];
  freedBytes: number;
  undoTokens: NleMediaTrashUndoToken[];
  updatedProject: NleProject | null;
}

export interface ClipMask {
  id: string;
  shape: MaskShape;
  enabled: boolean;
  x: number;
  y: number;
  width: number;
  height: number;
  rotationDeg: number;
  feather: number;
  expansion: number;
  invert: boolean;
  points: MaskPoint[];
}

export interface ChromaKeySettings {
  enabled: boolean;
  colorHex: string;
  tolerance: number;
  softness: number;
  spillSuppression: number;
}

export interface LumaKeySettings {
  enabled: boolean;
  threshold: number;
  tolerance: number;
  softness: number;
  invert: boolean;
}

export interface ClipEffect {
  id: string;
  effectId: string;
  enabled: boolean;
  intensity: number;
  params: Record<string, number>;
}

export interface ClipTransition {
  transitionId: string;
  durationUs: TimeUs;
  params: Record<string, number>;
}

export type EasingKind = "linear" | "hold" | "easeIn" | "easeOut" | "easeInOut" | "bezier";
export type LoopMode = "none" | "loop" | "pingPong";

export interface Keyframe {
  id: string;
  timeUs: TimeUs;
  value: number;
  easing: EasingKind;
  bezier: [number, number, number, number] | null;
}

export interface KeyframeTrack {
  property: string;
  loopMode: LoopMode;
  keyframes: Keyframe[];
}

export interface SpeedPoint {
  position: number;
  speed: number;
}

export interface AudioSettings {
  volume: number;
  pan: number;
  muted: boolean;
  fadeInUs: TimeUs;
  fadeOutUs: TimeUs;
  eqLowDb: number;
  eqMidDb: number;
  eqHighDb: number;
  compressorEnabled: boolean;
  noiseReduction: number;
  voiceEnhance: boolean;
  normalizeLufs: number | null;
  pitchSemitones: number;
  preservePitch: boolean;
  duckingEnabled: boolean;
  duckingAmountDb: number;
}

export interface TextStyle {
  content: string;
  fontFamily: string;
  fontSize: number;
  fontWeight: number;
  color: string;
  gradientEnd: string | null;
  align: string;
  letterSpacing: number;
  lineHeight: number;
  strokeColor: string;
  strokeWidth: number;
  shadowColor: string;
  shadowBlur: number;
  shadowOffsetX: number;
  shadowOffsetY: number;
  backgroundColor: string | null;
  backgroundOpacity: number;
  backgroundPadding: number;
  animationPreset: string;
  curveAmount: number;
}

export interface SubtitleWord {
  text: string;
  startUs: TimeUs;
  endUs: TimeUs;
}

export interface AssDocumentMeta {
  sourceFormat: string;
  scriptInfoRaw: string;
  playResX: number | null;
  playResY: number | null;
  stylesRaw: string;
  styleNames: string[];
  rawAssSource: string | null;
  missingFonts: string[];
  fallbackFont: string;
}

export interface SubtitleCue {
  id: string;
  startUs: TimeUs;
  endUs: TimeUs;
  text: string;
  speaker: string | null;
  words: SubtitleWord[];
  layer?: number;
  styleName?: string | null;
  rawAssText?: string | null;
  assOverridePrefix?: string | null;
  marginL?: number;
  marginR?: number;
  marginV?: number;
  effect?: string | null;
  isDrawing?: boolean;
  isDuplicateLayer?: boolean;
  spokenText?: string | null;
  timingSource?: string | null;
  hasKaraokeTags?: boolean;
}

export interface SubtitleParseReport {
  format: string;
  encoding: string;
  cues: SubtitleCue[];
  assMeta: AssDocumentMeta | null;
  eventCount: number;
  totalDurationUs: TimeUs;
  overlappingCount: number;
  drawingCount: number;
  duplicateLayerCount: number;
  karaokeCount: number;
  warnings: string[];
}

export interface GraphicElement {
  graphicId: string;
  kind: string;
  label: string;
  color: string;
  secondaryColor: string | null;
  svgMarkup: string | null;
  animation: string;
}

export interface NleClip {
  id: string;
  name: string;
  kind: ClipKind;
  assetId: string | null;
  startUs: TimeUs;
  durationUs: TimeUs;
  sourceInUs: TimeUs;
  sourceOutUs: TimeUs;
  speed: number;
  speedRamp: SpeedPoint[];
  reverse: boolean;
  freezeFrameUs: TimeUs | null;
  transform: ClipTransform;
  crop: ClipCrop;
  flipH: boolean;
  flipV: boolean;
  opacity: number;
  blendMode: BlendMode;
  color: ClipColorGrade;
  masks: ClipMask[];
  chromaKey: ChromaKeySettings;
  lumaKey: LumaKeySettings;
  trackMatteClipId: string | null;
  effects: ClipEffect[];
  transitionIn: ClipTransition | null;
  transitionOut: ClipTransition | null;
  keyframes: KeyframeTrack[];
  audio: AudioSettings;
  text: TextStyle | null;
  subtitles: SubtitleCue[];
  assMeta?: AssDocumentMeta | null;
  graphic: GraphicElement | null;
  linkedClipId: string | null;
  groupId: string | null;
  compoundId: string | null;
  colorTag: string | null;
  enabled: boolean;
}

export interface NleTrack {
  id: string;
  name: string;
  kind: TrackKind;
  order: number;
  locked: boolean;
  visible: boolean;
  muted: boolean;
  solo: boolean;
  volume: number;
  pan: number;
  clips: NleClip[];
}

export interface NleMarker {
  id: string;
  timeUs: TimeUs;
  label: string;
  color: string;
  markerType: string;
}

export interface CompoundSequence {
  id: string;
  name: string;
  width: number;
  height: number;
  fps: RationalFps;
  tracks: NleTrack[];
}

export interface NleTimeline {
  schemaVersion: number;
  width: number;
  height: number;
  fps: RationalFps;
  aspectPreset: string;
  backgroundColor: string;
  durationUs: TimeUs;
  inPointUs?: TimeUs | null;
  outPointUs?: TimeUs | null;
  tracks: NleTrack[];
  markers: NleMarker[];
  groups: string[][];
  compoundSequences: CompoundSequence[];
}

export interface NleProject {
  id: string;
  name: string;
  width: number;
  height: number;
  fps: RationalFps;
  durationUs: TimeUs;
  archived: boolean;
  revision: number;
  timeline: NleTimeline;
  hasRecovery: boolean;
  createdAt: string;
  updatedAt: string;
  lastOpenedAt: string;
}

export interface NleProjectSummary {
  id: string;
  name: string;
  width: number;
  height: number;
  fps: RationalFps;
  durationUs: TimeUs;
  archived: boolean;
  revision: number;
  updatedAt: string;
  lastOpenedAt: string;
}

export interface NleMediaAsset {
  id: string;
  projectId: string;
  name: string;
  sourcePath: string;
  managedCopy: boolean;
  kind: "video" | "audio" | "image" | "gif" | "subtitle" | string;
  durationUs: TimeUs;
  width: number | null;
  height: number | null;
  fpsNum: number | null;
  fpsDen: number | null;
  videoCodec: string | null;
  audioCodec: string | null;
  sampleRate: number | null;
  channels: number | null;
  fileSize: number;
  proxyPath: string | null;
  thumbnailPath: string | null;
  waveformPath: string | null;
  folder: string;
  tags: string[];
  missing: boolean;
  createdAt: string;
}

export interface NleTemplate {
  id: string;
  name: string;
  category: string;
  description: string;
  aspect: string;
  builtIn: boolean;
  timeline: NleTimeline;
  createdAt: string;
}

export interface NlePerformanceSettings {
  mode: "auto" | "low_ram" | "balanced" | "high_quality" | string;
  previewQuality: "full" | "half" | "quarter";
  frameCacheMb: number;
  autoProxy4k: boolean;
  proxyHeight: number;
  maxWorkers: number;
  hardwareAccel: boolean;
  diskCacheQuotaMb: number;
}

export interface NleCacheUsage {
  thumbnailsBytes: number;
  waveformsBytes: number;
  previewsBytes: number;
  proxiesBytes: number;
  aiModelsBytes: number;
  totalBytes: number;
}

export interface NleEncoderCapability {
  codec: string;
  encoder: string;
  hardware: boolean;
  verified: boolean;
  note: string;
}

export interface NleCapabilities {
  ffmpegVersion: string | null;
  ffprobeAvailable: boolean;
  libassAvailable: boolean;
  rubberbandAvailable: boolean;
  gstreamerAvailable: boolean;
  videoEncoders: NleEncoderCapability[];
  audioEncoders: string[];
  supportedContainers: string[];
  hardwareAccels: string[];
  audioInputDevices: string[];
  videoCaptureDevices: string[];
  screenCaptureAvailable: boolean;
}

export interface NleRenderRequest {
  projectId: string;
  outputPath: string;
  format: string;
  width: number;
  height: number;
  fps: RationalFps;
  videoCodec: string;
  audioCodec: string | null;
  preset: string;
  videoBitrateKbps: number | null;
  audioBitrateKbps: number | null;
  crf: number | null;
  useHardware: boolean;
  burnSubtitles: boolean;
  transparentAlpha: boolean;
  rangeStartUs: TimeUs | null;
  rangeEndUs: TimeUs | null;
}

export interface NleRenderJob {
  id: string;
  projectId: string;
  outputPath: string;
  format: string;
  videoCodec: string;
  audioCodec: string | null;
  width: number;
  height: number;
  fps: RationalFps;
  status: string;
  progress: number;
  etaSecs: number | null;
  error: string | null;
  hardwareEncoder: boolean;
  encoderUsed: string | null;
  fileSizeBytes: number | null;
  startedAt: string;
  finishedAt: string | null;
}

export interface NleRenderProgressEvent {
  jobId: string;
  projectId: string;
  status: string;
  progress: number;
  speedX: number | null;
  etaSecs: number | null;
  outputPath: string | null;
  error: string | null;
  fileSizeBytes: number | null;
}

export interface NlePluginManifest {
  schemaVersion: number;
  id: string;
  name: string;
  version: string;
  kind: string;
  minEditorVersion: string;
  permissions: string[];
  entry: string;
  description: string;
}

export interface NlePluginRecord {
  id: string;
  name: string;
  version: string;
  kind: string;
  enabled: boolean;
  manifest: NlePluginManifest;
  installDir: string;
  installedAt: string;
}

export interface NleAiModelStatus {
  id: string;
  name: string;
  category: string;
  description: string;
  license: string;
  diskSizeMb: number;
  hardwareReq: string;
  status: "available" | "not_installed" | "unavailable" | string;
  localPath: string | null;
  executable: string | null;
  requiresCloudConsent: boolean;
  note: string;
}

export interface NleEditOperation {
  op: string;
  trackId: string | null;
  clipId: string | null;
  timeUs: TimeUs | null;
  durationUs: TimeUs | null;
  text: string | null;
  transitionId: string | null;
  effectId: string | null;
  volume: number | null;
  aspect: string | null;
  destructive: boolean;
  params: Record<string, unknown>;
}

export interface NleAgentEditPlan {
  planId: string;
  schemaVersion: number;
  projectId: string;
  summary: string;
  requiresConfirmation: boolean;
  operations: NleEditOperation[];
}

export interface NleSilenceSegment {
  startUs: TimeUs;
  endUs: TimeUs;
  durationUs: TimeUs;
}

export interface NleLoudnessReport {
  integratedLufs: number;
  loudnessRange: number;
  truePeakDb: number;
}

export type NleEditorTool = "select" | "razor" | "roll" | "slip" | "slide";

export type NleLeftRailTab =
  | "media"
  | "audio"
  | "text"
  | "captions"
  | "stickers"
  | "transitions"
  | "effects"
  | "filters"
  | "templates"
  | "ai";

export interface NleBridgeHandoff {
  id: string;
  kind: "asset" | "script";
  assetPath?: string;
  title?: string;
  scriptText?: string;
  scenes?: Array<{ title: string; durationSecs: number; narration: string }>;
}

export type NleAgentMode =
  | "chat"
  | "analyze"
  | "plan"
  | "edit"
  | "auto_edit"
  | "review"
  | "export";

export type NlePermissionPolicy =
  | "read_only"
  | "confirm_before_apply"
  | "allow_routine"
  | "session_auto";

export interface EditorTransaction {
  schema_version: string;
  project_id: string;
  base_revision: number;
  description: string;
  idempotency_key?: string | null;
  operations: Array<Record<string, unknown>>;
}

export interface TransactionPreview {
  valid: boolean;
  baseRevision: number;
  currentRevision: number;
  expectedNextRevision: number;
  summary: string;
  diffLines: string[];
  requiresConfirmation: boolean;
  destructiveReasons: string[];
  warnings: string[];
  errors: string[];
  correctionHints?: string[];
  resolvedRefs: Record<string, string>;
}

export interface TransactionCommitResult {
  project: NleProject;
  checkpoint: NleCheckpoint | null;
  appliedCount: number;
  resolvedRefs: Record<string, string>;
}

export interface NleCheckpoint {
  id: string;
  projectId: string;
  revision: number;
  label: string;
  source: string;
  createdAt: string;
}

export interface NleAgentSession {
  id: string;
  projectId: string;
  agentProfileId: string | null;
  title: string;
  createdAt: string;
  updatedAt: string;
}

export interface NleAgentMessage {
  id: string;
  sessionId: string;
  role: string;
  mode: string;
  content: string;
  transactionJson: string | null;
  status: string;
  createdAt: string;
}

export interface NleAgentStreamEvent {
  runId: string;
  projectId: string;
  sessionId: string;
  messageId: string;
  status: string;
  textDelta: string | null;
  logLine: string | null;
  transactionJson: string | null;
  appliedRevision: number | null;
  error: string | null;
}

export interface ToolDefinition {
  name: string;
  version: string;
  category: string;
  description: string;
  inputSchema: Record<string, unknown>;
  outputSchema: Record<string, unknown>;
  permission: string;
  available: boolean;
  availabilityNote: string;
  resourceTier: string;
  cancellable: boolean;
  errorCodes: string[];
}

export interface CollaborationConfig {
  enabled: boolean;
  endpointUrl: string | null;
  workspaceId: string | null;
  status: string;
  note: string;
}

export type EditingProtocol =
  | "native_function_calling"
  | "mcp"
  | "cli_bridge"
  | "json_rpc"
  | "http"
  | "structured_json_plan"
  | "interactive_pty_cli";

export interface AgentEditingCompatibility {
  profileId: string;
  adapterKind: string;
  selectedProtocol: EditingProtocol;
  availableProtocols: EditingProtocol[];
  chatSupported: boolean;
  modelDiscoverySupported: boolean;
  projectAnalysisSupported: boolean;
  directEditingSupported: boolean;
  structuredPlanEditingSupported: boolean;
  streamingSupported: boolean;
  sessionContinuationSupported: boolean;
  cancellationSupported: boolean;
  verifiedByLiveTest: boolean;
  notes: string[];
  limitations: string[];
}

export interface OnboardingStepOutcome {
  step: string;
  status: "PASS" | "FAIL" | "BLOCKED" | string;
  latencyMs: number;
  detail: string;
  responseExcerpt: string | null;
}

export interface AgentOnboardingTestReport {
  profileId: string;
  modelId: string | null;
  selectedProtocol: EditingProtocol;
  readTest: OnboardingStepOutcome;
  editTest: OnboardingStepOutcome;
  rollbackVerified: boolean;
  compatibility: AgentEditingCompatibility;
}

export interface GeneratedEditorSkill {
  skillVersion: string;
  toolApiVersion: string;
  tier: "minimal" | "contextual" | "full" | string;
  estimatedTokens: number;
  includedToolCount: number;
  totalToolCount: number;
  markdown: string;
  toolSchemas: ToolDefinition[];
}

export interface UniversalCapabilityRegistry {
  schemaVersion: string;
  toolApiVersion: string;
  generatedAt: string;
  operations: ToolDefinition[];
  ordinaryModelTools: string[];
  mediaFormats: {
    video: string[];
    audio: string[];
    image: string[];
    subtitle: string[];
  };
  effects: Array<{ id: string; name: string; category: string }>;
  transitions: Array<{ id: string; name: string; ffmpegXfade: string; defaultDurationUs: number; category: string }>;
  aiModels: NleAiModelStatus[];
  tracking: { available: boolean; provider: string; note: string };
  captions: {
    manualFormats: string[];
    burnInVietnameseUtf8: boolean;
    autoTranscribeAvailable: boolean;
    autoTranscribeNote: string;
  };
  hardwareAcceleration: {
    hwAccels: string[];
    verifiedHwEncoders: string[];
    softwareFallbackAvailable: boolean;
  };
  exportFormats: {
    containers: string[];
    videoCodecs: string[];
    audioEncoders: string[];
    ffmpegAvailable: boolean;
    ffprobeAvailable: boolean;
  };
  currentPermissions: {
    policy: NlePermissionPolicy;
    requiresConfirmationForDestructive: boolean;
    allowsDirectDbWrite: boolean;
    allowsArbitraryShell: boolean;
  };
}

export interface DiscoveredHostAgent {
  adapterKind: string;
  displayName: string;
  installed: boolean;
  executablePath: string | null;
  version: string | null;
  authStatus: string;
  authDetail: string;
  integrationModes: string[];
  capabilities: {
    supportsModelDiscovery: boolean;
    supportsSessions: boolean;
    supportsStreaming: boolean;
    supportsPermissionEvents: boolean;
    supportsProjectDirFlag: boolean;
    supportsPromptFile: boolean;
    supportsStdin: boolean;
  };
  notes: string;
}

// ---- AI Visual Review, QA & Self-Refinement ----
export type ReviewSeverity = "CRITICAL" | "MAJOR" | "MINOR" | "SUGGESTION";
export type ReviewMode =
  | "review_only"
  | "suggest_fixes"
  | "auto_fix_technical"
  | "autonomous_refinement"
  | "manual_approval";

export interface ReviewBudget {
  maxIterations: number;
  maxAgentRequests: number;
  maxSampledFrames: number;
  maxPreviewMaxEdge: number;
  maxRuntimeMs: number;
  maxTokens?: number | null;
  maxTempDiskMb: number;
}

export interface ReviewObservation {
  id: string;
  projectId: string;
  timelineRevision: number;
  timestampUs: number;
  rangeEndUs: number | null;
  resolution: string;
  frameWidth: number;
  frameHeight: number;
  previewQuality: string;
  renderingStatus: string;
  observationSource: string;
  mediaKind: string;
  artifactPath: string;
  artifactSha256: string;
  cacheHit: boolean;
  stale: boolean;
  observedAt: string;
  frameTimesUs: number[];
  frameCount: number;
  metadata: Record<string, unknown>;
}

export interface ReviewFinding {
  id: string;
  key: string | null;
  category: string;
  severity: ReviewSeverity;
  confidence: number | null;
  classification: "objective" | "subjective" | "heuristic" | string;
  timestampUs: number | null;
  rangeStartUs: number | null;
  rangeEndUs: number | null;
  trackId: string | null;
  clipId: string | null;
  keyframeId: string | null;
  effectId: string | null;
  observationIds: string[];
  description: string;
  evidence: string[];
  suggestedCorrection: string | null;
  proposedOperations: Array<Record<string, unknown>>;
  expectedImpact: string | null;
  requiredCapabilities: string[];
  status: string;
  source: string;
}

export interface ReviewResourceUsage {
  framesSampled: number;
  previewsRendered: number;
  previewCacheHits: number;
  agentRequests: number;
  elapsedMs: number;
  tempDiskBytes: number;
  tokensReported: number | null;
}

export interface QualityReport {
  reportId: string;
  schemaVersion: string;
  projectId: string;
  timelineRevision: number;
  createdAt: string;
  mode: string;
  visualReviewStatus: string;
  reviewerProfileId: string | null;
  reviewerModelId: string | null;
  observations: ReviewObservation[];
  findings: ReviewFinding[];
  measurements: Record<string, unknown>;
  limitations: string[];
  heuristicRatings: Record<string, unknown> | null;
  budget: ReviewBudget;
  resourceUsage: ReviewResourceUsage;
  status: string;
}

export interface RefinementPlan {
  planId: string;
  projectId: string;
  baseRevision: number;
  reportId: string;
  description: string;
  targetedFindingIds: string[];
  targetedFindingKeys: string[];
  transaction: EditorTransaction;
  validation: TransactionPreview;
  expectedImpact: string;
  createdAt: string;
  status: string;
}

export interface ImprovementCheck {
  name: string;
  before: unknown;
  after: unknown;
  improved: boolean;
  note: string;
}

export interface VerificationSummary {
  targetedFindingIds: string[];
  targetedFindingKeys: string[];
  resolvedKeys: string[];
  remainingKeys: string[];
  newFindingIds: string[];
  improvementChecks: ImprovementCheck[];
  objectiveVerified: boolean;
  improvementDetected: boolean;
  notes: string[];
}

export interface RefinementRecord {
  id: string;
  projectId: string;
  baseRevision: number;
  resultRevision: number | null;
  baseCheckpointId: string | null;
  planId: string;
  reportId: string;
  targetedFindingIds: string[];
  appliedOperations: Array<Record<string, unknown>>;
  beforeReportId: string | null;
  afterReportId: string | null;
  beforeFrameObservationId: string | null;
  afterFrameObservationId: string | null;
  beforeFrameObservation: ReviewObservation | null;
  afterFrameObservation: ReviewObservation | null;
  verification: VerificationSummary | null;
  status: string;
  error: string | null;
  createdAt: string;
  updatedAt: string;
  acceptedAt: string | null;
  revertedAt: string | null;
  revertedRevision: number | null;
  automatic: boolean;
  operationsSignature: string;
}

export interface ReportSummary {
  reportId: string;
  projectId: string;
  timelineRevision: number;
  createdAt: string;
  mode: string;
  visualReviewStatus: string;
  status: string;
  totalFindings: number;
  critical: number;
  major: number;
  minor: number;
  suggestion: number;
  visualReviewCompleted: boolean;
}

export interface ModelModalityCapability {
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
  mediaLimits: Record<string, unknown>;
  modelImageSupport: string;
  imageDelivery: string;
  deliveryNote: string;
  source: string;
  liveVerified: boolean;
  notes: string[];
}

export interface ReviewCapabilities {
  schemaVersion: string;
  reportSchemaVersion: string;
  toolApiVersion: string;
  ffmpegAvailable: boolean;
  ffprobeAvailable: boolean;
  ocrAvailable: boolean;
  modes: string[];
  severityLevels: string[];
  styleProfiles: string[];
  tools: ToolDefinition[];
  approvedReviewModes: string[];
  notes: string[];
}

export interface RefinementOutcome {
  projectId: string;
  mode: string;
  iterations: number;
  reportIds: string[];
  refinements: RefinementRecord[];
  stoppedReason: string;
  finalRevision: number;
  finalReportId: string | null;
  cancelled: boolean;
}
