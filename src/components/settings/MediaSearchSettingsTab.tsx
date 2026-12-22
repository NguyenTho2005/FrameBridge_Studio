import React, { useEffect, useState } from "react";
import { Plus, Trash2 } from "lucide-react";
import { useI18n } from "../../i18n/I18nContext";
import { ipc } from "../../lib/ipc";
import type { CustomMediaSearchProvider, MediaSearchSettings } from "../../types";

export const MediaSearchSettingsTab: React.FC = () => {
  const { t } = useI18n();
  const [settings, setSettings] = useState<MediaSearchSettings | null>(null);
  const [openverseKey, setOpenverseKey] = useState("");
  const [githubToken, setGithubToken] = useState("");
  const [searxngKey, setSearxngKey] = useState("");
  const [customKeys, setCustomKeys] = useState<Record<string, string>>({});
  const [status, setStatus] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    void ipc.getMediaSearchSettings().then(setSettings);
  }, []);

  if (!settings) {
    return <div className="muted">Loading...</div>;
  }

  const update = (patch: Partial<MediaSearchSettings>) =>
    setSettings((prev) => (prev ? { ...prev, ...patch } : prev));

  const addCustom = () => {
    const id = `provider-${Date.now()}`;
    const next: CustomMediaSearchProvider = {
      id,
      name: "Custom Media Search",
      enabled: true,
      endpointUrl: "https://example.org/search?q={query}&limit={limit}",
      authHeader: "Authorization",
      resultsPath: "results",
      urlField: "url",
      titleField: "title",
      licenseField: "license",
      authorField: "author",
      hasSecret: false,
    };
    update({ customProviders: [...settings.customProviders, next] });
  };

  const patchCustom = (id: string, patch: Partial<CustomMediaSearchProvider>) =>
    update({
      customProviders: settings.customProviders.map((p) =>
        p.id === id ? { ...p, ...patch } : p
      ),
    });

  const handleSave = async () => {
    setSaving(true);
    setStatus(null);
    try {
      const saved = await ipc.saveMediaSearchSettings({
        settings,
        openverseApiKey: openverseKey || undefined,
        githubToken: githubToken || undefined,
        searxngApiKey: searxngKey || undefined,
        customApiKeys: customKeys,
      });
      setSettings(saved);
      setOpenverseKey("");
      setGithubToken("");
      setSearxngKey("");
      setCustomKeys({});
      setStatus(t("mediaSearchSaved"));
    } catch (e: unknown) {
      setStatus(e instanceof Error ? e.message : JSON.stringify(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
      {status && <div className="badge info">{status}</div>}

      <div className="bento-grid">
        <div className="bento-card bento-col-6">
          <div className="row" style={{ justifyContent: "space-between" }}>
            <strong>Openverse</strong>
            <span className="badge ok">{t("mediaSearchNoKey")}</span>
          </div>
          <label className="row" style={{ cursor: "pointer" }}>
            <input
              type="checkbox"
              checked={settings.openverseEnabled}
              onChange={(e) => update({ openverseEnabled: e.target.checked })}
            />
            <span>Images, SVG, illustrations &amp; audio (CC / PDM)</span>
          </label>
          <div className="field">
            <label>{t("mediaSearchOptionalKey")}{settings.openverseHasSecret ? " • saved" : ""}</label>
            <input
              type="password"
              autoComplete="off"
              placeholder="Bearer token"
              value={openverseKey}
              onChange={(e) => setOpenverseKey(e.target.value)}
            />
          </div>
        </div>

        <div className="bento-card bento-col-6">
          <div className="row" style={{ justifyContent: "space-between" }}>
            <strong>Wikimedia Commons</strong>
            <span className="badge ok">{t("mediaSearchNoKey")}</span>
          </div>
          <label className="row" style={{ cursor: "pointer" }}>
            <input
              type="checkbox"
              checked={settings.wikimediaEnabled}
              onChange={(e) => update({ wikimediaEnabled: e.target.checked })}
            />
            <span>Photos, diagrams &amp; SVG with extmetadata licenses</span>
          </label>
        </div>

        <div className="bento-card bento-col-6">
          <div className="row" style={{ justifyContent: "space-between" }}>
            <strong>GitHub Repo Assets</strong>
            <span className="badge ok">{t("mediaSearchNoKey")}</span>
          </div>
          <label className="row" style={{ cursor: "pointer" }}>
            <input
              type="checkbox"
              checked={settings.githubAssetsEnabled}
              onChange={(e) => update({ githubAssetsEnabled: e.target.checked })}
            />
            <span>README &amp; repository asset folders</span>
          </label>
          <div className="field">
            <label>GitHub Token ({t("mediaSearchOptionalKey")}){settings.githubHasSecret ? " • saved" : ""}</label>
            <input
              type="password"
              autoComplete="off"
              placeholder="ghp_..."
              value={githubToken}
              onChange={(e) => setGithubToken(e.target.value)}
            />
          </div>
        </div>

        <div className="bento-card bento-col-6">
          <div className="row" style={{ justifyContent: "space-between" }}>
            <strong>SearXNG</strong>
            <span className="badge">{t("mediaSearchOptionalKey")}</span>
          </div>
          <label className="row" style={{ cursor: "pointer" }}>
            <input
              type="checkbox"
              checked={settings.searxngEnabled}
              onChange={(e) => update({ searxngEnabled: e.target.checked })}
            />
            <span>Enable configured SearXNG instance</span>
          </label>
          <div className="field">
            <label>Base URL</label>
            <input
              type="url"
              placeholder="http://127.0.0.1:8080"
              value={settings.searxngBaseUrl}
              onChange={(e) => update({ searxngBaseUrl: e.target.value })}
            />
          </div>
          <div className="field">
            <label>API Key / Header Token{settings.searxngHasSecret ? " • saved" : ""}</label>
            <input
              type="password"
              autoComplete="off"
              value={searxngKey}
              onChange={(e) => setSearxngKey(e.target.value)}
            />
          </div>
        </div>
      </div>

      <div className="bento-card" style={{ gap: 8 }}>
        <div className="row" style={{ justifyContent: "space-between" }}>
          <strong>Custom Search Providers ({settings.customProviders.length})</strong>
          <button type="button" className="secondary" onClick={addCustom}>
            <Plus size={13} /> Add
          </button>
        </div>
        {settings.customProviders.map((p) => (
          <div key={p.id} className="row" style={{ gap: 6, flexWrap: "wrap" }}>
            <input
              type="checkbox"
              checked={p.enabled}
              onChange={(e) => patchCustom(p.id, { enabled: e.target.checked })}
            />
            <input
              type="text"
              style={{ width: 140 }}
              value={p.name}
              onChange={(e) => patchCustom(p.id, { name: e.target.value })}
            />
            <input
              type="url"
              style={{ flex: 1, minWidth: 180 }}
              value={p.endpointUrl}
              onChange={(e) => patchCustom(p.id, { endpointUrl: e.target.value })}
            />
            <input
              type="password"
              autoComplete="off"
              style={{ width: 120 }}
              placeholder={p.hasSecret ? "Saved" : "API key"}
              value={customKeys[p.id] ?? ""}
              onChange={(e) =>
                setCustomKeys((prev) => ({ ...prev, [p.id]: e.target.value }))
              }
            />
            <button
              type="button"
              className="danger"
              onClick={() =>
                update({
                  customProviders: settings.customProviders.filter((x) => x.id !== p.id),
                })
              }
            >
              <Trash2 size={13} />
            </button>
          </div>
        ))}
      </div>

      <div className="row" style={{ justifyContent: "space-between", flexWrap: "wrap" }}>
        <div className="field" style={{ width: 180 }}>
          <label>Max download (MiB)</label>
          <input
            type="number"
            min={1}
            max={200}
            value={settings.maxDownloadMb}
            onChange={(e) =>
              update({ maxDownloadMb: Math.max(1, Math.min(200, Number(e.target.value) || 50)) })
            }
          />
        </div>
        <button type="button" className="primary" disabled={saving} onClick={() => void handleSave()}>
          {t("mediaSearchSaveBtn")}
        </button>
      </div>
    </div>
  );
};
