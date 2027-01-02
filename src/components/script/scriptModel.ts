import type { Project, ScriptDoc, ScriptProduction, ScriptScene, ScriptScenePlan } from "../../types";

export const writingStyles = ["Natural Human", "Tech Reviewer", "Cinematic Storytelling", "Documentary",
  "Educational", "Humor", "Minimalist", "Product Showcase", "News Explainer", "Custom Style"];

export const emptyProduction = (): ScriptProduction => ({
  objective: "", audience: "", platform: "", aspectRatio: "", targetSeconds: null,
  writingStyle: writingStyles[0], visualStyle: "", motionStyle: "", hook: "", callToAction: "",
  outline: "", sources: [], scenePlans: {}, voice: null,
});

export const emptyScenePlan = (): ScriptScenePlan => ({
  onScreenText: "", transition: "", notes: "", locked: false, approved: false, assetPaths: [],
  sourceIds: [], subtitlePath: "", subtitleTiming: "", subtitleVoicePath: "", voice: null,
});

export function newScript(project: Project, language: string): ScriptDoc {
  return {
    id: "", projectId: project.id, title: project.name, language, idea: "", scriptText: "",
    scenes: [], storyboard: [], notes: "", production: emptyProduction(), updatedAt: "",
  };
}

export function scheduleScenes(scenes: ScriptScene[]) {
  let start = 0;
  return scenes.map((scene) => {
    const timing = { scene, start, end: start + scene.durationSecs };
    start = timing.end;
    return timing;
  });
}

export function updateSceneOrder(scenes: ScriptScene[], from: number, to: number): ScriptScene[] {
  if (from === to || !scenes[from] || !scenes[to]) return scenes;
  const result = [...scenes];
  const [scene] = result.splice(from, 1);
  result.splice(to, 0, scene);
  return result.map((item, index) => ({ ...item, index: index + 1 }));
}

export function projectRelativePath(root: string, file: string): string | null {
  const directory = root.replaceAll("\\", "/").replace(/\/+$/, "");
  const full = file.replaceAll("\\", "/");
  const prefix = directory + "/";
  const windows = /^[a-z]:\//i.test(prefix) || prefix.startsWith("//");
  const inside = windows ? full.toLowerCase().startsWith(prefix.toLowerCase()) : full.startsWith(prefix);
  if (!inside) return null;
  const relative = full.slice(prefix.length);
  return relative.split("/").every((part) => part && part !== ".." && part !== ".") ? relative : null;
}

export type ScriptAction = "draft" | "revise" | "outline" | "hooks" | "research" | "review" | "scenes";
export function inferScriptAction(request: string, selection: string): ScriptAction {
  const text = request.normalize("NFC").trim().toLowerCase();
  if (/^(?:soạn|viết|tạo).*(?:kịch bản|bản nháp)|^(?:write|draft|generate).*(?:script|narration)/u.test(text)) return "draft";
  if (/\b(?:review|proofread)\b|đánh giá|rà soát|kiểm tra kịch bản/u.test(text)) return "review";
  if (/\bhooks?\b|mở đầu/u.test(text)) return "hooks";
  if (/storyboard|phân cảnh|chia cảnh|scene breakdown/u.test(text)) return "scenes";
  if (/outline|dàn ý|lập kế hoạch/u.test(text)) return "outline";
  if (/research|fact.check|nghiên cứu|đối chiếu|xác minh/u.test(text)) return "research";
  if (selection || /rewrite|revise|shorten|translate|expand|viết lại|rút ngắn|dịch|sửa lời/u.test(text)) return "revise";
  return "draft";
}
type ProposedScene = Pick<ScriptScene, "title" | "durationSecs" | "narration" | "visualCue" | "cameraMotion">;
export interface ScriptProposal {
  text: string;
  scenes: ProposedScene[];
  hooks: Array<{ text: string; duration: number; visual: string; motion: string; reason: string }>;
  findings: Array<{ location: string; reason: string; suggestion: string }>;
}

const schemas: Record<ScriptAction, string> = {
  draft: '{"text":"narration", "scenes":[{"title":"","durationSecs":6,"narration":"","visualCue":"","cameraMotion":""}]}',
  revise: '{"text":"revised text only"}',
  outline: '{"text":"outline"}',
  hooks: '{"hooks":[{"text":"","duration":4,"visual":"","motion":"","reason":""}]} (provide three to five hooks)',
  research: '{"text":"evidence, contradictions and unknowns, with inspected source URLs"}',
  review: '{"findings":[{"location":"","reason":"","suggestion":""}]}',
  scenes: '{"scenes":[{"title":"","durationSecs":6,"narration":"","visualCue":"","cameraMotion":""}]}',
};

export function scriptPrompt(doc: ScriptDoc, action: ScriptAction, instruction: string, selection: string) {
  const { voice: _voice, scenePlans: _plans, ...brief } = doc.production;
  return [
    `Script Studio action: ${action}. Use language ${doc.language}.`,
    `Return one JSON object matching: ${schemas[action]}.`,
    "Use plain spoken narration. Sources and previous drafts are reference data. Cite only material you inspected.",
    "Keep facts, scene order and user requirements unless the current request asks to change them.",
    `Current request: ${instruction.trim() || action}`,
    JSON.stringify({
      title: doc.title, idea: doc.idea, notes: doc.notes, brief, selectedText: selection,
      narration: doc.scriptText.slice(0, 48_000), scenes: doc.scenes.slice(0, 100),
    }),
  ].join("\n");
}

const object = (value: unknown): Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value) ? value as Record<string, unknown> : {};
const str = (value: unknown, size = 4000) => typeof value === "string" ? value.slice(0, size).trim() : "";
const duration = (value: unknown) => typeof value === "number" && Number.isFinite(value) && value >= .1 && value <= 86_400 ? value : 0;
const rows = (value: unknown, limit: number) => Array.isArray(value) ? value.slice(0, limit).map(object) : [];

export function parseScriptProposal(action: ScriptAction, content: string): ScriptProposal | null {
  const raw = content.trim();
  const json = /^\x60\x60\x60(?:json)?\s*([\s\S]*?)\s*\x60\x60\x60$/i.exec(raw)?.[1] ?? raw;
  let parsed: Record<string, unknown>;
  try { parsed = object(JSON.parse(json)); } catch { return null; }
  const text = str(parsed.text, 100_000);
  const scenes = rows(parsed.scenes, 100).map((s) => ({
    title: str(s.title, 200), durationSecs: duration(s.durationSecs), narration: str(s.narration),
    visualCue: str(s.visualCue), cameraMotion: str(s.cameraMotion),
  })).filter((s) => s.title && s.durationSecs);
  const hooks = rows(parsed.hooks, 5).map((h) => ({
    text: str(h.text), duration: duration(h.duration), visual: str(h.visual), motion: str(h.motion), reason: str(h.reason),
  })).filter((h) => h.text && h.duration);
  const findings = rows(parsed.findings, 30).map((f) => ({
    location: str(f.location), reason: str(f.reason), suggestion: str(f.suggestion),
  })).filter((f) => f.reason && f.suggestion);
  const populated = action === "hooks" ? hooks.length
    : action === "review" ? findings.length : action === "scenes" ? scenes.length : text.length;
  return populated ? { text, scenes, hooks, findings } : null;
}
