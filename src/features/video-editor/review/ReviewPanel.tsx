import { AttachmentComposer, pickChatAttachments } from "../../../components/attachments/AttachmentComposer";
import { useAttachmentDraft } from "../../../components/attachments/attachmentState";
import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Camera,
  Check,
  ChevronDown,
  ChevronRight,
  Eye,
  History,
  Images,
  Loader2,
  RefreshCw,
  RotateCcw,
  ScanSearch,
  Sparkles,
  Square,
  Wand2,
  X,
} from "lucide-react";
import { nleIpc } from "../hooks/useNleIpc";
import type { ReviewBudgetInput } from "../hooks/useNleIpc";
import { nleT, type NleLang } from "../i18n/nleTranslations";
import type {
  ModelModalityCapability,
  NleProject,
  QualityReport,
  RefinementPlan,
  RefinementRecord,
  ReportSummary,
  ReviewCapabilities,
  ReviewFinding,
  ReviewMode,
  ReviewObservation,
  ReviewSeverity,
  VerificationSummary,
} from "../types";

interface ReviewPanelProps {
  lang: NleLang;
  project: NleProject;
  playheadUs: number;
  selectedClipIds: Set<string>;
  onSeek: (timeUs: number) => void;
  onProjectMutated: (fresh: NleProject) => void;
  onClose: () => void;
}

const DEFAULT_BUDGET: ReviewBudgetInput = {
  maxIterations: 2,
  maxAgentRequests: 2,
  maxSampledFrames: 12,
  maxPreviewMaxEdge: 480,
  maxRuntimeMs: 120_000,
  maxTempDiskMb: 256,
  maxTokens: null,
};

const SEVERITY_ORDER: ReviewSeverity[] = ["CRITICAL", "MAJOR", "MINOR", "SUGGESTION"];
const SEVERITY_CLASS: Record<string, string> = {
  CRITICAL: "critical",
  MAJOR: "major",
  MINOR: "minor",
  SUGGESTION: "suggestion",
};

function fmtSecs(us: number | null | undefined): string {
  if (us === null || us === undefined) return "—";
  return `${(us / 1_000_000).toFixed(2)}s`;
}

function shortHash(value: string | null | undefined): string {
  if (!value) return "—";
  return value.length > 10 ? `${value.slice(0, 10)}…` : value;
}

