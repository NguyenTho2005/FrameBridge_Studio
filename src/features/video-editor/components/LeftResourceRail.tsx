import React, { useMemo, useState } from "react";
import {
  Captions,
  Film,
  FolderOpen,
  Image as ImageIcon,
  LayoutTemplate,
  Music,
  Palette,
  Plus,
  Search,
  Sparkles,
  Sticker,
  Type,
  Wand2,
  Zap,
} from "lucide-react";
import { EFFECTS, FILTER_PRESETS, type FilterPreset } from "../effects/catalog";
import { ORIGINAL_GRAPHICS, type OriginalGraphicItem } from "../graphics/catalog";
import { nleT, type NleLang } from "../i18n/nleTranslations";
import { TRANSITIONS } from "../transitions/catalog";
import type {
  NleAgentEditPlan,
  NleAiModelStatus,
  NleLeftRailTab,
  NleMediaAsset,
  NleTemplate,
} from "../types";

interface LeftResourceRailProps {
  lang: NleLang;
  activeTab: NleLeftRailTab;
  onSelectTab: (t: NleLeftRailTab) => void;
  assets: NleMediaAsset[];
  templates: NleTemplate[];
  aiModels: NleAiModelStatus[];
  agentPlan: NleAgentEditPlan | null;
  aiStatusMsg: string | null;
  onImportMedia: (copyManaged: boolean, folder: boolean) => void;
  onAddAssetToTimeline: (asset: NleMediaAsset) => void;
  onRelinkAsset: (assetId: string) => void;
  onGenerateProxy: (assetId: string) => void;
  onAddTextClip: (content: string) => void;
  onAddSubtitleClip: () => void;
  subtitlePanel?: React.ReactNode;
  onAddGraphic: (g: OriginalGraphicItem) => void;
  onApplyTransition: (transitionId: string, durationUs: number) => void;
  onApplyEffect: (effectId: string, intensity: number) => void;
  onApplyFilter: (preset: FilterPreset) => void;
  onUseTemplate: (tpl: NleTemplate) => void;
  onDetectSilence: () => void;
  onDetectScenes: () => void;
  onDetectBeats: () => void;
  onMeasureLoudness: () => void;
  onPlanAgentEdit: (instruction: string) => void;
  onApplyAgentPlan: (confirm: boolean) => void;
}

