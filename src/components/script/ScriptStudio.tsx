import { AttachmentComposer, pickChatAttachments } from "../attachments/AttachmentComposer";
import { useAttachmentDraft, type AttachmentDraft } from "../attachments/attachmentState";
import React, { useEffect, useState } from "react";
import {
  ArrowRightCircle,
  AudioLines,
  BookOpen,
  Download,
  Plus,
  Paperclip,
  Save,
  Sparkles,
  Trash2,
} from "lucide-react";
import { useI18n } from "../../i18n/I18nContext";
import { ipc } from "../../lib/ipc";
import type { Project, ScriptScene, StoryboardCard } from "../../types";
import { FlatSelect } from "../ui/Select";
import { CompactVoiceBar } from "../tts/CompactVoiceBar";

interface ScriptStudioProps {
  project: Project | null;
  language: "en" | "vi";
  hasActiveAgent: boolean;
  onChangeLanguage: (lang: "en" | "vi") => void;
  onGenerateScriptWithAgent: (prompt: string, draft: AttachmentDraft) => Promise<void>;
  onAttachmentImported: (id: string) => void;
  onTransferToVideoAgent: (approvedPrompt: string) => void;
  onOpenInVideoEditor?: (payload: {
    title: string;
    scriptText: string;
    scenes: Array<{ title: string; durationSecs: number; narration: string }>;
  }) => void;
  onSendToAudioStudio?: (text: string) => void;
}

