import { AttachmentComposer, pickChatAttachments } from "../attachments/AttachmentComposer";
import { useAttachmentDraft, type AttachmentDraft } from "../attachments/attachmentState";
import { useEffect, useRef, useState } from "react";
import { ArrowDown, ArrowRight, ArrowUp, BookOpen, Copy, Download, History, Paperclip, Plus, Save, Sparkles, Trash2 } from "lucide-react";
import { fbmediaUrl, ipc } from "../../lib/ipc";
import { isFinalAgentStatus } from "../../lib/agentRuns";
import type { AgentProfile, ChatMessage, Project, ProjectMediaItem, ScriptDoc, ScriptProduction, ScriptScene, ScriptScenePlan, ScriptVersion } from "../../types";
import { FlatSelect } from "../ui/Select";
import { CompactVoiceBar } from "../tts/CompactVoiceBar";
import { useScriptDocument } from "./useScriptDocument";
import { emptyScenePlan, inferScriptAction, parseScriptProposal, projectRelativePath, scheduleScenes, scriptPrompt, updateSceneOrder, writingStyles, type ScriptAction } from "./scriptModel";
import { ScriptStyles } from "./ScriptStyles";
import "./script-studio.css";

type Run = { runId: string; sessionId: string; assistantMessageId: string };
type Selection = { start: number; end: number; text: string };
type ProposalJob = Run & { action: ScriptAction; selection: Selection | null };
type Panel = "brief" | "sources" | "script" | "scenes" | "storyboard" | "versions";

interface Props {
  project: Project | null;
  language: "en" | "vi";
  profiles: AgentProfile[];
  activeProfileId: string | null;
  agentBusy: boolean;
  approval: { id: string } | null;
  onAgentMonitor: () => void;
  onSelectProfile: (id: string) => void;
  onChangeLanguage: (lang: "en" | "vi") => void;
  onGenerateScriptWithAgent: (prompt: string, draft: AttachmentDraft) => Promise<Run | false>;
  onAttachmentImported: (id: string) => void;
  onTransferToVideoAgent: (approvedPrompt: string) => void;
  onOpenInVideoEditor?: (payload: { title: string; scriptText: string; scenes: ScriptScene[] }) => void;
  onSendToAudioStudio?: (text: string) => void;
}

export function ScriptStudio(props: Props) {
  if (!props.project) {
    return <div className="empty-state">{props.language === "vi" ? "Chọn dự án để mở Kịch bản." : "Select a project to open Script Studio."}</div>;
  }
  return <ScriptWorkspace key={props.project.id} {...props} project={props.project} />;
}

const topics: Panel[] = ["script", "brief", "sources", "scenes", "storyboard", "versions"];
const actions: ScriptAction[] = ["draft", "revise", "outline", "hooks", "research", "review", "scenes"];
const clock = (seconds: number) => `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, "0")}`;

