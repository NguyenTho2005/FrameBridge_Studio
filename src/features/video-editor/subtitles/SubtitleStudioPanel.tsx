import React, { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { isTauri } from "@tauri-apps/api/core";
import {
  Captions,
  ChevronDown,
  ChevronUp,
  ClipboardPaste,
  Flame,
  FolderOpen,
  Mic,
  Plus,
  Square,
  Upload,
  Volume2,
} from "lucide-react";
import { ipc } from "../../../lib/ipc";
import type { TtsDiscoveredProvider, TtsProviderConfig, TtsVoice } from "../../../types";
import type { NleLang } from "../i18n/nleTranslations";
import type { AssDocumentMeta, NleMediaAsset, SubtitleCue, SubtitleParseReport, TimeUs } from "../types";

export interface GeneratedVoiceBundle {
  combinedAsset: NleMediaAsset;
  segmentAssets: NleMediaAsset[];
  updatedCues: SubtitleCue[];
  alignmentMode: string;
  placement: "combined" | "per_cue";
  segments: Array<{
    cueId: string;
    alignedStartUs: TimeUs;
    alignedEndUs: TimeUs;
    spokenText: string;
    audioPath: string;
  }>;
  warnings: string[];
}

interface SubtitleStudioPanelProps {
  lang: NleLang;
  projectId: string | null;
  activeCues: SubtitleCue[];
  activeAssMeta: AssDocumentMeta | null;
  onAddEmptySubtitle: () => void;
  onImportReport: (report: SubtitleParseReport, sourceName: string) => void;
  onVoiceGenerated: (bundle: GeneratedVoiceBundle) => void;
  onBurnSubtitlesAndVoice: () => Promise<void>;
  nleIpc: {
    pickPaths: (folder: boolean) => Promise<string[]>;
    importSubtitleFile: (filePath: string) => Promise<SubtitleParseReport>;
    importSubtitleText: (text: string, hint?: string) => Promise<SubtitleParseReport>;
    readClipboardSubtitle: () => Promise<
      | { kind: "files"; items: Array<{ sourcePath: string; filename: string; report: SubtitleParseReport }>; errors: string[] }
      | { kind: "text"; report: SubtitleParseReport }
      | { kind: "empty" }
    >;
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
      includeDuplicateLayers?: boolean;
      outputFormat?: "wav" | "mp3";
      cues: SubtitleCue[];
      assMeta?: AssDocumentMeta | null;
    }) => Promise<{
      result: {
        jobId: string;
        alignmentMode: string;
        totalDurationMs: number;
        updatedCues: SubtitleCue[];
        skippedEventIds: string[];
        warnings: string[];
        segments: Array<{
          cueId: string;
          alignedStartUs: TimeUs;
          alignedEndUs: TimeUs;
          spokenText: string;
          audioPath: string;
        }>;
      };
      combinedAsset: NleMediaAsset;
      segmentAssets: NleMediaAsset[];
    }>;
  };
}

const COPY = {
  en: {
    title: "Subtitles & Voiceover",
    addSub: "Add Subtitle",
    importFile: "Import SRT/ASS",
    pasteBtn: "Paste Subtitle",
    dropHint: "Drop .srt, .ass, .ssa or .vtt here (or Ctrl+V)",
    dropActive: "Release to import subtitle",
    voiceSection: "Generate Voice from Subtitles",
    provider: "TTS Provider",
    voice: "Voice",
    timingMode: "Timing Mode",
    modePreserve: "A · Preserve Subtitle",
    modeVoice: "B · Voice-Driven",
    modeHybrid: "C · Hybrid",
    placement: "Timeline Clips",
    combined: "Combined narration",
    perCue: "Per-cue segments",
    includeDups: "Include duplicate layers",
    genVoice: "Generate Voice",
    burnBtn: "Generate Voice + Burn Subtitles",
    cancel: "Cancel",
    preview: "Preview Voice",
    events: "events",
  },
  vi: {
    title: "Phụ đề & Lồng tiếng",
    addSub: "Thêm phụ đề",
    importFile: "Nhập SRT/ASS",
    pasteBtn: "Dán phụ đề",
    dropHint: "Thả .srt, .ass, .ssa, .vtt vào đây (hoặc Ctrl+V)",
    dropActive: "Thả để nhập phụ đề",
    voiceSection: "Tạo voice từ phụ đề",
    provider: "Nhà cung cấp TTS",
    voice: "Giọng đọc",
    timingMode: "Chế độ đồng bộ",
    modePreserve: "A · Giữ thời gian phụ đề",
    modeVoice: "B · Theo độ dài giọng đọc",
    modeHybrid: "C · Kết hợp (Hybrid)",
    placement: "Clip âm thanh",
    combined: "1 clip gộp",
    perCue: "Từng câu riêng lẻ",
    includeDups: "Đọc cả lớp trùng lặp",
    genVoice: "Tạo voice từ phụ đề",
    burnBtn: "Tạo voice + Ghi phụ đề vào video",
    cancel: "Hủy",
    preview: "Nghe thử",
    events: "dòng",
  },
};

