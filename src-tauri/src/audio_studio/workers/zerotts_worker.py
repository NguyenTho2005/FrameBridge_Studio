#!/usr/bin/env python3
"""Minimal JSON-lines worker for ZeroTTS ONNX inference (lazy, local-only)."""
import json
import os
import sys
import time
import inspect

os.environ.setdefault("HF_HUB_OFFLINE", "1")
os.environ.setdefault("TRANSFORMERS_OFFLINE", "1")

_MODEL = None
_MODEL_DIR = None
_DEVICE = "cpu"


def reply(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def list_builtin_voices():
    voices = []
    if _MODEL is not None:
        for attr in ("list_voices", "voices", "available_voices", "preset_voices", "speakers"):
            if hasattr(_MODEL, attr):
                raw = getattr(_MODEL, attr)
                if callable(raw):
                    try:
                        raw = raw()
                    except Exception:
                        continue
                if isinstance(raw, dict):
                    voices = list(raw.keys())
                elif isinstance(raw, (list, tuple)):
                    voices = [str(x) for x in raw]
                if voices:
                    break
    if not voices and _MODEL_DIR:
        vdir = os.path.join(_MODEL_DIR, "voices")
        if os.path.isdir(vdir):
            items = []
            for f in os.listdir(vdir):
                full = os.path.join(vdir, f)
                if os.path.isdir(full) and (
                    os.path.isfile(os.path.join(full, "voice.npz"))
                    or os.path.isfile(os.path.join(full, "voice.bin"))
                ):
                    items.append(f)
                elif f.endswith((".npz", ".pt", ".npy", ".bin", ".wav")):
                    items.append(os.path.splitext(f)[0])
            voices = sorted(set(items))
    return voices


def handle_load(req):
    global _MODEL, _MODEL_DIR, _DEVICE
    t0 = time.perf_counter()
    model_dir = req.get("model_dir") or ""
    requested_device = (req.get("device") or "auto").lower()
    if not os.path.isdir(model_dir):
        return {"ok": False, "error": f"Model directory not found: {model_dir}"}

    import onnxruntime as ort
    avail = ort.get_available_providers()
    if requested_device == "cuda":
        if "CUDAExecutionProvider" not in avail:
            return {
                "ok": False,
                "error": f"CUDAExecutionProvider unavailable in onnxruntime (available: {avail})",
                "can_fallback_cpu": True,
            }
        _DEVICE = "cuda"
    elif requested_device == "directml":
        if "DmlExecutionProvider" not in avail:
            return {
                "ok": False,
                "error": f"DmlExecutionProvider unavailable in onnxruntime (available: {avail})",
                "can_fallback_cpu": True,
            }
        _DEVICE = "directml"
    elif requested_device in ("coreml", "metal"):
        if "CoreMLExecutionProvider" not in avail:
            return {
                "ok": False,
                "error": f"CoreMLExecutionProvider unavailable in onnxruntime (available: {avail})",
                "can_fallback_cpu": True,
            }
        _DEVICE = "coreml"
    elif requested_device == "auto":
        if "CUDAExecutionProvider" in avail:
            _DEVICE = "cuda"
        elif "DmlExecutionProvider" in avail:
            _DEVICE = "directml"
        elif "CoreMLExecutionProvider" in avail:
            _DEVICE = "coreml"
        else:
            _DEVICE = "cpu"
    else:
        _DEVICE = "cpu"

    from zerotts import ZeroTTS
    sig = inspect.signature(ZeroTTS.from_pretrained)
    kwargs = {}
    if "local_files_only" in sig.parameters:
        kwargs["local_files_only"] = True
    if "device" in sig.parameters:
        kwargs["device"] = _DEVICE
    try:
        _MODEL = ZeroTTS.from_pretrained(model_dir, **kwargs)
    except Exception as e:
        if "CUDA" in str(e).upper() or "MEMORY" in str(e).upper():
            return {"ok": False, "error": str(e), "can_fallback_cpu": requested_device == "cuda"}
        return {"ok": False, "error": str(e)}
    _MODEL_DIR = model_dir
    load_ms = int((time.perf_counter() - t0) * 1000)
    return {
        "ok": True,
        "device_used": _DEVICE,
        "load_time_ms": load_ms,
        "voices": list_builtin_voices(),
        "providers": avail,
    }


def save_audio(audio, sr, out_path):
    try:
        import soundfile as sf
        sf.write(out_path, audio, sr)
        return
    except Exception:
        pass
    import numpy as np
    import wave
    arr = np.asarray(audio, dtype=np.float32).squeeze()
    arr = np.clip(arr, -1.0, 1.0)
    pcm = (arr * 32767.0).astype(np.int16)
    with wave.open(out_path, "wb") as wf:
        wf.setnchannels(1)
        wf.setsampwidth(2)
        wf.setframerate(int(sr))
        wf.writeframes(pcm.tobytes())


def handle_synthesize(req, clone=False):
    if _MODEL is None:
        return {"ok": False, "error": "ZeroTTS model is not loaded"}
    text = (req.get("text") or "").strip()
    if not text:
        return {"ok": False, "error": "Empty text"}
    out_path = req.get("output_path") or ""
    voice = req.get("voice") or "maichi"
    ref_audio = req.get("reference_audio") or None
    speed = float(req.get("speed") or 1.0)
    t0 = time.perf_counter()
    try:
        fn = getattr(_MODEL, "synthesize", None) or getattr(_MODEL, "generate", None) or getattr(_MODEL, "tts", None)
        if fn is None:
            return {"ok": False, "error": "ZeroTTS instance missing synthesize/generate method"}
        sig = inspect.signature(fn)
        kw = {}
        if "text" in sig.parameters:
            kw["text"] = text
        if "output_path" in sig.parameters and out_path:
            kw["output_path"] = out_path
        if clone and ref_audio:
            for k in ("ref_audio", "reference_audio", "speaker_wav", "voice_prompt", "voice"):
                if k in sig.parameters:
                    kw[k] = ref_audio
                    break
        elif "voice" in sig.parameters:
            kw["voice"] = voice
        if "speed" in sig.parameters:
            kw["speed"] = speed
        res = fn(**kw) if "text" in kw else fn(text, **kw)
        if isinstance(res, str) and os.path.isfile(res):
            out_path = res
        elif isinstance(res, tuple) and len(res) == 2:
            audio, sr = res
            if isinstance(audio, int):
                sr, audio = audio, sr
            save_audio(audio, sr, out_path)
        elif res is not None and not os.path.isfile(out_path):
            sr = getattr(_MODEL, "sample_rate", 24000)
            save_audio(res, sr, out_path)
    except Exception as e:
        return {"ok": False, "error": str(e)}
    gen_ms = int((time.perf_counter() - t0) * 1000)
    if not out_path or not os.path.isfile(out_path) or os.path.getsize(out_path) == 0:
        return {"ok": False, "error": "ZeroTTS did not produce a valid audio file"}
    return {
        "ok": True,
        "output_path": out_path,
        "gen_ms": gen_ms,
        "device_used": _DEVICE,
        "cloned": bool(clone and ref_audio),
    }


def main():
    global _MODEL, _MODEL_DIR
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
        elif cmd == "list_voices":
            reply({"ok": True, "voices": list_builtin_voices()})
        elif cmd == "synthesize":
            reply(handle_synthesize(req, clone=False))
        elif cmd == "clone_synthesize":
            reply(handle_synthesize(req, clone=True))
        elif cmd == "unload":
            _MODEL = None
            _MODEL_DIR = None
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