function ScriptWorkspace(props: Props & { project: Project }) {
  const { project, language } = props;
  const tr = (vi: string, en: string) => language === "vi" ? vi : en;
  const { doc, error, dirty, saving, recovery, setRecovery, edit, persist } = useScriptDocument(project, language);
  const [panel, setPanel] = useState<Panel>("script");
  const [status, setStatus] = useState("");
  const [action, setAction] = useState<ScriptAction | "auto">("auto");
  const [instruction, setInstruction] = useState("");
  const [selection, setSelection] = useState<Selection | null>(null);
  const [activeSceneId, setActiveSceneId] = useState("");
  const [draggedScene, setDraggedScene] = useState<string | null>(null);
  const [media, setMedia] = useState<ProjectMediaItem[]>([]);
  const [versions, setVersions] = useState<ScriptVersion[]>([]);
  const [version, setVersion] = useState<ScriptDoc | null>(null);
  const [voiceTarget, setVoiceTarget] = useState("");
  const [jobLoading, setJobLoading] = useState(false);
  const [job, setJob] = useState<ProposalJob | null>(() => {
    try { return JSON.parse(localStorage.getItem(`framebridge.script-proposal.${project.id}`) ?? "null"); }
    catch { return null; }
  });
  const [reply, setReply] = useState<ChatMessage | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const draft = useAttachmentDraft({ projectId: project.id, projectKind: "studio", surface: "script" }, props.onAttachmentImported);
  const proposalKey = `framebridge.script-proposal.${project.id}`;

  useEffect(() => {
    if (!job) return;
    let current = true;
    const read = async () => {
      try {
        const messages = await ipc.listMessages(job.sessionId);
        if (current) setReply(messages.find((message) => message.id === job.assistantMessageId) ?? null);
      } catch (failure) {
        if (current) setStatus(String(failure));
      }
    };
    const subscription = ipc.onAgentEvent((event) => {
      if (event.runId === job.runId && event.messageId === job.assistantMessageId && isFinalAgentStatus(event.status)) void read();
    });
    void subscription.then(read).catch((failure) => { if (current) setStatus(String(failure)); });
    return () => { current = false; void subscription.then((unlisten) => unlisten()).catch(() => {}); };
  }, [job]);

  useEffect(() => {
    if (panel !== "scenes" && panel !== "storyboard") return;
    let current = true;
    void ipc.listProjectMedia(project.id).then((items) => { if (current) setMedia(items); })
      .catch((failure) => { if (current) setStatus(String(failure)); });
    return () => { current = false; };
  }, [panel, project.id]);

  const loadVersions = (offset = 0) => ipc.listScriptVersions(project.id, offset).then((items) =>
    setVersions((previous) => offset ? [...previous, ...items] : items));

  const run = (work: () => Promise<unknown>) => {
    setStatus("");
    void work().catch((failure) => setStatus(String(failure)));
  };

  if (!doc) return <div className="empty-state" role={error ? "alert" : "status"}>{error || tr("Đang tải kịch bản…", "Loading script…")}</div>;

  const production = doc.production;
  const schedule = scheduleScenes(doc.scenes);
  const total = schedule.at(-1)?.end ?? 0;
  const activeScene = doc.scenes.find((scene) => scene.id === activeSceneId) ?? doc.scenes[0];
  const activePlan = activeScene ? production.scenePlans[activeScene.id] ?? emptyScenePlan() : emptyScenePlan();
  const subtitlesOutdated = Boolean(activePlan.subtitleVoicePath
    && (activePlan.subtitleVoicePath !== activePlan.voice?.path || activePlan.voice?.sourceText.trim() !== activeScene?.narration.trim()));
  const words = doc.scriptText.trim().match(/\S+/gu)?.length ?? 0;
  const narration = doc.scriptText.trim() || doc.scenes.map((scene) => scene.narration).filter(Boolean).join("\n");
  const voice = voiceTarget ? production.scenePlans[voiceTarget]?.voice : production.voice;
  const voiceText = voiceTarget ? doc.scenes.find((scene) => scene.id === voiceTarget)?.narration ?? "" : narration;
  const running = !!job && (!reply || !isFinalAgentStatus(reply.status));
  const proposal = reply && reply.status === "completed" && job ? parseScriptProposal(job.action, reply.content) : null;

  const set = (patch: Partial<ScriptDoc>) => edit((current) => ({ ...current, ...patch }));
  const brief = (patch: Partial<ScriptProduction>) => edit((current) =>
    ({ ...current, production: { ...current.production, ...patch } }));

  const patchScene = (patch: Partial<ScriptScene>) => {
    if (!activeScene || activePlan.locked) return;
    edit((current) => ({ ...current, scenes: current.scenes.map((item) => item.id === activeScene.id ? { ...item, ...patch } : item) }));
  };

  const patchPlan = (patch: Partial<ScriptScenePlan>) => {
    if (!activeScene) return;
    edit((current) => ({ ...current, production: { ...current.production, scenePlans: {
      ...current.production.scenePlans, [activeScene.id]: { ...emptyScenePlan(), ...current.production.scenePlans[activeScene.id], ...patch },
    } } }));
  };

  const appendScenes = (proposed: Array<Pick<ScriptScene, "title" | "durationSecs" | "narration" | "visualCue" | "cameraMotion">>) => {
    const scenes = proposed.map((scene) => ({ ...scene, id: crypto.randomUUID() }));
    edit((current) => ({
      ...current,
      scenes: [...current.scenes, ...scenes.map((scene, index) => ({ ...scene, index: current.scenes.length + index + 1 }))],
      storyboard: [...current.storyboard, ...scenes.map((scene) => ({
        id: crypto.randomUUID(), sceneId: scene.id, shotType: "", compositionNotes: scene.visualCue, audioNotes: "",
      }))],
    }));
    if (scenes[0]) setActiveSceneId(scenes[0].id);
  };

  const reorder = (from: number, to: number) => {
    edit((current) => ({ ...current, scenes: updateSceneOrder(current.scenes, from, to) }));
  };

  const deleteScene = () => {
    if (!activeScene || activePlan.locked) return;
    run(async () => {
      await persist();
      await persist(tr("Trước khi xóa cảnh", "Before scene removal"));
      edit((current) => {
        const plans = { ...current.production.scenePlans };
        delete plans[activeScene.id];
        return { ...current,
          scenes: current.scenes.filter((scene) => scene.id !== activeScene.id).map((scene, index) => ({ ...scene, index: index + 1 })),
          storyboard: current.storyboard.filter((card) => card.sceneId !== activeScene.id),
          production: { ...current.production, scenePlans: plans },
        };
      });
      setActiveSceneId("");
    });
  };

  const forgetJob = () => {
    setReply(null);
    setJob(null);
    try { localStorage.removeItem(proposalKey); } catch { /* The answer remains in agent history. */ }
  };

  const launch = () => run(async () => {
    const nextAction = action === "auto" ? inferScriptAction(instruction, selection?.text ?? "") : action;
    setJobLoading(true);
    try {
      await persist();
      const selected = nextAction === "revise" ? selection : null;
      const result = await props.onGenerateScriptWithAgent(scriptPrompt(doc, nextAction, instruction, selected?.text ?? ""), draft);
      if (!result) throw new Error(tr("Agent chưa nhận được yêu cầu.", "The agent did not accept the request."));
      const pending = { ...result, action: nextAction, selection: selected };
      setJob(pending);
      setReply(null);
      try { localStorage.setItem(proposalKey, JSON.stringify(pending)); } catch { /* The reply remains in the project session. */ }
    } finally { setJobLoading(false); }
  });

  const apply = (change: () => void, label = tr("Trước khi áp dụng đề xuất", "Before applying proposal")) => run(async () => {
    await persist();
    await persist(label);
    change();
    await persist();
    if (panel === "versions") await loadVersions();
  });

  const handoff = () => run(async () => {
    await persist();
    const path = await ipc.exportProductionPackage(project.id);
    props.onTransferToVideoAgent(
      `Build a ${project.engineId} video composition in this project using the approved brief in ${JSON.stringify(path)}.` +
      "\nRead the versioned production manifest before editing. Preserve scene IDs, existing source, approved timings, assets and voice." +
      "\nUse verified local assets, inspect what already exists, and check before overwriting conflicting manual edits. Export only if requested."
    );
  });

  const labels: Record<Panel, string> = {
    script: tr("Kịch bản", "Script"), brief: tr("Thông tin sản xuất", "Production brief"),
    sources: tr("Nguồn tham khảo", "Sources"), scenes: tr("Phân cảnh", "Scenes"),
    storyboard: "Storyboard", versions: tr("Lịch sử phiên bản", "Versions"),
  };
  const actionNames: Record<ScriptAction, string> = {
    draft: tr("Soạn kịch bản", "Draft script"), revise: tr("Viết lại", "Revise"),
    outline: tr("Lập dàn ý", "Outline"), hooks: tr("Tạo hook", "Generate hooks"),
    research: tr("Nghiên cứu", "Research"), review: tr("Đánh giá kịch bản", "Review script"),
    scenes: tr("Đề xuất phân cảnh", "Plan scenes"),
  };
  const line = (label: string, value: string, change: (value: string) => void, limit = 5000) =>
    <label className="field">{label}<input value={value} onChange={(event) => change(event.target.value)} maxLength={limit} /></label>;
  const area = (label: string, value: string, change: (value: string) => void, rows = 3) =>
    <label className="field">{label}<textarea rows={rows} value={value} onChange={(event) => change(event.target.value)} /></label>;

  return (
    <section className="script-workspace script-pro" aria-label={labels.script}>
      <header className="bento-card script-pro-toolbar">
        <div className="row script-pro-title"><BookOpen size={16} aria-hidden /><strong>{project.name}</strong></div>
        <div className="row script-pro-controls">
          <FlatSelect compact ariaLabel={tr("Agent", "Agent")} value={props.activeProfileId ?? ""}
            options={props.profiles.map((profile) => ({ value: profile.id, label: profile.name }))}
            placeholder={tr("Chọn agent", "Choose agent")} onChange={props.onSelectProfile} />
          <FlatSelect compact ariaLabel={tr("Ngôn ngữ giao diện", "Interface language")} value={language}
            options={[{ value: "vi", label: "Tiếng Việt" }, { value: "en", label: "English" }]}
            onChange={(value) => props.onChangeLanguage(value as "vi" | "en")} />
          <button type="button" className="secondary" onClick={() => run(() => persist())}><Save size={14} />{tr("Lưu", "Save")}</button>
          <button type="button" className="secondary" onClick={() => run(async () => {
            await persist();
            setStatus(await ipc.exportProductionPackage(project.id));
          })}><Download size={14} />{tr("Xuất gói sản xuất", "Export production package")}</button>
          <button type="button" className="primary" onClick={handoff}><ArrowRight size={14} />{tr("Chuyển sang Video Agent", "Handoff to Video Agent")}</button>
        </div>
      </header>

      <div className="script-pro-layout">
        <nav className="bento-card script-pro-nav" aria-label={tr("Mục tiền kỳ", "Pre-production sections")}>
          {topics.map((topic) => <button type="button" key={topic}
            aria-pressed={panel === topic} onClick={() => {
              setPanel(topic);
              if (topic === "versions") run(() => loadVersions());
            }}>{labels[topic]}{topic === "scenes" ? ` (${doc.scenes.length})` : ""}</button>)}
        </nav>

        <section className="bento-card script-main" aria-label={labels[panel]}>
          <h2>{labels[panel]}</h2>
          {panel === "brief" && <>
            {line(tr("Tiêu đề video", "Video title"), doc.title, (title) => set({ title }))}
            {area(tr("Chủ đề và ý tưởng", "Topic and idea"), doc.idea, (idea) => set({ idea }))}
            <div className="script-form-grid">
              {line(tr("Mục tiêu", "Objective"), production.objective, (objective) => brief({ objective }))}
              {line(tr("Khán giả", "Audience"), production.audience, (audience) => brief({ audience }))}
              <label className="field">{tr("Nền tảng", "Platform")}
                <input value={production.platform} list="script-platforms" onChange={(event) => brief({ platform: event.target.value })} />
                <datalist id="script-platforms">{["TikTok", "YouTube Shorts", "Instagram Reels", "Facebook Reels", "YouTube Long-form", "Landscape"].map((value) => <option key={value} value={value} />)}</datalist>
              </label>
              <label className="field">{tr("Tỷ lệ khung hình", "Aspect ratio")}
                <input value={production.aspectRatio} list="script-ratios" onChange={(event) => brief({ aspectRatio: event.target.value })} />
                <datalist id="script-ratios">{["9:16", "16:9", "1:1", "4:5"].map((value) => <option key={value} value={value} />)}</datalist>
              </label>
              <label className="field">{tr("Thời lượng mục tiêu (giây)", "Target duration (seconds)")}
                <input type="number" min={1} max={86400} value={production.targetSeconds ?? ""} onChange={(event) =>
                  brief({ targetSeconds: event.target.value ? Number(event.target.value) : null })} />
              </label>
              <label className="field">{tr("Ngôn ngữ kịch bản", "Script language")}
                <select value={doc.language} onChange={(event) => set({ language: event.target.value })}>
                  <option value="vi">Tiếng Việt</option><option value="en">English</option>
                  {!["vi", "en"].includes(doc.language) && <option value={doc.language}>{doc.language}</option>}
                </select>
              </label>
              <label className="field">{tr("Giọng văn", "Writing style")}
                <input list="script-styles" value={production.writingStyle} onChange={(event) => brief({ writingStyle: event.target.value })} />
                <datalist id="script-styles">{writingStyles.map((value) => <option key={value} value={value} />)}</datalist>
              </label>
              {line(tr("Phong cách hình ảnh", "Visual style"), production.visualStyle, (visualStyle) => brief({ visualStyle }))}
              {line(tr("Chuyển động", "Motion style"), production.motionStyle, (motionStyle) => brief({ motionStyle }))}
              {line("CTA", production.callToAction, (callToAction) => brief({ callToAction }))}
            </div>
            {area(tr("Ghi chú sản xuất", "Production notes"), doc.notes, (notes) => set({ notes }))}
            <ScriptStyles language={language} current={production} onApply={brief} onStatus={setStatus} />
          </>}

          {panel === "sources" && <>
            <form className="row" onSubmit={(event) => {
              event.preventDefault();
              const url = input.current?.value.trim() ?? "";
              try {
                const parsed = new URL(url);
                if (!["http:", "https:"].includes(parsed.protocol) || parsed.username || parsed.password) throw new Error();
                if (!production.sources.some((source) => source.url === parsed.href)) {
                  brief({ sources: [...production.sources, { id: crypto.randomUUID(), title: parsed.hostname, url: parsed.href, notes: "" }] });
                }
                if (input.current) input.current.value = "";
              } catch { setStatus(tr("Nhập URL công khai hợp lệ.", "Enter a valid public URL.")); }
            }}>
              <input ref={input} type="url" aria-label={tr("URL nguồn", "Source URL")} placeholder="https://" required />
              <button type="submit" className="secondary"><Plus size={14} />{tr("Thêm nguồn", "Add source")}</button>
            </form>
            {production.sources.map((source) => <div className="editorial-item script-source" key={source.id}>
              <div className="row">
                <strong>{source.title}</strong>
                <span className="muted">{tr("Chưa xác minh", "Unverified")}</span>
                <button type="button" className="icon-btn" aria-label={tr("Bỏ nguồn", "Remove source")} onClick={() => edit((current) => ({
                  ...current, production: { ...current.production,
                    sources: current.production.sources.filter((item) => item.id !== source.id),
                    scenePlans: Object.fromEntries(Object.entries(current.production.scenePlans).map(([id, plan]) =>
                      [id, { ...plan, sourceIds: plan.sourceIds.filter((sourceId) => sourceId !== source.id) }])),
                  },
                }))}><Trash2 size={14} /></button>
              </div>
              <span className="script-path">{source.url}</span>
              {area(tr("Ghi chú nguồn", "Source notes"), source.notes, (notes) => brief({
                sources: production.sources.map((item) => item.id === source.id ? { ...item, notes } : item),
              }), 2)}
            </div>)}
            <AttachmentComposer draft={draft} enabled lang={language} className="field">
              <button type="button" className="secondary" onClick={() => void pickChatAttachments(draft)}>
                <Paperclip size={14} />{tr("Đính kèm tài liệu hoặc ảnh", "Attach documents or images")}
              </button>
            </AttachmentComposer>
          </>}

          {panel === "script" && <>
            {line("Hook", production.hook, (hook) => brief({ hook }))}
            <label className="field script-text-field">{tr("Lời thoại", "Narration")}
              <textarea className="script-editor-area" value={doc.scriptText} onChange={(event) => {
                setSelection(null);
                set({ scriptText: event.target.value });
              }} onSelect={(event) => {
                const { selectionStart: start, selectionEnd: end, value } = event.currentTarget;
                setSelection(start === end ? null : { start, end, text: value.slice(start, end) });
              }} />
            </label>
            {area(tr("Dàn ý và ghi chú nghiên cứu", "Outline and research notes"), production.outline, (outline) => brief({ outline }))}
            <div className="row script-pro-controls">
              <label className="secondary script-import">{tr("Nhập TXT/Markdown", "Import TXT/Markdown")}
                <input type="file" accept=".txt,.md,.markdown" onChange={(event) => {
                  const file = event.target.files?.[0];
                  event.target.value = "";
                  if (!file) return;
                  run(async () => {
                    if (file.size > 1_000_000) throw new Error(tr("Tệp lớn hơn 1 MB.", "File exceeds 1 MB."));
                    const scriptText = await file.text();
                    await persist();
                    await persist(tr("Trước khi nhập kịch bản", "Before script import"));
                    set({ scriptText });
                    await persist();
                  });
                }} />
              </label>
              {props.onSendToAudioStudio && <button type="button" className="secondary" onClick={() => props.onSendToAudioStudio?.(narration)}>
                {tr("Mở Xưởng Âm thanh", "Open Audio Studio")}
              </button>}
              {props.onOpenInVideoEditor && <button type="button" className="secondary" onClick={() => run(async () => {
                await persist();
                props.onOpenInVideoEditor?.({ title: doc.title, scriptText: doc.scriptText, scenes: doc.scenes });
              })}>{tr("Mở trong Chỉnh sửa Video", "Open in Video Editor")}</button>}
            </div>
          </>}

          {(panel === "scenes" || panel === "storyboard") && <>
            <div className="row script-pro-controls">
              <button type="button" className="secondary" onClick={() => appendScenes([{
                title: tr("Cảnh mới", "New scene"), durationSecs: 4, narration: "", visualCue: "", cameraMotion: "",
              }])}><Plus size={14} />{tr("Thêm cảnh", "Add scene")}</button>
              {activeScene && <>
                <button type="button" className="secondary" onClick={() => appendScenes([activeScene])}><Copy size={14} />{tr("Nhân bản", "Duplicate")}</button>
                <button type="button" className="secondary" disabled={activePlan.locked} onClick={deleteScene}><Trash2 size={14} />{tr("Bỏ cảnh", "Remove scene")}</button>
              </>}
            </div>
            <div className={panel === "storyboard" ? "script-shot-grid" : "script-shot-list"}>
              {schedule.map(({ scene, start, end }, index) => {
                const plan = production.scenePlans[scene.id];
                const image = media.find((asset) => asset.category === "image" && plan?.assetPaths.includes(asset.relPath));
                return <div className="editorial-item script-shot" key={scene.id} data-selected={activeScene?.id === scene.id}
                  draggable onDragStart={(event) => { event.dataTransfer.setData("text/plain", scene.id); setDraggedScene(scene.id); }}
                  onDragEnd={() => setDraggedScene(null)} onDragOver={(event) => { if (draggedScene) event.preventDefault(); }}
                  onDrop={(event) => {
                    if (!draggedScene) return;
                    event.preventDefault();
                    reorder(doc.scenes.findIndex((item) => item.id === draggedScene), index);
                    setDraggedScene(null);
                  }}>
                  <button type="button" aria-pressed={activeScene?.id === scene.id} onClick={() => setActiveSceneId(scene.id)}>
                    {panel === "storyboard" && image && <img src={fbmediaUrl(image.absPath)} alt="" loading="lazy" decoding="async" />}
                    <strong>{scene.title}</strong>
                    <span className="muted">{clock(start)}–{clock(end)} · {scene.durationSecs}s {plan?.approved ? "✓" : ""}</span>
                    {panel === "storyboard" && <span>{scene.narration}</span>}
                  </button>
                  <div className="row">
                    <button type="button" className="icon-btn" aria-label={tr("Đưa cảnh lên", "Move scene up")} disabled={!index} onClick={() => reorder(index, index - 1)}><ArrowUp size={13} /></button>
                    <button type="button" className="icon-btn" aria-label={tr("Đưa cảnh xuống", "Move scene down")} disabled={index === doc.scenes.length - 1} onClick={() => reorder(index, index + 1)}><ArrowDown size={13} /></button>
                  </div>
                </div>;
              })}
            </div>
            {activeScene && <details className="script-inspector" open>
              <summary>{tr("Chi tiết cảnh", "Scene details")}</summary>
              <div className="row script-pro-controls">
                <label><input type="checkbox" checked={activePlan.locked} onChange={(event) => patchPlan({ locked: event.target.checked })} /> {tr("Khóa cảnh", "Lock scene")}</label>
                <label><input type="checkbox" checked={activePlan.approved} onChange={(event) => patchPlan({ approved: event.target.checked })} /> {tr("Đã duyệt", "Approved")}</label>
              </div>
              <fieldset disabled={activePlan.locked} className="script-form-grid">
                {line(tr("Tên cảnh", "Scene title"), activeScene.title, (title) => patchScene({ title }))}
                <label className="field">{tr("Thời lượng cảnh (giây)", "Scene duration (seconds)")}
                  <input type="number" min={0.1} step={0.1} value={activeScene.durationSecs} onChange={(event) => {
                    const seconds = Number(event.target.value);
                    if (seconds >= .1 && seconds <= 86400) patchScene({ durationSecs: seconds });
                  }} />
                </label>
                {area(tr("Lời thoại", "Narration"), activeScene.narration, (narration) => patchScene({ narration }))}
                {area(tr("Hình ảnh", "Visual direction"), activeScene.visualCue, (visualCue) => patchScene({ visualCue }))}
                {line(tr("Chữ trên màn hình", "On-screen text"), activePlan.onScreenText, (onScreenText) => patchPlan({ onScreenText }))}
                {line(tr("Chuyển động", "Motion"), activeScene.cameraMotion, (cameraMotion) => patchScene({ cameraMotion }))}
                {line(tr("Chuyển cảnh", "Transition"), activePlan.transition, (transition) => patchPlan({ transition }))}
                {line(tr("Ghi chú cảnh", "Scene notes"), activePlan.notes, (notes) => patchPlan({ notes }))}
                <label className="field">{tr("Thêm tài nguyên có sẵn", "Add existing media")}
                  <select value="" onChange={(event) => patchPlan({ assetPaths: [...new Set([...activePlan.assetPaths, event.target.value].filter(Boolean))] })}>
                    <option value="">{tr("Chọn tài nguyên", "Select media")}</option>
                    {media.filter((item) => item.category !== "source").map((item) => <option key={item.id} value={item.relPath}>{item.name}</option>)}
                  </select>
                </label>
                <label className="field">{tr("Gắn nguồn vào cảnh", "Attach source to scene")}
                  <select value="" onChange={(event) => patchPlan({ sourceIds: [...new Set([...activePlan.sourceIds, event.target.value].filter(Boolean))] })}>
                    <option value="">{tr("Chọn nguồn", "Select source")}</option>
                    {production.sources.map((source) => <option key={source.id} value={source.id}>{source.title}</option>)}
                  </select>
                </label>
                {line(tr("Đường dẫn SRT/ASS trong dự án", "Project-relative SRT/ASS path"), activePlan.subtitlePath, (subtitlePath) => patchPlan({ subtitlePath, subtitleTiming: "imported", subtitleVoicePath: "" }))}
              </fieldset>
              <div className="row script-pro-controls">
                {(["srt", "ass"] as const).map((format) => <button type="button" key={format} className="secondary"
                  disabled={activePlan.locked || !activePlan.voice || activePlan.voice.sourceText.trim() !== activeScene.narration.trim()}
                  onClick={() => run(async () => {
                    await persist();
                    const result = await ipc.prepareScriptSceneSubtitles(project.id, activeScene.id, format);
                    patchPlan({ subtitlePath: result.path, subtitleTiming: result.timing, subtitleVoicePath: activePlan.voice?.path ?? "" });
                    await persist();
                  })}>{tr("Tạo", "Generate")} {format.toUpperCase()}</button>)}
                {activePlan.subtitleTiming === "estimated" && <span className="muted">{tr("Mốc ước tính", "Estimated timings")}</span>}
                {activePlan.subtitleTiming === "voice_word_timestamps" && <span className="muted">{tr("Mốc từ giọng đọc", "Voice word timestamps")}</span>}
                {subtitlesOutdated && <span className="badge warn">{tr("Phụ đề cần cập nhật", "Subtitles out of date")}</span>}
              </div>
              {activePlan.assetPaths.map((path) => <div key={path} className="row script-path">
                <span>{path} · {media.some((item) => item.relPath === path) ? tr("Đã liên kết", "Linked") : tr("Thiếu tệp", "Missing")}</span>
                <button type="button" className="icon-btn" aria-label={tr("Bỏ liên kết tài nguyên", "Unlink media")} disabled={activePlan.locked}
                  onClick={() => patchPlan({ assetPaths: activePlan.assetPaths.filter((value) => value !== path) })}><Trash2 size={13} /></button>
              </div>)}
              {production.sources.filter((source) => activePlan.sourceIds.includes(source.id)).map((source) => <div className="row" key={source.id}>
                <span>{source.title}</span><button type="button" className="icon-btn" aria-label={tr("Bỏ liên kết nguồn", "Unlink source")} disabled={activePlan.locked}
                  onClick={() => patchPlan({ sourceIds: activePlan.sourceIds.filter((id) => id !== source.id) })}><Trash2 size={13} /></button>
              </div>)}
              {activePlan.voice && <button type="button" className="secondary" disabled={activePlan.locked || activePlan.voice.sourceText.trim() !== activeScene.narration.trim()}
                onClick={() => patchScene({ durationSecs: (activePlan.voice?.durationMs ?? 0) / 1000 })}>
                {tr("Khớp cảnh theo voice", "Fit scene to voice")} · {(activePlan.voice.durationMs / 1000).toFixed(2)}s
              </button>}
              {panel === "storyboard" && doc.storyboard.filter((card) => card.sceneId === activeScene.id).map((card) => {
                const update = (patch: Partial<typeof card>) => edit((current) => ({
                  ...current, storyboard: current.storyboard.map((item) => item.id === card.id ? { ...item, ...patch } : item),
                }));
                return <fieldset key={card.id} disabled={activePlan.locked} className="script-form-grid">
                  {line(tr("Góc máy", "Shot type"), card.shotType, (shotType) => update({ shotType }))}
                  {line(tr("Bố cục", "Composition"), card.compositionNotes, (compositionNotes) => update({ compositionNotes }))}
                  {line(tr("Ghi chú âm thanh", "Audio notes"), card.audioNotes, (audioNotes) => update({ audioNotes }))}
                </fieldset>;
              })}
            </details>}
          </>}

          {panel === "versions" && <>
            <button type="button" className="secondary" onClick={() => run(async () => {
              await persist();
              await persist(tr("Phiên bản lưu thủ công", "Manual checkpoint"));
              await loadVersions();
            })}><History size={14} />{tr("Lưu phiên bản", "Save version")}</button>
            {versions.map((item) => <button key={item.id} type="button" className="secondary"
              onClick={() => run(async () => setVersion(await ipc.getScriptVersion(project.id, item.id)))}>
              {item.label} · {new Date(item.createdAt).toLocaleString(language)}
            </button>)}
            {versions.length > 0 && versions.length % 30 === 0 &&
              <button type="button" className="secondary" onClick={() => run(() => loadVersions(versions.length))}>{tr("Tải thêm", "Load more")}</button>}
            {version && <>
              <div className="script-version-compare">
                <div><strong>{tr("Phiên bản đã lưu", "Saved version")}</strong><pre>{version.scriptText}</pre></div>
                <div><strong>{tr("Bản hiện tại", "Current version")}</strong><pre>{doc.scriptText}</pre></div>
              </div>
              <button type="button" className="secondary" onClick={() => apply(() => set(version), tr("Trước khi khôi phục", "Before restore"))}>{tr("Khôi phục phiên bản", "Restore version")}</button>
            </>}
          </>}
        </section>

        <aside className="bento-card script-pro-ai" aria-label={tr("Trợ lý tiền kỳ", "Pre-production assistant")}>
          <h2>{tr("Trợ lý tiền kỳ", "Pre-production assistant")}</h2>
          <label className="field">{tr("Thao tác AI", "AI action")}
            <select value={action} onChange={(event) => setAction(event.target.value as ScriptAction | "auto")}>
              <option value="auto">{tr("Tự động", "Automatic")}</option>
              {actions.map((value) => <option key={value} value={value}>{actionNames[value]}</option>)}
            </select>
          </label>
          {area(tr("Yêu cầu của bạn", "Your request"), instruction, setInstruction)}
          {selection && <span className="muted">{tr("Đã chọn đoạn văn cho thao tác Viết lại.", "Text selected for Revise.")}</span>}
          <div className="row script-pro-controls">
            <button type="button" className="primary" onClick={() => launch()}
              disabled={!props.activeProfileId || props.agentBusy || jobLoading || draft.busy || draft.blocked || running}>
              <Sparkles size={14} />{tr("Gửi yêu cầu", "Ask agent")}
            </button>
            {(running || props.approval) && <button type="button" className="secondary" onClick={props.onAgentMonitor}>
              {tr("Theo dõi agent", "Monitor agent")}
            </button>}
            {job && !running && <button type="button" className="secondary" onClick={forgetJob}>{tr("Đóng đề xuất", "Dismiss proposal")}</button>}
          </div>
          {running && <p role="status" className="muted">{tr("Agent đang chuẩn bị đề xuất…", "The agent is preparing a proposal…")}</p>}
          {reply && !running && !proposal && <div role="alert"><p>{tr("Kết quả chưa có định dạng để áp dụng.", "This response cannot be applied as a structured proposal.")}</p><pre>{reply.content}</pre></div>}
          {proposal && job && <div className="script-ai-proposal">
            <strong>{actionNames[job.action]}</strong>
            {proposal.text && <pre>{proposal.text}</pre>}
            {job.action === "draft" || job.action === "revise" ?
              <button type="button" className="secondary" onClick={() => {
                const selected = job.selection;
                if (selected && doc.scriptText.slice(selected.start, selected.end) !== selected.text) {
                  setStatus(tr("Đoạn đã thay đổi. Chọn lại đoạn và gửi yêu cầu mới.", "The selected text changed. Select it again and submit a new request."));
                  return;
                }
                apply(() => {
                  edit((current) => ({ ...current, scriptText: selected
                    ? current.scriptText.slice(0, selected.start) + proposal.text + current.scriptText.slice(selected.end)
                    : proposal.text }));
                  setPanel("script");
                });
              }}>{tr("Áp dụng lời thoại", "Apply narration")}</button> : null}
            {["outline", "research"].includes(job.action) &&
              <button type="button" className="secondary" onClick={() => apply(() => brief({ outline: [production.outline, proposal.text].filter(Boolean).join("\n\n") }))}>
                {tr("Lưu vào dàn ý", "Add to outline")}
              </button>}
            {proposal.hooks.map((hook, index) => <div className="editorial-item script-proposal-row" key={index}>
              <strong>{hook.text} · {hook.duration}s</strong><span>{hook.visual} {hook.motion}</span><span className="muted">{hook.reason}</span>
              <button type="button" className="secondary" onClick={() => apply(() => brief({ hook: hook.text }))}>{tr("Dùng hook này", "Use this hook")}</button>
            </div>)}
            {proposal.findings.map((item, index) => <div key={index} className="editorial-item script-proposal-row">
              <strong>{item.location}</strong><span>{item.reason}</span><span>{item.suggestion}</span>
            </div>)}
            {proposal.scenes.length > 0 && <>
              <ol>{proposal.scenes.map((scene, index) => <li key={index}>{scene.title} · {scene.durationSecs}s</li>)}</ol>
              <button type="button" className="secondary" onClick={() => apply(() => {
                appendScenes(proposal.scenes); setPanel("scenes");
              })}>{tr("Thêm cảnh đề xuất", "Append proposed scenes")}</button>
            </>}
          </div>}
          <label className="field">{tr("Phạm vi voice", "Voice scope")}
            <select value={voiceTarget} onChange={(event) => setVoiceTarget(event.target.value)}>
              <option value="">{tr("Toàn bộ lời thoại", "All narration")}</option>
              {doc.scenes.map((scene) => <option key={scene.id} value={scene.id}>{scene.title}</option>)}
            </select>
          </label>
          <CompactVoiceBar projectId={project.id} getText={() => voiceText}
            onVoiceGenerated={(path, durationMs, sourceText, words) => {
              const relative = projectRelativePath(project.rootPath, path);
              if (!relative) { setStatus(tr("Voice nằm ngoài thư mục dự án.", "Voice is outside the project directory.")); return; }
              const nextVoice = { path: relative, durationMs, sourceText, words };
              edit((current) => {
                if (!voiceTarget) return { ...current, production: { ...current.production, voice: nextVoice } };
                if (!current.scenes.some((scene) => scene.id === voiceTarget)) return current;
                return { ...current, production: { ...current.production, scenePlans: { ...current.production.scenePlans,
                  [voiceTarget]: { ...emptyScenePlan(), ...current.production.scenePlans[voiceTarget], voice: nextVoice },
                } } };
              });
              props.onAttachmentImported(project.id);
            }} />
          {voice && <div className="muted">{tr("Voice thực tế", "Measured voice")} · {(voice.durationMs / 1000).toFixed(2)}s
            {voice.sourceText.trim() !== voiceText.trim() && ` · ${tr("Lời thoại đã thay đổi", "Narration changed")}`}
          </div>}
        </aside>
      </div>
      <footer className="script-status row" aria-live="polite">
        <span>{words} {tr("từ", "words")} · {doc.scenes.length} {tr("cảnh", "scenes")}</span>
        <span>{tr("Đọc ước tính", "Estimated reading")} {clock(words / 2.5)} · {tr("Phân cảnh", "Schedule")} {clock(total)}</span>
        <span>{saving ? tr("Đang lưu…", "Saving…") : dirty ? tr("Có chỉnh sửa", "Unsaved changes") : tr("Đã lưu", "Saved")}</span>
        {status && <span className="script-path">{status}</span>}
        {error && <strong role="alert">{error}</strong>}
        {recovery && <button type="button" className="secondary" onClick={() => apply(() => {
          set(recovery); setRecovery(null);
        }, tr("Trước khi khôi phục bản nháp", "Before draft recovery"))}>{tr("Khôi phục bản nháp", "Recover local draft")}</button>}
      </footer>
    </section>
  );
}