export const SubtitleStudioPanel: React.FC<SubtitleStudioPanelProps> = ({
  lang,
  projectId,
  activeCues,
  activeAssMeta,
  onAddEmptySubtitle,
  onImportReport,
  onVoiceGenerated,
  onBurnSubtitlesAndVoice,
  nleIpc,
}) => {
  const c = COPY[lang];
  const dropZoneRef = useRef<HTMLDivElement>(null);
  const [dragOver, setDragOver] = useState(false);
  const [lastReport, setLastReport] = useState<SubtitleParseReport | null>(null);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [showVoice, setShowVoice] = useState(true);
  const [providers, setProviders] = useState<Array<{ id: string; label: string }>>([]);
  const [providerId, setProviderId] = useState("");
  const [voices, setVoices] = useState<TtsVoice[]>([]);
  const [voiceId, setVoiceId] = useState("");
  const [timingMode, setTimingMode] = useState<"preserve_subtitle" | "voice_driven" | "hybrid">("voice_driven");
  const [placement, setPlacement] = useState<"combined" | "per_cue">("per_cue");
  const [includeDups, setIncludeDups] = useState(false);
  const [busy, setBusy] = useState(false);
  const [progressText, setProgressText] = useState<string | null>(null);
  const [activeJobId, setActiveJobId] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    void Promise.all([ipc.ttsListProviders(), ipc.ttsDiscoverProviders()])
      .then(([saved, disc]: [TtsProviderConfig[], TtsDiscoveredProvider[]]) => {
        if (!alive) return;
        const opts = [
          ...saved.map((p) => ({ id: p.id, label: `${p.name} [${p.providerType}]` })),
          ...disc
            .filter((d) => !saved.some((p) => p.id === d.id))
            .map((d) => ({ id: d.id, label: `${d.name} (${d.status})` })),
        ];
        setProviders(opts);
        const def =
          saved.find((p) => p.isDefault)?.id ||
          disc.find((d) => d.status === "ready" || d.status === "running")?.id ||
          opts[0]?.id ||
          "";
        setProviderId((prev) => prev || def);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, []);

  useEffect(() => {
    if (!providerId) return;
    let alive = true;
    void ipc.ttsListVoices(providerId)
      .then((list) => {
        if (!alive) return;
        setVoices(list);
        if (list.length && !list.some((v) => v.id === voiceId)) {
          const vi = list.find((v) => v.language.toLowerCase().startsWith("vi"));
          setVoiceId((vi ?? list[0]).id);
        }
      })
      .catch(() => {
        if (alive) setVoices([]);
      });
    return () => {
      alive = false;
    };
  }, [providerId]);

  const ingestFilePath = useCallback(
    async (filePath: string) => {
      setErrorMsg(null);
      try {
        const rep = await nleIpc.importSubtitleFile(filePath);
        const name = filePath.split(/[\\/]/).pop() || "subtitle";
        setLastReport(rep);
        onImportReport(rep, name);
        setStatusMsg(
          `Imported ${rep.format.toUpperCase()} (${rep.eventCount} ${c.events}, ${rep.encoding})` +
            (rep.warnings.length ? ` · ${rep.warnings[0]}` : "")
        );
      } catch (e) {
        setErrorMsg(e instanceof Error ? e.message : String(e));
      }
    },
    [c.events, nleIpc, onImportReport]
  );

  // Native Tauri drag-and-drop scoped strictly to Subtitle drop-zone
  useEffect(() => {
    if (!isTauri()) return;
    let alive = true;
    let unlisten: (() => void) | undefined;
    let frame = 0;
    const hit = (pos: { x: number; y: number }) => {
      const target = document.elementFromPoint(pos.x, pos.y);
      return Boolean(target && dropZoneRef.current?.contains(target));
    };
    void getCurrentWebviewWindow()
      .onDragDropEvent(({ payload }) => {
        if (!alive) return;
        if (payload.type === "leave") {
          setDragOver(false);
          return;
        }
        if (payload.type === "drop") {
          setDragOver(false);
          if (hit(payload.position)) {
            const subPaths = payload.paths.filter((p) => /\.(srt|ass|ssa|vtt|txt)$/i.test(p));
            if (subPaths.length === 0) {
              setErrorMsg("Unsupported file type. Drop .srt, .ass, .ssa, or .vtt.");
              return;
            }
            for (const p of subPaths) {
              void ingestFilePath(p);
            }
          }
          return;
        }
        const pos = payload.position;
        if (!frame) {
          frame = requestAnimationFrame(() => {
            frame = 0;
            setDragOver(hit(pos));
          });
        }
      })
      .then((fn) => {
        if (alive) unlisten = fn;
        else fn();
      })
      .catch(() => {});
    return () => {
      alive = false;
      cancelAnimationFrame(frame);
      unlisten?.();
    };
  }, [ingestFilePath]);

  const handlePaste = useCallback(async () => {
    setErrorMsg(null);
    setStatusMsg(null);
    try {
      const res = await nleIpc.readClipboardSubtitle();
      if (res.kind === "files") {
        for (const item of res.items) {
          setLastReport(item.report);
          onImportReport(item.report, item.filename);
        }
        setStatusMsg(
          `Pasted ${res.items.length} subtitle file(s) from clipboard.` +
            (res.errors.length ? ` (${res.errors.join("; ")})` : "")
        );
      } else if (res.kind === "text") {
        setLastReport(res.report);
        onImportReport(res.report, `pasted.${res.report.format}`);
        setStatusMsg(`Pasted raw ${res.report.format.toUpperCase()} (${res.report.eventCount} ${c.events}).`);
      } else {
        setErrorMsg("Clipboard has no subtitle file or valid SRT/ASS/VTT text.");
      }
    } catch (e) {
      setErrorMsg(e instanceof Error ? e.message : String(e));
    }
  }, [c.events, nleIpc, onImportReport]);

  // Scoped Ctrl+V handler ONLY when the Subtitle panel itself has focus (never intercepts text inputs!)
  const handleKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const tag = (e.target as HTMLElement | null)?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "v") {
      e.preventDefault();
      e.stopPropagation();
      void handlePaste();
    }
  };

  const handleImportButton = async () => {
    setErrorMsg(null);
    try {
      const picked = await nleIpc.pickPaths(false);
      for (const p of picked) {
        await ingestFilePath(p);
      }
    } catch (e) {
      setErrorMsg(e instanceof Error ? e.message : String(e));
    }
  };

  const handleGenerateVoice = async (andBurn = false) => {
    if (!projectId) {
      setErrorMsg("Open or create a Video Editor project first.");
      return;
    }
    if (!activeCues.length) {
      setErrorMsg("Import or paste a subtitle file first.");
      return;
    }
    if (!providerId) {
      setErrorMsg("Select a TTS provider first.");
      return;
    }
    setBusy(true);
    setErrorMsg(null);
    setProgressText(lang === "vi" ? "Đang tạo giọng đọc…" : "Generating voiceover…");
    try {
      const out = await nleIpc.generateVoiceFromSubtitles({
        projectId,
        providerId,
        voiceId: voiceId || null,
        language: "vi-VN",
        timingMode,
        minGapMs: 200,
        includeDuplicateLayers: includeDups,
        outputFormat: "wav",
        cues: activeCues,
        assMeta: activeAssMeta,
      });
      setActiveJobId(out.result.jobId);
      onVoiceGenerated({
        combinedAsset: out.combinedAsset,
        segmentAssets: out.segmentAssets,
        updatedCues: out.result.updatedCues,
        alignmentMode: out.result.alignmentMode,
        placement,
        segments: out.result.segments,
        warnings: out.result.warnings,
      });
      setStatusMsg(
        `Voice ready: ${(out.result.totalDurationMs / 1000).toFixed(2)}s · ${out.result.segments.length} segs · timing=${out.result.alignmentMode}` +
          (out.result.skippedEventIds.length ? ` · skipped=${out.result.skippedEventIds.length}` : "")
      );
      if (andBurn) {
        setProgressText(lang === "vi" ? "Đang ghi phụ đề vào MP4…" : "Burning subtitles into MP4…");
        await onBurnSubtitlesAndVoice();
      }
    } catch (e) {
      setErrorMsg(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
      setProgressText(null);
      setActiveJobId(null);
    }
  };

  const totalDurSecs = activeCues.reduce((max, cue) => Math.max(max, cue.endUs), 0) / 1_000_000;

  return (
    <div
      ref={dropZoneRef}
      tabIndex={0}
      onKeyDown={handleKeyDown}
      data-testid="nle-subtitle-panel"
      style={{
        display: "flex",
        flexDirection: "column",
        gap: 8,
        outline: "none",
      }}
    >
      <div className="nle-section-title" style={{ display: "flex", alignItems: "center", gap: 6 }}>
        <Captions size={13} /> {c.title}
      </div>

      {/* Drop Zone with lightweight 120ms transform/opacity motion */}
      <div
        className="nle-subtitle-dropzone"
        data-active={dragOver}
        style={{
          border: `2px dashed ${dragOver ? "var(--accent)" : "var(--border-strong)"}`,
          borderRadius: 10,
          padding: "10px 8px",
          textAlign: "center",
          fontSize: 11,
          background: dragOver ? "var(--accent-tint)" : "var(--bg-input)",
          transform: dragOver ? "scale(1.015)" : "scale(1)",
          transition: "transform 120ms ease, background 120ms ease, border-color 120ms ease",
        }}
      >
        <Upload size={14} style={{ opacity: 0.8, marginBottom: 2 }} />
        <div>{dragOver ? c.dropActive : c.dropHint}</div>
      </div>

      <div className="nle-grid-2">
        <button className="nle-btn-secondary" onClick={() => void handleImportButton()} data-testid="sub-import-btn">
          <FolderOpen size={12} /> {c.importFile}
        </button>
        <button className="nle-btn-secondary" onClick={() => void handlePaste()} data-testid="sub-paste-btn">
          <ClipboardPaste size={12} /> {c.pasteBtn}
        </button>
      </div>
      <button className="nle-btn-ghost" onClick={onAddEmptySubtitle}>
        <Plus size={12} /> {c.addSub}
      </button>

      {/* Summary Badges */}
      {(activeCues.length > 0 || lastReport) && (
        <div style={{ display: "flex", flexWrap: "wrap", gap: 4, fontSize: 10 }}>
          <span className="nle-chip ok">
            {(activeAssMeta?.sourceFormat ?? lastReport?.format ?? "srt").toUpperCase()}
          </span>
          <span className="nle-chip">{activeCues.length} {c.events}</span>
          <span className="nle-chip">{totalDurSecs.toFixed(1)}s</span>
          {activeAssMeta?.styleNames?.length ? (
            <span className="nle-chip">{activeAssMeta.styleNames.length} styles</span>
          ) : null}
          {activeAssMeta?.missingFonts?.length ? (
            <span className="nle-chip warn" title={activeAssMeta.missingFonts.join(", ")}>
              font fallback: {activeAssMeta.fallbackFont}
            </span>
          ) : null}
        </div>
      )}

      {statusMsg && <div className="nle-chip ok" style={{ whiteSpace: "normal", fontSize: 10.5 }}>{statusMsg}</div>}
      {errorMsg && <div className="nle-chip warn" style={{ whiteSpace: "normal", fontSize: 10.5 }}>{errorMsg}</div>}

      {/* Collapsible Voiceover Generation Section */}
      <div className="nle-asset-card" style={{ flexDirection: "column", alignItems: "stretch", gap: 6 }}>
        <button
          className="nle-btn-ghost"
          style={{ justifyContent: "space-between", width: "100%", padding: "2px 4px" }}
          onClick={() => setShowVoice((v) => !v)}
        >
          <span style={{ display: "flex", alignItems: "center", gap: 5, fontWeight: 700, fontSize: 11 }}>
            <Mic size={12} /> {c.voiceSection}
          </span>
          {showVoice ? <ChevronUp size={12} /> : <ChevronDown size={12} />}
        </button>

        {showVoice && (
          <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
            <div className="nle-field">
              <div className="nle-field-row"><span>{c.provider}</span></div>
              <select value={providerId} onChange={(e) => setProviderId(e.target.value)} data-testid="sub-tts-provider">
                {providers.map((p) => (
                  <option key={p.id} value={p.id}>{p.label}</option>
                ))}
              </select>
            </div>
            <div className="nle-field">
              <div className="nle-field-row"><span>{c.voice}</span></div>
              {voices.length > 0 ? (
                <select value={voiceId} onChange={(e) => setVoiceId(e.target.value)} data-testid="sub-tts-voice">
                  {voices.map((v) => (
                    <option key={v.id} value={v.id}>{v.name} ({v.language})</option>
                  ))}
                </select>
              ) : (
                <input
                  type="text"
                  value={voiceId}
                  onChange={(e) => setVoiceId(e.target.value)}
                  placeholder="vi-VN-HoaiMyNeural / quangminh"
                />
              )}
            </div>
            <div className="nle-field">
              <div className="nle-field-row"><span>{c.timingMode}</span></div>
              <select
                value={timingMode}
                onChange={(e) => setTimingMode(e.target.value as typeof timingMode)}
              >
                <option value="voice_driven">{c.modeVoice}</option>
                <option value="preserve_subtitle">{c.modePreserve}</option>
                <option value="hybrid">{c.modeHybrid}</option>
              </select>
            </div>
            <div className="nle-field">
              <div className="nle-field-row"><span>{c.placement}</span></div>
              <select value={placement} onChange={(e) => setPlacement(e.target.value as typeof placement)}>
                <option value="per_cue">{c.perCue}</option>
                <option value="combined">{c.combined}</option>
              </select>
            </div>
            <label className="nle-field-row" style={{ fontSize: 10.5 }}>
              <span>{c.includeDups}</span>
              <input type="checkbox" checked={includeDups} onChange={(e) => setIncludeDups(e.target.checked)} />
            </label>

            {progressText && (
              <div className="nle-chip info" style={{ fontSize: 10.5 }}>{progressText}</div>
            )}

            <button
              className="nle-btn-primary"
              disabled={busy || !activeCues.length}
              onClick={() => void handleGenerateVoice(false)}
              data-testid="sub-gen-voice-btn"
            >
              <Volume2 size={12} /> {c.genVoice}
            </button>
            <button
              className="nle-btn-secondary"
              disabled={busy || !activeCues.length}
              onClick={() => void handleGenerateVoice(true)}
              data-testid="sub-burn-voice-btn"
            >
              <Flame size={12} /> {c.burnBtn}
            </button>
            {activeJobId && (
              <button className="nle-btn-ghost" onClick={() => void ipc.ttsCancelJob(activeJobId)}>
                <Square size={11} /> {c.cancel}
              </button>
            )}
          </div>
        )}
      </div>
    </div>
  );
};
