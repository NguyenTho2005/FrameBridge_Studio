import { useEffect, useState } from "react";
import { useI18n } from "../../i18n/I18nContext";
import { renderPercent } from "../../lib/production";
import { ipc } from "../../lib/ipc";

export function ProgressRing({status,progress}:{status:string; progress?:number|null}) {
  const n = renderPercent(status,progress);
  if (n == null && status !== "running") return null;
  return <span className="production-progress" role="progressbar" aria-label={status} aria-valuenow={n ?? undefined}>
    <svg viewBox="0 0 24 24" className={n == null ? "job-spin" : ""} aria-hidden="true">
      <circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" strokeWidth="3" opacity=".22"/>
      <circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" strokeWidth="3" pathLength="100" strokeDasharray={String(n ?? 68)+" 100"} transform="rotate(-90 12 12)"/>
    </svg>{n != null && n+"%"}
  </span>;
}

export function ProductionSettings() {
  const vi = useI18n().lang === "vi";
  const [limits,set] = useState<Record<string,number>>();
  const [error,fail] = useState("");
  const [saving,busy] = useState(false);
  useEffect(()=>{void ipc.getPreference<Record<string,number>>("productionConcurrency").then(v=>set(v ?? {})).catch(e=>fail(String(e)))},[]);
  return <fieldset className="production-settings"><legend>{vi?"Sản xuất đồng thời":"Production concurrency"}</legend>
    {Object.entries({projects:vi?"Dự án":"Active projects", agents:vi?"Phiên Agent":"Agent sessions",renders:vi?"Kết xuất":"Render jobs",speech:vi?"Giọng nói TTS/STT":"TTS/STT workers"}).map(([key,label])=>
      <label key={key}>{label}<select disabled={!limits || saving} value={limits?.[key] ?? 0} onChange={async e=>{
        const next={...limits,[key]:Number(e.target.value)};
        busy(true);fail("");
        try {await ipc.setPreference("productionConcurrency",next);set(next)} catch(e){fail(String(e))} finally{busy(false)}
      }}>{[0,1,2,3,4,6,8].map(n=><option key={n} value={n}>{n || (vi?"Tự động":"Auto")}</option>)}</select></label>)}
    {error && <span role="alert">{error}</span>}
  </fieldset>
}
