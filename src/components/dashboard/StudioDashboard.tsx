import { useEffect, useMemo, useState } from "react";
import {
  ArrowRight, AudioLines, Bot, Clapperboard, Cpu, FileText, Film, FolderInput, FolderPlus, Sparkles,
} from "lucide-react";
import { useI18n } from "../../i18n/I18nContext";
import { fbmediaUrl, ipc } from "../../lib/ipc";
import type { EngineStatus, Project, ProjectTemplateInfo, RenderJobRecord, SkillInfo } from "../../types";

interface StudioDashboardProps {
  projects: Project[];
  templates: ProjectTemplateInfo[];
  engines: EngineStatus[];
  skills: SkillInfo[];
  onSelectProject: (project: Project) => void;
  onCreateFromTemplate: (template: ProjectTemplateInfo) => void;
  onOpenNewProject: () => void;
  onImportProject: () => void;
  onOpenStudio: () => void;
  onOpenScript: () => void;
  onOpenAudio: () => void;
  onOpenSettings: (tab: "agents" | "skills" | "engines") => void;
}

function EditorialArtwork() {
  return (
    <svg className="dashboard-hero-art" viewBox="0 0 244 174" aria-hidden="true">
      <g stroke="#171717" strokeWidth="2.7" strokeLinejoin="round">
        <path fill="#171717" d="m51 53 158-20 13 112-158 19z" />
        <path fill="#FFFCF7" d="m42 44 158-20 13 112-158 19z" />
        <path fill="#D5F68A" d="m54 55 135-17 10 83-135 17z" />
        <path fill="#D8CAFF" d="m76 122 36-58 23 28 17-21 33 40z" />
        <ellipse cx="164" cy="62" rx="12" ry="12" fill="#F7AFD3" />
        <path fill="#FFFCF7" d="m105 81 6 31 26-19z" />
        <path fill="#F7AFD3" d="m186 10 27-4 5 25-29 4z" />
        <path fill="none" d="m22 59-15 2m23 15-18 9m21 7-12 12m194-48 20-16m-18 29 21-8m-20 21 16 1M73 143l16-2m66-9 28-3" />
      </g>
    </svg>
  );
}

function ProjectThumbnail({ output }: { output: RenderJobRecord | undefined }) {
  const [poster, setPoster] = useState<string | null>(null);
  const path = output?.outputPath;

  useEffect(() => {
    if (!path) return;
    let current = true;
    void ipc.getVideoThumbnail(path).then((url) => {
      if (current) setPoster(fbmediaUrl(url, output.finishedAt ?? output.id));
    }).catch(() => {});
    return () => { current = false; };
  }, [path, output]);

  return (
    <span className="dashboard-project-thumb" aria-hidden="true">
      {poster ? <img src={poster} alt="" loading="lazy" decoding="async" /> : <Clapperboard size={24} />}
    </span>
  );
}

