import { AttachmentComposer, pickChatAttachments } from "../../../components/attachments/AttachmentComposer";
import { attachmentError, useAttachmentDraft } from "../../../components/attachments/attachmentState";
import React, { useEffect, useRef, useState } from "react";
import {
  Bot,
  Check,
  FileCode2,
  History,
  Paperclip,
  Send,
  ShieldCheck,
  Square,
  Undo2,
  Wrench,
  X,
} from "lucide-react";
import { nleIpc } from "../hooks/useNleIpc";
import { nleT, type NleLang } from "../i18n/nleTranslations";
import { AgentCompatibilityWizard } from "./AgentCompatibilityWizard";
import type {
  AgentEditingCompatibility,
  EditorTransaction,
  GeneratedEditorSkill,
  NleAgentMessage,
  NleAgentMode,
  NleCheckpoint,
  NlePermissionPolicy,
  NleProject,
  TransactionPreview,
  UniversalCapabilityRegistry,
} from "../types";

interface AgentEditorPanelProps {
  lang: NleLang;
  project: NleProject;
  selectedClipIds: Set<string>;
  onProjectMutated: (nextProject: NleProject) => void;
  onClose: () => void;
  onAttachmentImported: (id: string) => void;
}

const MODES: Array<{ id: NleAgentMode; label: string; labelVi: string }> = [
  { id: "chat", label: "Chat", labelVi: "Trò chuyện" },
  { id: "analyze", label: "Analyze", labelVi: "Phân tích" },
  { id: "plan", label: "Plan", labelVi: "Lập kế hoạch" },
  { id: "edit", label: "Edit", labelVi: "Chỉnh sửa" },
  { id: "auto_edit", label: "Auto Edit", labelVi: "Tự động dựng" },
  { id: "review", label: "Review", labelVi: "Đánh giá" },
  { id: "export", label: "Export", labelVi: "Xuất" },
];

const QUICK_PROMPTS = [
  "Cut the silent parts.",
  "Make this a 45-second YouTube Short.",
  "Add Vietnamese subtitles.",
  "Add cinematic color grading.",
  "Add smooth transitions.",
  "Zoom in for emphasis.",
];

