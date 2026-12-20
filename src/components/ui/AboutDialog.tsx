import React, { useEffect } from "react";
import { Info } from "lucide-react";
import { useI18n } from "../../i18n/I18nContext";
import type { AppInfoPayload, EngineStatus } from "../../types";

interface AboutDialogProps {
  appInfo: AppInfoPayload | null;
  engines?: EngineStatus[];
  onClose: () => void;
}

export const AboutDialog: React.FC<AboutDialogProps> = ({
  appInfo,
  engines = [],
  onClose,
}) => {
  const { t } = useI18n();

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        role="dialog"
        aria-modal="true"
        aria-label={t("aboutTitle")}
        style={{ maxWidth: 560 }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <span className="row">
            <Info size={15} color="var(--accent)" /> {t("aboutTitle")}
          </span>
          <button onClick={onClose}>{t("closeBtn")}</button>
        </div>
        <div className="modal-body" style={{ gap: 10 }}>
          <div className="row" style={{ justifyContent: "space-between" }}>
            <strong>
              {t("appTitle")} — {t("appEdition")}
            </strong>
            <span className="badge info mono">
              v{appInfo?.version ?? "…"}
            </span>
          </div>
          <div className="muted">{t("aboutDescription")}</div>
          <div className="bento-card" style={{ padding: 12, gap: 6 }}>
            <div>
              <strong>{t("aboutVersionLabel")}:</strong>{" "}
              <span className="mono">{appInfo?.version ?? "…"}</span>
            </div>
            <div>
              <strong>{t("aboutAppIdLabel")}:</strong>{" "}
              <span className="mono">{appInfo?.appId ?? "…"}</span>
            </div>
            <div>
              <strong>{t("aboutBinaryLabel")}:</strong>{" "}
              <span className="mono">{appInfo?.executableName ?? "…"}</span>
            </div>
            <div className="ellipsis" title={appInfo?.dataDir}>
              <strong>{t("aboutDataDirLabel")}:</strong>{" "}
              <span className="mono">{appInfo?.dataDir ?? "…"}</span>
            </div>
            <div className="ellipsis" title={appInfo?.configDir}>
              <strong>{t("aboutConfigDirLabel")}:</strong>{" "}
              <span className="mono">{appInfo?.configDir ?? "…"}</span>
            </div>
          </div>
          {engines.length > 0 && (
            <div>
              <strong style={{ fontSize: 12 }}>{t("dashEnginesTitle")}</strong>
              {engines.map((eng) => (
                <div
                  key={eng.id}
                  className="row"
                  style={{ justifyContent: "space-between", padding: "4px 0" }}
                >
                  <span>{eng.displayName}</span>
                  <span
                    className={`badge ${eng.installed ? "ok" : "warn"}`}
                  >
                    {eng.installed
                      ? eng.version ?? t("settingsCliReady")
                      : t("settingsCliMissing")}
                  </span>
                </div>
              ))}
            </div>
          )}
          <div className="muted" style={{ fontSize: 11 }}>
            {t("aboutLicenseNote")}
          </div>
        </div>
      </div>
    </div>
  );
};
