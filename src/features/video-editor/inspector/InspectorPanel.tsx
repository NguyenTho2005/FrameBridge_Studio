import React, { useState } from "react";
import { Plus, RotateCcw, Trash2 } from "lucide-react";
import { EFFECTS } from "../effects/catalog";
import { nleT, type NleLang } from "../i18n/nleTranslations";
import { exportSrtClient, exportVttClient } from "../subtitles/parser";
import type {
  BlendMode,
  ClipColorGrade,
  EasingKind,
  MaskShape,
  NleClip,
  SubtitleCue,
  TimeUs,
} from "../types";

interface InspectorPanelProps {
  lang: NleLang;
  clip: NleClip | null;
  playheadUs: TimeUs;
  onUpdateClip: (patch: Partial<NleClip>) => void;
  onPickLut: () => Promise<string | null>;
  onImportSubtitle: () => Promise<SubtitleCue[]>;
}

const NEUTRAL_COLOR: Partial<ClipColorGrade> = {
  exposure: 0,
  brightness: 0,
  contrast: 0,
  saturation: 1,
  temperature: 0,
  tint: 0,
  highlights: 0,
  shadows: 0,
  whites: 0,
  blacks: 0,
  sharpen: 0,
  vignette: 0,
  hueShiftDeg: 0,
  lutPath: null,
};

