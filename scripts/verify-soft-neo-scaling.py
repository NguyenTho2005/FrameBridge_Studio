#!/usr/bin/env python3
"""GTK display scaling captures (100%, 125%, 150%, 200%) for the Soft Neo-Brutalism UI."""
from __future__ import annotations

import argparse
import json
import os
import pathlib
import shutil
import sys
import time

import numpy as np
from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "test-artifacts/v1.1.0/scripts"))
from fb_native import App, Display, xdg_env  # noqa: E402
from e2e_common import seed_profile, seed_fixture_project  # noqa: E402


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("binary", type=pathlib.Path)
    ap.add_argument("out", type=pathlib.Path)
    ap.add_argument("--display", type=int, default=189)
    args = ap.parse_args()
    binary = args.binary.resolve(strict=True)
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    work = pathlib.Path(f"/tmp/fb-softneo-scale-{os.getpid()}")
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)
    report = {"binary": str(binary), "scales": {}, "screenshots": []}
    profile = work / "profile"
    configs = [
        ("100", {}),
        ("125", {"GDK_DPI_SCALE": "1.25"}),
        ("150", {"GDK_DPI_SCALE": "1.5"}),
        ("200", {"GDK_SCALE": "2"}),
    ]
    with Display(args.display, "3000x2000x24"):
        base_env = xdg_env(profile, {**os.environ})
        if binary.suffix == ".AppImage":
            base_env.setdefault("APPIMAGE_EXTRACT_AND_RUN", "1")
        boot = App([binary], base_env, work / "bootstrap.log")
        boot.start(timeout=90)
        time.sleep(1.2)
        boot.close_gracefully()
        seed_profile(base_env, opencode=True)
        seed_fixture_project(base_env, "Scaling Fixture Project")
        for label, extra in configs:
            env = dict(base_env, **extra)
            app = App([binary], env, work / f"scale-{label}.log")
            entry = {"env": extra}
            try:
                app.start(timeout=90)
                time.sleep(3.5)
                # Logical default is 1440x900; set a physical window that fits the Xephyr screen.
                scale = {"100": 1.0, "125": 1.25, "150": 1.5, "200": 2.0}[label]
                geo = app.resize(round(1440 * scale), round(900 * scale))
                time.sleep(1.2)
                path = out / f"scale-{label}-studio.png"
                app.screenshot(path)
                img = np.array(Image.open(path).convert("RGB"))
                entry.update({
                    "window": list(geo),
                    "screenshot": path.name,
                    "size": [int(img.shape[1]), int(img.shape[0])],
                    "bg": [int(v) for v in img[5, 5]],
                })
                # Resize to compact logical width to inspect clipping at each scale
                geo2 = app.resize(round(1024 * scale), round(768 * scale))
                time.sleep(0.9)
                path2 = out / f"scale-{label}-compact.png"
                app.screenshot(path2)
                entry["compactWindow"] = list(geo2)
                entry["compactScreenshot"] = path2.name
                report["screenshots"].extend([path.name, path2.name])
                entry["exitStatus"] = app.close_gracefully()
                report["scales"][label] = entry
            except Exception as exc:
                entry["error"] = f"{type(exc).__name__}: {exc}"
                try:
                    entry["exitStatus"] = app.close_gracefully()
                except Exception:
                    app.proc.terminate()
                report["scales"][label] = entry
    report["pass"] = all(not v.get("error") and v.get("exitStatus") == 0 for v in report["scales"].values())
    (out / "scaling.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    print(json.dumps(report, indent=2, ensure_ascii=False))
    return 0 if report["pass"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
