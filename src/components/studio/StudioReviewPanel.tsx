import { AttachmentComposer, pickChatAttachments } from "../attachments/AttachmentComposer";
import { useAttachmentDraft } from "../attachments/attachmentState";
import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Camera,
  Check,
  ChevronDown,
  ChevronRight,
  Eye,
  FileCode2,
  History,
  Images,
  Loader2,
  ScanSearch,
  Sparkles,
  Square,
  Undo2,
  Wand2,
  X,
} from "lucide-react";
import { ipc } from "../../lib/ipc";
import type {
  AgentProfile,
  RenderJobRecord,
  StudioFinding,
  StudioModelModality,
  StudioObservation,
  StudioQualityReport,
  StudioRefinementOutcome,
  StudioRefinementPlan,
  StudioRefinementRecord,
  StudioReviewBudget,
} from "../../types";

interface StudioReviewPanelProps {
  projectId: string | null;
  engineId: string | null;
  language: "en" | "vi";
  previewVideoPath: string | null;
  activeRenderJob: RenderJobRecord | null;
  profiles: AgentProfile[];
  activeProfileId: string | null;
  selectedModel: string;
  currentTime: number;
  onSeek: (secs: number) => void;
  onRefreshPreview: () => void;
  onClose: () => void;
}

const TXT: Record<"en" | "vi", Record<string, string>> = {
  en: {
    title: "AI Review & Auto-Refine",
    collapse: "Collapse",
    close: "Close",
    reviewDraft: "Review Draft",
    reviewScene: "Review Scene",
    reviewPreview: "Review Current Preview",
    reviewFinal: "Review Final Export",
    multimodal: "Multimodal Review",
    improve: "Improve Video",
    autoRefine: "Auto-Refine",
    createPlan: "Create Refinement Plan",
    compare: "Compare Revisions",
    diff: "Show Source Diff",
    undo: "Undo Refinement",
    accept: "Accept Result",
    stop: "Stop",
    draft: "Draft",
    reviewer: "Reviewer Agent",
    coding: "Coding Agent",
    model: "Model",
    technicalOnly: "Local technical (FFmpeg)",
    prompt: "Creative brief / refinement instruction",
    promptPlaceholder: "e.g. Fix typography overflow and improve readability without changing art direction",
    findings: "Findings",
    observations: "Rendered Observations",
    history: "Refinement History",
    plan: "Proposed Changes",
    all: "All",
    noFindings: "No review findings yet. Render a draft, then click Review Draft.",
    noObservations: "No observations captured yet.",
    noHistory: "No refinements yet.",
    revision: "Revision",
    renderArtifact: "Render artifact",
    validation: "Validation",
    valid: "valid",
    invalid: "invalid",
    changedFiles: "Changed files",
    sourceDiff: "Source diff",
    verification: "Verification",
    resolved: "resolved",
    objectiveVerified: "Targeted objective defects resolved",
    improvement: "Measurable improvement detected",
    noImprovement: "No measurable improvement",
    newFindings: "New critical/major findings",
    pixelsChanged: "Rendered pixels changed",
    evidence: "Evidence",
    suggestedCorrection: "Suggested correction",
    sourceFiles: "Relevant source files",
    confidence: "Confidence",
    working: "Working on real rendered observations...",
    cancelRequested: "Stop requested",
    imageInput: "image input",
    noImageInput: "no image attachment transport",
    allowTextOnly: "Allow text-only analysis",
    budgetIterations: "Max passes",
    budgetFrames: "Max frames",
    budgetEdge: "Max edge px",
    budget: "Budget",
    sourceStale: "Stale (source changed)",
    noArtifact: "No completed render artifact yet; rendering a draft first...",
    renderStatus: "Render status",
    iterations: "Iterations",
    resources: "Resources",
    frames: "frames",
    agentCalls: "agent calls",
    renders: "renders",
    stoppedReason: "Stop reason",
    reviewOnlyHint: "The selected agent receives real rendered frames only when the adapter and model support image delivery. Text-only models never claim visual inspection.",
    compareUnavailable: "Before/after frames are unavailable for this refinement.",
    applyPlan: "Run Refinement",
    finalExport: "final export",
  },
  vi: {
    title: "AI Đánh giá & Tự tinh chỉnh",
    collapse: "Thu gọn",
    close: "Đóng",
    reviewDraft: "Đánh giá bản nháp",
    reviewScene: "Đánh giá cảnh",
    reviewPreview: "Đánh giá khung xem hiện tại",
    reviewFinal: "Đánh giá bản xuất cuối",
    multimodal: "Đánh giá đa phương thức",
    improve: "Nâng chất lượng video",
    autoRefine: "Tự tinh chỉnh",
    createPlan: "Tạo kế hoạch sửa mã",
    compare: "So sánh phiên bản",
    diff: "Xem diff mã nguồn",
    undo: "Hoàn tác bản sửa",
    accept: "Chấp nhận kết quả",
    stop: "Dừng",
    draft: "Bản nháp",
    reviewer: "Agent đánh giá",
    coding: "Agent sửa mã",
    model: "Model",
    technicalOnly: "Kỹ thuật cục bộ (FFmpeg)",
    prompt: "Yêu cầu sáng tạo / hướng dẫn tinh chỉnh",
    promptPlaceholder: "vd: Sửa chữ tràn viền và tăng độ dễ đọc mà không đổi phong cách",
    findings: "Phát hiện",
    observations: "Khung hình thật đã quan sát",
    history: "Lịch sử tinh chỉnh",
    plan: "Thay đổi đề xuất",
    all: "Tất cả",
    noFindings: "Chưa có phát hiện. Hãy render bản nháp rồi bấm Đánh giá bản nháp.",
    noObservations: "Chưa có khung hình quan sát.",
    noHistory: "Chưa có bản tinh chỉnh.",
    revision: "Phiên bản",
    renderArtifact: "Tạo phẩm render",
    validation: "Kiểm tra hợp lệ",
    valid: "hợp lệ",
    invalid: "không hợp lệ",
    changedFiles: "Tệp đã sửa",
    sourceDiff: "Diff mã nguồn",
    verification: "Kiểm chứng",
    resolved: "đã xử lý",
    objectiveVerified: "Đã giải quyết lỗi khách quan mục tiêu",
    improvement: "Có cải thiện đo được",
    noImprovement: "Không cải thiện đo được",
    newFindings: "Lỗi nghiêm trọng mới",
    pixelsChanged: "Điểm ảnh render đã thay đổi",
    evidence: "Bằng chứng",
    suggestedCorrection: "Cách sửa gợi ý",
    sourceFiles: "Tệp nguồn liên quan",
    confidence: "Độ tin cậy",
    working: "Đang xử lý trên khung hình render thật...",
    cancelRequested: "Đã yêu cầu dừng",
    imageInput: "nhận ảnh",
    noImageInput: "không gửi được ảnh đính kèm",
    allowTextOnly: "Cho phép phân tích chỉ văn bản",
    budgetIterations: "Số lượt tối đa",
    budgetFrames: "Số khung tối đa",
    budgetEdge: "Cạnh tối đa (px)",
    budget: "Ngân sách",
    sourceStale: "Cũ (mã nguồn đã đổi)",
    noArtifact: "Chưa có bản render hoàn tất; đang render bản nháp trước...",
    renderStatus: "Trạng thái render",
    iterations: "Số lượt",
    resources: "Tài nguyên",
    frames: "khung",
    agentCalls: "lượt agent",
    renders: "lượt render",
    stoppedReason: "Lý do dừng",
    reviewOnlyHint: "Agent chỉ nhận khung hình thật khi adapter và model hỗ trợ gửi ảnh. Model chỉ văn bản không bao giờ khẳng định đã xem hình.",
    compareUnavailable: "Không có khung trước/sau cho bản tinh chỉnh này.",
    applyPlan: "Chạy tinh chỉnh",
    finalExport: "bản xuất cuối",
  },
};