export function StudioDashboard({
  projects, templates, engines, skills, onSelectProject, onCreateFromTemplate,
  onOpenNewProject, onImportProject, onOpenStudio, onOpenScript, onOpenAudio, onOpenSettings,
}: StudioDashboardProps) {
  const { t } = useI18n();
  const recent = useMemo(() => projects.filter((project) => !project.archived).slice(0, 6), [projects]);
  const [jobs, setJobs] = useState<RenderJobRecord[]>([]);

  useEffect(() => {
    let current = true;
    void Promise.all(recent.map((project) => ipc.listRenderJobs(project.id).catch(() => [])))
      .then((lists) => {
        if (current) setJobs(lists.flat().sort((a, b) => b.startedAt.localeCompare(a.startedAt)));
      });
    return () => { current = false; };
  }, [recent]);

  const outputs = jobs.filter((job) => job.status === "completed" && job.outputPath
    && recent.some((project) => project.id === job.projectId));

  return (
    <main className="dashboard">
      <div className="dashboard-grid bento-grid">
        <section className="bento-card bento-col-8 dashboard-hero">
          <EditorialArtwork />
          <div className="dashboard-hero-copy">
            <h1>{t("dashWelcomeTitle")}</h1>
            <p>{t("dashWelcomeSub")}</p>
          </div>
          <div className="row dashboard-actions">
            <button className="primary" onClick={onOpenNewProject}><FolderPlus size={15} />{t("dashQuickCreate")}</button>
            <button className="secondary" onClick={onImportProject}><FolderInput size={15} />{t("importProjectBtn")}</button>
          </div>
        </section>

        <section className="bento-card bento-col-4 dashboard-output">
          <h2 className="row"><Film size={16} />{t("dashRecentOutputs")}</h2>
          {outputs.length === 0 && <p className="muted">{t("dashNoOutputs")}</p>}
          {outputs.slice(0, 4).map((job) => {
            const filename = job.outputPath?.split("/").pop() ?? job.id;
            const proj = projects.find((p) => p.id === job.projectId);
            return (
              <button
                key={job.id}
                className="dashboard-output-card"
                title={job.outputPath ?? undefined}
                onClick={() => { if (job.outputPath) void ipc.openRenderedFile(job.outputPath).catch(() => {}); }}
              >
                <span className="dashboard-output-icon" aria-hidden="true"><Film size={15} /></span>
                <span className="dashboard-output-meta">
                  <span className="dashboard-output-name">{filename}</span>
                  <span className="dashboard-output-sub mono">
                    {proj?.name ? `${proj.name} · ` : ""}{job.quality.toUpperCase()}
                  </span>
                </span>
                <ArrowRight size={14} style={{ flexShrink: 0 }} />
              </button>
            );
          })}
        </section>

        <section className="bento-card bento-col-8 dashboard-recent">
          <h2>{t("dashRecentProjects")}</h2>
          {recent.length === 0 ? <p className="muted">{t("emptyProjectsDesc")}</p> : (
            <div className="dashboard-projects">
              {recent.map((project) => {
                const output = outputs.find((job) => job.projectId === project.id);
                const status = jobs.find((job) => job.projectId === project.id)?.status;
                return (
                  <button key={project.id} className="bento-card interactive dashboard-project"
                    title={project.rootPath} onClick={() => onSelectProject(project)}>
                    <ProjectThumbnail key={output?.id ?? project.id} output={output} />
                    <strong className="ellipsis">{project.name}</strong>
                    <span className="row dashboard-section-title">
                      <span className="badge">{project.engineId}</span>
                      {status === "running" && <span className="badge info">{t("dashRendering")}</span>}
                      {status === "completed" && <span className="badge ok">{t("dashRendered")}</span>}
                      {status === "failed" && <span className="badge err">{t("dashRenderFailed")}</span>}
                    </span>
                  </button>
                );
              })}
            </div>
          )}
        </section>

        <section className="bento-card bento-col-4 dashboard-readiness dashboard-shortcuts">
          <h2>{t("dashShortcuts")}</h2>
          <button className="secondary dashboard-shortcut shortcut-studio" onClick={onOpenStudio}><Clapperboard size={15} />{t("dashOpenStudio")}</button>
          <button className="secondary dashboard-shortcut shortcut-script" onClick={onOpenScript}><FileText size={15} />{t("dashOpenScript")}</button>
          <button className="secondary dashboard-shortcut shortcut-audio" onClick={onOpenAudio}><AudioLines size={15} />{t("tabAudioStudio")}</button>
          <button className="secondary dashboard-shortcut shortcut-agents" onClick={() => onOpenSettings("agents")}><Bot size={15} />{t("dashManageAgents")}</button>
          <button className="secondary dashboard-shortcut shortcut-skills" onClick={() => onOpenSettings("skills")}><Sparkles size={15} />{t("dashConfigureSkills")} ({skills.length})</button>
        </section>

        <section className="bento-card bento-col-8 dashboard-templates">
          <h2>{t("dashTemplatesTitle")}</h2>
          <div className="dashboard-projects">
            {templates.map((template) => (
              <button key={template.id} className="bento-card interactive dashboard-project"
                onClick={() => onCreateFromTemplate(template)}>
                <span className="row dashboard-section-title">
                  <span className="badge info">{template.engineId}</span>
                  <span className="badge mono">{template.aspect}</span>
                </span>
                <strong>{template.name}</strong>
                <span className="muted">{template.description}</span>
              </button>
            ))}
          </div>
        </section>

        <section className="bento-card bento-col-4 dashboard-readiness dashboard-engines">
          <h2>{t("dashEnginesTitle")}</h2>
          {engines.map((engine) => (
            <div key={engine.id} className="row dashboard-section-title">
              <span className="row"><Cpu size={13} />{engine.displayName}</span>
              <span className={`badge ${engine.installed ? "ok" : "warn"}`}>
                {engine.installed ? engine.version ?? t("settingsCliReady") : t("settingsCliMissing")}
              </span>
            </div>
          ))}
          <button className="secondary" onClick={() => onOpenSettings("engines")}>{t("settingsTabEngines")}</button>
        </section>
      </div>
    </main>
  );
}
