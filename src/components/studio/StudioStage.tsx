import React, { useCallback, useRef, useState } from "react";
import type {
  CompositionInfo,
  MediaMetadata,
  RenderJobRecord,
  TimelineClip,
  TimelineData,
} from "../../types";
import { ResizeHandle } from "../layout/ResizeHandle";
import { VideoPreview } from "../preview/VideoPreview";
import { TimelinePanel } from "../timeline/TimelinePanel";

interface StudioStageProps {
  projectId: string | null;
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
  const videoElRef = useRef<HTMLVideoElement | null>(null);

  const handleVideoRef = useCallback((el: HTMLVideoElement | null) => {
    videoElRef.current = el;
  }, []);

  const handleSeek = useCallback((t: number) => {
    const video = videoElRef.current;
    const target = video && Number.isFinite(video.duration) ? Math.min(t, video.duration) : t;
    if (video) video.currentTime = target;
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
    </div>
  );
});
