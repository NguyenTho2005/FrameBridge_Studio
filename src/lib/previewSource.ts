// Keep the cached poster visible without opening a decoder on every workspace visit.
// VideoPreview keys the element by stream URL, so a new source gets a fresh element.
export function attachPreview(video: HTMLVideoElement) {
  if (!video.src && video.dataset.previewSrc) video.src = video.dataset.previewSrc;
}

export function seekPreview(video: HTMLVideoElement, seconds: number) {
  attachPreview(video);
  if (video.readyState === 0) {
    video.dataset.pendingSeek = String(seconds);
    return;
  }
  video.currentTime = seconds;
}

export function restorePreviewSeek(video: HTMLVideoElement) {
  const pending = video.dataset.pendingSeek;
  if (pending == null) return;
  delete video.dataset.pendingSeek;
  const target = Number(pending);
  video.currentTime = Number.isFinite(video.duration) ? Math.min(target, video.duration) : target;
}