export const InspectorPanel: React.FC<InspectorPanelProps> = ({
  lang,
  clip,
  playheadUs,
  onUpdateClip,
  onPickLut,
  onImportSubtitle,
}) => {
  const [tab, setTab] = useState<
    "video" | "speed" | "color" | "mask" | "effects" | "keyframes" | "audio" | "text" | "subtitles"
  >("video");

  if (!clip) {
    return (
      <aside className="nle-panel">
        <div className="nle-preview-top">
          <span className="nle-section-title">{nleT(lang, "inspectorTitle")}</span>
        </div>
        <div className="nle-inspector-body">
          <p className="muted" style={{ fontSize: 12 }}>{nleT(lang, "noSelection")}</p>
        </div>
      </aside>
    );
  }

  const tabs: Array<[typeof tab, string]> =
    clip.kind === "text"
      ? [["text", nleT(lang, "tabText")], ["video", nleT(lang, "tabVideo")], ["keyframes", nleT(lang, "tabKeyframes")]]
      : clip.kind === "subtitle"
        ? [["subtitles", nleT(lang, "tabSubtitles")], ["text", nleT(lang, "tabText")]]
        : clip.kind === "audio"
          ? [["audio", nleT(lang, "tabAudio")], ["speed", nleT(lang, "tabSpeed")], ["keyframes", nleT(lang, "tabKeyframes")]]
          : [
              ["video", nleT(lang, "tabVideo")],
              ["speed", nleT(lang, "tabSpeed")],
              ["color", nleT(lang, "tabColor")],
              ["mask", nleT(lang, "tabMask")],
              ["effects", nleT(lang, "tabEffects")],
              ["keyframes", nleT(lang, "tabKeyframes")],
              ["audio", nleT(lang, "tabAudio")],
            ];

  const activeTab = tabs.some(([id]) => id === tab) ? tab : tabs[0][0];

  const relUs = Math.max(0, Math.min(clip.durationUs, playheadUs - clip.startUs));

  const addKeyframe = (property: string, value: number, easing: EasingKind = "linear") => {
    const existing = clip.keyframes.find((k) => k.property === property);
    const kf = { id: crypto.randomUUID(), timeUs: relUs, value, easing, bezier: null };
    const nextTracks = existing
      ? clip.keyframes.map((t) =>
          t.property === property ? { ...t, keyframes: [...t.keyframes, kf].sort((a, b) => a.timeUs - b.timeUs) } : t
        )
      : [...clip.keyframes, { property, loopMode: "none" as const, keyframes: [kf] }];
    onUpdateClip({ keyframes: nextTracks });
  };

  const slider = (
    label: string,
    value: number,
    min: number,
    max: number,
    step: number,
    onChange: (v: number) => void,
    unit = ""
  ) => (
    <div className="nle-field">
      <div className="nle-field-row">
        <span>{label}</span>
        <span style={{ fontFamily: "var(--font-mono)" }}>{value.toFixed(step < 0.1 ? 2 : 1)}{unit}</span>
      </div>
      <input
        type="range"
        min={min}
        max={max}
        step={step}
        value={value}
        onChange={(e) => onChange(Number(e.target.value))}
      />
    </div>
  );

  return (
    <aside className="nle-panel">
      <div className="nle-preview-top">
        <span className="nle-section-title" style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
          {clip.name}
        </span>
      </div>
      <div className="nle-inspector-tabs">
        {tabs.map(([id, label]) => (
          <button
            key={id}
            className={`nle-btn-ghost ${activeTab === id ? "active" : ""}`}
            onClick={() => setTab(id)}
          >
            {label}
          </button>
        ))}
      </div>

      <div className="nle-inspector-body">
        {activeTab === "video" && (
          <>
            {slider(`${nleT(lang, "position")} X`, clip.transform.x, -1, 1, 0.01, (v) =>
              onUpdateClip({ transform: { ...clip.transform, x: v } })
            )}
            {slider(`${nleT(lang, "position")} Y`, clip.transform.y, -1, 1, 0.01, (v) =>
              onUpdateClip({ transform: { ...clip.transform, y: v } })
            )}
            {slider(nleT(lang, "scale"), clip.transform.scaleX, 0.1, 4, 0.05, (v) =>
              onUpdateClip({ transform: { ...clip.transform, scaleX: v, scaleY: v } }), "×"
            )}
            {slider(nleT(lang, "rotation"), clip.transform.rotationDeg, -180, 180, 1, (v) =>
              onUpdateClip({ transform: { ...clip.transform, rotationDeg: v } }), "°"
            )}
            {slider(nleT(lang, "opacity"), clip.opacity, 0, 1, 0.02, (v) => onUpdateClip({ opacity: v }))}

            <div className="nle-field">
              <div className="nle-field-row"><span>{nleT(lang, "blendMode")}</span></div>
              <select
                value={clip.blendMode}
                onChange={(e) => onUpdateClip({ blendMode: e.target.value as BlendMode })}
              >
                {(["normal", "multiply", "screen", "overlay", "darken", "lighten", "add", "softLight"] as BlendMode[]).map((m) => (
                  <option key={m} value={m}>{m}</option>
                ))}
              </select>
            </div>

            <div className="nle-grid-2">
              <button
                className={`nle-btn-secondary ${clip.flipH ? "active" : ""}`}
                onClick={() => onUpdateClip({ flipH: !clip.flipH })}
              >
                {nleT(lang, "flipH")}
              </button>
              <button
                className={`nle-btn-secondary ${clip.flipV ? "active" : ""}`}
                onClick={() => onUpdateClip({ flipV: !clip.flipV })}
              >
                {nleT(lang, "flipV")}
              </button>
            </div>

            {slider(`${nleT(lang, "crop")} L`, clip.crop.left, 0, 0.4, 0.01, (v) => onUpdateClip({ crop: { ...clip.crop, left: v } }))}
            {slider(`${nleT(lang, "crop")} R`, clip.crop.right, 0, 0.4, 0.01, (v) => onUpdateClip({ crop: { ...clip.crop, right: v } }))}
            {slider(`${nleT(lang, "crop")} T`, clip.crop.top, 0, 0.4, 0.01, (v) => onUpdateClip({ crop: { ...clip.crop, top: v } }))}
            {slider(`${nleT(lang, "crop")} B`, clip.crop.bottom, 0, 0.4, 0.01, (v) => onUpdateClip({ crop: { ...clip.crop, bottom: v } }))}
          </>
        )}

        {activeTab === "speed" && (
          <>
            {slider(nleT(lang, "speed"), clip.speed, 0.25, 4, 0.05, (v) => onUpdateClip({ speed: v }), "×")}
            <label className="nle-field-row" style={{ cursor: "pointer" }}>
              <span>{nleT(lang, "preservePitch")}</span>
              <input
                type="checkbox"
                checked={clip.audio.preservePitch}
                onChange={(e) => onUpdateClip({ audio: { ...clip.audio, preservePitch: e.target.checked } })}
              />
            </label>
            <label className="nle-field-row" style={{ cursor: "pointer" }}>
              <span>{nleT(lang, "reverse")}</span>
              <input
                type="checkbox"
                checked={clip.reverse}
                onChange={(e) => onUpdateClip({ reverse: e.target.checked })}
              />
            </label>
            <button
              className="nle-btn-secondary"
              onClick={() =>
                onUpdateClip({
                  freezeFrameUs: clip.freezeFrameUs === null ? relUs : null,
                })
              }
            >
              {clip.freezeFrameUs === null ? nleT(lang, "freezeFrame") : "Unfreeze Frame"}
            </button>
          </>
        )}

        {activeTab === "color" && (
          <>
            <div className="nle-grid-2">
              <button className="nle-btn-secondary" onClick={() => onUpdateClip({ color: { ...clip.color, ...NEUTRAL_COLOR } })}>
                <RotateCcw size={12} /> {nleT(lang, "resetColor")}
              </button>
              <button
                className="nle-btn-secondary"
                onClick={async () => {
                  const p = await onPickLut();
                  if (p) onUpdateClip({ color: { ...clip.color, lutPath: p, lutIntensity: 1 } });
                }}
              >
                {nleT(lang, "importLut")}
              </button>
            </div>
            {clip.color.lutPath && <span className="nle-chip ok" title={clip.color.lutPath}>LUT active</span>}
            {slider(nleT(lang, "exposure"), clip.color.exposure, -2, 2, 0.05, (v) => onUpdateClip({ color: { ...clip.color, exposure: v } }))}
            {slider(nleT(lang, "brightness"), clip.color.brightness, -1, 1, 0.02, (v) => onUpdateClip({ color: { ...clip.color, brightness: v } }))}
            {slider(nleT(lang, "contrast"), clip.color.contrast, -1, 1, 0.02, (v) => onUpdateClip({ color: { ...clip.color, contrast: v } }))}
            {slider(nleT(lang, "saturation"), clip.color.saturation, 0, 3, 0.05, (v) => onUpdateClip({ color: { ...clip.color, saturation: v } }))}
            {slider(nleT(lang, "temperature"), clip.color.temperature, -1, 1, 0.02, (v) => onUpdateClip({ color: { ...clip.color, temperature: v } }))}
            {slider(nleT(lang, "tint"), clip.color.tint, -1, 1, 0.02, (v) => onUpdateClip({ color: { ...clip.color, tint: v } }))}
            {slider(nleT(lang, "highlights"), clip.color.highlights, -1, 1, 0.02, (v) => onUpdateClip({ color: { ...clip.color, highlights: v } }))}
            {slider(nleT(lang, "shadows"), clip.color.shadows, -1, 1, 0.02, (v) => onUpdateClip({ color: { ...clip.color, shadows: v } }))}
            {slider(nleT(lang, "sharpen"), clip.color.sharpen, 0, 2, 0.05, (v) => onUpdateClip({ color: { ...clip.color, sharpen: v } }))}
            {slider(nleT(lang, "vignette"), clip.color.vignette, 0, 1, 0.02, (v) => onUpdateClip({ color: { ...clip.color, vignette: v } }))}
          </>
        )}

        {activeTab === "mask" && (
          <>
            <div className="nle-grid-2">
              {(["rectangle", "circle", "linear"] as MaskShape[]).map((shape) => (
                <button
                  key={shape}
                  className="nle-btn-secondary"
                  onClick={() =>
                    onUpdateClip({
                      masks: [
                        ...clip.masks,
                        {
                          id: crypto.randomUUID(),
                          shape,
                          enabled: true,
                          x: 0.5,
                          y: 0.5,
                          width: 0.7,
                          height: 0.7,
                          rotationDeg: 0,
                          feather: 0.05,
                          expansion: 0,
                          invert: false,
                          points: [],
                        },
                      ],
                    })
                  }
                >
                  + {shape}
                </button>
              ))}
            </div>
            {clip.masks.map((m) => (
              <div key={m.id} className="nle-asset-card" style={{ flexDirection: "column", alignItems: "stretch" }}>
                <div className="nle-field-row">
                  <strong>{m.shape}</strong>
                  <button
                    className="nle-icon-btn"
                    onClick={() => onUpdateClip({ masks: clip.masks.filter((x) => x.id !== m.id) })}
                  >
                    <Trash2 size={12} />
                  </button>
                </div>
                {slider("Width", m.width, 0.05, 1.5, 0.02, (v) =>
                  onUpdateClip({ masks: clip.masks.map((x) => (x.id === m.id ? { ...x, width: v } : x)) })
                )}
                {slider("Feather", m.feather, 0, 1, 0.02, (v) =>
                  onUpdateClip({ masks: clip.masks.map((x) => (x.id === m.id ? { ...x, feather: v } : x)) })
                )}
              </div>
            ))}
            <span className="nle-divider" style={{ width: "100%", height: 1 }} />
            <label className="nle-field-row">
              <span>{nleT(lang, "chromaKey")}</span>
              <input
                type="checkbox"
                checked={clip.chromaKey.enabled}
                onChange={(e) => onUpdateClip({ chromaKey: { ...clip.chromaKey, enabled: e.target.checked } })}
              />
            </label>
            {clip.chromaKey.enabled && (
              <>
                <input
                  type="color"
                  value={clip.chromaKey.colorHex}
                  onChange={(e) => onUpdateClip({ chromaKey: { ...clip.chromaKey, colorHex: e.target.value } })}
                />
                {slider("Tolerance", clip.chromaKey.tolerance, 0.02, 0.6, 0.01, (v) =>
                  onUpdateClip({ chromaKey: { ...clip.chromaKey, tolerance: v } })
                )}
                {slider("Spill", clip.chromaKey.spillSuppression, 0, 1, 0.02, (v) =>
                  onUpdateClip({ chromaKey: { ...clip.chromaKey, spillSuppression: v } })
                )}
              </>
            )}
            <label className="nle-field-row">
              <span>{nleT(lang, "lumaKey")}</span>
              <input
                type="checkbox"
                checked={clip.lumaKey.enabled}
                onChange={(e) => onUpdateClip({ lumaKey: { ...clip.lumaKey, enabled: e.target.checked } })}
              />
            </label>
          </>
        )}

        {activeTab === "effects" && (
          <>
            {clip.effects.length === 0 && <p className="muted" style={{ fontSize: 11 }}>No effects applied yet. Add from the left Effects tab.</p>}
            {clip.effects.map((fx) => {
              const spec = EFFECTS.find((e) => e.id === fx.effectId);
              return (
                <div key={fx.id} className="nle-asset-card" style={{ flexDirection: "column", alignItems: "stretch" }}>
                  <div className="nle-field-row">
                    <strong>{lang === "vi" ? spec?.nameVi ?? fx.effectId : spec?.name ?? fx.effectId}</strong>
                    <div style={{ display: "flex", gap: 4 }}>
                      <input
                        type="checkbox"
                        checked={fx.enabled}
                        onChange={(e) =>
                          onUpdateClip({
                            effects: clip.effects.map((x) => (x.id === fx.id ? { ...x, enabled: e.target.checked } : x)),
                          })
                        }
                      />
                      <button
                        className="nle-icon-btn"
                        onClick={() => onUpdateClip({ effects: clip.effects.filter((x) => x.id !== fx.id) })}
                      >
                        <Trash2 size={12} />
                      </button>
                    </div>
                  </div>
                  {slider("Intensity", fx.intensity, 0, 1, 0.02, (v) =>
                    onUpdateClip({
                      effects: clip.effects.map((x) => (x.id === fx.id ? { ...x, intensity: v } : x)),
                    })
                  )}
                </div>
              );
            })}
          </>
        )}

        {activeTab === "keyframes" && (
          <>
            <div className="nle-grid-2">
              <button className="nle-btn-secondary" onClick={() => addKeyframe("opacity", clip.opacity, "easeInOut")}>
                <Plus size={11} /> Opacity
              </button>
              <button className="nle-btn-secondary" onClick={() => addKeyframe("scale", clip.transform.scaleX, "easeOut")}>
                <Plus size={11} /> Scale
              </button>
              <button className="nle-btn-secondary" onClick={() => addKeyframe("x", clip.transform.x, "bezier")}>
                <Plus size={11} /> Pos X
              </button>
              <button className="nle-btn-secondary" onClick={() => addKeyframe("volume", clip.audio.volume, "linear")}>
                <Plus size={11} /> Volume
              </button>
            </div>
            {clip.keyframes.map((kt) => (
              <div key={kt.property} className="nle-asset-card" style={{ flexDirection: "column", alignItems: "stretch" }}>
                <div className="nle-field-row">
                  <strong>{kt.property} ({kt.keyframes.length})</strong>
                  <button
                    className="nle-icon-btn"
                    onClick={() => onUpdateClip({ keyframes: clip.keyframes.filter((x) => x.property !== kt.property) })}
                  >
                    <Trash2 size={11} />
                  </button>
                </div>
                {kt.keyframes.map((kf) => (
                  <div key={kf.id} className="nle-field-row" style={{ fontFamily: "var(--font-mono)", fontSize: 10 }}>
                    <span>{(kf.timeUs / 1_000_000).toFixed(2)}s</span>
                    <span>{kf.value.toFixed(2)} ({kf.easing})</span>
                  </div>
                ))}
              </div>
            ))}
          </>
        )}

        {activeTab === "audio" && (
          <>
            {slider(nleT(lang, "volume"), clip.audio.volume, 0, 2, 0.05, (v) =>
              onUpdateClip({ audio: { ...clip.audio, volume: v } }), "×"
            )}
            {slider(nleT(lang, "pan"), clip.audio.pan, -1, 1, 0.05, (v) =>
              onUpdateClip({ audio: { ...clip.audio, pan: v } })
            )}
            {slider(nleT(lang, "fadeIn"), clip.audio.fadeInUs / 1_000_000, 0, 3, 0.1, (v) =>
              onUpdateClip({ audio: { ...clip.audio, fadeInUs: Math.round(v * 1_000_000) } }), "s"
            )}
            {slider(nleT(lang, "fadeOut"), clip.audio.fadeOutUs / 1_000_000, 0, 3, 0.1, (v) =>
              onUpdateClip({ audio: { ...clip.audio, fadeOutUs: Math.round(v * 1_000_000) } }), "s"
            )}
            {slider(nleT(lang, "eqLow"), clip.audio.eqLowDb, -12, 12, 0.5, (v) =>
              onUpdateClip({ audio: { ...clip.audio, eqLowDb: v } }), "dB"
            )}
            {slider(nleT(lang, "eqMid"), clip.audio.eqMidDb, -12, 12, 0.5, (v) =>
              onUpdateClip({ audio: { ...clip.audio, eqMidDb: v } }), "dB"
            )}
            {slider(nleT(lang, "eqHigh"), clip.audio.eqHighDb, -12, 12, 0.5, (v) =>
              onUpdateClip({ audio: { ...clip.audio, eqHighDb: v } }), "dB"
            )}
            {slider(nleT(lang, "noiseReduction"), clip.audio.noiseReduction, 0, 1, 0.05, (v) =>
              onUpdateClip({ audio: { ...clip.audio, noiseReduction: v } })
            )}
            <label className="nle-field-row">
              <span>{nleT(lang, "voiceEnhance")}</span>
              <input
                type="checkbox"
                checked={clip.audio.voiceEnhance}
                onChange={(e) => onUpdateClip({ audio: { ...clip.audio, voiceEnhance: e.target.checked } })}
              />
            </label>
            <label className="nle-field-row">
              <span>{nleT(lang, "compressor")}</span>
              <input
                type="checkbox"
                checked={clip.audio.compressorEnabled}
                onChange={(e) => onUpdateClip({ audio: { ...clip.audio, compressorEnabled: e.target.checked } })}
              />
            </label>
            <button
              className="nle-btn-secondary"
              onClick={() =>
                onUpdateClip({
                  audio: { ...clip.audio, normalizeLufs: clip.audio.normalizeLufs === null ? -14 : null },
                })
              }
            >
              {nleT(lang, "normalizeLufs")}: {clip.audio.normalizeLufs !== null ? "ON" : "OFF"}
            </button>
          </>
        )}

        {activeTab === "text" && clip.text && (
          <>
            <div className="nle-field">
              <div className="nle-field-row"><span>{nleT(lang, "textContent")}</span></div>
              <textarea
                rows={3}
                value={clip.text.content}
                onChange={(e) => onUpdateClip({ text: { ...clip.text!, content: e.target.value } })}
              />
            </div>
            <div className="nle-field">
              <div className="nle-field-row"><span>{nleT(lang, "fontFamily")}</span></div>
              <select
                value={clip.text.fontFamily}
                onChange={(e) => onUpdateClip({ text: { ...clip.text!, fontFamily: e.target.value } })}
              >
                <option value="Noto Sans">Noto Sans (Vietnamese)</option>
                <option value="DejaVu Sans">DejaVu Sans</option>
                <option value="Liberation Mono">Liberation Mono</option>
              </select>
            </div>
            {slider(nleT(lang, "fontSize"), clip.text.fontSize, 18, 160, 2, (v) =>
              onUpdateClip({ text: { ...clip.text!, fontSize: v } }), "px"
            )}
            <div className="nle-field-row">
              <span>Color</span>
              <input
                type="color"
                value={clip.text.color}
                onChange={(e) => onUpdateClip({ text: { ...clip.text!, color: e.target.value } })}
              />
            </div>
            <div className="nle-field">
              <div className="nle-field-row"><span>{nleT(lang, "animation")}</span></div>
              <select
                value={clip.text.animationPreset}
                onChange={(e) => onUpdateClip({ text: { ...clip.text!, animationPreset: e.target.value } })}
              >
                <option value="none">None</option>
                <option value="fade">Fade</option>
                <option value="pop">Pop-up</option>
                <option value="bounce">Bounce</option>
                <option value="slide">Slide</option>
                <option value="typewriter">Typewriter</option>
                <option value="karaoke">Karaoke</option>
              </select>
            </div>
          </>
        )}

        {activeTab === "subtitles" && (
          <>
            <div className="nle-grid-2">
              <button
                className="nle-btn-secondary"
                onClick={async () => {
                  const cues = await onImportSubtitle();
                  if (cues.length) onUpdateClip({ subtitles: cues });
                }}
              >
                {nleT(lang, "importSubtitles")}
              </button>
              <button
                className="nle-btn-secondary"
                onClick={() =>
                  onUpdateClip({
                    subtitles: [
                      ...clip.subtitles,
                      {
                        id: crypto.randomUUID(),
                        startUs: 0,
                        endUs: 2_000_000,
                        text: "Phụ đề mới",
                        speaker: null,
                        words: [],
                      },
                    ],
                  })
                }
              >
                + Cue
              </button>
            </div>
            <div className="nle-grid-2">
              <button
                className="nle-btn-ghost"
                onClick={() => {
                  const blob = new Blob([exportSrtClient(clip.subtitles)], { type: "text/plain" });
                  const a = document.createElement("a");
                  a.href = URL.createObjectURL(blob);
                  a.download = "subtitles.srt";
                  a.click();
                  URL.revokeObjectURL(a.href);
                }}
              >
                {nleT(lang, "exportSrt")}
              </button>
              <button
                className="nle-btn-ghost"
                onClick={() => {
                  const blob = new Blob([exportVttClient(clip.subtitles)], { type: "text/vtt" });
                  const a = document.createElement("a");
                  a.href = URL.createObjectURL(blob);
                  a.download = "subtitles.vtt";
                  a.click();
                  URL.revokeObjectURL(a.href);
                }}
              >
                {nleT(lang, "exportVtt")}
              </button>
            </div>
            <div className="nle-grid-2">
              <button
                className="nle-btn-ghost"
                onClick={() => {
                  const meta = clip.assMeta;
                  const fmtTime = (us: number) => {
                    const cs = Math.max(0, Math.floor(us / 10_000));
                    const h = Math.floor(cs / 360_000);
                    const m = Math.floor((cs % 360_000) / 6_000);
                    const s = Math.floor((cs % 6_000) / 100);
                    const c = cs % 100;
                    const p = (n: number) => String(n).padStart(2, "0");
                    return `${h}:${p(m)}:${p(s)}.${p(c)}`;
                  };
                  const info = meta?.scriptInfoRaw?.trim() || "ScriptType: v4.00+\nPlayResX: 1920\nPlayResY: 1080\nScaledBorderAndShadow: yes";
                  const styles = meta?.stylesRaw?.trim() || "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Noto Sans,48,&H00FFFFFF,&H0049FFD5,&H00171717,&H99000000,-1,0,0,0,100,100,0,0,1,2.5,1.5,2,36,36,72,1";
                  const events = clip.subtitles.map((cue) => {
                    const st = cue.styleName ?? "Default";
                    const name = cue.speaker ?? "";
                    const body = cue.rawAssText ?? `${cue.assOverridePrefix ?? ""}${cue.text.replace(/\n/g, "\\N")}`;
                    return `Dialogue: ${cue.layer ?? 0},${fmtTime(cue.startUs)},${fmtTime(cue.endUs)},${st},${name},${cue.marginL ?? 0},${cue.marginR ?? 0},${cue.marginV ?? 0},${cue.effect ?? ""},${body}`;
                  }).join("\n");
                  const ass = `[Script Info]\n${info}\n\n[V4+ Styles]\n${styles}\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n${events}\n`;
                  const blob = new Blob([ass], { type: "text/x-ssa;charset=utf-8" });
                  const a = document.createElement("a");
                  a.href = URL.createObjectURL(blob);
                  a.download = "subtitles.ass";
                  a.click();
                  URL.revokeObjectURL(a.href);
                }}
              >
                Export ASS
              </button>
              <div style={{ display: "flex", gap: 3 }}>
                <button
                  className="nle-btn-ghost"
                  style={{ flex: 1, padding: "2px 4px", fontSize: 10 }}
                  title="Shift all cues -100ms"
                  onClick={() =>
                    onUpdateClip({
                      subtitles: clip.subtitles.map((c) => ({
                        ...c,
                        startUs: Math.max(0, c.startUs - 100_000),
                        endUs: Math.max(100_000, c.endUs - 100_000),
                      })),
                    })
                  }
                >
                  -0.1s
                </button>
                <button
                  className="nle-btn-ghost"
                  style={{ flex: 1, padding: "2px 4px", fontSize: 10 }}
                  title="Shift all cues +100ms"
                  onClick={() =>
                    onUpdateClip({
                      subtitles: clip.subtitles.map((c) => ({
                        ...c,
                        startUs: c.startUs + 100_000,
                        endUs: c.endUs + 100_000,
                      })),
                    })
                  }
                >
                  +0.1s
                </button>
              </div>
            </div>
            {clip.subtitles.map((cue, idx) => (
              <div key={cue.id} className="nle-asset-card" style={{ flexDirection: "column", alignItems: "stretch", gap: 4 }}>
                <div className="nle-field-row" style={{ fontSize: 10, fontFamily: "var(--font-mono)" }}>
                  <span>#{idx + 1} · {(cue.startUs / 1_000_000).toFixed(2)}s → {(cue.endUs / 1_000_000).toFixed(2)}s</span>
                  <div style={{ display: "flex", gap: 3 }}>
                    {cue.styleName && <span className="nle-chip">{cue.styleName}</span>}
                    {cue.isDrawing && <span className="nle-chip warn">draw</span>}
                    {cue.isDuplicateLayer && <span className="nle-chip warn">dup</span>}
                    <button
                      className="nle-icon-btn"
                      title="Delete cue"
                      onClick={() =>
                        onUpdateClip({ subtitles: clip.subtitles.filter((c) => c.id !== cue.id) })
                      }
                    >
                      <Trash2 size={10} />
                    </button>
                  </div>
                </div>
                <input
                  type="text"
                  value={cue.text}
                  onChange={(e) =>
                    onUpdateClip({
                      subtitles: clip.subtitles.map((c) => (c.id === cue.id ? { ...c, text: e.target.value } : c)),
                    })
                  }
                />
              </div>
            ))}
          </>
        )}
      </div>
    </aside>
  );
};
