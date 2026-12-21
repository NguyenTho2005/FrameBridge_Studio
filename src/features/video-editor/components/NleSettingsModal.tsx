import React, { useEffect, useState } from "react";
import { Trash2, X } from "lucide-react";
import { nleIpc } from "../hooks/useNleIpc";
import { nleT, type NleLang } from "../i18n/nleTranslations";
import type { NleCacheUsage, NlePerformanceSettings, NlePluginRecord } from "../types";

interface NleSettingsModalProps {
  lang: NleLang;
  perf: NlePerformanceSettings;
  onUpdatePerf: (next: NlePerformanceSettings) => void;
  onClose: () => void;
}

const fmtMb = (bytes: number) => `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;

export const NleSettingsModal: React.FC<NleSettingsModalProps> = ({
  lang,
  perf,
  onUpdatePerf,
  onClose,
}) => {
  const [cache, setCache] = useState<NleCacheUsage | null>(null);
  const [plugins, setPlugins] = useState<NlePluginRecord[]>([]);
  const [msg, setMsg] = useState<string | null>(null);

  const refresh = () => {
    void nleIpc.getCacheUsage().then(setCache).catch(() => {});
    void nleIpc.listPlugins().then(setPlugins).catch(() => {});
  };

  useEffect(refresh, []);

  const clearBucket = async (bucket: "thumbnails" | "waveforms" | "previews" | "proxies") => {
    const freed = await nleIpc.clearCache(bucket);
    setMsg(`Cleared ${bucket}: ${fmtMb(freed)} freed. Source media untouched.`);
    refresh();
  };

  return (
    <div className="nle-modal-backdrop" onClick={onClose}>
      <div className="nle-modal" onClick={(e) => e.stopPropagation()}>
        <div className="nle-modal-header">
          <span>{nleT(lang, "settingsBtn")}</span>
          <button className="nle-icon-btn" onClick={onClose} aria-label={nleT(lang, "close")}>
            <X size={16} />
          </button>
        </div>

        <div className="nle-modal-body">
          {msg && <div className="nle-chip ok">{msg}</div>}

          <div className="nle-section-title">{nleT(lang, "perfMode")}</div>
          <div className="nle-grid-2">
            <select
              className="nle-select-compact"
              value={perf.mode}
              onChange={(e) => onUpdatePerf({ ...perf, mode: e.target.value })}
            >
              <option value="auto">{nleT(lang, "perfAuto")}</option>
              <option value="low_ram">{nleT(lang, "perfLowRam")}</option>
              <option value="balanced">{nleT(lang, "perfBalanced")}</option>
              <option value="high_quality">{nleT(lang, "perfHighQuality")}</option>
            </select>
            <select
              className="nle-select-compact"
              value={perf.previewQuality}
              onChange={(e) =>
                onUpdatePerf({ ...perf, previewQuality: e.target.value as "full" | "half" | "quarter" })
              }
            >
              <option value="full">{nleT(lang, "qualityFull")}</option>
              <option value="half">{nleT(lang, "qualityHalf")}</option>
              <option value="quarter">{nleT(lang, "qualityQuarter")}</option>
            </select>
          </div>

          <div className="nle-section-title" style={{ marginTop: 6 }}>{nleT(lang, "cacheTitle")}</div>
          {cache && (
            <div className="nle-grid-2">
              <button className="nle-btn-secondary" onClick={() => void clearBucket("thumbnails")}>
                {nleT(lang, "clearThumbnails")} ({fmtMb(cache.thumbnailsBytes)})
              </button>
              <button className="nle-btn-secondary" onClick={() => void clearBucket("waveforms")}>
                {nleT(lang, "clearWaveforms")} ({fmtMb(cache.waveformsBytes)})
              </button>
              <button className="nle-btn-secondary" onClick={() => void clearBucket("previews")}>
                {nleT(lang, "clearPreviews")} ({fmtMb(cache.previewsBytes)})
              </button>
              <button className="nle-btn-secondary" onClick={() => void clearBucket("proxies")}>
                {nleT(lang, "clearProxies")} ({fmtMb(cache.proxiesBytes)})
              </button>
            </div>
          )}

          <div className="nle-section-title" style={{ marginTop: 6 }}>{nleT(lang, "pluginsTitle")}</div>
          <button
            className="nle-btn-secondary"
            onClick={async () => {
              try {
                const picked = await nleIpc.pickPaths(true);
                if (picked[0]) {
                  await nleIpc.installPlugin(picked[0]);
                  setMsg("Plugin installed.");
                  refresh();
                }
              } catch (e) {
                setMsg(e instanceof Error ? e.message : String(e));
              }
            }}
          >
            {nleT(lang, "installPlugin")}
          </button>
          {plugins.map((pl) => (
            <div key={pl.id} className="nle-asset-card">
              <div className="nle-asset-info">
                <div className="nle-asset-name">{pl.name} v{pl.version}</div>
                <div className="nle-asset-meta">{pl.kind} · {pl.manifest.permissions.join(", ")}</div>
              </div>
              <input
                type="checkbox"
                checked={pl.enabled}
                onChange={async (e) => {
                  await nleIpc.setPluginEnabled(pl.id, e.target.checked);
                  refresh();
                }}
              />
              <button
                className="nle-icon-btn"
                onClick={async () => {
                  await nleIpc.removePlugin(pl.id);
                  refresh();
                }}
              >
                <Trash2 size={12} />
              </button>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
};
