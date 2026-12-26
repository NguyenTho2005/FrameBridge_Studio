import React, { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Bot, Command, Download, FolderPlus, Redo2, Save, ScanSearch, Settings, Undo2 } from "lucide-react";
import { AgentEditorPanel } from "../ai/AgentEditorPanel";
import { CommandPaletteModal, type PaletteCommand } from "../components/CommandPaletteModal";
import { LeftResourceRail } from "../components/LeftResourceRail";
import { SubtitleStudioPanel, type GeneratedVoiceBundle } from "../subtitles/SubtitleStudioPanel";
import { NleSettingsModal } from "../components/NleSettingsModal";
import "../components/video-editor.css";
import type { FilterPreset } from "../effects/catalog";
import { ExportModal } from "../export/ExportModal";
import type { OriginalGraphicItem } from "../graphics/catalog";
import { useNleIpc } from "./useNleIpcCompat";
import { nleT, type NleLang } from "../i18n/nleTranslations";
import { InspectorPanel } from "../inspector/InspectorPanel";
import { PreviewCompositor } from "../preview/PreviewCompositor";
import { PreviewStage } from "../preview/PreviewStage";
import {
  createDefaultClip,
  deleteClips,
  findPreferredTrackIndex,
  frameDurationUs,
  recomputeDuration,
  splitClipAt,
} from "../timeline/timelineMath";
import { TimelinePanel } from "../timeline/TimelinePanel";
import type {
  NleAgentEditPlan,
  NleAiModelStatus,
  NleBridgeHandoff,
  NleCapabilities,
  NleEditorTool,
  NleLeftRailTab,
  NleMediaAsset,
  NlePerformanceSettings,
  NleProject,
  NleProjectSummary,
  NleRenderJob,
  NleTemplate,
  NleTimeline,
  TimeUs,
  TrackKind,
} from "../types";
import { US_PER_SEC } from "../types";

const ReviewPanel = lazy(() =>
  import("../review/ReviewPanel").then((m) => ({ default: m.ReviewPanel }))
);

export interface VideoEditorWorkspaceProps {
  language: NleLang;
  handoff?: NleBridgeHandoff | null;
  onClearHandoff?: () => void;
}

const DEFAULT_PERF: NlePerformanceSettings = {
  mode: "auto",
  previewQuality: "half",
  frameCacheMb: 128,
  autoProxy4k: true,
  proxyHeight: 540,
  maxWorkers: 2,
  hardwareAccel: true,
  diskCacheQuotaMb: 2048,
};

const MAX_UNDO = 200;

