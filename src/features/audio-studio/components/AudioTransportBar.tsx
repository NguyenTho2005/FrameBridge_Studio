import React, { memo, useCallback, useEffect, useRef, useState } from "react";
import {
  Clapperboard,
  Download,
  Pause,
  Play,
  Repeat,
  Scissors,
  Volume2,
  VolumeX,
} from "lucide-react";
import { useMediaStreamUrl } from "../../../hooks/useMediaStreamUrl";
import { useI18n } from "../../../i18n/I18nContext";

interface AudioTransportBarProps {
  audioPath: string | null;
  label?: string;
  peaks: number[];
  onSendToTimeline?: (path: string) => void;
  onSendToVideoStudio?: (path: string) => void;
  onExport?: (path: string) => void;
}

function fmtTime(secs: number): string {
  if (!Number.isFinite(secs) || secs < 0) return "00:00";
  const m = Math.floor(secs / 60);
  const s = Math.floor(secs % 60);
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

export const AudioTransportBar: React.FC<AudioTransportBarProps> = memo(
  ({ audioPath, label, peaks, onSendToTimeline, onSendToVideoStudio, onExport }) => {
    const { t } = useI18n();
    const audioRef = useRef<HTMLAudioElement>(null);
    const canvasRef = useRef<HTMLCanvasElement>(null);
    const rafRef = useRef<number>(0);
    const [playing, setPlaying] = useState(false);
    const [current, setCurrent] = useState(0);
    const [duration, setDuration] = useState(0);
    const [volume, setVolume] = useState(1);
    const [muted, setMuted] = useState(false);
    const [speed, setSpeed] = useState(1);
    const [loop, setLoop] = useState(false);

    const { url } = useMediaStreamUrl(audioPath, audioPath ? audioPath.length : 0);

    const drawWaveform = useCallback(
      (progress: number) => {
        const canvas = canvasRef.current;
        if (!canvas) return;
        const dpr = window.devicePixelRatio || 1;
        const rect = canvas.getBoundingClientRect();
        const w = Math.max(100, Math.floor(rect.width));
        const h = Math.max(36, Math.floor(rect.height));
        if (canvas.width !== w * dpr || canvas.height !== h * dpr) {
          canvas.width = w * dpr;
          canvas.height = h * dpr;
        }
        const ctx = canvas.getContext("2d");
        if (!ctx) return;
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        ctx.clearRect(0, 0, w, h);

        const bars = peaks.length > 0 ? peaks : [];
        const midY = h / 2;
        const playedX = w * Math.max(0, Math.min(1, progress));

        const style = getComputedStyle(document.documentElement);
        const accent = style.getPropertyValue("--accent").trim() || "#D5F68A";
        const idle = style.getPropertyValue("--text-muted").trim() || "#666666";
        const ink = style.getPropertyValue("--text-primary").trim() || "#ffffff";

        if (bars.length === 0) {
          // Honest neutral baseline when audio is loaded without extracted waveform peaks
          ctx.fillStyle = idle;
          ctx.globalAlpha = 0.35;
          ctx.fillRect(10, midY - 1, Math.max(0, w - 20), 2);
          ctx.globalAlpha = 1;
          if (progress > 0 && progress < 1) {
            ctx.fillStyle = ink;
            ctx.fillRect(playedX - 1, 2, 2, h - 4);
          }
          return;
        }

        const barCount = Math.min(bars.length, Math.max(32, Math.floor(w / 5)));
        const step = w / barCount;
        const barW = Math.max(2, step - 2);

        for (let i = 0; i < barCount; i++) {
          const idx = Math.floor((i / barCount) * bars.length);
          const amp = Math.max(0.06, Math.min(1, bars[idx] ?? 0.1));
          const bh = amp * (h - 10);
          const x = i * step + 1;
          ctx.fillStyle = x <= playedX ? accent : idle;
          ctx.globalAlpha = x <= playedX ? 1 : 0.45;
          ctx.fillRect(x, midY - bh / 2, barW, bh);
        }
        ctx.globalAlpha = 1;
        if (progress > 0 && progress < 1) {
          ctx.fillStyle = ink;
          ctx.fillRect(playedX - 1, 2, 2, h - 4);
        }
      },
      [peaks]
    );

    useEffect(() => {
      drawWaveform(duration > 0 ? current / duration : 0);
    }, [current, duration, drawWaveform]);

    useEffect(() => {
      const root = document.documentElement;
      const observer = new MutationObserver(() => {
        drawWaveform(duration > 0 ? current / duration : 0);
      });
      observer.observe(root, { attributes: true, attributeFilter: ["data-theme"] });
      return () => observer.disconnect();
    }, [current, duration, drawWaveform]);

    useEffect(() => {
      if (!playing) {
        cancelAnimationFrame(rafRef.current);
        return;
      }
      const tick = () => {
        const el = audioRef.current;
        if (el && el.duration > 0) {
          drawWaveform(el.currentTime / el.duration);
          setCurrent(el.currentTime);
        }
        rafRef.current = requestAnimationFrame(tick);
      };
      rafRef.current = requestAnimationFrame(tick);
      return () => cancelAnimationFrame(rafRef.current);
    }, [playing, drawWaveform]);

    useEffect(() => {
      const el = audioRef.current;
      if (!el) return;
      el.volume = muted ? 0 : volume;
      el.playbackRate = speed;
      el.loop = loop;
    }, [volume, muted, speed, loop]);

    useEffect(() => {
      setPlaying(false);
      setCurrent(0);
      setDuration(0);
    }, [url]);

    const togglePlay = () => {
      const el = audioRef.current;
      if (!el || !url) return;
      if (el.paused) {
        void el.play().then(() => setPlaying(true)).catch(() => {});
      } else {
        el.pause();
        setPlaying(false);
      }
    };

    const handleSeek = (e: React.MouseEvent<HTMLCanvasElement>) => {
      const el = audioRef.current;
      const canvas = canvasRef.current;
      if (!el || !canvas || !el.duration) return;
      const rect = canvas.getBoundingClientRect();
      const frac = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
      el.currentTime = frac * el.duration;
      setCurrent(el.currentTime);
      drawWaveform(frac);
    };

    return (
      <div className="audio-transport">
        {url && (
          <audio
            ref={audioRef}
            src={url}
            preload="metadata"
            onLoadedMetadata={(e) => setDuration(e.currentTarget.duration || 0)}
            onEnded={() => setPlaying(false)}
            onPause={() => setPlaying(false)}
            onPlay={() => setPlaying(true)}
          />
        )}
        {audioPath ? (
          <canvas
            ref={canvasRef}
            className="audio-waveform-canvas"
            onClick={handleSeek}
            aria-label="Audio waveform seek bar"
          />
        ) : (
          <div className="audio-waveform-empty" role="status">
            <span>{t("audioEmptyWaveform")}</span>
          </div>
        )}
        <div className="audio-transport-row">
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <button
              className="audio-sec-btn"
              onClick={togglePlay}
              disabled={!url}
              aria-label={playing ? "Pause" : "Play"}
              style={{ padding: "6px 10px" }}
            >
              {playing ? <Pause size={14} /> : <Play size={14} />}
            </button>
            <span style={{ fontFamily: "var(--font-mono)", fontSize: 12, color: "var(--text-secondary)" }}>
              {fmtTime(current)} / {fmtTime(duration)}
            </span>
            {label && (
              <span className="muted ellipsis" style={{ maxWidth: 220, fontSize: 12 }}>
                {label}
              </span>
            )}
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
            <button
              className="audio-sec-btn"
              onClick={() => setLoop((v) => !v)}
              aria-pressed={loop}
              style={{
                padding: "5px 8px",
                borderColor: loop ? "var(--action)" : undefined,
              }}
              title="Loop"
            >
              <Repeat size={13} />
            </button>
            <select
              className="audio-input"
              style={{ width: 68, padding: "4px 6px", fontSize: 11.5 }}
              value={speed}
              onChange={(e) => setSpeed(Number(e.target.value))}
              aria-label="Playback speed"
            >
              {[0.75, 1, 1.25, 1.5, 2].map((s) => (
                <option key={s} value={s}>{s}x</option>
              ))}
            </select>
            <button
              className="audio-sec-btn"
              onClick={() => setMuted((m) => !m)}
              style={{ padding: "5px 8px" }}
              aria-label={muted ? "Unmute" : "Mute"}
            >
              {muted || volume === 0 ? <VolumeX size={13} /> : <Volume2 size={13} />}
            </button>
            <input
              type="range"
              min={0}
              max={1}
              step={0.05}
              value={muted ? 0 : volume}
              onChange={(e) => {
                setMuted(false);
                setVolume(Number(e.target.value));
              }}
              style={{ width: 66 }}
              aria-label="Volume"
            />
            {audioPath && onExport && (
              <button className="audio-sec-btn" onClick={() => onExport(audioPath)} title="Export">
                <Download size={13} />
              </button>
            )}
            {audioPath && onSendToVideoStudio && (
              <button className="audio-sec-btn" onClick={() => onSendToVideoStudio(audioPath)}>
                <Clapperboard size={13} /> {t("audioSendProject")}
              </button>
            )}
            {audioPath && onSendToTimeline && (
              <button className="audio-cta-btn" style={{ padding: "6px 12px", fontSize: 12 }} onClick={() => onSendToTimeline(audioPath)}>
                <Scissors size={13} /> {t("audioSendTimeline")}
              </button>
            )}
          </div>
        </div>
      </div>
    );
  }
);
