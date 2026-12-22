#!/usr/bin/env python3
"""Minimal JSON-lines worker for Faster-Whisper STT (lazy, local-only)."""
import json
import os
import sys
import time

os.environ.setdefault("HF_HUB_OFFLINE", "1")
_MODEL = None
_DEVICE = "cpu"


def reply(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def handle_load(req):
    global _MODEL, _DEVICE
    t0 = time.perf_counter()
    model_dir = req.get("model_dir") or ""
    requested = (req.get("device") or "auto").lower()
    if not os.path.isdir(model_dir):
        return {"ok": False, "error": f"Whisper model directory not found: {model_dir}"}
    from faster_whisper import WhisperModel
    device = "cpu"
    compute = "int8"
    if requested == "cuda":
        device = "cuda"
        compute = "float16"
    try:
        _MODEL = WhisperModel(model_dir, device=device, compute_type=compute, local_files_only=True)
    except Exception as e:
        return {
            "ok": False,
            "error": str(e),
            "can_fallback_cpu": requested == "cuda",
        }
    _DEVICE = device
    return {"ok": True, "device_used": _DEVICE, "load_time_ms": int((time.perf_counter() - t0) * 1000)}


def _load_wav_f32(path):
    """Read PCM WAV directly via stdlib wave+numpy to avoid PyAV 19.x metadata_errors break in faster-whisper."""
    import wave
    import numpy as np
    with wave.open(path, "rb") as wf:
        sr = wf.getframerate()
        ch = wf.getnchannels()
        sw = wf.getsampwidth()
        frames = wf.readframes(wf.getnframes())
    if sw == 2:
        arr = np.frombuffer(frames, dtype=np.int16).astype(np.float32) / 32768.0
    elif sw == 4:
        arr = np.frombuffer(frames, dtype=np.int32).astype(np.float32) / 2147483648.0
    else:
        return None
    if ch > 1:
        arr = arr.reshape(-1, ch).mean(axis=1)
    if sr != 16000 and len(arr) > 0:
        return None
    return arr


def handle_transcribe(req):
    if _MODEL is None:
        return {"ok": False, "error": "Whisper model is not loaded"}
    audio_path = req.get("audio_path") or ""
    if not os.path.isfile(audio_path):
        return {"ok": False, "error": f"Audio file not found: {audio_path}"}
    language = req.get("language") or None
    if language in ("auto", ""):
        language = None
    word_ts = bool(req.get("word_timestamps", True))
    t0 = time.perf_counter()
    try:
        audio_input = audio_path
        if audio_path.lower().endswith(".wav"):
            decoded = _load_wav_f32(audio_path)
            if decoded is not None:
                audio_input = decoded
        segments_iter, info = _MODEL.transcribe(
            audio_input,
            language=language,
            word_timestamps=word_ts,
            vad_filter=True,
        )
        segments = []
        texts = []
        for idx, seg in enumerate(segments_iter):
            words = []
            if word_ts and seg.words:
                for w in seg.words:
                    words.append({
                        "word": w.word.strip(),
                        "startSecs": round(float(w.start), 3),
                        "endSecs": round(float(w.end), 3),
                        "probability": round(float(w.probability), 3) if w.probability is not None else None,
                    })
            t = seg.text.strip()
            if t:
                texts.append(t)
            segments.append({
                "id": idx + 1,
                "startSecs": round(float(seg.start), 3),
                "endSecs": round(float(seg.end), 3),
                "text": t,
                "words": words,
            })
        elapsed_ms = int((time.perf_counter() - t0) * 1000)
        has_words = any(s["words"] for s in segments)
        return {
            "ok": True,
            "language": info.language or (language or "unknown"),
            "durationSecs": round(float(info.duration or 0.0), 3),
            "elapsedMs": elapsed_ms,
            "timingSource": "asr_alignment" if has_words else "segment_only",
            "fullText": " ".join(texts),
            "segments": segments,
        }
    except Exception as e:
        return {"ok": False, "error": str(e)}


def main():
    global _MODEL
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            req = json.loads(line)
        except Exception as e:
            reply({"ok": False, "error": f"bad json: {e}"})
            continue
        cmd = req.get("cmd")
        if cmd == "ping":
            reply({"ok": True, "loaded": _MODEL is not None, "device": _DEVICE})
        elif cmd == "load":
            reply(handle_load(req))
        elif cmd == "transcribe":
            reply(handle_transcribe(req))
        elif cmd == "unload":
            _MODEL = None
            import gc
            gc.collect()
            reply({"ok": True, "unloaded": True})
        elif cmd == "quit":
            reply({"ok": True})
            break
        else:
            reply({"ok": False, "error": f"unknown cmd: {cmd}"})


if __name__ == "__main__":
    main()