export const ScriptStudio: React.FC<ScriptStudioProps> = ({
  project,
  language,
  hasActiveAgent,
  onChangeLanguage,
  onGenerateScriptWithAgent,
  onAttachmentImported,
  onTransferToVideoAgent,
  onOpenInVideoEditor,
  onSendToAudioStudio,
}) => {
  const { t } = useI18n();
  const [title, setTitle] = useState("");
  const [savedIdea, setSavedIdea] = useState("");
  const attachmentDraft = useAttachmentDraft({
    projectId: project?.id ?? null, projectKind: "studio", surface: "script",
  }, onAttachmentImported);
  const idea = attachmentDraft.preferences.hasIdea === "yes" ? attachmentDraft.prompt : savedIdea;
  const setIdea = (text: string) => {
    attachmentDraft.setPreference("hasIdea", "yes");
    attachmentDraft.setPrompt(text);
  };
  const [scriptText, setScriptText] = useState("");
  const [scenes, setScenes] = useState<ScriptScene[]>([]);
  const [storyboard, setStoryboard] = useState<StoryboardCard[]>([]);
  const [notes, setNotes] = useState("");
  const [status, setStatus] = useState<string | null>(null);

  useEffect(() => {
    if (!project) return;
    let current = true;
    void ipc.getScriptDoc(project.id).then((doc) => {
      if (!current) return;
      if (doc) {
        setTitle(doc.title);
        setSavedIdea(doc.idea);
        setScriptText(doc.scriptText);
        setScenes(doc.scenes);
        setStoryboard(doc.storyboard);
        setNotes(doc.notes);
      } else {
        setTitle(project.name);
        setSavedIdea("");
        setScriptText("");
        setScenes([]);
        setStoryboard([]);
        setNotes("");
      }
    }).catch(() => {});
    return () => { current = false; };
  }, [project?.id]);

  if (!project) {
    return (
      <div className="empty-state" style={{ flex: 1 }}>
        <div className="empty-state-title">{t("scriptHeading")}</div>
        <div className="muted">{t("scriptNoProject")}</div>
      </div>
    );
  }

  const persist = async () => {
    await ipc.saveScriptDoc({
      projectId: project.id,
      title,
      language,
      idea,
      scriptText,
      scenes,
      storyboard,
      notes,
    });
    setStatus(t("scriptSavedMsg"));
  };

  const handleAddScene = () => {
    const id = crypto.randomUUID();
    const index = scenes.length + 1;
    setScenes((prev) => [
      ...prev,
      {
        id,
        index,
        title: language === "vi" ? `Cảnh ${index}` : `Scene ${index}`,
        durationSecs: 4,
        narration: "",
        visualCue: "",
        cameraMotion: "Smooth pan",
      },
    ]);
    setStoryboard((prev) => [
      ...prev,
      {
        id: crypto.randomUUID(),
        sceneId: id,
        shotType: "Medium Shot",
        compositionNotes: "",
        audioNotes: "",
      },
    ]);
  };

  const handleExportPackage = async () => {
    await persist();
    const outPath = await ipc.exportProductionPackage(project.id);
    setStatus(outPath);
  };

  const handleTransfer = async () => {
    await persist();
    const scenesSummary = scenes
      .map(
        (s) =>
          `Scene ${s.index} (${s.durationSecs}s) - ${s.title}: Visual [${s.visualCue}], Camera [${s.cameraMotion}], Voiceover [${s.narration}]`
      )
      .join("\n");
    const prompt = `Build a ${project.engineId} video composition from this approved script (${language.toUpperCase()}):\nTitle: ${title}\nIdea: ${idea}\n\nScript:\n${scriptText}\n\nScenes:\n${scenesSummary}\n\nNotes:\n${notes}`;
    onTransferToVideoAgent(prompt);
  };

  return (
    <div className="script-workspace">
      <div
        style={{ maxWidth: 1240, margin: "0 auto", gap: 14 }}
        className="bento-grid"
      >
        <div className="bento-card bento-col-12">
          <div className="row" style={{ justifyContent: "space-between", flexWrap: "wrap", gap: 10 }}>
            <div style={{ minWidth: 0 }}>
              <div className="row">
                <BookOpen size={16} color="var(--accent)" />
                <strong style={{ fontFamily: "var(--font-display)", fontSize: 15 }}>
                  {t("scriptHeading")}
                </strong>
              </div>
              <div className="muted">{t("scriptSub")}</div>
            </div>

            <div className="row" style={{ flexWrap: "wrap", gap: 10 }}>
              <div className="script-toolbar-group">
                <div style={{ width: 124 }}>
                  <FlatSelect
                    compact
                    value={language}
                    onChange={(v) => onChangeLanguage(v as "en" | "vi")}
                    options={[
                      { value: "en", label: "English" },
                      { value: "vi", label: "Tiếng Việt" },
                    ]}
                  />
                </div>
                <button
                  className="secondary"
                  disabled={!hasActiveAgent || attachmentDraft.blocked || attachmentDraft.busy}
                  onClick={() =>
                    onGenerateScriptWithAgent(
                      `Write a structured ${
                        language === "vi" ? "Vietnamese" : "English"
                      } video script and scene breakdown (without editing source files yet) for: Title="${title}", Idea="${idea}".`,
                      attachmentDraft,
                    )
                  }
                >
                  <Sparkles size={13} /> {t("scriptAiDraft")}
                </button>
                <button className="secondary" onClick={() => void persist()}>
                  <Save size={13} /> {t("scriptSave")}
                </button>
                <button className="secondary" onClick={() => void handleExportPackage()}>
                  <Download size={13} /> {t("scriptExportPkg")}
                </button>
              </div>
              <div className="script-toolbar-group">
                <button className="primary" onClick={() => void handleTransfer()}>
                  <ArrowRightCircle size={13} /> {t("scriptSendToAgent")}
                </button>
                {onSendToAudioStudio && (
                  <button
                    className="secondary"
                    onClick={() =>
                      onSendToAudioStudio(
                        scriptText.trim() ||
                          scenes
                            .map((s) => s.narration)
                            .filter(Boolean)
                            .join("\n\n")
                      )
                    }
                  >
                    <AudioLines size={13} /> {t("tabAudioStudio")}
                  </button>
                )}
                {onOpenInVideoEditor && (
                  <button
                    className="secondary"
                    onClick={() =>
                      onOpenInVideoEditor({
                        title,
                        scriptText,
                        scenes: scenes.map((s) => ({
                          title: s.title,
                          durationSecs: s.durationSecs,
                          narration: s.narration,
                        })),
                      })
                    }
                  >
                    <ArrowRightCircle size={13} /> {t("openInVideoEditor")}
                  </button>
                )}
              </div>
            </div>
          </div>
          {status && <div className="badge ok">{status}</div>}
        </div>

        <div className="bento-card bento-col-6">
          <div className="field">
            <label>{t("scriptTitleLabel")}</label>
            <input
              type="text"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
            />
          </div>
          <AttachmentComposer draft={attachmentDraft} enabled={Boolean(project)} lang={language} className="field">
            <label htmlFor="script-idea">{t("scriptIdeaLabel")}</label>
            <input id="script-idea" data-chat-prompt type="text" value={idea} onChange={(event) => setIdea(event.target.value)} />
            <div className="row">
              <button type="button" className="secondary" disabled={attachmentDraft.busy}
                onClick={() => void pickChatAttachments(attachmentDraft)}>
                <Paperclip size={13} aria-hidden /> {t("attachFileTip")}
              </button>
            </div>
          </AttachmentComposer>
        </div>

        <div className="bento-card bento-col-6">
          <div className="field" style={{ flex: 1 }}>
            <label>{t("scriptNotesLabel")}</label>
            <textarea
              rows={4}
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
              style={{ flex: 1 }}
            />
          </div>
        </div>

        <div className="bento-card bento-col-12">
          <div className="field">
            <label>{t("scriptEditorLabel")}</label>
            <textarea
              className="script-editor-area"
              rows={9}
              value={scriptText}
              onChange={(e) => setScriptText(e.target.value)}
            />
          </div>
          <CompactVoiceBar
            projectId={project.id}
            getText={() =>
              scriptText.trim() || scenes.map((s) => s.narration).filter(Boolean).join("\n")
            }
            onVoiceGenerated={(audioPath, durationMs) => {
              setStatus(`Voiceover saved (${(durationMs / 1000).toFixed(2)}s): ${audioPath}`);
              onAttachmentImported(project.id);
            }}
          />
        </div>

        <div className="bento-card bento-col-12">
          <div className="row" style={{ justifyContent: "space-between" }}>
            <strong>
              {t("scriptScenesLabel")} ({scenes.length})
            </strong>
            <button className="secondary" onClick={handleAddScene}>
              <Plus size={13} /> {t("scriptAddScene")}
            </button>
          </div>
          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            {scenes.map((sc, idx) => (
              <div
                key={sc.id}
                className="editorial-item script-scene-row"
                style={{
                  padding: 10,
                  display: "grid",
                  gridTemplateColumns: "minmax(0,1.2fr) 78px minmax(0,1.4fr) minmax(0,1.4fr) minmax(0,1fr) 32px",
                  gap: 8,
                  alignItems: "center",
                }}
              >
                <input
                  type="text"
                  value={sc.title}
                  onChange={(e) =>
                    setScenes((prev) =>
                      prev.map((x, i) =>
                        i === idx ? { ...x, title: e.target.value } : x
                      )
                    )
                  }
                />
                <input
                  type="number"
                  step="0.5"
                  min="0.5"
                  value={sc.durationSecs}
                  onChange={(e) =>
                    setScenes((prev) =>
                      prev.map((x, i) =>
                        i === idx
                          ? { ...x, durationSecs: Number(e.target.value) || 2 }
                          : x
                      )
                    )
                  }
                />
                <input
                  type="text"
                  value={sc.visualCue}
                  onChange={(e) =>
                    setScenes((prev) =>
                      prev.map((x, i) =>
                        i === idx ? { ...x, visualCue: e.target.value } : x
                      )
                    )
                  }
                  placeholder="Visual"
                />
                <input
                  type="text"
                  value={sc.narration}
                  onChange={(e) =>
                    setScenes((prev) =>
                      prev.map((x, i) =>
                        i === idx ? { ...x, narration: e.target.value } : x
                      )
                    )
                  }
                  placeholder="Narration"
                />
                <input
                  type="text"
                  value={sc.cameraMotion}
                  onChange={(e) =>
                    setScenes((prev) =>
                      prev.map((x, i) =>
                        i === idx ? { ...x, cameraMotion: e.target.value } : x
                      )
                    )
                  }
                  placeholder="Camera"
                />
                <button
                  className="icon-btn danger"
                  onClick={() => {
                    setScenes((prev) => prev.filter((_, i) => i !== idx));
                    setStoryboard((prev) =>
                      prev.filter((c) => c.sceneId !== sc.id)
                    );
                  }}
                >
                  <Trash2 size={13} />
                </button>
              </div>
            ))}
          </div>
        </div>

        <div className="bento-card bento-col-12">
          <strong>{t("scriptStoryboardLabel")}</strong>
          <div
            style={{
              display: "grid",
              gridTemplateColumns: "repeat(auto-fill, minmax(220px, 1fr))",
              gap: 8,
            }}
          >
            {storyboard.map((card, idx) => {
              const sc = scenes.find((s) => s.id === card.sceneId);
              return (
                <div
                  key={card.id}
                  className="script-storyboard-card"
                  style={{
                    padding: 10,
                    borderRadius: 12,
                    background: "var(--bg-elevated)",
                    border: "2px solid var(--editorial-outline)",
                    boxShadow: "3px 3px 0 var(--shadow-ink)",
                    display: "flex",
                    flexDirection: "column",
                    gap: 6,
                  }}
                >
                  <strong style={{ fontSize: 12 }}>
                    #{idx + 1} {sc?.title ?? "Scene"}
                  </strong>
                  <input
                    type="text"
                    value={card.shotType}
                    onChange={(e) =>
                      setStoryboard((prev) =>
                        prev.map((c) =>
                          c.id === card.id
                            ? { ...c, shotType: e.target.value }
                            : c
                        )
                      )
                    }
                  />
                  <textarea
                    rows={2}
                    value={card.compositionNotes}
                    onChange={(e) =>
                      setStoryboard((prev) =>
                        prev.map((c) =>
                          c.id === card.id
                            ? { ...c, compositionNotes: e.target.value }
                            : c
                        )
                      )
                    }
                  />
                  <input
                    type="text"
                    value={card.audioNotes}
                    onChange={(e) =>
                      setStoryboard((prev) =>
                        prev.map((c) =>
                          c.id === card.id
                            ? { ...c, audioNotes: e.target.value }
                            : c
                        )
                      )
                    }
                  />
                </div>
              );
            })}
          </div>
        </div>
      </div>
    </div>
  );
};
