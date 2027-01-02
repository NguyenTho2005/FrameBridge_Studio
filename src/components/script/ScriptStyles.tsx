import { useEffect, useState } from "react";
import { ipc } from "../../lib/ipc";
import type { ScriptProduction } from "../../types";

type Style = Pick<ScriptProduction, "writingStyle" | "audience" | "visualStyle" | "motionStyle" | "callToAction">;
type Profile = Style & { name: string };
const preference = "script_writing_styles";
const keys = ["writingStyle", "audience", "visualStyle", "motionStyle", "callToAction"] as const;

function readProfiles(value: unknown): Profile[] {
  if (!Array.isArray(value)) return [];
  return value.filter((entry): entry is Profile =>
    !!entry && typeof entry.name === "string" && entry.name.trim() && entry.name.length <= 80
      && keys.every((key) => typeof entry[key] === "string" && entry[key].length <= 5000),
  ).slice(0, 50);
}

export function ScriptStyles({ language, current, onApply, onStatus }: {
  language: "en" | "vi";
  current: ScriptProduction;
  onApply: (style: Partial<ScriptProduction>) => void;
  onStatus: (status: string) => void;
}) {
  const tr = (vi: string, en: string) => language === "vi" ? vi : en;
  const [profiles, setProfiles] = useState<Profile[]>([]);
  const [name, setName] = useState("");
  const [selected, setSelected] = useState("");
  const [ready, setReady] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let current = true;
    void ipc.getPreference<unknown>(preference).then((value) => {
      if (!current) return;
      setProfiles(readProfiles(value));
      setReady(true);
    }).catch((error) => { if (current) onStatus(String(error)); });
    return () => { current = false; };
  }, [onStatus]);

  const save = async (next: Profile[]) => {
    setBusy(true);
    try {
      await ipc.setPreference(preference, next);
      setProfiles(next);
    } catch (error) { onStatus(String(error)); }
    finally { setBusy(false); }
  };

  const profile = profiles.find((item) => item.name === selected);
  return <details className="script-inspector">
    <summary>{tr("Hồ sơ phong cách viết", "Writing style profiles")}</summary>
    <div className="row script-pro-controls">
      <label className="field">{tr("Hồ sơ", "Profile")}
        <select value={selected} onChange={(event) => { setSelected(event.target.value); setName(event.target.value); }}>
          <option value="">{tr("Chọn hồ sơ", "Choose profile")}</option>
          {profiles.map((item) => <option key={item.name} value={item.name}>{item.name}</option>)}
        </select>
      </label>
      <button type="button" className="secondary" disabled={!profile} onClick={() => {
        if (!profile) return;
        const { name: _, ...values } = profile;
        onApply(values);
      }}>{tr("Áp dụng hồ sơ", "Apply profile")}</button>
      <button type="button" className="secondary" disabled={!profile || busy} onClick={() => {
        void save(profiles.filter((item) => item.name !== selected));
        setSelected("");
      }}>{tr("Bỏ hồ sơ", "Remove profile")}</button>
    </div>
    <div className="row script-pro-controls">
      <label className="field">{tr("Tên hồ sơ lưu", "Profile name")}
        <input maxLength={80} value={name} onChange={(event) => setName(event.target.value)} />
      </label>
      <button type="button" className="secondary" disabled={!name.trim() || !ready || busy} onClick={() => {
        const profile: Profile = {
          name: name.trim(), writingStyle: current.writingStyle, audience: current.audience,
          visualStyle: current.visualStyle, motionStyle: current.motionStyle, callToAction: current.callToAction,
        };
        const next = [...profiles.filter((item) => item.name !== profile.name), profile];
        if (next.length > 50) { onStatus(tr("Tối đa 50 hồ sơ.", "Limit of 50 profiles.")); return; }
        void save(next);
        setSelected(profile.name);
      }}>{tr("Lưu kiểu viết hiện tại", "Save current style")}</button>
    </div>
  </details>;
}