export const VideoEditorWorkspace: React.FC<VideoEditorWorkspaceProps> = ({
  language,
  handoff,
  onClearHandoff,
}) => {
  const nleIpc = useNleIpc();
  const [projects, setProjects] = useState<NleProjectSummary[]>([]);
  const [project, setProject] = useState<NleProject | null>(null);
  const [timeline, setTimeline] = useState<NleTimeline | null>(null);
  const [assets, setAssets] = useState<NleMediaAsset[]>([]);
  const [mediaLifecycle, setMediaLifecycle] = useState<import("../types").NleMediaLifecycleReport | null>(null);
  const [undoAssets, setUndoAssets] = useState<{ label: string; tokens: import("../types").NleMediaTrashUndoToken[] } | null>(null);
  const attachmentProject = useRef<string | undefined>(undefined);
  attachmentProject.current = project?.id;

  const [waveforms, setWaveforms] = useState<Map<string, number[]>>(() => new Map());
  const [templates, setTemplates] = useState<NleTemplate[]>([]);
  const [caps, setCaps] = useState<NleCapabilities | null>(null);
  const [aiModels, setAiModels] = useState<NleAiModelStatus[]>([]);
  const [renderJobs, setRenderJobs] = useState<NleRenderJob[]>([]);
  const [perf, setPerf] = useState<NlePerformanceSettings>(DEFAULT_PERF);

  const [saveState, setSaveState] = useState<"saved" | "saving" | "unsaved">("saved");
  const [leftTab, setLeftTab] = useState<NleLeftRailTab>("media");
  const [activeTool, setActiveTool] = useState<NleEditorTool>("select");
  const [snapEnabled, setSnapEnabled] = useState(true);
  const [pxPerSec, setPxPerSec] = useState(60);
  const [playheadUs, setPlayheadUs] = useState<TimeUs>(0);
  const [playing, setPlaying] = useState(false);
  const [loop, setLoop] = useState(false);
  const [playbackRate, setPlaybackRate] = useState(1);
  const [masterVolume, setMasterVolume] = useState(1);
  const [selectedClipIds, setSelectedClipIds] = useState<Set<string>>(() => new Set());
  const [showExport, setShowExport] = useState(false);
  const [showSettings, setShowSettings] = useState(false);
  const [showAiPanel, setShowAiPanel] = useState(true);
  const [showReviewPanel, setShowReviewPanel] = useState(false);
  const [showPalette, setShowPalette] = useState(false);
  const [agentPlan, setAgentPlan] = useState<NleAgentEditPlan | null>(null);
  const [aiStatusMsg, setAiStatusMsg] = useState<string | null>(null);

  const undoStack = useRef<NleTimeline[]>([]);
  const redoStack = useRef<NleTimeline[]>([]);
  const saveTimer = useRef<number | null>(null);
  const savePending = useRef<(() => Promise<void>) | null>(null);
  const projectLoad = useRef(0);
  const projectSelection = useRef(0);
  const saveRevision = useRef({ value: 0 });
  const saving = useRef<Promise<void> | null>(null);
  const flushSave = useCallback(async () => {
    if (saveTimer.current) window.clearTimeout(saveTimer.current);
    saveTimer.current = null;
    while (saving.current) await saving.current;
    const write = savePending.current;
    if (!write) return;
    savePending.current = null;
    saving.current = write();
    try {
      await saving.current;
    } catch (error) {
      savePending.current ??= write;
      throw error;
    } finally {
      saving.current = null;
    }
  }, []);
  const rafRef = useRef<number | null>(null);
  const lastFrameMs = useRef<number>(0);

  const compositor = useMemo(() => new PreviewCompositor((abs) => nleIpc.mediaUrl(abs)), [nleIpc]);

  // Clean teardown when leaving Video Editor workspace
  useEffect(() => {
    return () => {
      projectLoad.current++;
      void flushSave().catch(console.warn);
      if (rafRef.current) cancelAnimationFrame(rafRef.current);
      compositor.clearCacheAndDispose();
      void nleIpc.suspendWorkspace().catch(() => {});
    };
  }, [compositor, nleIpc]);

  const loadProjectIntoState = useCallback(
    async (proj: NleProject) => {
      const load = ++projectLoad.current;
      saveRevision.current = { value: proj.revision };
      setAssets([]);
      setRenderJobs([]);
      setWaveforms(new Map());
      setMediaLifecycle(null);
      setProject(proj);
      setTimeline(proj.timeline);
      setPlayheadUs(0);
      setPlaying(false);
      setSelectedClipIds(new Set());
      undoStack.current = [];
      redoStack.current = [];
      const [assetList, jobs, lc] = await Promise.all([
        nleIpc.listAssets(proj.id).catch(() => []),
        nleIpc.listRenderJobs(proj.id).catch(() => []),
        nleIpc.inspectMediaLifecycle(proj.id).catch(() => null),
      ]);
      if (load !== projectLoad.current) return;
      setAssets(assetList);
      setMediaLifecycle(lc);
      setRenderJobs(jobs);
      const wfMap = new Map<string, number[]>();
      for (const a of assetList) {
        if (a.waveformPath) {
          const peaks = await nleIpc.getWaveform(a.waveformPath).catch(() => []);
          if (load !== projectLoad.current) return;
          if (peaks.length) wfMap.set(a.id, peaks);
        }
      }
      setWaveforms(wfMap);
      setSaveState("saved");
    },
    [nleIpc]
  );

  // Lazy bootstrap on first mount
  useEffect(() => {
    let active = true;
    void (async () => {
      const [list, tpls, perfCfg, models, capInfo] = await Promise.all([
        nleIpc.listProjects(false).catch(() => []),
        nleIpc.listTemplates().catch(() => []),
        nleIpc.getPerformanceSettings().catch(() => DEFAULT_PERF),
        nleIpc.listAiModels().catch(() => []),
        nleIpc.getCapabilities().catch(() => null),
      ]);
      if (!active) return;
      setProjects(list);
      setTemplates(tpls);
      setPerf(perfCfg);
      setAiModels(models);
      setCaps(capInfo);

      if (list.length > 0) {
        const opened = await nleIpc.openProject(list[0].id).catch(() => null);
        if (active && opened) await loadProjectIntoState(opened);
      } else {
        const created = await nleIpc
          .createProject({ name: language === "vi" ? "Dự án đầu tiên" : "Untitled Project", aspect: "16:9" })
          .catch(() => null);
        if (active && created) {
          setProjects([
            {
              id: created.id,
              name: created.name,
              width: created.width,
              height: created.height,
              fps: created.fps,
              durationUs: created.durationUs,
              archived: created.archived,
              revision: created.revision ?? 1,
              updatedAt: created.updatedAt,
              lastOpenedAt: created.lastOpenedAt,
            },
          ]);
          await loadProjectIntoState(created);
        }
      }
    })();

    let unlisten: (() => void) | null = null;
    void nleIpc
      .onRenderProgress((evt) => {
        if (!active || attachmentProject.current !== evt.projectId) return;
        setRenderJobs((prev) => {
          const idx = prev.findIndex((j) => j.id === evt.jobId);
          let next: NleRenderJob[];
          if (idx === -1) {
            next = prev;
          } else {
            next = [...prev];
            next[idx] = {
              ...next[idx],
              status: evt.status,
              progress: evt.progress,
              error: evt.error,
              fileSizeBytes: evt.fileSizeBytes ?? next[idx].fileSizeBytes,
            };
          }
          return next;
        });
      })
      .then((fn) => {
        if (active) unlisten = fn;
        else fn();
      });

    return () => {
      active = false;
      if (unlisten) unlisten();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Process explicit cross-workspace handoff from Video Studio / Script Studio
  useEffect(() => {
    if (!handoff || !project || !timeline) return;
    void (async () => {
      if (handoff.kind === "asset" && handoff.assetPath) {
        const imported = await nleIpc
          .importMedia({ projectId: project.id, sourcePaths: [handoff.assetPath], copyManaged: false })
          .catch(() => []);
        if (imported.length > 0) {
          setAssets((prev) => [...imported, ...prev]);
        }
      } else if (handoff.kind === "script" && handoff.scenes?.length) {
        const next = structuredClone(timeline);
        const subIdx = findPreferredTrackIndex(next, ["subtitle", "text"]);
        let cursorUs = 0;
        for (const sc of handoff.scenes) {
          const durUs = Math.max(1_000_000, Math.round(sc.durationSecs * US_PER_SEC));
          const clip = createDefaultClip("text", sc.title, cursorUs, durUs);
          clip.text = {
            content: sc.narration || sc.title,
            fontFamily: "Noto Sans",
            fontSize: 46,
            fontWeight: 700,
            color: "#FFFFFF",
            gradientEnd: null,
            align: "center",
            letterSpacing: 0,
            lineHeight: 1.25,
            strokeColor: "#171717",
            strokeWidth: 3,
            shadowColor: "#000000",
            shadowBlur: 5,
            shadowOffsetX: 0,
            shadowOffsetY: 2,
            backgroundColor: "#171717",
            backgroundOpacity: 0.65,
            backgroundPadding: 10,
            animationPreset: "fade",
            curveAmount: 0,
          };
          next.tracks[subIdx].clips.push(clip);
          cursorUs += durUs;
        }
        commitTimeline(recomputeDuration(next));
      }
      onClearHandoff?.();
    })();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [handoff?.id, project?.id]);

  // Playback clock (requestAnimationFrame)
  useEffect(() => {
    if (!playing || !timeline) {
      compositor.pauseAll();
      return;
    }
    lastFrameMs.current = performance.now();
    const tick = (now: number) => {
      const dtMs = Math.min(100, now - lastFrameMs.current);
      lastFrameMs.current = now;
      const dtUs = Math.round(dtMs * 1000 * playbackRate);
      setPlayheadUs((prev) => {
        const next = prev + dtUs;
        if (timeline.durationUs > 0 && next >= timeline.durationUs) {
          if (loop) return 0;
          setPlaying(false);
          return timeline.durationUs;
        }
        return next;
      });
      rafRef.current = requestAnimationFrame(tick);
    };
    rafRef.current = requestAnimationFrame(tick);
    return () => {
      if (rafRef.current) cancelAnimationFrame(rafRef.current);
    };
  }, [playing, timeline, playbackRate, loop, compositor]);

  const scheduleAutosave = useCallback(
    (projId: string, nextTl: NleTimeline, isAutosave = true) => {
      setSaveState("unsaved");
      if (saveTimer.current) window.clearTimeout(saveTimer.current);
      const load = projectLoad.current;
      const revision = saveRevision.current;
      const write = async () => {
        if (load === projectLoad.current) setSaveState("saving");
        const saved = await nleIpc.saveProject({
          projectId: projId, timeline: nextTl, isAutosave, expectedRevision: revision.value,
        });
        revision.value = saved.revision;
        if (load !== projectLoad.current) return;
        setProject(saved);
        if (!savePending.current) setSaveState("saved");
      };
      savePending.current = write;
      if (!isAutosave) return;
      saveTimer.current = window.setTimeout(() => {
        void flushSave().catch(e => {
          if (load !== projectLoad.current) return;
          setSaveState("unsaved");
          setAiStatusMsg(e?.message ?? String(e));
        });
      }, 900);
    },
    [nleIpc, flushSave]
  );

  const commitTimeline = useCallback(
    (nextTl: NleTimeline, pushUndo = true) => {
      setTimeline((prev) => {
        if (pushUndo && prev) {
          undoStack.current.push(prev);
          if (undoStack.current.length > MAX_UNDO) undoStack.current.shift();
          redoStack.current = [];
        }
        return nextTl;
      });
      if (project) scheduleAutosave(project.id, nextTl);
    },
    [project, scheduleAutosave]
  );

  const handleUndo = useCallback(() => {
    if (!timeline || undoStack.current.length === 0) return;
    const prev = undoStack.current.pop()!;
    redoStack.current.push(timeline);
    commitTimeline(prev, false);
  }, [timeline, commitTimeline]);

  const handleRedo = useCallback(() => {
    if (!timeline || redoStack.current.length === 0) return;
    const next = redoStack.current.pop()!;
    undoStack.current.push(timeline);
    commitTimeline(next, false);
  }, [timeline, commitTimeline]);

  const handleSaveNow = useCallback(async () => {
    if (!project || !timeline) return;
    const load = projectLoad.current;
    scheduleAutosave(project.id, timeline, false);
    try {
      await flushSave();
    } catch (e) {
      if (load === projectLoad.current) {
        setSaveState("unsaved");
        setAiStatusMsg(e instanceof Error ? e.message : String(e));
      }
      throw e;
    }
  }, [project, timeline, scheduleAutosave, flushSave]);

  // Keyboard shortcuts scoped to NLE workspace
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (target && ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName)) return;
      if (e.code === "Space") {
        e.preventDefault();
        setPlaying((p) => !p);
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z" && !e.shiftKey) {
        e.preventDefault();
        handleUndo();
      } else if ((e.ctrlKey || e.metaKey) && ((e.key.toLowerCase() === "z" && e.shiftKey) || e.key.toLowerCase() === "y")) {
        e.preventDefault();
        handleRedo();
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setShowPalette((v) => !v);
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
        e.preventDefault();
        void handleSaveNow();
      } else if (e.key.toLowerCase() === "i" && !e.ctrlKey && !e.metaKey && timeline) {
        commitTimeline({ ...timeline, inPointUs: playheadUs });
      } else if (e.key.toLowerCase() === "o" && !e.ctrlKey && !e.metaKey && timeline) {
        commitTimeline({ ...timeline, outPointUs: playheadUs });
      } else if (e.key === "ArrowLeft" && timeline) {
        setPlayheadUs((p) => Math.max(0, p - frameDurationUs(timeline.fps)));
      } else if (e.key === "ArrowRight" && timeline) {
        setPlayheadUs((p) => p + frameDurationUs(timeline.fps));
      } else if ((e.key === "Delete" || e.key === "Backspace") && timeline && selectedClipIds.size > 0) {
        commitTimeline(deleteClips(timeline, selectedClipIds, e.shiftKey));
        setSelectedClipIds(new Set());
      } else if (e.key.toLowerCase() === "s" && !e.ctrlKey && !e.metaKey && timeline && selectedClipIds.size === 1) {
        const [cid] = selectedClipIds;
        commitTimeline(splitClipAt(timeline, cid, playheadUs));
      } else if (e.key.toLowerCase() === "m" && timeline) {
        const next = structuredClone(timeline);
        next.markers.push({
          id: crypto.randomUUID(),
          timeUs: playheadUs,
          label: `Marker`,
          color: "#C84435",
          markerType: "note",
        });
        commitTimeline(next);
      } else if (e.key.toLowerCase() === "n") {
        setSnapEnabled((v) => !v);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [timeline, selectedClipIds, playheadUs, handleUndo, handleRedo, handleSaveNow, commitTimeline]);

  const assetsById = useMemo(() => new Map(assets.map((a) => [a.id, a])), [assets]);

  const selectedClip = useMemo(() => {
    if (!timeline || selectedClipIds.size === 0) return null;
    const firstId = selectedClipIds.values().next().value;
    for (const tr of timeline.tracks) {
      const hit = tr.clips.find((c) => c.id === firstId);
      if (hit) return hit;
    }
    return null;
  }, [timeline, selectedClipIds]);

  const updateSelectedClip = (patch: Partial<typeof selectedClip extends null ? never : NonNullable<typeof selectedClip>>) => {
    if (!timeline || !selectedClip) return;
    const next = {
      ...timeline,
      tracks: timeline.tracks.map((tr) => ({
        ...tr,
        clips: tr.clips.map((c) => (c.id === selectedClip.id ? { ...c, ...patch } : c)),
      })),
    };
    commitTimeline(recomputeDuration(next));
  };

  if (!project || !timeline) {
    return (
      <div className="nle-root" style={{ alignItems: "center", justifyContent: "center" }}>
        <span className="muted">Loading Video Editor...</span>
      </div>
    );
  }

  return (
    <div className="nle-root">
      {/* Top NLE Toolbar */}
      <div className="nle-toolbar">
        <div className="nle-toolbar-group">
          <select
            className="nle-select-compact"
            aria-label={nleT(language, "projectsList")}
            value={project.id}
            onChange={async (e) => {
              const id = e.target.value;
              const selection = ++projectSelection.current;
              try { await flushSave(); } catch (e) {
                setSaveState("unsaved");
                setAiStatusMsg((e as Error).message);
                return;
              }
              const opened = await nleIpc.openProject(id);
              if (selection !== projectSelection.current) return;
              await loadProjectIntoState(opened);
            }}
          >
            {projects.map((p) => (
              <option key={p.id} value={p.id}>{p.name}</option>
            ))}
          </select>
          <button
            className="nle-btn-secondary"
            onClick={async () => {
              const selection = ++projectSelection.current;
              try { await flushSave(); } catch (e) {
                setSaveState("unsaved");
                setAiStatusMsg((e as Error).message);
                return;
              }
              const created = await nleIpc.createProject({
                name: `${nleT(language, "newProject")} ${projects.length + 1}`,
                aspect: "16:9",
              });
              setProjects(await nleIpc.listProjects(false));
              if (selection === projectSelection.current) await loadProjectIntoState(created);
            }}
          >
            <FolderPlus size={13} /> {nleT(language, "newProject")}
          </button>
          <span className={`nle-chip ${saveState === "saved" ? "ok" : "warn"}`}>
            {saveState === "saved" ? nleT(language, "saved") : saveState === "saving" ? nleT(language, "saving") : nleT(language, "unsaved")}
          </span>
          {project.hasRecovery && (
            <button
              className="nle-btn-secondary"
              onClick={async () => {
                const rec = await nleIpc.recoverProject(project.id);
                await loadProjectIntoState(rec);
              }}
            >
              {nleT(language, "recoverBtn")}
            </button>
          )}
        </div>

        <div className="nle-toolbar-group">
          <button className="nle-icon-btn" onClick={handleUndo} title={nleT(language, "undo")} aria-label={nleT(language, "undo")}>
            <Undo2 size={14} />
          </button>
          <button className="nle-icon-btn" onClick={handleRedo} title={nleT(language, "redo")} aria-label={nleT(language, "redo")}>
            <Redo2 size={14} />
          </button>
          <button className="nle-btn-secondary" onClick={() => void handleSaveNow()}>
            <Save size={13} /> {nleT(language, "save")}
          </button>
          <button className="nle-icon-btn" onClick={() => setShowPalette(true)} title="Command Palette (Ctrl+K)" aria-label="Command Palette">
            <Command size={14} />
          </button>
          <button
            className={`nle-btn-ghost ${showAiPanel ? "active" : ""}`}
            onClick={() => setShowAiPanel((v) => !v)}
            title="Toggle AI Video Agent"
            aria-pressed={showAiPanel}
          >
            <Bot size={14} /> AI Agent
          </button>
          <button
            className={`nle-btn-ghost ${showReviewPanel ? "active" : ""}`}
            onClick={() => setShowReviewPanel((v) => !v)}
            title={nleT(language, "reviewTitle")}
            aria-pressed={showReviewPanel}
            data-testid="nle-review-toggle"
          >
            <ScanSearch size={14} /> {nleT(language, "reviewBtn")}
          </button>
          <button className="nle-icon-btn" onClick={() => setShowSettings(true)} title={nleT(language, "settingsBtn")} aria-label={nleT(language, "settingsBtn")}>
            <Settings size={14} />
          </button>
          <button className="nle-btn-primary" onClick={() => setShowExport(true)}>
            <Download size={13} /> {nleT(language, "exportBtn")}
          </button>
        </div>
      </div>

      {/* Upper 3/4-column workbench */}
      <div className={`nle-upper ${showAiPanel ? "with-ai" : ""}`}>
        <LeftResourceRail
          lang={language}
          activeTab={leftTab}
          onSelectTab={setLeftTab}
          assets={assets}
          mediaLifecycle={mediaLifecycle}
          templates={templates}
          aiModels={aiModels}
          agentPlan={agentPlan}
          aiStatusMsg={aiStatusMsg}
          onImportMedia={async (copyManaged, folder) => {
            try {
              const paths = await nleIpc.pickPaths(folder);
              if (!paths.length) return;
              const imported = await nleIpc.importMedia({
                projectId: project.id,
                sourcePaths: paths,
                copyManaged,
              });
              setAssets((prev) => [...imported, ...prev]);
              void nleIpc.inspectMediaLifecycle(project.id).then(setMediaLifecycle).catch(() => {});
              for (const a of imported) {
                if (a.waveformPath) {
                  const peaks = await nleIpc.getWaveform(a.waveformPath).catch(() => []);
                  if (peaks.length) {
                    setWaveforms((prev) => {
                      const next = new Map(prev);
                      next.set(a.id, peaks);
                      return next;
                    });
                  }
                }
              }
            } catch {
              // user cancelled dialog
            }
          }}
          onAddAssetToTimeline={(asset) => {
            const next = structuredClone(timeline);
            const preferred: TrackKind[] =
              asset.kind === "audio"
                ? ["audio"]
                : asset.kind === "image"
                  ? ["overlay", "video"]
                  : ["video"];
            const trIdx = findPreferredTrackIndex(next, preferred);
            const tr = next.tracks[trIdx];
            const endPos = tr.clips.reduce((acc, c) => Math.max(acc, c.startUs + c.durationUs), 0);
            const clip = createDefaultClip(
              asset.kind === "audio" ? "audio" : asset.kind === "image" ? "image" : asset.kind === "gif" ? "gif" : "video",
              asset.name,
              endPos,
              Math.max(1_000_000, asset.durationUs || 5_000_000),
              asset.id
            );
            tr.clips.push(clip);
            commitTimeline(recomputeDuration(next));
            setSelectedClipIds(new Set([clip.id]));
            void nleIpc.inspectMediaLifecycle(project.id).then(setMediaLifecycle).catch(() => {});
          }}
          onRelinkAsset={async (assetId) => {
            const picked = await nleIpc.pickPaths(false).catch(() => []);
            if (picked[0]) {
              const updated = await nleIpc.relinkAsset(assetId, picked[0]);
              setAssets((prev) => prev.map((a) => (a.id === assetId ? updated : a)));
              void nleIpc.inspectMediaLifecycle(project.id).then(setMediaLifecycle).catch(() => {});
            }
          }}
          onReplaceAsset={async (assetId) => {
            const picked = await nleIpc.pickPaths(false).catch(() => []);
            if (picked[0]) {
              const updated = await nleIpc.replaceAsset(project.id, assetId, picked[0]);
              setAssets((prev) => prev.map((a) => (a.id === assetId ? updated : a)));
              void nleIpc.inspectMediaLifecycle(project.id).then(setMediaLifecycle).catch(() => {});
            }
          }}
          onDeleteAssets={async (targets, mode, removeClips, allowExternalDelete) => {
            const res = await nleIpc.deleteAssets(
              project.id,
              targets.map((t) => t.id),
              mode,
              removeClips,
              allowExternalDelete
            );
            if (attachmentProject.current !== project.id) return;
            if (res.updatedProject) {
              saveRevision.current.value = res.updatedProject.revision;
              setProject(res.updatedProject);
              setTimeline(res.updatedProject.timeline);
              setSelectedClipIds(new Set());
            }
            const freshAssets = await nleIpc.listAssets(project.id);
            setAssets(freshAssets);
            void nleIpc.inspectMediaLifecycle(project.id).then(setMediaLifecycle).catch(() => {});
            if (mode !== "permanent_delete" && res.undoTokens.length > 0) {
              setUndoAssets({
                label: `${language === "vi" ? "Đã gỡ/chuyển Thùng rác" : "Removed"} (${res.deletedIds.length})`,
                tokens: res.undoTokens,
              });
            }
          }}
          undoAssetsLabel={undoAssets?.label ?? null}
          onUndoDeleteAssets={async () => {
            if (!undoAssets) return;
            const toks = undoAssets.tokens;
            setUndoAssets(null);
            await nleIpc.restoreAssets(project.id, toks);
            setAssets(await nleIpc.listAssets(project.id));
            void nleIpc.inspectMediaLifecycle(project.id).then(setMediaLifecycle).catch(() => {});
          }}
          onGenerateProxy={async (assetId) => {
            setAiStatusMsg("Generating proxy...");
            const updated = await nleIpc.generateProxy(assetId, perf.proxyHeight);
            setAssets((prev) => prev.map((a) => (a.id === assetId ? updated : a)));
            setAiStatusMsg("Proxy ready.");
          }}
          onAddTextClip={(content) => {
            const next = structuredClone(timeline);
            const trIdx = findPreferredTrackIndex(next, ["text"]);
            const clip = createDefaultClip("text", content.slice(0, 24), playheadUs, 3_000_000);
            clip.text = {
              content,
              fontFamily: "Noto Sans",
              fontSize: 58,
              fontWeight: 700,
              color: "#FFFFFF",
              gradientEnd: null,
              align: "center",
              letterSpacing: 0,
              lineHeight: 1.25,
              strokeColor: "#171717",
              strokeWidth: 3,
              shadowColor: "#000000",
              shadowBlur: 5,
              shadowOffsetX: 0,
              shadowOffsetY: 3,
              backgroundColor: null,
              backgroundOpacity: 0.72,
              backgroundPadding: 12,
              animationPreset: "pop",
              curveAmount: 0,
            };
            next.tracks[trIdx].clips.push(clip);
            commitTimeline(recomputeDuration(next));
            setSelectedClipIds(new Set([clip.id]));
          }}
          onAddSubtitleClip={() => {
            const next = structuredClone(timeline);
            const trIdx = findPreferredTrackIndex(next, ["subtitle", "text"]);
            const clip = createDefaultClip("subtitle", "Subtitles", 0, Math.max(5_000_000, timeline.durationUs));
            clip.subtitles = [
              { id: crypto.randomUUID(), startUs: 0, endUs: 2_500_000, text: "Xin chào Việt Nam!", speaker: null, words: [] },
            ];
            next.tracks[trIdx].clips.push(clip);
            commitTimeline(recomputeDuration(next));
            setSelectedClipIds(new Set([clip.id]));
          }}
          subtitlePanel={
            <SubtitleStudioPanel
              lang={language}
              projectId={project.id}
              activeCues={
                selectedClip?.kind === "subtitle"
                  ? selectedClip.subtitles
                  : timeline.tracks.flatMap((tr) => tr.clips).find((c) => c.kind === "subtitle")?.subtitles ?? []
              }
              activeAssMeta={
                selectedClip?.kind === "subtitle"
                  ? selectedClip.assMeta ?? null
                  : timeline.tracks.flatMap((tr) => tr.clips).find((c) => c.kind === "subtitle")?.assMeta ?? null
              }
              nleIpc={nleIpc}
              onAddEmptySubtitle={() => {
                const next = structuredClone(timeline);
                const trIdx = findPreferredTrackIndex(next, ["subtitle", "text"]);
                const clip = createDefaultClip("subtitle", "Subtitles", 0, Math.max(5_000_000, timeline.durationUs));
                clip.subtitles = [
                  { id: crypto.randomUUID(), startUs: 0, endUs: 2_500_000, text: "Xin chào Việt Nam!", speaker: null, words: [] },
                ];
                next.tracks[trIdx].clips.push(clip);
                commitTimeline(recomputeDuration(next));
                setSelectedClipIds(new Set([clip.id]));
              }}
              onImportReport={(rep, sourceName) => {
                const next = structuredClone(timeline);
                const trIdx = findPreferredTrackIndex(next, ["subtitle", "text"]);
                const dur = Math.max(1_000_000, rep.totalDurationUs || 5_000_000);
                const clip = createDefaultClip("subtitle", sourceName, 0, dur);
                clip.subtitles = rep.cues;
                clip.assMeta = rep.assMeta;
                next.tracks[trIdx].clips.push(clip);
                commitTimeline(recomputeDuration(next));
                setSelectedClipIds(new Set([clip.id]));
                setAiStatusMsg(`Imported ${rep.format.toUpperCase()} (${rep.eventCount} cues)`);
              }}
              onVoiceGenerated={(bundle: GeneratedVoiceBundle) => {
                setAssets((prev) => {
                  const seen = new Set(prev.map((a) => a.id));
                  const add = [bundle.combinedAsset, ...bundle.segmentAssets].filter((a) => !seen.has(a.id));
                  return [...add, ...prev];
                });
                const next = structuredClone(timeline);
                const subClip = next.tracks.flatMap((tr) => tr.clips).find((c) => c.kind === "subtitle");
                if (subClip) {
                  subClip.subtitles = bundle.updatedCues;
                  const maxEnd = bundle.updatedCues.reduce((m, c) => Math.max(m, c.endUs), subClip.durationUs);
                  subClip.durationUs = Math.max(subClip.durationUs, maxEnd);
                }
                const audioIdx = findPreferredTrackIndex(next, ["audio"]);
                const audioTr = next.tracks[audioIdx];
                if (bundle.placement === "combined") {
                  const aClip = createDefaultClip(
                    "audio",
                    "Voiceover (Combined)",
                    0,
                    Math.max(500_000, bundle.combinedAsset.durationUs),
                    bundle.combinedAsset.id
                  );
                  audioTr.clips.push(aClip);
                } else {
                  bundle.segments.forEach((seg, idx) => {
                    const segAsset = bundle.segmentAssets[idx];
                    if (!segAsset) return;
                    const dur = Math.max(200_000, segAsset.durationUs || seg.alignedEndUs - seg.alignedStartUs);
                    const aClip = createDefaultClip("audio", `VO ${idx + 1}: ${seg.spokenText.slice(0, 18)}`, seg.alignedStartUs, dur, segAsset.id);
                    audioTr.clips.push(aClip);
                  });
                }
                commitTimeline(recomputeDuration(next));
                setAiStatusMsg(`Voiceover added (${bundle.alignmentMode})`);
              }}
              onBurnSubtitlesAndVoice={async () => {
                const safeName = project.name.replace(/[^a-zA-Z0-9_-]+/g, "_") || "video";
                const outPath = `/tmp/framebridge_burn_${safeName}_${Date.now()}.mp4`;
                const res = await nleIpc.burnSubtitlesAndVoice(project.id, outPath, true);
                setAiStatusMsg(`Burned MP4 exported & verified: ${res.job.outputPath}`);
              }}
            />
          }
          onAddGraphic={(g: OriginalGraphicItem) => {
            const next = structuredClone(timeline);
            const trIdx = findPreferredTrackIndex(next, ["overlay", "sticker", "video"]);
            const clip = createDefaultClip("graphic", g.label, playheadUs, 3_000_000);
            clip.graphic = {
              graphicId: g.id,
              kind: g.kind,
              label: g.label,
              color: g.color,
              secondaryColor: null,
              svgMarkup: g.svgMarkup,
              animation: "pop",
            };
            next.tracks[trIdx].clips.push(clip);
            commitTimeline(recomputeDuration(next));
            setSelectedClipIds(new Set([clip.id]));
          }}
          onApplyTransition={(transitionId, durationUs) => {
            if (!selectedClip) return;
            updateSelectedClip({ transitionIn: { transitionId, durationUs, params: {} } });
          }}
          onApplyEffect={(effectId, intensity) => {
            if (!selectedClip) return;
            updateSelectedClip({
              effects: [
                ...selectedClip.effects,
                { id: crypto.randomUUID(), effectId, enabled: true, intensity, params: {} },
              ],
            });
          }}
          onApplyFilter={(preset: FilterPreset) => {
            if (!selectedClip) return;
            updateSelectedClip({
              color: {
                ...selectedClip.color,
                contrast: preset.contrast,
                saturation: preset.saturation,
                temperature: preset.temperature,
                tint: preset.tint,
                brightness: preset.brightness,
                vignette: preset.vignette,
              },
            });
          }}
          onUseTemplate={(tpl) => {
            commitTimeline(structuredClone(tpl.timeline));
          }}
          onDetectSilence={async () => {
            const aid = selectedClip?.assetId ?? assets[0]?.id;
            if (!aid) return;
            const segs = await nleIpc.detectSilence(aid);
            setAiStatusMsg(`Found ${segs.length} silence segments.`);
          }}
          onDetectScenes={async () => {
            const aid = selectedClip?.assetId ?? assets.find((a) => a.kind === "video")?.id;
            if (!aid) return;
            const cuts = await nleIpc.detectScenes(aid);
            const next = structuredClone(timeline);
            for (const us of cuts) {
              next.markers.push({ id: crypto.randomUUID(), timeUs: us, label: "Scene", color: "#B4A0FF", markerType: "chapter" });
            }
            commitTimeline(next);
            setAiStatusMsg(`Marked ${cuts.length} scene cuts.`);
          }}
          onDetectBeats={async () => {
            const aid = selectedClip?.assetId ?? assets.find((a) => a.audioCodec)?.id;
            if (!aid) return;
            const beats = await nleIpc.detectBeats(aid);
            const next = structuredClone(timeline);
            for (const us of beats.slice(0, 40)) {
              next.markers.push({ id: crypto.randomUUID(), timeUs: us, label: "Beat", color: "#D5F68A", markerType: "beat" });
            }
            commitTimeline(next);
            setAiStatusMsg(`Marked ${beats.length} beats.`);
          }}
          onMeasureLoudness={async () => {
            const aid = selectedClip?.assetId ?? assets.find((a) => a.audioCodec)?.id;
            if (!aid) return;
            const report = await nleIpc.measureLoudness(aid);
            setAiStatusMsg(`Integrated: ${report.integratedLufs.toFixed(1)} LUFS · Peak: ${report.truePeakDb.toFixed(1)} dB`);
          }}
          onPlanAgentEdit={async (instruction) => {
            const plan = await nleIpc.planAgentEdit(project.id, instruction, timeline);
            setAgentPlan(plan);
          }}
          onApplyAgentPlan={async (confirm) => {
            if (!agentPlan) return;
            const next = await nleIpc.applyAgentOperations(timeline, agentPlan.operations, confirm);
            commitTimeline(next);
            setAgentPlan(null);
            setAiStatusMsg("Applied agent edit plan.");
          }}
        />

        <PreviewStage
          lang={language}
          timeline={timeline}
          assetsById={assetsById}
          compositor={compositor}
          playheadUs={playheadUs}
          playing={playing}
          loop={loop}
          playbackRate={playbackRate}
          previewQuality={perf.previewQuality}
          masterVolume={masterVolume}
          onTogglePlay={() => setPlaying((p) => !p)}
          onStop={() => {
            setPlaying(false);
            setPlayheadUs(0);
          }}
          onStepFrame={(delta) => {
            setPlaying(false);
            setPlayheadUs((p) => Math.max(0, p + delta * frameDurationUs(timeline.fps)));
          }}
          onToggleLoop={() => setLoop((v) => !v)}
          onChangeRate={setPlaybackRate}
          onChangeQuality={(q) => setPerf((p) => ({ ...p, previewQuality: q }))}
          onChangeAspect={(aspect) => {
            const map: Record<string, [number, number]> = {
              "16:9": [1920, 1080],
              "9:16": [1080, 1920],
              "1:1": [1080, 1080],
              "4:5": [1080, 1350],
              "4:3": [1440, 1080],
            };
            const [w, h] = map[aspect] ?? [1920, 1080];
            commitTimeline({ ...timeline, width: w, height: h, aspectPreset: aspect });
          }}
          onChangeVolume={setMasterVolume}
        />

        <InspectorPanel
          lang={language}
          clip={selectedClip}
          playheadUs={playheadUs}
          onUpdateClip={updateSelectedClip}
          onPickLut={async () => {
            const picked = await nleIpc.pickPaths(false).catch(() => []);
            if (picked[0]) {
              await nleIpc.validateLut(picked[0]);
              return picked[0];
            }
            return null;
          }}
          onImportSubtitle={async () => {
            const picked = await nleIpc.pickPaths(false).catch(() => []);
            if (!picked[0]) return [];
            return nleIpc.parseSubtitleFile(picked[0]);
          }}
        />

        {showAiPanel && (
          <AgentEditorPanel
            key={project.id}
            onAttachmentImported={(id) => {
              if (attachmentProject.current !== id) return;
              void nleIpc.listAssets(id).then((items) => {
                if (attachmentProject.current === id) setAssets(items);
              }).catch(() => {});
            }}
            lang={language}
            project={project}
            selectedClipIds={selectedClipIds}
            onProjectMutated={(fresh) => {
              if (attachmentProject.current !== fresh.id) return;
              saveRevision.current.value = fresh.revision;
              setProject(fresh);
              setTimeline(fresh.timeline);
              setSaveState("saved");
            }}
            onClose={() => setShowAiPanel(false)}
          />
        )}
      </div>

      {/* Bottom Multi-Track Timeline */}
      <TimelinePanel
        lang={language}
        timeline={timeline}
        assetsById={assetsById}
        waveformsByAsset={waveforms}
        playheadUs={playheadUs}
        selectedClipIds={selectedClipIds}
        activeTool={activeTool}
        snapEnabled={snapEnabled}
        pxPerSec={pxPerSec}
        onSeek={(us) => setPlayheadUs(us)}
        onSelectClip={(cid, add) =>
          setSelectedClipIds((prev) => {
            if (!add) return new Set([cid]);
            const next = new Set(prev);
            if (next.has(cid)) next.delete(cid);
            else next.add(cid);
            return next;
          })
        }
        onSetTool={setActiveTool}
        onToggleSnap={() => setSnapEnabled((v) => !v)}
        onSetZoom={setPxPerSec}
        onSplitAtPlayhead={() => {
          const [cid] = selectedClipIds;
          if (!cid) return;
          commitTimeline(splitClipAt(timeline, cid, playheadUs));
        }}
        onDeleteSelected={(ripple) => {
          commitTimeline(deleteClips(timeline, selectedClipIds, ripple));
          setSelectedClipIds(new Set());
        }}
        onDuplicateSelected={() => {
          if (!selectedClip) return;
          const next = structuredClone(timeline);
          for (const tr of next.tracks) {
            const idx = tr.clips.findIndex((c) => c.id === selectedClip.id);
            if (idx !== -1) {
              const dup = structuredClone(tr.clips[idx]);
              dup.id = crypto.randomUUID();
              dup.startUs = dup.startUs + dup.durationUs;
              tr.clips.push(dup);
              break;
            }
          }
          commitTimeline(recomputeDuration(next));
        }}
        onAddMarker={() => {
          const next = structuredClone(timeline);
          next.markers.push({
            id: crypto.randomUUID(),
            timeUs: playheadUs,
            label: `Marker`,
            color: "#C84435",
            markerType: "note",
          });
          commitTimeline(next);
        }}
        onAddTrack={(kind) => {
          const next = structuredClone(timeline);
          next.tracks.push({
            id: crypto.randomUUID(),
            name: `${kind[0].toUpperCase()}${kind.slice(1)} ${next.tracks.length + 1}`,
            kind,
            order: next.tracks.length,
            locked: false,
            visible: true,
            muted: false,
            solo: false,
            volume: 1,
            pan: 0,
            clips: [],
          });
          commitTimeline(next);
        }}
        onToggleTrackFlag={(trackId, flag) => {
          commitTimeline({
            ...timeline,
            tracks: timeline.tracks.map((t) => (t.id === trackId ? { ...t, [flag]: !t[flag] } : t)),
          });
        }}
        onRemoveTrack={(trackId) => {
          commitTimeline(
            recomputeDuration({
              ...timeline,
              tracks: timeline.tracks.filter((t) => t.id !== trackId),
            })
          );
        }}
        onMoveClip={(clipId, newStartUs) => {
          const next = {
            ...timeline,
            tracks: timeline.tracks.map((tr) => ({
              ...tr,
              clips: tr.clips.map((c) => (c.id === clipId ? { ...c, startUs: Math.max(0, newStartUs) } : c)),
            })),
          };
          commitTimeline(recomputeDuration(next), false);
        }}
        onTrimClip={(clipId, newStartUs, newDurationUs) => {
          const next = {
            ...timeline,
            tracks: timeline.tracks.map((tr) => ({
              ...tr,
              clips: tr.clips.map((c) =>
                c.id === clipId
                  ? {
                      ...c,
                      startUs: Math.max(0, newStartUs),
                      durationUs: newDurationUs,
                      sourceOutUs: c.sourceInUs + Math.round(newDurationUs * c.speed),
                    }
                  : c
              ),
            })),
          };
          commitTimeline(recomputeDuration(next), false);
        }}
      />

      {showExport && (
        <ExportModal
          lang={language}
          projectId={project.id}
          projectName={project.name}
          timeline={timeline}
          caps={caps}
          renderJobs={renderJobs}
          onStartExport={async (req) => {
            await handleSaveNow();
            const job = await nleIpc.startExport(req);
            if (attachmentProject.current !== job.projectId) return;
            setRenderJobs((prev) => [job, ...prev.filter(item => item.id !== job.id)]);
            const latest = await nleIpc.listRenderJobs(job.projectId);
            if (attachmentProject.current === job.projectId) {
              setRenderJobs(prev => prev.map(item => {
                const current = latest.find(j => j.id === item.id);
                return current && !["queued", "running"].includes(current.status) ? current : item;
              }));
            }
          }}
          onCancelExport={async (jobId) => {
            await nleIpc.cancelExport(jobId);
          }}
          onClose={() => setShowExport(false)}
        />
      )}

      {showReviewPanel && (
        <Suspense fallback={null}>
          <ReviewPanel
            lang={language}
            project={project}
            playheadUs={playheadUs}
            selectedClipIds={selectedClipIds}
            onSeek={(us) => setPlayheadUs(us)}
            onProjectMutated={(fresh) => {
              if (attachmentProject.current !== fresh.id) return;
              saveRevision.current.value = fresh.revision;
              setProject(fresh);
              setTimeline(fresh.timeline);
              setSaveState("saved");
              setRenderJobs((prev) => prev);
            }}
            onClose={() => setShowReviewPanel(false)}
          />
        </Suspense>
      )}

      {showSettings && (
        <NleSettingsModal
          lang={language}
          perf={perf}
          onUpdatePerf={(next) => {
            setPerf(next);
            void nleIpc.setPerformanceSettings(next).catch(() => {});
          }}
          onClose={() => setShowSettings(false)}
        />
      )}

      {showPalette && (
        <CommandPaletteModal
          commands={([
            { id: "save", label: "Save Project", category: "Project", shortcut: "Ctrl+S", run: () => void handleSaveNow() },
            { id: "undo", label: "Undo", category: "Edit", shortcut: "Ctrl+Z", run: handleUndo },
            { id: "redo", label: "Redo", category: "Edit", shortcut: "Ctrl+Shift+Z", run: handleRedo },
            { id: "export", label: "Open Export Dialog", category: "Export", run: () => setShowExport(true) },
            { id: "ai-toggle", label: "Toggle AI Video Agent Panel", category: "AI", run: () => setShowAiPanel((v) => !v) },
            { id: "review-toggle", label: "Toggle AI Review Panel", category: "AI", run: () => setShowReviewPanel((v) => !v) },
            { id: "settings", label: "Open Editor Settings", category: "System", run: () => setShowSettings(true) },
            { id: "set-in", label: "Set Timeline In Point", category: "Timeline", shortcut: "I", run: () => commitTimeline({ ...timeline, inPointUs: playheadUs }) },
            { id: "set-out", label: "Set Timeline Out Point", category: "Timeline", shortcut: "O", run: () => commitTimeline({ ...timeline, outPointUs: playheadUs }) },
            { id: "marker", label: "Add Marker at Playhead", category: "Timeline", shortcut: "M", run: () => commitTimeline({ ...timeline, markers: [...timeline.markers, { id: crypto.randomUUID(), timeUs: playheadUs, label: "Marker", color: "#C84435", markerType: "note" }] }) },
            { id: "aspect-916", label: "Convert Canvas to 9:16 Vertical", category: "Canvas", run: () => commitTimeline({ ...timeline, width: 1080, height: 1920, aspectPreset: "9:16" }) },
            { id: "aspect-169", label: "Convert Canvas to 16:9 Landscape", category: "Canvas", run: () => commitTimeline({ ...timeline, width: 1920, height: 1080, aspectPreset: "16:9" }) },
            { id: "snap", label: "Toggle Timeline Snapping", category: "Timeline", shortcut: "N", run: () => setSnapEnabled((v) => !v) },
          ] satisfies PaletteCommand[])}
          onClose={() => setShowPalette(false)}
        />
      )}
    </div>
  );
};
