import React, { Suspense, lazy, useCallback, useEffect, useRef, useState } from "react";
import type {
  AgentProfile,
  CompositionInfo,
  MediaMetadata,
  RenderJobRecord,
  TimelineClip,
  TimelineData,
} from "../../types";
import { ResizeHandle } from "../layout/ResizeHandle";
import { seekPreview } from "../../lib/previewSource";
import { VideoPreview } from "../preview/VideoPreview";
import { TimelinePanel } from "../timeline/TimelinePanel";
import { CompactVoiceBar } from "../tts/CompactVoiceBar";

const StudioReviewPanel = lazy(() =>
  import("./StudioReviewPanel").then((m) => ({ default: m.StudioReviewPanel }))
);

interface StudioStageProps {
  projectId: string | null;
  engineId: string | null;
  language: "en" | "vi";
  profiles: AgentProfile[];
  activeProfileId: string | null;
  selectedModel: string;
  resolvedTheme: "light" | "dark";
  composition: CompositionInfo | null;
  previewVideoPath: string | null;
  previewMeta: MediaMetadata | null;
  activeRenderJob: RenderJobRecord | null;
  renderLogs: string[];
  previewCacheBust: number;
  timeline: TimelineData | null;
  onRefreshPreview: () => void;
  onStartRender: (quality: "draft" | "final") => void;
  onCancelRender: () => void;
  onOpenRenderedFile: (path: string) => void;
  onOpenTerminal: () => void;
  onNewProject: () => void;
  onApplyClipTiming: (
    clip: TimelineClip,
    newStart: number,
    newDuration: number
  ) => Promise<void>;
  onSendEditToAgent: (instruction: string) => void;
  onTimelineDragDelta: (delta: number) => void;
  onTimelineDragEnd: () => void;
}

/**
 * Isolates high-frequency playback time and playing state from the rest of App
 * so 60 FPS scrubbing/playback never re-renders Sidebar, AgentPanel, or MediaPanel.
 */
export const StudioStage: React.FC<StudioStageProps> = React.memo(({
  projectId,
  engineId,
  language,
  profiles,
  activeProfileId,
  selectedModel,
  resolvedTheme,
  composition,
  previewVideoPath,
  previewMeta,
  activeRenderJob,
  renderLogs,
  previewCacheBust,
  timeline,
  onRefreshPreview,
  onStartRender,
  onCancelRender,
  onOpenRenderedFile,
  onOpenTerminal,
  onNewProject,
  onApplyClipTiming,
  onSendEditToAgent,
  onTimelineDragDelta,
  onTimelineDragEnd,
}) => {
  const [currentTime, setCurrentTime] = useState(0);
  const [isPlaying, setIsPlaying] = useState(false);
  const [showReview, setShowReview] = useState(false);
  const videoElRef = useRef<HTMLVideoElement | null>(null);

  useEffect(() => {
    setCurrentTime(0);
    setIsPlaying(false);
    setShowReview(false);
  }, [projectId]);

  const handleVideoRef = useCallback((el: HTMLVideoElement | null) => {
    videoElRef.current = el;
  }, []);

  const handleSeek = useCallback((t: number) => {
    const video = videoElRef.current;
    const target = video && Number.isFinite(video.duration) ? Math.min(t, video.duration) : t;
    if (video) seekPreview(video, target);
    setCurrentTime(target);
  }, []);

  return (
    <div className="center-column">
      <VideoPreview
        projectId={projectId}
        composition={composition}
        videoPath={previewVideoPath}
        mediaMeta={previewMeta}
        activeRenderJob={activeRenderJob}
        renderLogs={renderLogs}
        currentTime={currentTime}
        isPlaying={isPlaying}
        previewCacheBust={previewCacheBust}
        onVideoRef={handleVideoRef}
        onTimeUpdate={setCurrentTime}
        onDurationChange={() => {}}
        onPlayStateChange={setIsPlaying}
        onRefreshPreview={onRefreshPreview}
        onStartRender={onStartRender}
        onCancelRender={onCancelRender}
        onOpenRenderedFile={onOpenRenderedFile}
        onOpenTerminal={onOpenTerminal}
        onNewProject={onNewProject}
        reviewOpen={showReview}
        onToggleReview={() => setShowReview((v) => !v)}
      />

      <ResizeHandle
        direction="horizontal"
        onDragDelta={onTimelineDragDelta}
        onDragEnd={onTimelineDragEnd}
      />

      <TimelinePanel
        timeline={timeline}
        resolvedTheme={resolvedTheme}
        currentTime={currentTime}
        isPlaying={isPlaying}
        videoEl={videoElRef.current}
        onSeek={handleSeek}
        onApplyClipTiming={onApplyClipTiming}
        onSendEditToAgent={onSendEditToAgent}
      />

      {projectId && (
        <CompactVoiceBar
          projectId={projectId}
          getText={() => ""}
          onVoiceGenerated={() => onRefreshPreview()}
        />
      )}

      {showReview && (
        <Suspense fallback={null}>
          <StudioReviewPanel
            projectId={projectId}
            engineId={engineId}
            language={language}
            previewVideoPath={previewVideoPath}
            activeRenderJob={activeRenderJob}
            profiles={profiles}
            activeProfileId={activeProfileId}
            selectedModel={selectedModel}
            currentTime={currentTime}
            onSeek={handleSeek}
            onRefreshPreview={onRefreshPreview}
            onClose={() => setShowReview(false)}
          />
        </Suspense>
      )}
    </div>
  );
});