const ReviewImage: React.FC<{
  projectId: string;
  path: string;
  alt: string;
  cache: React.MutableRefObject<Map<string, string>>;
  onLoaded?: () => void;
}> = ({ projectId, path, alt, cache, onLoaded }) => {
  const [src, setSrc] = useState<string | undefined>(() => cache.current.get(path));
  useEffect(() => {
    let active = true;
    if (cache.current.has(path)) {
      setSrc(cache.current.get(path));
      return;
    }
    void nleIpc
      .reviewArtifactDataUrl(projectId, path)
      .then((url) => {
        cache.current.set(path, url);
        if (active) {
          setSrc(url);
          onLoaded?.();
        }
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [cache, onLoaded, path, projectId]);
  if (!src) {
    return <div className="nle-review-img-placeholder" aria-hidden="true" />;
  }
  return <img className="nle-review-img" src={src} alt={alt} draggable={false} />;
};

export const ReviewPanel: React.FC<ReviewPanelProps> = ({
  lang,
  project,
  playheadUs,
  selectedClipIds,
  onSeek,
  onProjectMutated,
  onClose,
}) => {
  const [mode, setMode] = useState<ReviewMode>("review_only");
  const [budget, setBudget] = useState<ReviewBudgetInput>(DEFAULT_BUDGET);
  const [showBudget, setShowBudget] = useState(false);
  const [profiles, setProfiles] = useState<Array<{ id: string; name: string; adapterKind: string; defaultModel: string | null }>>([]);
  const [profileId, setProfileId] = useState<string>("");
  const [models, setModels] = useState<Array<{ id: string; name: string }>>([]);
  const [modelId, setModelId] = useState<string>("");
  const [modelCap, setModelCap] = useState<ModelModalityCapability | null>(null);
  const [caps, setCaps] = useState<ReviewCapabilities | null>(null);
  const [allowTextOnly, setAllowTextOnly] = useState(false);
  const [focusSecs, setFocusSecs] = useState<string>("");
  const draft = useAttachmentDraft({ projectId: project.id, projectKind: "editor", surface: "nle-review" });
  const { prompt, setPrompt } = draft;
  const [report, setReport] = useState<QualityReport | null>(null);
  const [reports, setReports] = useState<ReportSummary[]>([]);
  const [history, setHistory] = useState<RefinementRecord[]>([]);
  const [plan, setPlan] = useState<RefinementPlan | null>(null);
  const [activeRefinement, setActiveRefinement] = useState<RefinementRecord | null>(null);
  const [extraObservations, setExtraObservations] = useState<ReviewObservation[]>([]);
  const [timelineFindings, setTimelineFindings] = useState<ReviewFinding[] | null>(null);
  const [severityFilter, setSeverityFilter] = useState<string>("all");
  const [tab, setTab] = useState<"findings" | "observations" | "history">("findings");
  const [busy, setBusy] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [expandedFinding, setExpandedFinding] = useState<string | null>(null);
  const [compareState, setCompareState] = useState<{
    before: ReviewObservation | null;
    after: ReviewObservation | null;
    pixelDiff: number | null;
    beforeRevision: number | null;
    afterRevision: number | null;
    stale: boolean;
    mode: "side" | "split";
    split: number;
  } | null>(null);
  const [collapsed, setCollapsed] = useState(false);
  const imageCache = useRef<Map<string, string>>(new Map());
  const cancelRequested = useRef(false);

  const refreshLists = useCallback(async () => {
    const [reps, hist] = await Promise.all([
      nleIpc.reviewListReports(project.id).catch(() => []),
      nleIpc.reviewListHistory(project.id).catch(() => []),
    ]);
    setReports(reps);
    setHistory(hist);
  }, [project.id]);

  const refreshCaps = useCallback(async () => {
    const res = await nleIpc
      .reviewCapabilities(profileId || null, modelId || null)
      .catch(() => null);
    if (res) {
      setCaps(res.review);
      setModelCap(res.model);
    }
  }, [modelId, profileId]);

  useEffect(() => {
    void nleIpc.listHostAgentProfiles().then(setProfiles).catch(() => {});
    void refreshLists();
    void nleIpc
      .reviewGetReport(project.id)
      .then((r) => {
        setReport(r);
      })
      .catch(() => {});
  }, [project.id, refreshLists]);

  useEffect(() => {
    if (project.revision && report && report.timelineRevision !== project.revision) {
      // Report stays visible with its revision; UI labels staleness explicitly.
    }
  }, [project.revision, report]);

  useEffect(() => {
    if (!profileId) {
      setModels([]);
      setModelId("");
      void refreshCaps();
      return;
    }
    void nleIpc
      .discoverHostAgentModels(profileId)
      .then((res) => {
        const list = res.models ?? [];
        setModels(list);
        setModelId((prev) => prev || list[0]?.id || "");
      })
      .catch(() => setModels([]));
  }, [profileId, refreshCaps]);

  useEffect(() => {
    void refreshCaps();
  }, [refreshCaps]);

  const budgetPayload = useMemo<Partial<ReviewBudgetInput>>(
    () => ({
      maxIterations: budget.maxIterations,
      maxAgentRequests: budget.maxAgentRequests,
      maxSampledFrames: budget.maxSampledFrames,
      maxPreviewMaxEdge: budget.maxPreviewMaxEdge,
      maxRuntimeMs: Math.round(budget.maxRuntimeMs),
      maxTempDiskMb: budget.maxTempDiskMb,
      maxTokens: null,
    }),
    [budget]
  );

  const applyReport = useCallback(
    (r: QualityReport) => {
      setReport(r);
      setPlan(null);
      setTimelineFindings(null);
      void refreshLists();
    },
    [refreshLists]
  );

  const withBusy = async (label: string, fn: () => Promise<void>) => {
    if (busy) return;
    setBusy(label);
    setError(null);
    setStatus(null);
    cancelRequested.current = false;
    try {
      await fn();
    } catch (e) {
      const msg = typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
      setError(msg);
    } finally {
      setBusy(null);
    }
  };

  const focusTimestampUs = (): number | null => {
    if (focusSecs.trim() !== "") {
      const v = Number(focusSecs);
      if (Number.isFinite(v) && v >= 0) return Math.round(v * 1_000_000);
    }
    return null;
  };

  const runTechnical = (reviewMode: ReviewMode = mode) =>
    withBusy("technical", async () => {
      const r = await nleIpc.reviewRunTechnical(project.id, reviewMode, budgetPayload);
      applyReport(r);
      setStatus(`${r.findings.length} finding(s) · rev ${r.timelineRevision}`);
    });

  const runAgentReview = (reviewMode: ReviewMode = mode) =>
    withBusy("agent", async () => {
      if (!profileId) {
        setError(nleT(lang, "reviewLocalPlannerNote"));
        return;
      }
      if (!draft.beginSubmission()) return;
      let r: Awaited<ReturnType<typeof nleIpc.reviewRunAgent>>;
      try {
        r = await nleIpc.reviewRunAgent({
        projectId: project.id,
        agentProfileId: profileId,
        modelId: modelId || null,
        mode: reviewMode,
        budget: budgetPayload,
        prompt: prompt.trim() || null,
        focusTimestampUs: focusTimestampUs(),
        allowTextOnly,
        attachments: draft.paths,
        attachmentNames: draft.originalNames,
      });
        draft.finishSubmission(r.visualReviewStatus !== "multimodal_failed", prompt, draft.paths);
      } catch (error) {
        draft.finishSubmission(false, prompt, draft.paths);
        throw error;
      }
      applyReport(r);
      setStatus(
        `${r.visualReviewStatus} · ${r.findings.length} finding(s) · rev ${r.timelineRevision}`
      );
    });

  const createPlan = (reportId?: string | null) =>
    withBusy("plan", async () => {
      const p = await nleIpc.reviewCreatePlan(project.id, reportId ?? report?.reportId ?? null, null);
      setPlan(p);
      setStatus(
        p.validation.valid
          ? `${p.transaction.operations.length} operation(s) validated · ${p.expectedImpact}`
          : p.validation.errors.join("; ")
      );
    });

  const applyAndVerify = (targetPlan: RefinementPlan, confirmed = false) =>
    withBusy("apply", async () => {
      const applied = await nleIpc.reviewApplyPlan(
        project.id,
        targetPlan.planId,
        mode,
        confirmed,
        true
      );
      setActiveRefinement(applied);
      const fresh = await nleIpc.openProject(project.id).catch(() => null);
      if (fresh) onProjectMutated(fresh);
      setStatus(`Applied → rev ${applied.resultRevision ?? "?"}. Verifying rendered result...`);
      const budgetArg = budgetPayload as Partial<ReviewBudgetInput>;
      const verified = await nleIpc.reviewVerifyRefinement(project.id, applied.id, budgetArg);
      setActiveRefinement(verified);
      setPlan(null);
      await refreshLists();
      const after = await nleIpc.reviewGetReport(project.id, verified.afterReportId).catch(() => null);
      if (after) setReport(after);
      const v = verified.verification;
      setStatus(
        v
          ? `${verified.status} · resolved ${v.resolvedKeys.length}/${v.targetedFindingKeys.length} · ${
              v.improvementDetected ? nleT(lang, "reviewImprovementDetected") : nleT(lang, "reviewNoImprovement")
            }`
          : verified.status
      );
    });

  const runController = (controllerMode: ReviewMode) =>
    withBusy("controller", async () => {
      const outcome = await nleIpc.reviewRunController(
        project.id,
        controllerMode,
        controllerMode === "manual_approval" ? false : false,
        budgetPayload
      );
      const fresh = await nleIpc.openProject(project.id).catch(() => null);
      if (fresh) onProjectMutated(fresh);
      if (outcome.refinements.length > 0) {
        setActiveRefinement(outcome.refinements[outcome.refinements.length - 1]);
      }
      await refreshLists();
      if (outcome.finalReportId) {
        const latest = await nleIpc.reviewGetReport(project.id, outcome.finalReportId).catch(() => null);
        if (latest) setReport(latest);
      }
      if (outcome.stoppedReason.startsWith("plan_ready:") || outcome.stoppedReason.startsWith("awaiting_manual_approval:")) {
        const p = await nleIpc.reviewCreatePlan(project.id, outcome.finalReportId, null).catch(() => null);
        if (p) setPlan(p);
      }
      setStatus(
        `${outcome.stoppedReason} · ${outcome.iterations} pass(es) · rev ${outcome.finalRevision}${
          outcome.cancelled ? ` · ${nleT(lang, "reviewStopped")}` : ""
        }`
      );
    });

  const improveVisualQuality = () =>
    withBusy("improve", async () => {
      if (profileId && modelCap?.imageInput) {
        // Dual-agent flow: reviewer inspects real frames, then objective findings become a validated plan.
        const r = await nleIpc.reviewRunAgent({
          projectId: project.id,
          agentProfileId: profileId,
          modelId: modelId || null,
          mode: "suggest_fixes",
          budget: budgetPayload,
          prompt:
            prompt.trim() ||
            "Review the actual rendered frames for typography, composition, color, motion and clarity problems. Provide specific evidence and minimal corrective operations.",
          focusTimestampUs: focusTimestampUs(),
          allowTextOnly: false,
        });
        applyReport(r);
        const p = await nleIpc.reviewCreatePlan(project.id, r.reportId, null);
        setPlan(p);
        if (!p.validation.valid) {
          setStatus(p.validation.errors.join("; "));
          return;
        }
        if (mode === "review_only" || mode === "suggest_fixes") {
          setStatus(`Plan ready (${p.transaction.operations.length} ops). Review and apply when ready.`);
          return;
        }
        await applyAndVerify(p, mode !== "manual_approval");
      } else {
        await runController("auto_fix_technical");
      }
    });

  const stopReview = async () => {
    cancelRequested.current = true;
    await nleIpc.reviewCancel(project.id).catch(() => false);
    setStatus(nleT(lang, "reviewCancelRequested"));
  };

  const revertActive = () =>
    withBusy("revert", async () => {
      if (!activeRefinement) return;
      const rec = await nleIpc.reviewRevertRefinement(project.id, activeRefinement.id);
      setActiveRefinement(rec);
      const fresh = await nleIpc.openProject(project.id).catch(() => null);
      if (fresh) onProjectMutated(fresh);
      await refreshLists();
      setStatus(`Reverted → rev ${rec.revertedRevision ?? "?"}`);
    });

  const acceptActive = () =>
    withBusy("accept", async () => {
      if (!activeRefinement) return;
      const rec = await nleIpc.reviewAcceptRevision(project.id, activeRefinement.id);
      setActiveRefinement(rec);
      await refreshLists();
      setStatus(`Accepted revision ${rec.resultRevision ?? "?"}`);
    });

  const openComparison = (record: RefinementRecord) =>
    withBusy("compare", async () => {
      const cmp = await nleIpc.reviewCompareRevisions({
        projectId: project.id,
        refinementId: record.id,
      });
      setCompareState({
        before: cmp.beforeObservation,
        after: cmp.afterObservation,
        pixelDiff: cmp.frameComparison?.meanAbsolutePixelDiff ?? null,
        beforeRevision: cmp.beforeRevision,
        afterRevision: cmp.afterRevision,
        stale: cmp.stale,
        mode: "side",
        split: 50,
      });
      setActiveRefinement(record);
    });

  const reviewSelection = () =>
    withBusy("selection", async () => {
      const clipId = Array.from(selectedClipIds)[0];
      const clip = clipId
        ? project.timeline.tracks.flatMap((t) => t.clips).find((c) => c.id === clipId)
        : undefined;
      const start = clip?.startUs ?? 0;
      const dur = clip?.durationUs ?? project.durationUs;
      const times = [start, start + Math.floor(dur / 2), Math.max(start, start + dur - 40_000)];
      const obs: ReviewObservation[] = [];
      for (const t of times) {
        const o = (await nleIpc.reviewInvokeTool("review.capture_frame", {
          project_id: project.id,
          time_us: Math.min(t, Math.max(0, project.durationUs - 1)),
          budget: budgetPayload,
        })) as ReviewObservation;
        if (o && o.id) obs.push(o);
      }
      setExtraObservations(obs);
      setTab("observations");
      setStatus(`${obs.length} real frame(s) captured from selection at rev ${project.revision}`);
    });

  const reviewScene = () =>
    withBusy("scene", async () => {
      const t = playheadUs;
      const clip = project.timeline.tracks
        .flatMap((tr) => tr.clips)
        .find((c) => t >= c.startUs && t < c.startUs + c.durationUs);
      const start = clip?.startUs ?? Math.max(0, t - 500_000);
      const end = clip ? Math.min(project.durationUs - 1, clip.startUs + clip.durationUs - 1) : Math.min(project.durationUs - 1, t + 500_000);
      const mid = Math.floor((start + end) / 2);
      const timesUs = Array.from(new Set([start, mid, end, Math.max(0, t)])).filter((x) => x >= 0 && x < Math.max(1, project.durationUs));
      const sheet = (await nleIpc.reviewInvokeTool("review.generate_contact_sheet", {
        project_id: project.id,
        times_us: timesUs,
        budget: budgetPayload,
      })) as { sheet?: ReviewObservation; frames?: ReviewObservation[] } | ReviewObservation;
      const obsList: ReviewObservation[] = [];
      if (sheet && typeof sheet === "object" && "sheet" in sheet && sheet.sheet) {
        obsList.push(sheet.sheet, ...(sheet.frames ?? []));
      } else if (sheet && typeof sheet === "object" && "id" in sheet) {
        obsList.push(sheet as ReviewObservation);
      }
      setExtraObservations(obsList);
      setTab("observations");
      setStatus(`Scene contact sheet rendered at rev ${project.revision}`);
    });

  const analyzeTimeline = () =>
    withBusy("timeline", async () => {
      const res = (await nleIpc.reviewInvokeTool("review.inspect_timeline", {
        project_id: project.id,
      })) as { findings?: ReviewFinding[] };
      setTimelineFindings(res.findings ?? []);
      setTab("findings");
      setStatus(`${res.findings?.length ?? 0} timeline finding(s) at rev ${project.revision}`);
    });

  const observations: ReviewObservation[] = useMemo(() => {
    const map = new Map<string, ReviewObservation>();
    for (const o of report?.observations ?? []) map.set(o.id, o);
    for (const o of extraObservations) map.set(o.id, o);
    return Array.from(map.values());
  }, [extraObservations, report]);

  const findings: ReviewFinding[] = useMemo(() => {
    if (timelineFindings) return timelineFindings;
    return report?.findings ?? [];
  }, [report, timelineFindings]);

  const filteredFindings = useMemo(
    () => (severityFilter === "all" ? findings : findings.filter((f) => f.severity === severityFilter)),
    [findings, severityFilter]
  );

  const counts = useMemo(() => {
    const c: Record<string, number> = { CRITICAL: 0, MAJOR: 0, MINOR: 0, SUGGESTION: 0 };
    for (const f of findings) c[f.severity] = (c[f.severity] ?? 0) + 1;
    return c;
  }, [findings]);

  const goCompare = async () => {
    if (activeRefinement) {
      await openComparison(activeRefinement);
      return;
    }
    if (history.length > 0) {
      await openComparison(history[0]);
    }
  };

  const imgCache = imageCache;

  return (
    <aside
      className={`nle-review-drawer ${collapsed ? "collapsed" : ""}`}
      aria-label={nleT(lang, "reviewTitle")}
      data-testid="nle-review-panel"
    >
      <div className="nle-review-header">
        <button
          className="nle-icon-btn"
          onClick={() => setCollapsed((v) => !v)}
          aria-expanded={!collapsed}
          aria-label={collapsed ? nleT(lang, "reviewTitle") : nleT(lang, "reviewCollapse")}
          title={collapsed ? nleT(lang, "reviewTitle") : nleT(lang, "reviewCollapse")}
        >
          {collapsed ? <ChevronRight size={14} /> : <ChevronDown size={14} />}
        </button>
        <ScanSearch size={15} />
        <strong className="nle-review-title">{nleT(lang, "reviewTitle")}</strong>
        {busy && <Loader2 size={14} className="nle-spin" aria-hidden="true" />}
        <span className="nle-chip">rev {report?.timelineRevision ?? project.revision}</span>
        <button
          className="nle-icon-btn"
          onClick={onClose}
          aria-label={nleT(lang, "close")}
          title={nleT(lang, "close")}
        >
          <X size={14} />
        </button>
      </div>
      {!collapsed && (
        <div className="nle-review-body">
          {busy && (
            <div className="nle-review-progress" role="status" aria-live="polite">
              <Loader2 size={13} className="nle-spin" />
              <span>{nleT(lang, "reviewWorking")}</span>
              <button className="nle-btn-secondary" onClick={() => void stopReview()}>
                <Square size={11} /> {nleT(lang, "reviewStop")}
              </button>
            </div>
          )}
          {error && (
            <div className="nle-review-alert error" role="alert">
              <AlertTriangle size={13} />
              <div>
                <div>{error.includes("VISUAL_REVIEW_UNAVAILABLE") ? nleT(lang, "reviewVisualUnavailable") : error}</div>
              </div>
            </div>
          )}
          {status && (
            <div className="nle-review-alert" role="status">
              <Check size={13} /> <div>{status}</div>
            </div>
          )}

          <div className="nle-review-controls">
            <label className="nle-review-field">
              <span>{nleT(lang, "reviewMode")}</span>
              <select
                className="nle-select-compact"
                value={mode}
                onChange={(e) => setMode(e.target.value as ReviewMode)}
                aria-label={nleT(lang, "reviewMode")}
              >
                <option value="review_only">{nleT(lang, "reviewReviewOnly")}</option>
                <option value="suggest_fixes">{nleT(lang, "reviewSuggest")}</option>
                <option value="auto_fix_technical">{nleT(lang, "reviewAutoFix")}</option>
                <option value="autonomous_refinement">{nleT(lang, "reviewAutonomous")}</option>
                <option value="manual_approval">{nleT(lang, "reviewManual")}</option>
              </select>
            </label>
            <label className="nle-review-field">
              <span>{nleT(lang, "reviewReviewer")}</span>
              <select
                className="nle-select-compact"
                value={profileId}
                onChange={(e) => setProfileId(e.target.value)}
                aria-label={nleT(lang, "reviewReviewer")}
              >
                <option value="">{nleT(lang, "reviewLocalTechnical")}</option>
                {profiles.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name} ({p.adapterKind})
                  </option>
                ))}
              </select>
            </label>
            {profileId && (
              <label className="nle-review-field">
                <span>{nleT(lang, "reviewModel")}</span>
                <select
                  className="nle-select-compact"
                  value={modelId}
                  onChange={(e) => setModelId(e.target.value)}
                  aria-label={nleT(lang, "reviewModel")}
                >
                  <option value="">default</option>
                  {models.map((m) => (
                    <option key={m.id} value={m.id}>
                      {m.name || m.id}
                    </option>
                  ))}
                </select>
              </label>
            )}
            <label className="nle-review-field">
              <span>{nleT(lang, "reviewFocusTime")}</span>
              <input
                className="nle-input-compact"
                type="number"
                min={0}
                step={0.1}
                value={focusSecs}
                onChange={(e) => setFocusSecs(e.target.value)}
                placeholder={(playheadUs / 1_000_000).toFixed(1)}
              />
            </label>
          </div>

          {profileId && modelCap && (
            <div className={`nle-review-capability ${modelCap.imageInput ? "ok" : "warn"}`}>
              <Eye size={12} />
              <span>
                {modelCap.imageInput
                  ? `Image input: ${modelCap.imageDelivery} · ${modelCap.source} · ${modelCap.modelId || "default"}`
                  : `${nleT(lang, "reviewVisualUnavailable")} (${modelCap.imageDelivery})`}
              </span>
              {!modelCap.imageInput && (
                <label className="nle-review-check">
                  <input
                    type="checkbox"
                    checked={allowTextOnly}
                    onChange={(e) => setAllowTextOnly(e.target.checked)}
                  />
                  {nleT(lang, "reviewAllowTextOnly")}
                </label>
              )}
            </div>
          )}
          {profileId && (
            <AttachmentComposer draft={draft} lang={lang} enabled={!busy}>
            <textarea
              className="nle-review-prompt"
              value={prompt}
              onChange={(e) => setPrompt(e.target.value)}
              placeholder="e.g. Review readability, composition and visual quality without changing the style"
              rows={2}
              aria-label={nleT(lang, "reviewAgentReview")}
            />
              <button type="button" className="nle-btn-secondary" disabled={!!busy}
                onClick={() => void pickChatAttachments(draft)}>
                {lang === "vi" ? "Đính kèm cho AI Review" : "Attach to AI Review"}
              </button>
            </AttachmentComposer>
          )}

          <div className="nle-review-actions">
            <button
              className="nle-btn-secondary"
              disabled={!!busy}
              onClick={() => void runTechnical("review_only")}
            >
              <ScanSearch size={12} /> {nleT(lang, "reviewReviewVideo")}
            </button>
            <button
              className="nle-btn-secondary"
              disabled={!!busy}
              onClick={() => void analyzeTimeline()}
            >
              <AlertTriangle size={12} /> {nleT(lang, "reviewAnalyzeTimeline")}
            </button>
            <button className="nle-btn-secondary" disabled={!!busy} onClick={() => void reviewSelection()}>
              <Camera size={12} /> {nleT(lang, "reviewReviewSelection")}
            </button>
            <button className="nle-btn-secondary" disabled={!!busy} onClick={() => void reviewScene()}>
              <Images size={12} /> {nleT(lang, "reviewReviewScene")}
            </button>
            <button
              className="nle-btn-secondary"
              disabled={!!busy || draft.blocked || draft.busy}
              onClick={() => void runAgentReview("review_only")}
              title={profileId ? nleT(lang, "reviewAgentReview") : nleT(lang, "reviewLocalPlannerNote")}
            >
              <Eye size={12} /> {nleT(lang, "reviewAgentReview")}
            </button>
            <button
              className="nle-btn-primary"
              disabled={!!busy}
              onClick={() => void runController("auto_fix_technical")}
            >
              <Wand2 size={12} /> {nleT(lang, "reviewAutoFixBtn")}
            </button>
            <button className="nle-btn-primary" disabled={!!busy} onClick={() => void improveVisualQuality()}>
              <Sparkles size={12} /> {nleT(lang, "reviewImprove")}
            </button>
            <button
              className="nle-btn-secondary"
              disabled={!!busy}
              onClick={() => void runController(mode === "autonomous_refinement" ? "autonomous_refinement" : "suggest_fixes")}
            >
              <RefreshCw size={12} /> {nleT(lang, "reviewRefineAgain")}
            </button>
            <button
              className="nle-btn-secondary"
              disabled={!!busy || !report}
              onClick={() => void createPlan()}
            >
              <Wand2 size={12} /> {nleT(lang, "reviewCreatePlan")}
            </button>
            <button className="nle-btn-secondary" disabled={!!busy || history.length === 0} onClick={() => void goCompare()}>
              <Images size={12} /> {nleT(lang, "reviewBeforeAfter")}
            </button>
          </div>

          <div className="nle-review-budget">
            <button
              className="nle-btn-ghost"
              onClick={() => setShowBudget((v) => !v)}
              aria-expanded={showBudget}
            >
              {showBudget ? <ChevronDown size={12} /> : <ChevronRight size={12} />} {nleT(lang, "reviewBudget")}
            </button>
            {showBudget && (
              <div className="nle-review-budget-grid">
                <label>
                  {nleT(lang, "reviewMaxIterations")}
                  <input
                    type="number"
                    min={1}
                    max={6}
                    value={budget.maxIterations}
                    onChange={(e) => setBudget((b) => ({ ...b, maxIterations: Number(e.target.value) || 1 }))}
                  />
                </label>
                <label>
                  {nleT(lang, "reviewMaxFrames")}
                  <input
                    type="number"
                    min={4}
                    max={64}
                    value={budget.maxSampledFrames}
                    onChange={(e) => setBudget((b) => ({ ...b, maxSampledFrames: Number(e.target.value) || 12 }))}
                  />
                </label>
                <label>
                  {nleT(lang, "reviewMaxEdge")}
                  <input
                    type="number"
                    min={160}
                    max={1280}
                    step={40}
                    value={budget.maxPreviewMaxEdge}
                    onChange={(e) => setBudget((b) => ({ ...b, maxPreviewMaxEdge: Number(e.target.value) || 480 }))}
                  />
                </label>
                <label>
                  {nleT(lang, "reviewMaxRuntime")}
                  <input
                    type="number"
                    min={5}
                    max={3600}
                    value={Math.round(budget.maxRuntimeMs / 1000)}
                    onChange={(e) =>
                      setBudget((b) => ({ ...b, maxRuntimeMs: (Number(e.target.value) || 120) * 1000 }))
                    }
                  />
                </label>
              </div>
            )}
          </div>

          {report && (
            <div className="nle-review-summary">
              <div className="nle-review-summary-row">
                <span className={`nle-chip ${report.timelineRevision === project.revision ? "ok" : "warn"}`}>
                  {nleT(lang, "reviewReportRev")} {report.timelineRevision}
                  {report.timelineRevision !== project.revision ? ` → ${project.revision} (${nleT(lang, "reviewStale")})` : ""}
                </span>
                <span className="nle-chip">{report.visualReviewStatus}</span>
                <span className="nle-chip">{report.mode}</span>
                <span className="nle-chip">
                  {nleT(lang, "reviewResources")}: {report.resourceUsage.framesSampled} {nleT(lang, "reviewFrames")} ·{" "}
                  {report.resourceUsage.agentRequests} {nleT(lang, "reviewAgentRequests")} ·{" "}
                  {(report.resourceUsage.elapsedMs / 1000).toFixed(1)}s
                </span>
                {report.observations.length > 0 && (
                  <button className="nle-btn-ghost" onClick={() => setTab("observations")}>
                    <Images size={12} /> {report.observations.length} {nleT(lang, "reviewObservations")}
                  </button>
                )}
              </div>
              {typeof report.measurements?.reviewerOutput === "object" &&
                report.measurements.reviewerOutput !== null &&
                typeof (report.measurements.reviewerOutput as Record<string, unknown>).visualDescription === "string" && (
                  <div className="nle-review-visual-desc">
                    <Eye size={12} />
                    <span>
                      {String((report.measurements.reviewerOutput as Record<string, unknown>).visualDescription)}
                    </span>
                  </div>
                )}
              <div className="nle-review-sev-counts">
                {SEVERITY_ORDER.map((sev) => (
                  <button
                    key={sev}
                    className={`nle-sev-pill ${SEVERITY_CLASS[sev]} ${severityFilter === sev ? "active" : ""}`}
                    onClick={() => setSeverityFilter((f) => (f === sev ? "all" : sev))}
                    aria-pressed={severityFilter === sev}
                  >
                    {sev} {counts[sev] ?? 0}
                  </button>
                ))}
              </div>
            </div>
          )}

          {plan && (
            <div className="nle-review-plan">
              <div className="nle-review-plan-head">
                <strong>
                  {plan.transaction.operations.length} operation(s) ·{" "}
                  <span className={plan.validation.valid ? "ok" : "err"}>
                    {plan.validation.valid ? "validated" : "invalid"}
                  </span>
                </strong>
                <span className="muted">{plan.expectedImpact}</span>
              </div>
              <ul className="nle-review-diff">
                {plan.validation.diffLines.map((line, i) => (
                  <li key={i}>{line}</li>
                ))}
              </ul>
              {plan.validation.errors.length > 0 && (
                <ul className="nle-review-errors">
                  {plan.validation.errors.map((e, i) => (
                    <li key={i}>{e}</li>
                  ))}
                </ul>
              )}
              <div className="nle-review-actions">
                <button
                  className="nle-btn-primary"
                  disabled={!plan.validation.valid || !!busy || mode === "review_only" || mode === "suggest_fixes"}
                  onClick={() => void applyAndVerify(plan, mode !== "manual_approval")}
                  title={
                    mode === "manual_approval"
                      ? nleT(lang, "reviewManual")
                      : nleT(lang, "reviewApplyPlan")
                  }
                >
                  <Wand2 size={12} /> {nleT(lang, "reviewApplyPlan")}
                </button>
                <button className="nle-btn-secondary" onClick={() => setPlan(null)}>
                  {nleT(lang, "close")}
                </button>
              </div>
              {mode === "manual_approval" && (
                <p className="muted nle-review-hint">{nleT(lang, "reviewManual")}: {nleT(lang, "reviewApplyPlan")}</p>
              )}
            </div>
          )}

          {activeRefinement && (
            <div className="nle-review-refinement">
              <div className="nle-review-plan-head">
                <strong>
                  {activeRefinement.baseRevision} → {activeRefinement.resultRevision ?? "?"} ·{" "}
                  <span className="nle-chip">{activeRefinement.status}</span>
                </strong>
                <div className="nle-review-actions">
                  {activeRefinement.status !== "reverted" && activeRefinement.status !== "accepted" && (
                    <>
                      {(activeRefinement.status === "verified" || activeRefinement.status === "partial") && (
                        <button className="nle-btn-primary" disabled={!!busy} onClick={() => void acceptActive()}>
                          <Check size={12} /> {nleT(lang, "reviewAccept")}
                        </button>
                      )}
                      <button className="nle-btn-secondary" disabled={!!busy} onClick={() => void revertActive()}>
                        <RotateCcw size={12} /> {nleT(lang, "reviewRevert")}
                      </button>
                    </>
                  )}
                  <button className="nle-btn-secondary" disabled={!!busy} onClick={() => void openComparison(activeRefinement)}>
                    <Images size={12} /> {nleT(lang, "reviewBeforeAfter")}
                  </button>
                </div>
              </div>
              {activeRefinement.verification && (
                <div className="nle-review-verification">
                  {renderVerification(activeRefinement.verification, lang)}
                </div>
              )}
            </div>
          )}

          <div className="nle-review-tabs" role="tablist">
            <button
              role="tab"
              aria-selected={tab === "findings"}
              className={tab === "findings" ? "active" : ""}
              onClick={() => setTab("findings")}
            >
              {nleT(lang, "reviewFindings")} ({findings.length})
            </button>
            <button
              role="tab"
              aria-selected={tab === "observations"}
              className={tab === "observations" ? "active" : ""}
              onClick={() => setTab("observations")}
            >
              {nleT(lang, "reviewObservations")} ({observations.length})
            </button>
            <button
              role="tab"
              aria-selected={tab === "history"}
              className={tab === "history" ? "active" : ""}
              onClick={() => setTab("history")}
            >
              <History size={12} /> {nleT(lang, "reviewHistory")} ({history.length})
            </button>
          </div>

          {tab === "findings" && (
            <div className="nle-review-list" data-testid="nle-review-findings">
              {filteredFindings.length === 0 && (
                <div className="nle-review-empty">{nleT(lang, "reviewNoFindings")}</div>
              )}
              {filteredFindings.map((f) => {
                const open = expandedFinding === f.id;
                return (
                  <div
                    key={f.id}
                    className={`nle-review-finding ${SEVERITY_CLASS[f.severity] ?? "minor"} ${open ? "open" : ""}`}
                  >
                    <button
                      className="nle-review-finding-head"
                      onClick={() => {
                        setExpandedFinding(open ? null : f.id);
                        if (f.timestampUs !== null && f.timestampUs !== undefined) onSeek(f.timestampUs);
                      }}
                      title={nleT(lang, "reviewSeek")}
                      aria-expanded={open}
                    >
                      <span className={`nle-sev-badge ${SEVERITY_CLASS[f.severity] ?? "minor"}`}>{f.severity}</span>
                      <span className="nle-review-finding-desc">{f.description}</span>
                      <span className="nle-review-finding-meta">
                        {f.category} · {fmtSecs(f.timestampUs)}
                      </span>
                    </button>
                    {open && (
                      <div className="nle-review-finding-body">
                        <div className="nle-review-meta-row">
                          <span>{f.classification}</span>
                          <span>{f.source}</span>
                          <span>
                            {nleT(lang, "reviewConfidence")}: {f.confidence === null ? "— (not calibrated)" : f.confidence}
                          </span>
                          {f.clipId && <span>clip {shortHash(f.clipId)}</span>}
                          {f.trackId && <span>track {shortHash(f.trackId)}</span>}
                          {f.keyframeId && <span>keyframe {shortHash(f.keyframeId)}</span>}
                          {f.effectId && <span>effect {shortHash(f.effectId)}</span>}
                        </div>
                        <div>
                          <strong>{nleT(lang, "reviewEvidence")}:</strong>
                          <ul>
                            {f.evidence.map((e, i) => (
                              <li key={i}>{e}</li>
                            ))}
                          </ul>
                        </div>
                        {f.suggestedCorrection && (
                          <div>
                            <strong>{nleT(lang, "reviewSuggestedFix")}:</strong> {f.suggestedCorrection}
                          </div>
                        )}
                        {f.expectedImpact && (
                          <div>
                            <strong>{nleT(lang, "reviewExpectedImpact")}:</strong> {f.expectedImpact}
                          </div>
                        )}
                        {f.proposedOperations.length > 0 && (
                          <details>
                            <summary>
                              {nleT(lang, "reviewProposedOps")} ({f.proposedOperations.length})
                            </summary>
                            <pre className="nle-review-pre">
                              {JSON.stringify(f.proposedOperations, null, 2)}
                            </pre>
                          </details>
                        )}
                        {f.observationIds.length > 0 && (
                          <div className="muted nle-review-obs-refs">
                            observations: {f.observationIds.map(shortHash).join(", ")}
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
            <div className="nle-review-observations">
              {observations.length === 0 && <div className="nle-review-empty">{nleT(lang, "reviewNoFindings")}</div>}
              {observations.map((o) => {
                const isImage = ["frame", "contact_sheet", "export_frame"].includes(o.mediaKind);
                return (
                  <button
                    key={o.id}
                    className="nle-review-observation"
                    onClick={() => onSeek(o.timestampUs)}
                    title={nleT(lang, "reviewSeek")}
                  >
                    {isImage ? (
                      <ReviewImage
                        projectId={o.projectId}
                        path={o.artifactPath}
                        alt={`${o.mediaKind} at ${fmtSecs(o.timestampUs)} revision ${o.timelineRevision}`}
                        cache={imgCache}
                      />
                    ) : (
                      <div className="nle-review-img-placeholder">
                        <span>{o.mediaKind}</span>
                      </div>
                    )}
                    <div className="nle-review-obs-meta">
                      <span>{o.mediaKind}</span>
                      <span>{fmtSecs(o.timestampUs)}</span>
                      <span>rev {o.timelineRevision}</span>
                      <span>{o.frameWidth}×{o.frameHeight}</span>
                      <span>{o.resolution}</span>
                      <span>{o.observationSource}</span>
                      {o.stale && <span className="nle-chip warn">{nleT(lang, "reviewStale")}</span>}
                    </div>
                  </button>
                );
              })}
            </div>
          )}

          {tab === "history" && (
            <div className="nle-review-list">
              {history.length === 0 && <div className="nle-review-empty">{nleT(lang, "reviewHistory")}: —</div>}
              {history.map((rec) => (
                <div key={rec.id} className="nle-review-history-item">
                  <div className="nle-review-history-head">
                    <strong>
                      rev {rec.baseRevision} → {rec.resultRevision ?? "?"} · {rec.status}
                    </strong>
                    <span className="muted">{rec.createdAt}</span>
                  </div>
                  <div className="nle-review-meta-row">
                    <span>{rec.appliedOperations.length} op(s)</span>
                    {rec.automatic && <span>automatic</span>}
                    {rec.verification && (
                      <span>
                        resolved {rec.verification.resolvedKeys.length}/{rec.verification.targetedFindingKeys.length}
                      </span>
                    )}
                  </div>
                  <div className="nle-review-actions">
                    <button className="nle-btn-secondary" onClick={() => void openComparison(rec)}>
                      <Images size={12} /> {nleT(lang, "reviewBeforeAfter")}
                    </button>
                    {(rec.status === "verified" || rec.status === "partial") && (
                      <button
                        className="nle-btn-secondary"
                        onClick={() =>
                          withBusy("accept", async () => {
                            const fresh = await nleIpc.reviewAcceptRevision(project.id, rec.id);
                            setActiveRefinement(fresh);
                            await refreshLists();
                          })
                        }
                      >
                        <Check size={12} /> {nleT(lang, "reviewAccept")}
                      </button>
                    )}
                    {rec.status !== "reverted" && (
                      <button
                        className="nle-btn-secondary"
                        onClick={() =>
                          withBusy("revert", async () => {
                            const fresh = await nleIpc.reviewRevertRefinement(project.id, rec.id);
                            setActiveRefinement(fresh);
                            const opened = await nleIpc.openProject(project.id).catch(() => null);
                            if (opened) onProjectMutated(opened);
                            await refreshLists();
                          })
                        }
                      >
                        <RotateCcw size={12} /> {nleT(lang, "reviewRevert")}
                      </button>
                    )}
                  </div>
                </div>
              ))}
            </div>
          )}

          {report && (report.limitations.length > 0 || reports.length > 0) && (
            <details className="nle-review-limitations">
              <summary>
                {nleT(lang, "reviewLimitations")} ({report.limitations.length})
              </summary>
              <ul>
                {report.limitations.map((l, i) => (
                  <li key={i}>{l}</li>
                ))}
              </ul>
              {caps && (
                <div className="muted">
                  FFmpeg: {caps.ffmpegAvailable ? "yes" : "no"} · OCR: {caps.ocrAvailable ? "yes" : "no"} · schema{" "}
                  {caps.reportSchemaVersion}
                </div>
              )}
            </details>
          )}
        </div>
      )}

      {compareState && (
        <div
          className="nle-modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-label={nleT(lang, "reviewBeforeAfter")}
          onClick={() => setCompareState(null)}
        >
          <div className="nle-modal nle-review-compare-modal" onClick={(e) => e.stopPropagation()}>
            <div className="nle-modal-header">
              <strong>
                {nleT(lang, "reviewBeforeAfter")} · rev {compareState.beforeRevision ?? "?"} →{" "}
                {compareState.afterRevision ?? "?"}
              </strong>
              {compareState.stale && <span className="nle-chip warn">{nleT(lang, "reviewStale")}</span>}
              <div className="nle-toolbar-group">
                <button
                  className={`nle-btn-ghost ${compareState.mode === "side" ? "active" : ""}`}
                  onClick={() => setCompareState((s) => (s ? { ...s, mode: "side" } : s))}
                >
                  {nleT(lang, "reviewSideBySide")}
                </button>
                <button
                  className={`nle-btn-ghost ${compareState.mode === "split" ? "active" : ""}`}
                  onClick={() => setCompareState((s) => (s ? { ...s, mode: "split" } : s))}
                >
                  {nleT(lang, "reviewSplitView")}
                </button>
                <button
                  className="nle-icon-btn"
                  onClick={() => setCompareState(null)}
                  aria-label={nleT(lang, "close")}
                >
                  <X size={14} />
                </button>
              </div>
            </div>
            <div className="nle-modal-body">
              {compareState.before && compareState.after ? (
                compareState.mode === "side" ? (
                  <div className="nle-compare-side">
                    <figure>
                      <ReviewImage
                        projectId={project.id}
                        path={compareState.before.artifactPath}
                        alt={`before revision ${compareState.beforeRevision}`}
                        cache={imgCache}
                      />
                      <figcaption>
                        Before · rev {compareState.beforeRevision} · {fmtSecs(compareState.before.timestampUs)}
                      </figcaption>
                    </figure>
                    <figure>
                      <ReviewImage
                        projectId={project.id}
                        path={compareState.after.artifactPath}
                        alt={`after revision ${compareState.afterRevision}`}
                        cache={imgCache}
                      />
                      <figcaption>
                        After · rev {compareState.afterRevision} · {fmtSecs(compareState.after.timestampUs)}
                      </figcaption>
                    </figure>
                  </div>
                ) : (
                  <div className="nle-compare-split-wrap">
                    <div className="nle-compare-split">
                      <ReviewImage
                        projectId={project.id}
                        path={compareState.after.artifactPath}
                        alt={`after revision ${compareState.afterRevision}`}
                        cache={imgCache}
                      />
                      <div
                        className="nle-compare-split-before"
                        style={{ clipPath: `inset(0 ${100 - compareState.split}% 0 0)` }}
                      >
                        <ReviewImage
                          projectId={project.id}
                          path={compareState.before.artifactPath}
                          alt={`before revision ${compareState.beforeRevision}`}
                          cache={imgCache}
                        />
                      </div>
                      <div className="nle-compare-split-line" style={{ left: `${compareState.split}%` }} />
                    </div>
                    <input
                      className="nle-compare-slider"
                      type="range"
                      min={0}
                      max={100}
                      value={compareState.split}
                      onChange={(e) => setCompareState((s) => (s ? { ...s, split: Number(e.target.value) } : s))}
                      aria-label={nleT(lang, "reviewSplitView")}
                    />
                    <div className="muted">
                      Before (left) / After (right) · drag to compare · {fmtSecs(compareState.before.timestampUs)}
                    </div>
                  </div>
                )
              ) : (
                <div className="nle-review-empty">
                  {nleT(lang, "reviewBeforeAfter")} — observations unavailable for these revisions.
                </div>
              )}
              {compareState.pixelDiff !== null && (
                <div className="nle-review-meta-row">
                  mean absolute pixel diff: {compareState.pixelDiff.toFixed(2)}/255
                </div>
              )}
            </div>
          </div>
        </div>
      )}
    </aside>
  );
};

function renderVerification(v: VerificationSummary, lang: NleLang): React.ReactNode {
  return (
    <div>
      <div className="nle-review-meta-row">
        <span className={v.objectiveVerified ? "nle-chip ok" : "nle-chip warn"}>
          {v.objectiveVerified ? nleT(lang, "reviewObjectiveVerified") : `${v.resolvedKeys.length}/${v.targetedFindingKeys.length}`}
        </span>
        <span className={v.improvementDetected ? "nle-chip ok" : "nle-chip warn"}>
          {v.improvementDetected ? nleT(lang, "reviewImprovementDetected") : nleT(lang, "reviewNoImprovement")}
        </span>
      </div>
      {v.improvementChecks.length > 0 && (
        <ul className="nle-review-checks">
          {v.improvementChecks.map((c) => (
            <li key={c.name} className={c.improved ? "ok" : "muted"}>
              <strong>{c.name}</strong>: {String(c.before)} → {String(c.after)} {c.improved ? "✓" : ""}
              <span className="muted"> — {c.note}</span>
            </li>
          ))}
        </ul>
      )}
      {v.remainingKeys.length > 0 && (
        <div className="muted">remaining: {v.remainingKeys.join(", ")}</div>
      )}
      {v.notes.map((n, i) => (
        <div key={i} className="muted nle-review-note">
          {n}
        </div>
      ))}
    </div>
  );
}