const SEV_ORDER: StudioFinding["severity"][] = ["CRITICAL", "MAJOR", "MINOR", "SUGGESTION"];
const SEV_CLASS: Record<string, string> = { CRITICAL: "critical", MAJOR: "major", MINOR: "minor", SUGGESTION: "suggestion" };

function fmtSec(us: number | null | undefined): string {
  if (us === null || us === undefined) return "—";
  return `${(us / 1_000_000).toFixed(2)}s`;
}

const StudioImage: React.FC<{
  projectId: string;
  path: string;
  alt: string;
  cache: React.MutableRefObject<Map<string, string>>;
}> = ({ projectId, path, alt, cache }) => {
  const [src, setSrc] = useState<string | undefined>(() => cache.current.get(path));
  useEffect(() => {
    let active = true;
    if (cache.current.has(path)) {
      setSrc(cache.current.get(path));
      return;
    }
    void ipc
      .studioReviewArtifactDataUrl(projectId, path)
      .then((url) => {
        cache.current.set(path, url);
        if (active) setSrc(url);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [cache, path, projectId]);
  if (!src) return <div className="studio-review-img-placeholder" aria-hidden="true" />;
  return <img className="studio-review-img" src={src} alt={alt} draggable={false} />;
};

export const StudioReviewPanel: React.FC<StudioReviewPanelProps> = ({
  projectId,
  engineId,
  language,
  previewVideoPath,
  activeRenderJob,
  profiles,
  activeProfileId,
  selectedModel,
  currentTime,
  onSeek,
  onRefreshPreview,
  onClose,
}) => {
  const T = useCallback((key: string) => TXT[language][key] ?? TXT.en[key] ?? key, [language]);
  const [collapsed, setCollapsed] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [report, setReport] = useState<StudioQualityReport | null>(null);
  const [artifacts, setArtifacts] = useState<Array<Record<string, unknown>>>([]);
  const [refinements, setRefinements] = useState<StudioRefinementRecord[]>([]);
  const [activeRefinement, setActiveRefinement] = useState<StudioRefinementRecord | null>(null);
  const [plan, setPlan] = useState<StudioRefinementPlan | null>(null);
  const [outcome, setOutcome] = useState<StudioRefinementOutcome | null>(null);
  const [extraObservations, setExtraObservations] = useState<StudioObservation[]>([]);
  const [severityFilter, setSeverityFilter] = useState<string>("all");
  const [tab, setTab] = useState<"findings" | "observations" | "history">("findings");
  const [expandedFinding, setExpandedFinding] = useState<string | null>(null);
  const [showDiff, setShowDiff] = useState(false);
  const [diffText, setDiffText] = useState<string>("");
  const [diffFiles, setDiffFiles] = useState<Array<{ path: string; change: string }>>([]);
  const [compare, setCompare] = useState<{
    before: StudioObservation;
    after: StudioObservation;
    diff: number | null;
    mode: "side" | "split";
    split: number;
  } | null>(null);
  const draft = useAttachmentDraft({ projectId, projectKind: "studio", surface: "studio-review" });
  const { prompt, setPrompt } = draft;
  const [reviewerProfileId, setReviewerProfileId] = useState<string>(activeProfileId ?? "");
  const [reviewerModels, setReviewerModels] = useState<Array<{ id: string; name: string }>>([]);
  const [reviewerModelId, setReviewerModelId] = useState<string>(selectedModel || "");
  const [codingProfileId, setCodingProfileId] = useState<string>(activeProfileId ?? "");
  const [codingModels, setCodingModels] = useState<Array<{ id: string; name: string }>>([]);
  const [codingModelId, setCodingModelId] = useState<string>(selectedModel || "");
  const [modelCap, setModelCap] = useState<StudioModelModality | null>(null);
  const [capsNotes, setCapsNotes] = useState<string[]>([]);
  const [allowTextOnly, setAllowTextOnly] = useState(false);
  const [showBudget, setShowBudget] = useState(false);
  const [budget, setBudget] = useState<StudioReviewBudget>({
    maxRefinementIterations: 2,
    maxAgentCalls: 4,
    maxObservedFrames: 16,
    maxReviewMaxEdge: 480,
    maxRuntimeMs: 600_000,
    maxTempDiskMb: 512,
    maxTokens: null,
  });
  const cache = useRef<Map<string, string>>(new Map());
  const activeTimer = useRef<number | null>(null);

  const refreshAll = useCallback(async () => {
    if (!projectId) return;
    const [arts, reps, refs, caps] = await Promise.all([
      ipc.studioReviewListArtifacts(projectId).catch(() => []),
      ipc.studioReviewListReports(projectId).catch(() => []),
      ipc.studioReviewListRefinements(projectId).catch(() => []),
      ipc
        .studioReviewCapabilities(projectId, reviewerProfileId || null, reviewerModelId || null)
        .catch(() => null),
    ]);
    setArtifacts(arts as Array<Record<string, unknown>>);
    setRefinements(refs);
    if (reps.length > 0) setReport((prev) => (prev && prev.reportId === reps[0].reportId ? prev : reps[0]));
    if (caps) {
      setModelCap(caps.model);
      setCapsNotes(caps.studio.notes ?? []);
    }
  }, [projectId, reviewerModelId, reviewerProfileId]);

  useEffect(() => {
    setReport(null);
    setPlan(null);
    setOutcome(null);
    setActiveRefinement(null);
    setExtraObservations([]);
    setCompare(null);
    void refreshAll();
  }, [projectId, refreshAll]);

  useEffect(() => {
    if (activeProfileId) {
      setReviewerProfileId((prev) => prev || activeProfileId);
      setCodingProfileId((prev) => prev || activeProfileId);
    }
  }, [activeProfileId]);

  useEffect(() => {
    if (!reviewerProfileId) {
      setReviewerModels([]);
      return;
    }
    void ipc
      .discoverAgentModels(reviewerProfileId)
      .then((res) => {
        const list = res.models ?? [];
        setReviewerModels(list);
        setReviewerModelId((prev) => prev || list[0]?.id || "");
      })
      .catch(() => setReviewerModels([]));
  }, [reviewerProfileId]);

  useEffect(() => {
    if (!codingProfileId) {
      setCodingModels([]);
      return;
    }
    void ipc
      .discoverAgentModels(codingProfileId)
      .then((res) => {
        const list = res.models ?? [];
        setCodingModels(list);
        setCodingModelId((prev) => prev || list[0]?.id || "");
      })
      .catch(() => setCodingModels([]));
  }, [codingProfileId]);

  useEffect(() => {
    return () => {
      if (activeTimer.current) window.clearInterval(activeTimer.current);
    };
  }, []);

  const budgetArg = useMemo(() => ({ ...budget }), [budget]);

  const withBusy = async (label: string, fn: () => Promise<void>) => {
    if (busy) return;
    setBusy(label);
    setError(null);
    setStatus(null);
    try {
      await fn();
    } catch (e) {
      const msg = typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
      setError(msg);
    } finally {
      setBusy(null);
    }
  };

  const completedArtifacts = useMemo(
    () =>
      artifacts.filter(
        (a) => a.status === "completed" && typeof a.outputPath === "string" && a.outputPath
      ) as unknown as Array<{
        id: string;
        quality: string;
        outputPath: string;
        status: string;
        sourceRevisionId: string | null;
        sourceDigest: string;
      }>,
    [artifacts]
  );

  const pickArtifactId = (kind: "draft" | "preview" | "final"): string | null => {
    if (kind === "preview" && previewVideoPath) {
      const match = completedArtifacts.find((a) => a.outputPath === previewVideoPath);
      if (match) return match.id;
    }
    if (kind === "final") {
      return completedArtifacts.find((a) => a.quality === "final")?.id ?? null;
    }
    return completedArtifacts[0]?.id ?? null;
  };

  const ensureDraftArtifact = async (): Promise<string | null> => {
    const existing = pickArtifactId("draft");
    if (existing) return existing;
    setStatus(T("noArtifact"));
    const res = (await ipc.studioReviewInvokeTool("studio.request_draft_render", {
      project_id: projectId,
      quality: "draft",
    })) as { artifactId?: string };
    onRefreshPreview();
    await refreshAll();
    return res?.artifactId ?? pickArtifactId("draft");
  };

  const invokeInspect = async (artifact_id: string | null, mode: string) => {
    const r = (await ipc.studioReviewInvokeTool("studio.inspect_render", {
      project_id: projectId,
      artifact_id,
      mode,
      budget: budgetArg,
    })) as StudioQualityReport;
    setReport(r);
    setTab("findings");
    await refreshAll();
    setStatus(`${r.findings.length} finding(s) · artifact ${r.renderArtifactId.slice(0, 8)} · ${r.visualReviewStatus}`);
  };

  const reviewDraft = () =>
    withBusy("review", async () => {
      if (!projectId) return;
      const aid = await ensureDraftArtifact();
      await invokeInspect(aid, "review_only");
    });

  const reviewCurrentPreview = () =>
    withBusy("review", async () => {
      if (!projectId) return;
      const aid = pickArtifactId("preview") ?? (await ensureDraftArtifact());
      await invokeInspect(aid, "review_only");
    });

  const reviewFinal = () =>
    withBusy("review", async () => {
      if (!projectId) return;
      const aid = pickArtifactId("final");
      if (!aid) {
        setError(`No completed ${T("finalExport")} artifact. Render a Final export first.`);
        return;
      }
      await invokeInspect(aid, "review_only");
    });

  const reviewScene = () =>
    withBusy("scene", async () => {
      if (!projectId) return;
      const aid = await ensureDraftArtifact();
      if (!aid) return;
      const t = Math.max(0, Math.round(currentTime * 1_000_000));
      const res = (await ipc.studioReviewInvokeTool("studio.generate_contact_sheet", {
        project_id: projectId,
        artifact_id: aid,
        times_us: [Math.max(0, t - 250_000), Math.max(0, t), t + 250_000],
        budget: budgetArg,
      })) as { sheet?: StudioObservation; frames?: StudioObservation[] };
      const list: StudioObservation[] = [];
      if (res?.sheet) list.push(res.sheet);
      for (const f of res?.frames ?? []) list.push(f);
      setExtraObservations(list);
      setTab("observations");
      setStatus(`Scene contact sheet captured around ${currentTime.toFixed(2)}s at real rendered frames`);
    });

  const runMultimodal = () =>
    withBusy("agent-review", async () => {
      if (!projectId) return;
      if (!reviewerProfileId) {
        setError("Select a reviewer agent profile first");
        return;
      }
      const aid = pickArtifactId("preview") ?? pickArtifactId("draft");
      if (!draft.beginSubmission()) return;
      let r: Awaited<ReturnType<typeof ipc.studioReviewRunAgent>>;
      try {
        r = await ipc.studioReviewRunAgent({
        projectId,
        agentProfileId: reviewerProfileId,
        modelId: reviewerModelId || null,
        artifactId: aid,
        mode: "review_only",
        budget: budgetArg,
        prompt: prompt.trim() || null,
        focusTimestampUs: Math.round(currentTime * 1_000_000),
        allowTextOnly,
        attachments: draft.paths,
        attachmentNames: draft.originalNames,
      });
        draft.finishSubmission(r.visualReviewStatus !== "multimodal_failed", prompt, draft.paths);
      } catch (error) {
        draft.finishSubmission(false, prompt, draft.paths);
        throw error;
      }
      setReport(r);
      setTab("findings");
      await refreshAll();
      setStatus(`${r.visualReviewStatus} · ${r.findings.length} finding(s)`);
    });

  const createPlan = () =>
    withBusy("plan", async () => {
      if (!projectId) return;
      const p = await ipc.studioReviewCreatePlan({
        projectId,
        reportId: report?.reportId ?? null,
        instructions: prompt.trim() || null,
      });
      setPlan(p);
      setStatus(`${p.targetFindingIds.length} finding(s) targeted · ${p.expectedImpact || p.status}`);
    });

  const runSingleRefinement = (autoRender = true) =>
    withBusy("refine", async () => {
      if (!projectId) return;
      if (!codingProfileId) {
        setError("Select a coding agent profile for source refinement");
        return;
      }
      const rec = await ipc.studioReviewRunRefinement({
        projectId,
        planId: plan?.planId ?? null,
        instructions: prompt.trim() || null,
        codingProfileId,
        codingModelId: codingModelId || null,
        reviewerProfileId: reviewerProfileId || null,
        reviewerModelId: reviewerModelId || null,
        mode: "auto_fix_technical",
        autoRender,
        budget: budgetArg,
      });
      setActiveRefinement(rec);
      setPlan(null);
      await refreshAll();
      onRefreshPreview();
      if (rec.error) setError(rec.error);
      setStatus(`Refinement ${rec.status} · ${rec.changedFiles.length} file(s) changed${rec.verification ? ` · resolved ${rec.verification.resolvedKeys.length}/${rec.verification.targetedFindingKeys.length}` : ""}`);
    });

  const improveVideo = () =>
    withBusy("improve", async () => {
      if (!projectId) return;
      if (reviewerProfileId && modelCap?.imageInput) {
        const aid = pickArtifactId("preview") ?? pickArtifactId("draft");
        const r = await ipc.studioReviewRunAgent({
          projectId,
          agentProfileId: reviewerProfileId,
          modelId: reviewerModelId || null,
          artifactId: aid,
          mode: "suggest_fixes",
          budget: budgetArg,
          prompt: prompt.trim() || "Review actual rendered frames; identify visual problems with evidence and targeted source corrections.",
          focusTimestampUs: Math.round(currentTime * 1_000_000),
          allowTextOnly: false,
        });
        setReport(r);
        await refreshAll();
      }
      await runSingleRefinement(true);
    });

  const autoRefine = () =>
    withBusy("auto", async () => {
      if (!projectId) return;
      if (!codingProfileId) {
        setError("Select a coding agent profile for auto-refinement");
        return;
      }
      const res = await ipc.studioReviewRunAutoRefinement({
        projectId,
        instructions: prompt.trim() || null,
        codingProfileId,
        codingModelId: codingModelId || null,
        reviewerProfileId: reviewerProfileId || null,
        reviewerModelId: reviewerModelId || null,
        mode: "autonomous_refinement",
        budget: budgetArg,
      });
      setOutcome(res);
      if (res.refinements.length > 0) {
        setActiveRefinement(res.refinements[res.refinements.length - 1]);
      }
      await refreshAll();
      onRefreshPreview();
      setStatus(`${res.stoppedReason} · ${res.iterations} pass(es) · rev ${res.finalSourceRevisionId?.slice(0, 12) ?? "—"}`);
    });

  const stop = async () => {
    if (!projectId) return;
    await ipc.studioReviewCancel(projectId).catch(() => false);
    setStatus(T("cancelRequested"));
  };

  const selectedOrLatestRefinement = (): StudioRefinementRecord | null =>
    activeRefinement ?? refinements[0] ?? null;

  const openCompare = (rec: StudioRefinementRecord) =>
    withBusy("compare", async () => {
      if (!projectId) return;
      const baseId = rec.baseArtifactId;
      const resultId = rec.resultArtifactId;
      if (!baseId || !resultId) {
        setError(T("compareUnavailable"));
        return;
      }
      const t = Math.round(currentTime * 1_000_000);
      const before = (await ipc.studioReviewInvokeTool("studio.capture_frame", {
        project_id: projectId,
        artifact_id: baseId,
        time_us: t,
        budget: budgetArg,
      })) as StudioObservation;
      const after = (await ipc.studioReviewInvokeTool("studio.capture_frame", {
        project_id: projectId,
        artifact_id: resultId,
        time_us: t,
        budget: budgetArg,
      })) as StudioObservation;
      let diff: number | null = null;
      try {
        const cmp = (await ipc.studioReviewInvokeTool("studio.compare_renders", {
          project_id: projectId,
          from_artifact_id: baseId,
          to_artifact_id: resultId,
          time_us: t,
          budget: budgetArg,
        })) as { mean_absolute_pixel_diff?: number };
        diff = cmp.mean_absolute_pixel_diff ?? null;
      } catch {
        diff = null;
      }
      setCompare({ before, after, diff, mode: "side", split: 50 });
      setActiveRefinement(rec);
    });

  const openSourceDiff = (rec: StudioRefinementRecord) =>
    withBusy("diff", async () => {
      if (!projectId) return;
      const d = await ipc.studioReviewSourceDiff({ projectId, refinementId: rec.id });
      setDiffText(d.diff || "");
      setDiffFiles(d.changedFiles.map((c) => ({ path: c.path, change: c.change })));
      setShowDiff(true);
      setActiveRefinement(rec);
    });

  const revert = (rec: StudioRefinementRecord) =>
    withBusy("revert", async () => {
      if (!projectId) return;
      const r = await ipc.studioReviewRevert(projectId, rec.id);
      setActiveRefinement(r);
      await refreshAll();
      onRefreshPreview();
      setStatus(`Refinement reverted: ${rec.baseRevisionId.slice(0, 12)}`);
    });

  const accept = (rec: StudioRefinementRecord) =>
    withBusy("accept", async () => {
      if (!projectId) return;
      const r = await ipc.studioReviewAccept(projectId, rec.id);
      setActiveRefinement(r);
      await refreshAll();
      setStatus(`Accepted refinement ${rec.id.slice(0, 12)}`);
    });

  const observations: StudioObservation[] = useMemo(() => {
    const map = new Map<string, StudioObservation>();
    for (const o of report?.observations ?? []) map.set(o.id, o);
    for (const o of extraObservations) map.set(o.id, o);
    return Array.from(map.values());
  }, [extraObservations, report]);

  const findings = report?.findings ?? [];
  const filteredFindings = severityFilter === "all" ? findings : findings.filter((f) => f.severity === severityFilter);
  const counts = useMemo(() => {
    const c: Record<string, number> = { CRITICAL: 0, MAJOR: 0, MINOR: 0, SUGGESTION: 0 };
    for (const f of findings) c[f.severity] = (c[f.severity] ?? 0) + 1;
    return c;
  }, [findings]);

  const renderJobStatus = activeRenderJob?.status ?? "idle";
  const latestArtifact = completedArtifacts[0];

  return (
    <aside className={`studio-review-drawer ${collapsed ? "collapsed" : ""}`} aria-label={T("title")} data-testid="studio-review-panel">
      <div className="studio-review-header">
        <button className="icon-btn secondary" onClick={() => setCollapsed((v) => !v)} aria-expanded={!collapsed} aria-label={T("title")}>
          {collapsed ? <ChevronRight size={14} /> : <ChevronDown size={14} />}
        </button>
        <ScanSearch size={15} />
        <strong className="studio-review-title">{T("title")}</strong>
        {busy && <Loader2 size={14} className="studio-review-spin" aria-hidden="true" />}
        <span className="studio-review-chip">{engineId ?? "—"}</span>
        <button className="icon-btn secondary" onClick={onClose} aria-label={T("close")}>
          <X size={14} />
        </button>
      </div>
      {!collapsed && (
        <div className="studio-review-body">
          {busy && (
            <div className="studio-review-banner" role="status" aria-live="polite">
              <Loader2 size={13} className="studio-review-spin" />
              <span>{T("working")}</span>
              <button className="secondary" onClick={() => void stop()} style={{ padding: "2px 7px", fontSize: 11 }}>
                <Square size={11} /> {T("stop")}
              </button>
            </div>
          )}
          {error && (
            <div className="studio-review-banner error" role="alert">
              <AlertTriangle size={13} />
              <span>{error}</span>
            </div>
          )}
          {status && (
            <div className="studio-review-banner" role="status">
              <Check size={13} />
              <span>{status}</span>
            </div>
          )}
          <p className="studio-review-hint">{T("reviewOnlyHint")}</p>

          <div className="studio-review-grid">
            <label className="studio-review-field">
              <span>{T("reviewer")}</span>
              <select
                className="studio-review-input"
                value={reviewerProfileId}
                onChange={(e) => {
                  setReviewerProfileId(e.target.value);
                  setReviewerModelId("");
                }}
              >
                <option value="">{T("technicalOnly")}</option>
                {profiles.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name} ({p.adapterKind})
                  </option>
                ))}
              </select>
            </label>
            {reviewerProfileId && (
              <label className="studio-review-field">
                <span>{T("model")}</span>
                <select className="studio-review-input" value={reviewerModelId} onChange={(e) => setReviewerModelId(e.target.value)}>
                  <option value="">default</option>
                  {reviewerModels.map((m) => (
                    <option key={m.id} value={m.id}>
                      {m.name || m.id}
                    </option>
                  ))}
                </select>
              </label>
            )}
            <label className="studio-review-field">
              <span>{T("coding")}</span>
              <select
                className="studio-review-input"
                value={codingProfileId}
                onChange={(e) => {
                  setCodingProfileId(e.target.value);
                  setCodingModelId("");
                }}
              >
                <option value="">—</option>
                {profiles.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name} ({p.adapterKind})
                  </option>
                ))}
              </select>
            </label>
            {codingProfileId && (
              <label className="studio-review-field">
                <span>{T("model")}</span>
                <select className="studio-review-input" value={codingModelId} onChange={(e) => setCodingModelId(e.target.value)}>
                  <option value="">default</option>
                  {codingModels.map((m) => (
                    <option key={m.id} value={m.id}>
                      {m.name || m.id}
                    </option>
                  ))}
                </select>
              </label>
            )}
          </div>
          {reviewerProfileId && modelCap && (
            <div className={`studio-review-capability ${modelCap.imageInput ? "ok" : "warn"}`}>
              <Eye size={12} />
              <span>
                {modelCap.imageInput
                  ? `${T("imageInput")}: ${modelCap.imageDelivery} · ${modelCap.source} · ${modelCap.modelId || "default"}`
                  : `${T("noImageInput")} (${modelCap.imageDelivery}; model ${modelCap.modelImageSupport})`}
              </span>
              {!modelCap.imageInput && (
                <label className="studio-review-check">
                  <input type="checkbox" checked={allowTextOnly} onChange={(e) => setAllowTextOnly(e.target.checked)} />
                  {T("allowTextOnly")}
                </label>
              )}
            </div>
          )}
          <AttachmentComposer draft={draft} lang={language} enabled={!!projectId && !busy}>
          <textarea
            className="studio-review-prompt"
            rows={2}
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
            placeholder={T("promptPlaceholder")}
            aria-label={T("prompt")}
          />
            <button type="button" className="secondary" disabled={!projectId || !!busy}
              onClick={() => void pickChatAttachments(draft)}>
              {language === "vi" ? "Đính kèm cho AI Review" : "Attach to AI Review"}
            </button>
          </AttachmentComposer>

          <div className="studio-review-actions">
            <button className="secondary" disabled={!!busy || !projectId} onClick={() => void reviewDraft()}>
              <ScanSearch size={12} /> {T("reviewDraft")}
            </button>
            <button className="secondary" disabled={!!busy || !projectId} onClick={() => void reviewCurrentPreview()}>
              <Eye size={12} /> {T("reviewPreview")}
            </button>
            <button className="secondary" disabled={!!busy || !projectId} onClick={() => void reviewScene()}>
              <Camera size={12} /> {T("reviewScene")}
            </button>
            <button className="secondary" disabled={!!busy || !projectId} onClick={() => void reviewFinal()}>
              <Images size={12} /> {T("reviewFinal")}
            </button>
            <button className="secondary" disabled={!!busy || !projectId || draft.blocked || draft.busy} onClick={() => void runMultimodal()}>
              <Eye size={12} /> {T("multimodal")}
            </button>
            <button className="secondary" disabled={!!busy || !report} onClick={() => void createPlan()}>
              <FileCode2 size={12} /> {T("createPlan")}
            </button>
            <button className="primary" disabled={!!busy || !projectId} onClick={() => void improveVideo()}>
              <Sparkles size={12} /> {T("improve")}
            </button>
            <button className="primary" disabled={!!busy || !projectId} onClick={() => void autoRefine()}>
              <Wand2 size={12} /> {T("autoRefine")}
            </button>
            <button className="secondary" disabled={!!busy || !selectedOrLatestRefinement()} onClick={() => { const r = selectedOrLatestRefinement(); if (r) void openCompare(r); }}>
              <Images size={12} /> {T("compare")}
            </button>
            <button className="secondary" disabled={!!busy || !selectedOrLatestRefinement()} onClick={() => { const r = selectedOrLatestRefinement(); if (r) void openSourceDiff(r); }}>
              <FileCode2 size={12} /> {T("diff")}
            </button>
            <button className="secondary" disabled={!!busy || !selectedOrLatestRefinement()} onClick={() => { const r = selectedOrLatestRefinement(); if (r) void revert(r); }}>
              <Undo2 size={12} /> {T("undo")}
            </button>
            <button className="secondary" disabled={!!busy || !selectedOrLatestRefinement()} onClick={() => { const r = selectedOrLatestRefinement(); if (r) void accept(r); }}>
              <Check size={12} /> {T("accept")}
            </button>
            {plan && (
              <button className="primary" disabled={!!busy || !codingProfileId} onClick={() => void runSingleRefinement(true)}>
                <Wand2 size={12} /> {T("applyPlan")}
              </button>
            )}
          </div>

          <div className="studio-review-budget">
            <button className="secondary" style={{ padding: "2px 7px", fontSize: 11 }} onClick={() => setShowBudget((v) => !v)} aria-expanded={showBudget}>
              {showBudget ? <ChevronDown size={12} /> : <ChevronRight size={12} />} {T("budget")}
            </button>
            {showBudget && (
              <div className="studio-review-grid" style={{ marginTop: 6 }}>
                <label className="studio-review-field">
                  <span>{T("budgetIterations")}</span>
                  <input className="studio-review-input" type="number" min={1} max={5} value={budget.maxRefinementIterations} onChange={(e) => setBudget((b) => ({ ...b, maxRefinementIterations: Number(e.target.value) || 2 }))} />
                </label>
                <label className="studio-review-field">
                  <span>{T("budgetFrames")}</span>
                  <input className="studio-review-input" type="number" min={4} max={48} value={budget.maxObservedFrames} onChange={(e) => setBudget((b) => ({ ...b, maxObservedFrames: Number(e.target.value) || 16 }))} />
                </label>
                <label className="studio-review-field">
                  <span>{T("budgetEdge")}</span>
                  <input className="studio-review-input" type="number" min={160} max={1280} step={40} value={budget.maxReviewMaxEdge} onChange={(e) => setBudget((b) => ({ ...b, maxReviewMaxEdge: Number(e.target.value) || 480 }))} />
                </label>
              </div>
            )}
          </div>

          <div className="studio-review-meta">
            <span className="studio-review-chip">
              {T("renderStatus")}: {renderJobStatus}
            </span>
            <span className="studio-review-chip">
              {T("renderArtifact")}: {latestArtifact ? `${latestArtifact.id.slice(0, 8)} (${latestArtifact.quality})` : "—"}
            </span>
            {report && (
              <>
                <span className="studio-review-chip">
                  {T("revision")}: {report.sourceRevisionId.slice(0, 12)} · {report.visualReviewStatus}
                </span>
                <span className="studio-review-chip">
                  {T("resources")}: {report.resourceUsage.observedFrames} {T("frames")} · {report.resourceUsage.agentCalls} {T("agentCalls")} · {(report.resourceUsage.elapsedMs / 1000).toFixed(1)}s
                </span>
              </>
            )}
            {outcome && (
              <span className="studio-review-chip">
                {T("iterations")}: {outcome.iterations} · {T("stoppedReason")}: {outcome.stoppedReason}
              </span>
            )}
            {report && (
              <span className="studio-review-chip">
                {report.reviewerProfileId ? `reviewer ${report.reviewerProfileId}` : T("technicalOnly")}
                {report.reviewerModelId ? ` / ${report.reviewerModelId}` : ""}
              </span>
            )}
          </div>

          {report && (
            <div className="studio-review-summary">
              {typeof report.measurements.reviewerOutput === "object" &&
                report.measurements.reviewerOutput !== null &&
                typeof (report.measurements.reviewerOutput as Record<string, unknown>).visualDescription === "string" && (
                  <div className="studio-review-visual-desc">
                    <Eye size={12} />
                    <span>{String((report.measurements.reviewerOutput as Record<string, unknown>).visualDescription)}</span>
                  </div>
                )}
              <div className="studio-review-sev-counts">
                {SEV_ORDER.map((sev) => (
                  <button
                    key={sev}
                    className={`studio-review-sev ${SEV_CLASS[sev]} ${severityFilter === sev ? "active" : ""}`}
                    onClick={() => setSeverityFilter((f) => (f === sev ? "all" : sev))}
                    aria-pressed={severityFilter === sev}
                  >
                    {sev} {counts[sev] ?? 0}
                  </button>
                ))}
              </div>
              {report.observations[0] && (
                <div className="studio-review-thumb-row">
                  {report.observations
                    .filter((o) => ["frame", "contact_sheet"].includes(o.observationType))
                    .slice(0, 2)
                    .map((o) => (
                      <button key={o.id} className="studio-review-thumb" onClick={() => onSeek(o.timestampUs / 1_000_000)} title={fmtSec(o.timestampUs)}>
                        <StudioImage projectId={projectId ?? ""} path={o.artifactPath} alt={`${o.observationType} ${fmtSec(o.timestampUs)}`} cache={cache} />
                        <span>
                          {fmtSec(o.timestampUs)} · {o.stale ? T("sourceStale") : `rev ${o.sourceRevision.slice(0, 8)}`}
                        </span>
                      </button>
                    ))}
                </div>
              )}
            </div>
          )}

          {plan && (
            <div className="studio-review-card">
              <div className="studio-review-card-head">
                <strong>
                  {T("plan")} · {plan.targetFindingIds.length} finding(s) · {plan.status}
                </strong>
              </div>
              <pre className="studio-review-pre">{plan.correctiveInstructions}</pre>
              <div className="studio-review-actions">
                <button className="primary" disabled={!!busy || !codingProfileId} onClick={() => void runSingleRefinement(true)}>
                  <Wand2 size={12} /> {T("applyPlan")}
                </button>
                <button className="secondary" onClick={() => setPlan(null)}>
                  {T("close")}
                </button>
              </div>
            </div>
          )}

          {activeRefinement && (
            <div className="studio-review-card">
              <div className="studio-review-card-head">
                <strong>
                  {activeRefinement.baseRevisionId.slice(0, 8)} → {(activeRefinement.resultRevisionId ?? "—").slice(0, 8)} ·{" "}
                  <span className="studio-review-chip">{activeRefinement.status}</span>
                </strong>
                <div className="studio-review-actions">
                  {(activeRefinement.status === "verified" || activeRefinement.status === "partial") && (
                    <button className="primary" style={{ padding: "2px 7px", fontSize: 11 }} disabled={!!busy} onClick={() => void accept(activeRefinement)}>
                      <Check size={12} /> {T("accept")}
                    </button>
                  )}
                  {activeRefinement.status !== "reverted" && activeRefinement.status !== "accepted" && (
                    <button className="secondary" style={{ padding: "2px 7px", fontSize: 11 }} disabled={!!busy} onClick={() => void revert(activeRefinement)}>
                      <Undo2 size={12} /> {T("undo")}
                    </button>
                  )}
                  <button className="secondary" style={{ padding: "2px 7px", fontSize: 11 }} disabled={!!busy} onClick={() => void openCompare(activeRefinement)}>
                    <Images size={12} /> {T("compare")}
                  </button>
                  <button className="secondary" style={{ padding: "2px 7px", fontSize: 11 }} disabled={!!busy} onClick={() => void openSourceDiff(activeRefinement)}>
                    <FileCode2 size={12} /> {T("diff")}
                  </button>
                </div>
              </div>
              {activeRefinement.error && (
                <div className="studio-review-banner error" role="alert">
                  <AlertTriangle size={12} />
                  <span>{activeRefinement.error}</span>
                </div>
              )}
              {activeRefinement.validationAfter && (
                <div className="studio-review-meta">
                  <span className={`studio-review-chip ${activeRefinement.validationAfter.valid ? "ok" : "warn"}`}>
                    {T("validation")}: {String(activeRefinement.validationAfter.valid ? T("valid") : T("invalid"))}
                  </span>
                  <span className="studio-review-chip">
                    {T("changedFiles")}: {activeRefinement.changedFiles.length}
                  </span>
                </div>
              )}
              {activeRefinement.changedFiles.length > 0 && (
                <ul className="studio-review-file-list">
                  {activeRefinement.changedFiles.slice(0, 12).map((f, i) => (
                    <li key={i}>{f}</li>
                  ))}
                </ul>
              )}
              {activeRefinement.verification && (
                <div className="studio-review-verification">
                  <div className="studio-review-meta">
                    <span className={`studio-review-chip ${activeRefinement.verification.objectiveVerified ? "ok" : "warn"}`}>
                      {activeRefinement.verification.objectiveVerified
                        ? T("objectiveVerified")
                        : `${T("resolved")} ${activeRefinement.verification.resolvedKeys.length}/${activeRefinement.verification.targetedFindingKeys.length}`}
                    </span>
                    <span className={`studio-review-chip ${activeRefinement.verification.improvementDetected ? "ok" : "warn"}`}>
                      {activeRefinement.verification.improvementDetected ? T("improvement") : T("noImprovement")}
                    </span>
                    {activeRefinement.verification.newFindingIds.length > 0 && (
                      <span className="studio-review-chip warn">
                        {T("newFindings")}: {activeRefinement.verification.newFindingIds.length}
                      </span>
                    )}
                  </div>
                  <ul className="studio-review-checks">
                    {activeRefinement.verification.improvementChecks.map((c) => (
                      <li key={c.name} className={c.improved ? "ok" : "muted"}>
                        <strong>{c.name}</strong>: {String(c.before)} → {String(c.after)} {c.improved ? "✓" : ""}
                        <span className="muted"> — {c.note}</span>
                      </li>
                    ))}
                  </ul>
                  {activeRefinement.verification.notes.map((n, i) => (
                    <div key={i} className="studio-review-note">
                      {n}
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}

          <div className="studio-review-tabs" role="tablist">
            <button role="tab" aria-selected={tab === "findings"} className={tab === "findings" ? "active" : ""} onClick={() => setTab("findings")}>
              {T("findings")} ({findings.length})
            </button>
            <button role="tab" aria-selected={tab === "observations"} className={tab === "observations" ? "active" : ""} onClick={() => setTab("observations")}>
              {T("observations")} ({observations.length})
            </button>
            <button role="tab" aria-selected={tab === "history"} className={tab === "history" ? "active" : ""} onClick={() => setTab("history")}>
              <History size={12} /> {T("history")} ({refinements.length})
            </button>
          </div>

          {tab === "findings" && (
            <div className="studio-review-list" data-testid="studio-review-findings">
              {filteredFindings.length === 0 && <div className="studio-review-empty">{T("noFindings")}</div>}
              {filteredFindings.map((f) => {
                const open = expandedFinding === f.id;
                return (
                  <div key={f.id} className={`studio-review-finding ${SEV_CLASS[f.severity] ?? "minor"} ${open ? "open" : ""}`}>
                    <button
                      className="studio-review-finding-head"
                      aria-expanded={open}
                      onClick={() => {
                        setExpandedFinding(open ? null : f.id);
                        if (f.timestampUs !== null && f.timestampUs !== undefined) onSeek(f.timestampUs / 1_000_000);
                      }}
                      title="Seek to issue timestamp"
                    >
                      <span className={`studio-review-sev-badge ${SEV_CLASS[f.severity] ?? "minor"}`}>{f.severity}</span>
                      <span className="studio-review-finding-desc">{f.description}</span>
                      <span className="studio-review-finding-meta">
                        {f.category} · {fmtSec(f.timestampUs)}
                      </span>
                    </button>
                    {open && (
                      <div className="studio-review-finding-body">
                        <div className="studio-review-meta">
                          <span>{f.classification}</span>
                          <span>{f.source}</span>
                          <span>
                            {T("confidence")}: {f.confidence === null ? "— (not calibrated)" : f.confidence}
                          </span>
                          {f.affectedScene && <span>scene {f.affectedScene}</span>}
                        </div>
                        {f.evidence.length > 0 && (
                          <div>
                            <strong>{T("evidence")}:</strong>
                            <ul>
                              {f.evidence.map((e, i) => (
                                <li key={i}>{e}</li>
                              ))}
                            </ul>
                          </div>
                        )}
                        {f.suggestedCorrection && (
                          <div>
                            <strong>{T("suggestedCorrection")}:</strong> {f.suggestedCorrection}
                          </div>
                        )}
                        {f.sourceFiles.length > 0 && (
                          <div>
                            <strong>{T("sourceFiles")}:</strong> {f.sourceFiles.join(", ")}
                          </div>
                        )}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}

          {tab === "observations" && (
            <div className="studio-review-observations">
              {observations.length === 0 && <div className="studio-review-empty">{T("noObservations")}</div>}
              {observations.map((o) => (
                <button key={o.id} className="studio-review-observation" onClick={() => onSeek(o.timestampUs / 1_000_000)} title={fmtSec(o.timestampUs)}>
                  {["frame", "contact_sheet"].includes(o.observationType) ? (
                    <StudioImage projectId={projectId ?? ""} path={o.artifactPath} alt={`${o.observationType} ${fmtSec(o.timestampUs)}`} cache={cache} />
                  ) : (
                    <div className="studio-review-img-placeholder">{o.observationType}</div>
                  )}
                  <div className="studio-review-obs-meta">
                    <span>{o.observationType}</span>
                    <span>{fmtSec(o.timestampUs)}</span>
                    <span>artifact {o.renderArtifactId.slice(0, 8)}</span>
                    <span>rev {o.sourceRevision.slice(0, 8)}</span>
                    <span>{o.resolution}</span>
                    <span>{o.observationSource}</span>
                    {o.stale && <span className="studio-review-chip warn">{T("sourceStale")}</span>}
                  </div>
                </button>
              ))}
            </div>
          )}

          {tab === "history" && (
            <div className="studio-review-list">
              {refinements.length === 0 && <div className="studio-review-empty">{T("noHistory")}</div>}
              {refinements.map((rec) => (
                <div key={rec.id} className="studio-review-history">
                  <div className="studio-review-card-head">
                    <strong>
                      {rec.baseRevisionId.slice(0, 8)} → {(rec.resultRevisionId ?? "—").slice(0, 8)} · {rec.status}
                    </strong>
                    <span className="muted">{rec.createdAt}</span>
                  </div>
                  <div className="studio-review-meta">
                    <span>{rec.changedFiles.length} file(s)</span>
                    {rec.validationAfter && <span>validation {rec.validationAfter.valid ? T("valid") : T("invalid")}</span>}
                    {rec.verification && (
                      <span>
                        resolved {rec.verification.resolvedKeys.length}/{rec.verification.targetedFindingKeys.length}
                      </span>
                    )}
                  </div>
                  <div className="studio-review-actions">
                    <button className="secondary" style={{ padding: "2px 7px", fontSize: 11 }} onClick={() => void openCompare(rec)}>
                      <Images size={12} /> {T("compare")}
                    </button>
                    <button className="secondary" style={{ padding: "2px 7px", fontSize: 11 }} onClick={() => void openSourceDiff(rec)}>
                      <FileCode2 size={12} /> {T("diff")}
                    </button>
                    {(rec.status === "verified" || rec.status === "partial") && (
                      <button className="secondary" style={{ padding: "2px 7px", fontSize: 11 }} onClick={() => void accept(rec)}>
                        <Check size={12} /> {T("accept")}
                      </button>
                    )}
                    {rec.status !== "reverted" && rec.resultRevisionId && (
                      <button className="secondary" style={{ padding: "2px 7px", fontSize: 11 }} onClick={() => void revert(rec)}>
                        <Undo2 size={12} /> {T("undo")}
                      </button>
                    )}
                  </div>
                </div>
              ))}
            </div>
          )}

          {(report?.limitations.length ?? 0) > 0 && (
            <details className="studio-review-limitations">
              <summary>{T("budget")} / limitations ({report?.limitations.length})</summary>
              <ul>
                {report?.limitations.map((l, i) => (
                  <li key={i}>{l}</li>
                ))}
                {capsNotes.map((n, i) => (
                  <li key={`c-${i}`}>{n}</li>
                ))}
              </ul>
            </details>
          )}
        </div>
      )}

      {showDiff && (
        <div className="studio-review-modal-backdrop" role="dialog" aria-modal="true" aria-label={T("sourceDiff")} onClick={() => setShowDiff(false)}>
          <div className="studio-review-modal" onClick={(e) => e.stopPropagation()}>
            <div className="studio-review-card-head">
              <strong>{T("sourceDiff")}</strong>
              <button className="icon-btn secondary" onClick={() => setShowDiff(false)} aria-label={T("close")}>
                <X size={14} />
              </button>
            </div>
            {diffFiles.length > 0 && (
              <ul className="studio-review-file-list">
                {diffFiles.map((f) => (
                  <li key={f.path}>
                    {f.path} ({f.change})
                  </li>
                ))}
              </ul>
            )}
            <pre className="studio-review-diff">{diffText || "—"}</pre>
          </div>
        </div>
      )}

      {compare && (
        <div className="studio-review-modal-backdrop" role="dialog" aria-modal="true" aria-label={T("compare")} onClick={() => setCompare(null)}>
          <div className="studio-review-modal" onClick={(e) => e.stopPropagation()}>
            <div className="studio-review-card-head">
              <strong>
                {T("compare")} · {fmtSec(compare.before.timestampUs)}
              </strong>
              <div className="studio-review-tab-group">
                <button className={`secondary ${compare.mode === "side" ? "active" : ""}`} style={{ padding: "2px 7px", fontSize: 11 }} onClick={() => setCompare((c) => (c ? { ...c, mode: "side" } : c))}>
                  Side-by-side
                </button>
                <button className={`secondary ${compare.mode === "split" ? "active" : ""}`} style={{ padding: "2px 7px", fontSize: 11 }} onClick={() => setCompare((c) => (c ? { ...c, mode: "split" } : c))}>
                  Split view
                </button>
                <button className="icon-btn secondary" onClick={() => setCompare(null)} aria-label={T("close")}>
                  <X size={14} />
                </button>
              </div>
            </div>
            {compare.mode === "side" ? (
              <div className="studio-review-compare-side">
                <figure>
                  <StudioImage projectId={projectId ?? ""} path={compare.before.artifactPath} alt="before" cache={cache} />
                  <figcaption>Before · artifact {compare.before.renderArtifactId.slice(0, 8)} · {fmtSec(compare.before.timestampUs)}</figcaption>
                </figure>
                <figure>
                  <StudioImage projectId={projectId ?? ""} path={compare.after.artifactPath} alt="after" cache={cache} />
                  <figcaption>After · artifact {compare.after.renderArtifactId.slice(0, 8)} · {fmtSec(compare.after.timestampUs)}</figcaption>
                </figure>
              </div>
            ) : (
              <div className="studio-review-compare-wrap">
                <div className="studio-review-compare-split">
                  <StudioImage projectId={projectId ?? ""} path={compare.after.artifactPath} alt="after" cache={cache} />
                  <div className="studio-review-compare-before" style={{ clipPath: `inset(0 ${100 - compare.split}% 0 0)` }}>
                    <StudioImage projectId={projectId ?? ""} path={compare.before.artifactPath} alt="before" cache={cache} />
                  </div>
                  <div className="studio-review-compare-line" style={{ left: `${compare.split}%` }} />
                </div>
                <input type="range" min={0} max={100} value={compare.split} onChange={(e) => setCompare((c) => (c ? { ...c, split: Number(e.target.value) } : c))} aria-label="Split position" />
              </div>
            )}
            {compare.diff !== null && (
              <div className="studio-review-meta">
                <span className="studio-review-chip">mean absolute pixel diff: {compare.diff.toFixed(2)}/255</span>
              </div>
            )}
          </div>
        </div>
      )}
    </aside>
  );
};