export const AgentEditorPanel: React.FC<AgentEditorPanelProps> = ({
  lang,
  project,
  selectedClipIds,
  onProjectMutated,
  onClose,
  onAttachmentImported,
}) => {
  const [profiles, setProfiles] = useState<Array<{ id: string; name: string; adapterKind: string; defaultModel: string | null }>>([]);
  const draft = useAttachmentDraft({ projectId: project.id, projectKind: "editor", surface: "nle" }, onAttachmentImported);
  const profileId = draft.preferences.profileId ?? "local-planner";
  const setProfileId = (value: string) => draft.setPreference("profileId", value);
  const [models, setModels] = useState<Array<{ id: string; name: string }>>([]);
  const modelId = draft.preferences["model:" + profileId] ?? "";
  const setModelId = (value: string) => draft.setPreference("model:" + profileId, value);
  const mode = (draft.preferences.mode as NleAgentMode | undefined) ?? "edit";
  const setMode = (value: NleAgentMode) => draft.setPreference("mode", value);
  const [policy, setPolicy] = useState<NlePermissionPolicy>("confirm_before_apply");
  const [includeTimeline, setIncludeTimeline] = useState(true);
  const [includeMedia, setIncludeMedia] = useState(true);
  const [includeMarkers, setIncludeMarkers] = useState(true);
  const { prompt, setPrompt } = draft;
  const runDraft = useRef<{ id?: string; text: string; paths: string[] } | null>(null);
  const draftRef = useRef(draft);
  draftRef.current = draft;
  const [sessionId, setSessionId] = useState<string | null>(null);
  const [messages, setMessages] = useState<NleAgentMessage[]>([]);
  const [activeRunId, setActiveRunId] = useState<string | null>(null);
  const [pendingTx, setPendingTx] = useState<{ tx: EditorTransaction; preview: TransactionPreview } | null>(null);
  const [checkpoints, setCheckpoints] = useState<NleCheckpoint[]>([]);
  const [showCheckpoints, setShowCheckpoints] = useState(false);
  const [statusNote, setStatusNote] = useState<string | null>(null);
  const [compat, setCompat] = useState<AgentEditingCompatibility | null>(null);
  const [showWizard, setShowWizard] = useState(false);
  const [showSkillModal, setShowSkillModal] = useState(false);
  const [skillViewTab, setSkillViewTab] = useState<"minimal" | "full" | "capabilities">("minimal");
  const [generatedSkill, setGeneratedSkill] = useState<GeneratedEditorSkill | null>(null);
  const [capRegistry, setCapRegistry] = useState<UniversalCapabilityRegistry | null>(null);

  useEffect(() => {
    void nleIpc.listHostAgentProfiles().then(setProfiles).catch(() => {});
    void nleIpc.listCheckpoints(project.id).then(setCheckpoints).catch(() => {});
    void nleIpc.listAgentSessions(project.id).then(async (sessions) => {
      if (sessions.length > 0) {
        setSessionId(sessions[0].id);
        setMessages(await nleIpc.listAgentMessages(sessions[0].id).catch(() => []));
      }
    }).catch(() => {});
  }, [project.id]);

  useEffect(() => {
    void nleIpc.detectAgentProtocols(profileId).then(setCompat).catch(() => setCompat(null));
    let current = true;
    if (profileId === "local-planner") {
      setModels([]);
      return;
    }
    void nleIpc
      .discoverHostAgentModels(profileId)
      .then((res) => {
        if (!current) return;
        setModels(res.models ?? []);
        if (!draftRef.current.preferences["model:" + profileId]) setModelId(res.models?.[0]?.id ?? "");
      })
      .catch(() => { if (current) setModels([]); });
    return () => { current = false; };
  }, [profileId]);

  useEffect(() => {
    if (!showSkillModal) return;
    if (skillViewTab === "capabilities") {
      void nleIpc.getCapabilityRegistry(policy).then(setCapRegistry).catch(() => {});
    } else {
      void nleIpc
        .getEditorSkill({ tier: skillViewTab, mode, promptHint: prompt || null, policy })
        .then(setGeneratedSkill)
        .catch(() => {});
    }
  }, [showSkillModal, skillViewTab, mode, policy, prompt]);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let alive = true;
    void nleIpc
      .onAgentStream((evt) => {
        if (!alive || evt.projectId !== project.id) return;
        setMessages((prev) => {
          const idx = prev.findIndex((m) => m.id === evt.messageId);
          if (idx === -1) {
            return [
              ...prev,
              {
                id: evt.messageId,
                sessionId: evt.sessionId,
                role: "assistant",
                mode,
                content: evt.textDelta ?? "",
                transactionJson: evt.transactionJson,
                status: evt.status,
                createdAt: new Date().toISOString(),
              },
            ];
          }
          const copy = [...prev];
          copy[idx] = {
            ...copy[idx],
            content: copy[idx].content + (evt.textDelta ?? ""),
            transactionJson: evt.transactionJson ?? copy[idx].transactionJson,
            status: evt.status,
          };
          return copy;
        });

        if (evt.status !== "running") {
          setActiveRunId(null);
          const sent = runDraft.current;
          if (sent && (!sent.id || sent.id === evt.runId)) runDraft.current = null;
          if (evt.appliedRevision) {
            void nleIpc.openProject(project.id).then((fresh) => {
              onProjectMutated(fresh);
              setStatusNote(`Applied AI edit → rev ${fresh.revision}`);
            });
            void nleIpc.listCheckpoints(project.id).then(setCheckpoints);
          } else if (evt.transactionJson) {
            try {
              const tx = JSON.parse(evt.transactionJson) as EditorTransaction;
              if (tx.project_id !== project.id) {
                setStatusNote("The agent transaction targets a different Video Editor project.");
                return;
              }
              void nleIpc.previewTransaction(tx, policy).then((preview) => {
                setPendingTx({ tx, preview });
              });
            } catch {
              // invalid tx json
            }
          }
          if (evt.error) setStatusNote(evt.error);
        }
      })
      .then((fn) => {
        if (alive) unlisten = fn; else fn();
      });
    return () => {
      alive = false;
      if (unlisten) unlisten();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [project.id, policy]);

  const handleSend = async (textOverride?: string) => {
    const content = (textOverride ?? prompt).trim();
    if (!content || activeRunId || !draft.beginSubmission()) return;
    const sent = { text: content, paths: draft.paths, id: undefined as string | undefined };
    runDraft.current = sent;
    setStatusNote(null);
    setPendingTx(null);
    let dispose: (() => void) | undefined;
    try {
      // Keep the draft settlement listener through workspace switches until this request ends.
      dispose = await nleIpc.onAgentStream((event) => {
        if (event.projectId !== project.id || event.status === "running" || (sent.id && sent.id !== event.runId)) return;
        draft.finishSubmission(event.status === "completed", sent.text, sent.paths);
        dispose?.();
      });
      const [runId, sid] = await nleIpc.runAgentEdit({
        projectId: project.id,
        sessionId,
        agentProfileId: profileId,
        modelId: modelId || null,
        mode,
        policy,
        prompt: content,
        includeTimeline,
        selectedClipIds: Array.from(selectedClipIds),
        includeMedia,
        includeMarkers,
        attachments: sent.paths,
        attachmentNames: draft.originalNames,
      });
      sent.id = runId;
      if (runDraft.current === sent) setActiveRunId(runId);
      setSessionId(sid);
      const stored = await nleIpc.listAgentMessages(sid);
      setMessages(stored);
    } catch (error) {
      dispose?.();
      runDraft.current = null;
      draft.finishSubmission(false, content, sent.paths);
      setStatusNote(attachmentError(error));
    }
  };

  const handleApplyPending = async () => {
    if (!pendingTx) return;
    try {
      if (pendingTx.tx.project_id !== project.id) {
        setPendingTx(null);
        setStatusNote("The agent transaction targets a different Video Editor project.");
        return;
      }
      const committed = await nleIpc.applyTransaction(pendingTx.tx, policy, true);
      onProjectMutated(committed.project);
      setPendingTx(null);
      setStatusNote(`Committed ${committed.appliedCount} op(s) → rev ${committed.project.revision}`);
      setCheckpoints(await nleIpc.listCheckpoints(project.id));
    } catch (e) {
      setStatusNote(e instanceof Error ? e.message : String(e));
    }
  };

  return (
    <aside className="nle-panel nle-ai-panel">
      <div className="nle-preview-top">
        <div className="nle-preview-meta">
          <Bot size={14} />
          <span className="nle-section-title">{lang === "vi" ? "Trợ lý AI NLE" : "AI Video Agent"}</span>
          <span className="nle-chip">r{project.revision}</span>
        </div>
        <div className="nle-preview-meta">
          <button
            className="nle-icon-btn"
            onClick={() => setShowSkillModal(true)}
            title={nleT(lang, "viewSkillBtn")}
            aria-label={nleT(lang, "viewSkillBtn")}
          >
            <FileCode2 size={13} />
          </button>
          <button
            className="nle-icon-btn"
            onClick={() => setShowWizard(true)}
            title={nleT(lang, "onboardBtn")}
            aria-label={nleT(lang, "onboardBtn")}
          >
            <Wrench size={13} />
          </button>
          <button
            className={`nle-icon-btn ${showCheckpoints ? "active" : ""}`}
            onClick={() => setShowCheckpoints((v) => !v)}
            title="Checkpoints & Undo AI"
            aria-label="Checkpoints"
          >
            <History size={13} />
          </button>
          <button className="nle-icon-btn" onClick={onClose} aria-label="Close AI Panel">
            <X size={13} />
          </button>
        </div>
      </div>

      {/* Auto-selected Protocol & Compatibility Bar */}
      <div style={{ display: "flex", flexWrap: "wrap", alignItems: "center", justifyContent: "space-between", gap: 4, padding: "4px 10px", borderBottom: "1px solid var(--border)", fontSize: 10 }}>
        <span
          className="nle-chip"
          title={compat?.notes?.join(" ") ?? ""}
          style={{ maxWidth: "100%", minWidth: 0, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}
        >
          {compat ? `${compat.selectedProtocol} · ${compat.adapterKind}` : profileId}
        </span>
        <div style={{ display: "flex", gap: 4, flexShrink: 0 }}>
          <button className="nle-btn-ghost" style={{ fontSize: 10, padding: "1px 5px", minHeight: 20 }} onClick={() => setShowSkillModal(true)}>
            {nleT(lang, "viewSkillBtn")}
          </button>
          <button className="nle-btn-ghost" style={{ fontSize: 10, padding: "1px 5px", minHeight: 20 }} onClick={() => setShowWizard(true)}>
            {nleT(lang, "onboardBtn")}
          </button>
        </div>
      </div>

      {/* Agent, Model & Permission Controls */}
      <div style={{ padding: "8px 10px", borderBottom: "1px solid var(--border)", display: "flex", flexDirection: "column", gap: 6 }}>
        <div className="nle-grid-2">
          <select
            className="nle-select-compact"
            value={profileId}
            onChange={(e) => setProfileId(e.target.value)}
            aria-label="Agent selector"
          >
            <option value="local-planner">Local NLE Planner (offline)</option>
            {profiles.map((p) => (
              <option key={p.id} value={p.id}>{p.name} ({p.adapterKind})</option>
            ))}
          </select>
          <select
            className="nle-select-compact"
            value={policy}
            onChange={(e) => setPolicy(e.target.value as NlePermissionPolicy)}
            aria-label="Permission policy"
          >
            <option value="read_only">Read-only</option>
            <option value="confirm_before_apply">Confirm edits</option>
            <option value="allow_routine">Allow routine</option>
            <option value="session_auto">Session auto</option>
          </select>
        </div>

        {models.length > 0 && (
          <select
            className="nle-select-compact"
            value={modelId}
            onChange={(e) => setModelId(e.target.value)}
            aria-label="Model selector"
          >
            {models.map((m) => (
              <option key={m.id} value={m.id}>{m.name || m.id}</option>
            ))}
          </select>
        )}

        <div style={{ display: "flex", flexWrap: "wrap", gap: 3 }}>
          {MODES.map((m) => (
            <button
              key={m.id}
              className={`nle-btn-ghost ${mode === m.id ? "active" : ""}`}
              style={{ fontSize: 10, padding: "1px 5px", minHeight: 20 }}
              onClick={() => setMode(m.id)}
            >
              {lang === "vi" ? m.labelVi : m.label}
            </button>
          ))}
        </div>

        <div style={{ display: "flex", gap: 8, fontSize: 10, color: "var(--text-muted)" }}>
          <label><input type="checkbox" checked={includeTimeline} onChange={(e) => setIncludeTimeline(e.target.checked)} /> Timeline</label>
          <label><input type="checkbox" checked={includeMedia} onChange={(e) => setIncludeMedia(e.target.checked)} /> Media</label>
          <label><input type="checkbox" checked={includeMarkers} onChange={(e) => setIncludeMarkers(e.target.checked)} /> Markers</label>
        </div>
      </div>

      {/* Checkpoints Drawer */}
      {showCheckpoints && (
        <div style={{ padding: 8, borderBottom: "1px solid var(--border)", maxHeight: 150, overflowY: "auto", display: "flex", flexDirection: "column", gap: 4 }}>
          <div className="nle-field-row">
            <strong style={{ fontSize: 11 }}>Checkpoints ({checkpoints.length})</strong>
            <button
              className="nle-btn-ghost"
              onClick={async () => {
                await nleIpc.createCheckpoint(project.id, `Manual r${project.revision}`);
                setCheckpoints(await nleIpc.listCheckpoints(project.id));
              }}
            >
              + Save
            </button>
          </div>
          {checkpoints.map((cp) => (
            <div key={cp.id} className="nle-asset-card" style={{ padding: 4 }}>
              <div className="nle-asset-info">
                <div className="nle-asset-name">{cp.label}</div>
                <div className="nle-asset-meta">r{cp.revision} · {cp.source}</div>
              </div>
              <button
                className="nle-btn-secondary"
                style={{ fontSize: 10, padding: "2px 6px", minHeight: 22 }}
                onClick={async () => {
                  const restored = await nleIpc.restoreCheckpoint(project.id, cp.id);
                  onProjectMutated(restored);
                  setStatusNote(`Restored checkpoint r${cp.revision}`);
                }}
              >
                <Undo2 size={10} />
              </button>
            </div>
          ))}
        </div>
      )}

      {/* Messages & Transaction Review */}
      <div className="nle-inspector-body" style={{ flex: 1, minHeight: 0, overflowY: "auto" }}>
        {statusNote && <div className="nle-chip ok" style={{ whiteSpace: "normal" }}>{statusNote}</div>}

        {messages.length === 0 && (
          <div style={{ display: "flex", flexWrap: "wrap", gap: 4 }}>
            {QUICK_PROMPTS.map((q) => (
              <button
                key={q}
                className="nle-card-btn"
                style={{ fontSize: 10, padding: "4px 7px" }}
                onClick={() => void handleSend(q)}
              >
                {q}
              </button>
            ))}
          </div>
        )}

        {messages.map((m) => (
          <div
            key={m.id}
            className="nle-asset-card"
            style={{
              flexDirection: "column",
              alignItems: "stretch",
              background: m.role === "user" ? "var(--item-selected)" : "var(--bg-elevated)",
            }}
          >
            <div className="nle-field-row" style={{ fontSize: 9, textTransform: "uppercase" }}>
              <strong>{m.role} · {m.mode}</strong>
              <span>{m.status}</span>
            </div>
            <div style={{ fontSize: 11, whiteSpace: "pre-wrap", wordBreak: "break-word" }}>
              {m.content || (m.status === "running" ? "Thinking..." : "")}
            </div>
          </div>
        ))}

        {pendingTx && (
          <div className="nle-asset-card" style={{ flexDirection: "column", alignItems: "stretch", borderColor: "var(--action)" }}>
            <div className="nle-field-row">
              <strong style={{ fontSize: 11 }}><ShieldCheck size={12} /> {pendingTx.preview.summary}</strong>
              <span className="nle-chip">r{pendingTx.preview.baseRevision}→r{pendingTx.preview.expectedNextRevision}</span>
            </div>
            <ul style={{ margin: "4px 0", paddingLeft: 16, fontSize: 10 }}>
              {pendingTx.preview.diffLines.map((line, i) => (
                <li key={i}>{line}</li>
              ))}
            </ul>
            {pendingTx.preview.errors.length > 0 && (
              <div className="nle-chip warn" style={{ whiteSpace: "normal" }}>
                {pendingTx.preview.errors.join(" | ")}
              </div>
            )}
            {pendingTx.preview.correctionHints && pendingTx.preview.correctionHints.length > 0 && (
              <div style={{ fontSize: 10, color: "var(--text-muted)", whiteSpace: "pre-wrap" }}>
                Hint: {pendingTx.preview.correctionHints.join(" ")}
              </div>
            )}
            <div className="nle-grid-2">
              <button
                className="nle-btn-primary"
                disabled={!pendingTx.preview.valid}
                onClick={() => void handleApplyPending()}
              >
                <Check size={12} /> Apply Plan
              </button>
              <button className="nle-btn-secondary" onClick={() => setPendingTx(null)}>
                Dismiss
              </button>
            </div>
          </div>
        )}
      </div>

      {/* Composer */}
      <AttachmentComposer draft={draft} lang={lang} enabled className="nle-attachment-composer">
        <textarea
          rows={2}
          value={prompt}
          onChange={(e) => setPrompt(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              void handleSend();
            }
          }}
          placeholder={lang === "vi" ? "Ra lệnh chỉnh sửa video..." : "Tell the agent how to edit this video..."}
          style={{ width: "100%", fontSize: 11, background: "var(--bg-input)", border: "1px solid var(--border-strong)", borderRadius: 6, padding: 6 }}
        />
        <div className="nle-field-row">
          <button
            className="nle-btn-ghost"
            onClick={() => void pickChatAttachments(draft)}
            disabled={draft.busy}
            title={lang === "vi" ? "Đính kèm tệp" : "Attach files"}
            aria-label={lang === "vi" ? "Đính kèm tệp" : "Attach files"}
          >
            <Paperclip size={12} aria-hidden />
          </button>
          {activeRunId ? (
            <button className="nle-btn-secondary" onClick={() => void nleIpc.cancelAgentEdit(activeRunId)}>
              <Square size={11} /> Stop
            </button>
          ) : (
            <button className="nle-btn-primary" disabled={!prompt.trim() || draft.blocked || draft.busy} onClick={() => void handleSend()}>
              <Send size={11} /> Send
            </button>
          )}
        </div>
      </AttachmentComposer>

      {showWizard && (
        <AgentCompatibilityWizard
          lang={lang}
          onClose={() => setShowWizard(false)}
          onOnboarded={(newId) => {
            void nleIpc.listHostAgentProfiles().then(setProfiles).catch(() => {});
            setProfileId(newId);
            setStatusNote(`Onboarded and selected agent profile ${newId}`);
          }}
        />
      )}

      {showSkillModal && (
        <div className="nle-modal-backdrop" role="dialog" aria-modal="true" aria-label="Generated Video Editor Skill">
          <div className="nle-modal" style={{ width: "min(740px, 94vw)", maxHeight: "88vh", display: "flex", flexDirection: "column" }}>
            <div className="nle-modal-header">
              <strong>Auto-Generated Editor Skill & Capabilities</strong>
              <button className="nle-icon-btn" onClick={() => setShowSkillModal(false)} aria-label={nleT(lang, "close")}>
                <X size={14} />
              </button>
            </div>
            <div style={{ display: "flex", gap: 6, padding: "8px 14px", borderBottom: "1px solid var(--border)" }}>
              <button className={`nle-btn-ghost ${skillViewTab === "minimal" ? "active" : ""}`} onClick={() => setSkillViewTab("minimal")}>Minimal Skill</button>
              <button className={`nle-btn-ghost ${skillViewTab === "full" ? "active" : ""}`} onClick={() => setSkillViewTab("full")}>Full Skill</button>
              <button className={`nle-btn-ghost ${skillViewTab === "capabilities" ? "active" : ""}`} onClick={() => setSkillViewTab("capabilities")}>Capability Registry JSON</button>
              {skillViewTab !== "capabilities" && generatedSkill && (
                <span className="nle-chip" style={{ marginLeft: "auto" }}>
                  ~{generatedSkill.estimatedTokens} tok · {generatedSkill.includedToolCount}/{generatedSkill.totalToolCount} tools
                </span>
              )}
            </div>
            <pre
              className="nle-modal-body"
              style={{
                flex: 1,
                overflowY: "auto",
                margin: 0,
                fontSize: 11,
                whiteSpace: "pre-wrap",
                wordBreak: "break-word",
                fontFamily: "monospace",
              }}
            >
              {skillViewTab === "capabilities"
                ? JSON.stringify(capRegistry, null, 2)
                : generatedSkill?.markdown ?? "Loading..."}
            </pre>
          </div>
        </div>
      )}
    </aside>
  );
};