export const LeftResourceRail: React.FC<LeftResourceRailProps> = ({
  lang,
  activeTab,
  onSelectTab,
  assets,
  templates,
  aiModels,
  agentPlan,
  aiStatusMsg,
  onImportMedia,
  onAddAssetToTimeline,
  onRelinkAsset,
  onGenerateProxy,
  onAddTextClip,
  onAddSubtitleClip,
  subtitlePanel,
  onAddGraphic,
  onApplyTransition,
  onApplyEffect,
  onApplyFilter,
  onUseTemplate,
  onDetectSilence,
  onDetectScenes,
  onDetectBeats,
  onMeasureLoudness,
  onPlanAgentEdit,
  onApplyAgentPlan,
}) => {
  const [search, setSearch] = useState("");
  const [agentPrompt, setAgentPrompt] = useState("");

  const railItems: Array<[NleLeftRailTab, string, React.ElementType]> = [
    ["media", nleT(lang, "railMedia"), Film],
    ["audio", nleT(lang, "railAudio"), Music],
    ["text", nleT(lang, "railText"), Type],
    ["captions", nleT(lang, "railCaptions"), Captions],
    ["stickers", nleT(lang, "railStickers"), Sticker],
    ["transitions", nleT(lang, "railTransitions"), Zap],
    ["effects", nleT(lang, "railEffects"), Wand2],
    ["filters", nleT(lang, "railFilters"), Palette],
    ["templates", nleT(lang, "railTemplates"), LayoutTemplate],
    ["ai", nleT(lang, "railAi"), Sparkles],
  ];

  const filteredAssets = useMemo(() => {
    const q = search.trim().toLowerCase();
    return assets.filter((a) => {
      if (activeTab === "audio" && a.kind !== "audio") return false;
      if (!q) return true;
      return a.name.toLowerCase().includes(q) || a.kind.toLowerCase().includes(q);
    });
  }, [assets, search, activeTab]);

  return (
    <aside className="nle-panel nle-left-panel">
      <nav className="nle-rail-tabs" aria-label="Editor resources">
        {railItems.map(([id, label, Icon]) => (
          <button
            key={id}
            className={`nle-rail-tab ${activeTab === id ? "active" : ""}`}
            onClick={() => onSelectTab(id)}
            aria-pressed={activeTab === id}
          >
            <Icon size={15} />
            <span>{label}</span>
          </button>
        ))}
      </nav>

      <div className="nle-rail-content">
        {(activeTab === "media" || activeTab === "audio") && (
          <>
            <div className="nle-grid-2">
              <button className="nle-btn-primary" onClick={() => onImportMedia(false, false)}>
                <Plus size={12} /> {nleT(lang, "importMedia")}
              </button>
              <button className="nle-btn-secondary" onClick={() => onImportMedia(false, true)}>
                <FolderOpen size={12} /> {nleT(lang, "importFolder")}
              </button>
            </div>
            <div style={{ position: "relative" }}>
              <Search size={12} style={{ position: "absolute", left: 8, top: 8, color: "var(--text-muted)" }} />
              <input
                type="search"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                placeholder={nleT(lang, "searchMedia")}
                style={{ width: "100%", paddingLeft: 26, minHeight: 28, fontSize: 12 }}
              />
            </div>
            {filteredAssets.length === 0 ? (
              <div className="muted" style={{ fontSize: 11, padding: "12px 2px" }}>
                <strong>{nleT(lang, "noMediaTitle")}</strong>
                <p style={{ margin: "4px 0 0" }}>{nleT(lang, "noMediaDesc")}</p>
              </div>
            ) : (
              filteredAssets.map((a) => (
                <div key={a.id} className="nle-asset-card">
                  <div className="nle-asset-thumb">
                    {a.kind === "audio" ? <Music size={14} /> : a.kind === "image" ? <ImageIcon size={14} /> : <Film size={14} />}
                  </div>
                  <div className="nle-asset-info">
                    <div className="nle-asset-name" title={a.sourcePath}>{a.name}</div>
                    <div className="nle-asset-meta">
                      {a.kind} · {(a.durationUs / 1_000_000).toFixed(1)}s
                      {a.missing && <span style={{ color: "var(--coral-text)" }}> · {nleT(lang, "missingBadge")}</span>}
                    </div>
                  </div>
                  {a.missing ? (
                    <button className="nle-btn-secondary" onClick={() => onRelinkAsset(a.id)}>
                      {nleT(lang, "relinkBtn")}
                    </button>
                  ) : (
                    <div style={{ display: "flex", flexDirection: "column", gap: 3 }}>
                      <button className="nle-btn-secondary" onClick={() => onAddAssetToTimeline(a)}>
                        +
                      </button>
                      {a.kind === "video" && !a.proxyPath && (
                        <button
                          className="nle-btn-ghost"
                          style={{ fontSize: 9, padding: "0 4px", minHeight: 18 }}
                          onClick={() => onGenerateProxy(a.id)}
                          title="Generate fast-seek proxy"
                        >
                          PX
                        </button>
                      )}
                    </div>
                  )}
                </div>
              ))
            )}
          </>
        )}

        {activeTab === "text" && (
          <>
            <div className="nle-section-title">{nleT(lang, "railText")}</div>
            <button className="nle-btn-primary" onClick={() => onAddTextClip(lang === "vi" ? "Tiêu đề mới" : "New Title")}>
              <Plus size={12} /> {nleT(lang, "addTextClip")}
            </button>
            <div className="nle-grid-2">
              {["Xin chào Việt Nam", "Lower Third", "Chapter 01", "CALL TO ACTION"].map((sample) => (
                <button key={sample} className="nle-card-btn" onClick={() => onAddTextClip(sample)}>
                  {sample}
                </button>
              ))}
            </div>
          </>
        )}

        {activeTab === "captions" && (
          subtitlePanel ? (
            <>{subtitlePanel}</>
          ) : (
            <>
              <div className="nle-section-title">{nleT(lang, "railCaptions")}</div>
              <button className="nle-btn-primary" onClick={onAddSubtitleClip}>
                <Plus size={12} /> {nleT(lang, "addSubtitleClip")}
              </button>
              <p className="muted" style={{ fontSize: 11 }}>
                Supports UTF-8 Vietnamese SRT, VTT, and ASS import/export and real libass burn-in.
              </p>
            </>
          )
        )}

        {activeTab === "stickers" && (
          <>
            <div className="nle-section-title">{nleT(lang, "railStickers")}</div>
            <div className="nle-grid-2">
              {ORIGINAL_GRAPHICS.map((g) => (
                <button key={g.id} className="nle-card-btn" onClick={() => onAddGraphic(g)}>
                  <div
                    style={{ width: 32, height: 24 }}
                    dangerouslySetInnerHTML={{ __html: g.svgMarkup }}
                  />
                  <span>{lang === "vi" ? g.labelVi : g.label}</span>
                </button>
              ))}
            </div>
          </>
        )}

        {activeTab === "transitions" && (
          <>
            <div className="nle-section-title">{nleT(lang, "railTransitions")} ({TRANSITIONS.length})</div>
            <div className="nle-grid-2">
              {TRANSITIONS.map((tr) => (
                <button
                  key={tr.id}
                  className="nle-card-btn"
                  onClick={() => onApplyTransition(tr.id, tr.defaultDurationUs)}
                >
                  <span>{lang === "vi" ? tr.nameVi : tr.name}</span>
                  <span className="nle-asset-meta">{(tr.defaultDurationUs / 1_000_000).toFixed(2)}s</span>
                </button>
              ))}
            </div>
          </>
        )}

        {activeTab === "effects" && (
          <>
            <div className="nle-section-title">{nleT(lang, "railEffects")} ({EFFECTS.length})</div>
            <div className="nle-grid-2">
              {EFFECTS.map((fx) => (
                <button
                  key={fx.id}
                  className="nle-card-btn"
                  onClick={() => onApplyEffect(fx.id, fx.defaultIntensity)}
                >
                  <span>{lang === "vi" ? fx.nameVi : fx.name}</span>
                  <span className="nle-asset-meta">{fx.category}</span>
                </button>
              ))}
            </div>
          </>
        )}

        {activeTab === "filters" && (
          <>
            <div className="nle-section-title">{nleT(lang, "railFilters")}</div>
            <div className="nle-grid-2">
              {FILTER_PRESETS.map((p) => (
                <button key={p.id} className="nle-card-btn" onClick={() => onApplyFilter(p)}>
                  <span>{lang === "vi" ? p.nameVi : p.name}</span>
                </button>
              ))}
            </div>
          </>
        )}

        {activeTab === "templates" && (
          <>
            <div className="nle-section-title">{nleT(lang, "railTemplates")} ({templates.length})</div>
            {templates.map((tpl) => (
              <button key={tpl.id} className="nle-card-btn" style={{ width: "100%" }} onClick={() => onUseTemplate(tpl)}>
                <div style={{ display: "flex", justifyContent: "space-between", width: "100%" }}>
                  <strong>{tpl.name}</strong>
                  <span className="nle-chip">{tpl.aspect}</span>
                </div>
                <span className="nle-asset-meta">{tpl.category}</span>
              </button>
            ))}
          </>
        )}

        {activeTab === "ai" && (
          <>
            <div className="nle-section-title">{nleT(lang, "aiSmartTools")}</div>
            <div className="nle-grid-2">
              <button className="nle-btn-secondary" onClick={onDetectSilence}>{nleT(lang, "aiDetectSilence")}</button>
              <button className="nle-btn-secondary" onClick={onDetectScenes}>{nleT(lang, "aiDetectScenes")}</button>
              <button className="nle-btn-secondary" onClick={onDetectBeats}>{nleT(lang, "aiDetectBeats")}</button>
              <button className="nle-btn-secondary" onClick={onMeasureLoudness}>{nleT(lang, "aiLoudness")}</button>
            </div>
            {aiStatusMsg && <div className="nle-chip ok" style={{ whiteSpace: "normal" }}>{aiStatusMsg}</div>}

            <div className="nle-section-title" style={{ marginTop: 6 }}>{nleT(lang, "aiAgentBridge")}</div>
            <textarea
              rows={2}
              value={agentPrompt}
              onChange={(e) => setAgentPrompt(e.target.value)}
              placeholder={nleT(lang, "aiAgentPlaceholder")}
              style={{ width: "100%", fontSize: 11, background: "var(--bg-input)", border: "1px solid var(--border-strong)", borderRadius: 6, padding: 6 }}
            />
            <button
              className="nle-btn-primary"
              disabled={!agentPrompt.trim()}
              onClick={() => onPlanAgentEdit(agentPrompt)}
            >
              {nleT(lang, "aiPlanBtn")}
            </button>
            {agentPlan && (
              <div className="nle-asset-card" style={{ flexDirection: "column", alignItems: "stretch" }}>
                <strong style={{ fontSize: 11 }}>{agentPlan.summary}</strong>
                <button className="nle-btn-secondary" onClick={() => onApplyAgentPlan(agentPlan.requiresConfirmation)}>
                  {nleT(lang, "aiApplyBtn")}
                </button>
              </div>
            )}

            <div className="nle-section-title" style={{ marginTop: 6 }}>{nleT(lang, "aiModelsTitle")}</div>
            <p className="muted" style={{ fontSize: 10, margin: 0 }}>{nleT(lang, "aiNeverBundledNote")}</p>
            {aiModels.map((m) => (
              <div key={m.id} className="nle-asset-card" style={{ flexDirection: "column", alignItems: "stretch", gap: 2 }}>
                <div className="nle-field-row">
                  <strong style={{ fontSize: 11 }}>{m.name}</strong>
                  <span className={`nle-chip ${m.status === "available" ? "ok" : ""}`}>{m.status}</span>
                </div>
                <span className="nle-asset-meta">{m.license} · {m.diskSizeMb} MiB</span>
              </div>
            ))}
          </>
        )}
      </div>
    </aside>
  );
};
