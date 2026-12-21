#!/usr/bin/python3
"""Run matched idle benchmark, disable-switch check, and capture real Dark/Light NLE screenshots."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "test-artifacts/v1.1.0/scripts"))
import fb_native  # noqa: E402


def wait_for_window(proc):
    for _ in range(400):
        out = subprocess.run(["wmctrl", "-lp"], text=True, capture_output=True, check=False).stdout
        for row in out.splitlines():
            cols = row.split(maxsplit=4)
            if len(cols) > 2 and cols[2] == str(proc.pid):
                return cols[0]
        if proc.poll() is not None:
            raise RuntimeError(f"App exited with {proc.returncode}")
        time.sleep(0.05)
    raise RuntimeError("No mapped window")


def screenshot(win_id, path):
    # Use xwd/ffmpeg or ImageMagick import? Actually Gdk with fresh env works when imported after Display enters!
    code = (
        "import gi, subprocess, re; "
        "gi.require_version('Gdk','3.0'); gi.require_version('GdkX11','3.0'); "
        "from gi.repository import Gdk, GdkX11; "
        f"win_id='{win_id}'; "
        "info=subprocess.check_output(['xwininfo','-id',win_id],text=True); "
        "w=int(re.search(r'^\\s+Width:\\s+(\\d+)',info,re.M)[1]); "
        "h=int(re.search(r'^\\s+Height:\\s+(\\d+)',info,re.M)[1]); "
        "win=GdkX11.X11Window.foreign_new_for_display(Gdk.Display.get_default(), int(win_id,16)); "
        "s=max(1,win.get_scale_factor()); "
        f"Gdk.pixbuf_get_from_window(win,0,0,w//s,h//s).savev('{path}','png',[],[])"
    )
    subprocess.run([sys.executable, "-c", code], check=True)


def tree_mem(root_pid):
    children = {}
    root = None
    for path in Path("/proc").glob("[0-9]*/stat"):
        try:
            prefix, tail = path.read_text().rsplit(") ", 1)
            pid_s, name = prefix.split(" (", 1)
            fields = tail.split()
            pid = int(pid_s)
            entry = (pid, name)
            children.setdefault(int(fields[1]), []).append(entry)
            if pid == root_pid:
                root = entry
        except (OSError, ValueError, IndexError):
            continue
    if root is None:
        return 0, 0, []
    tree = [root]
    for pid, _ in tree:
        tree.extend(children.get(pid, []))
    tot_pss = 0
    tot_rss = 0
    rows = []
    for pid, name in tree:
        try:
            vals = dict(re.findall(r"^(Pss|Rss):\s+(\d+)", Path(f"/proc/{pid}/smaps_rollup").read_text(), re.M))
            p, r = int(vals["Pss"]), int(vals["Rss"])
        except (OSError, KeyError):
            p, r = 0, 0
        tot_pss += p
        tot_rss += r
        rows.append({"pid": pid, "name": name, "pss_mib": round(p / 1024, 2)})
    return tot_pss, tot_rss, rows


def run_check(binary, out_dir):
    out_dir.mkdir(parents=True, exist_ok=True)
    results = {}

    with fb_native.Display(int(os.environ.get("FRAMEBRIDGE_TEST_DISPLAY", "144")), "1500x1000x24"):
        # 1. Idle launch (Video Editor UNOPENED)
        prof = out_dir / "idle-profile"
        env = dict(os.environ, FRAMEBRIDGE_BENCH_RAF="1")
        for k in ("data", "config", "cache"):
            d = prof / k
            d.mkdir(parents=True, exist_ok=True)
            env[f"XDG_{k.upper()}_HOME"] = str(d)
        log_path = out_dir / "idle.log"
        with log_path.open("w") as log:
            t0 = time.monotonic()
            proc = subprocess.Popen([str(binary)], env=env, stdout=log, stderr=log)
            try:
                win_id = wait_for_window(proc)
                mapped_ms = round((time.monotonic() - t0) * 1000)
                time.sleep(10)
                pss_k, rss_k, rows = tree_mem(proc.pid)
                screenshot(win_id, out_dir / "idle-studio-dark.png")
                raw = log_path.read_text()
                init_m = re.search(r"initialized in (\d+) ms", raw)
                raf_m = re.search(r"fb_raf_metrics (.*)", raw)
                results["idle_unopened"] = {
                    "mapped_ms": mapped_ms,
                    "backend_setup_ms": int(init_m[1]) if init_m else None,
                    "total_pss_mib": round(pss_k / 1024, 2),
                    "total_rss_mib": round(rss_k / 1024, 2),
                    "nle_initialized": "NLE Video Editor runtime lazily initialized" in raw,
                    "nle_db_exists": (prof / "data/framebridge-rust-studio/video-editor/nle.db").exists(),
                    "frame_metrics": raf_m[1] if raf_m else None,
                    "tree": rows,
                }

                # Click "Video Editor" 4th tab (around top center-right)
                info = subprocess.check_output(["xwininfo", "-id", win_id], text=True)
                w = int(re.search(r"^\s+Width:\s+(\d+)", info, re.M)[1])
                h = int(re.search(r"^\s+Height:\s+(\d+)", info, re.M)[1])
                x_abs = int(re.search(r"^\s+Absolute upper-left X:\s+(\d+)", info, re.M)[1])
                y_abs = int(re.search(r"^\s+Absolute upper-left Y:\s+(\d+)", info, re.M)[1])

                # Try clicking along topbar tab region using x11
                xlib, xtst = fb_native._load_x11()
                dpy = xlib.XOpenDisplay(None)
                def click_rel(rx, ry):
                    xtst.XTestFakeMotionEvent(dpy, -1, int(x_abs + rx), int(y_abs + ry), 0)
                    xtst.XTestFakeButtonEvent(dpy, 1, 1, 0)
                    xtst.XTestFakeButtonEvent(dpy, 1, 0, 0)
                    xlib.XFlush(dpy)
                    time.sleep(0.6)

                # Video Editor tab is right of Script Studio in centered topbar
                click_rel(w * 0.565, 22)
                time.sleep(3)
                raw2 = log_path.read_text()
                if "NLE Video Editor runtime lazily initialized" not in raw2:
                    # probe slightly left/right in case font width differs
                    for frac in (0.585, 0.55, 0.60, 0.53):
                        click_rel(w * frac, 22)
                        time.sleep(1.5)
                        if "NLE Video Editor runtime lazily initialized" in log_path.read_text():
                            break
                time.sleep(2.5)
                pss_nle, _, _ = tree_mem(proc.pid)
                screenshot(win_id, out_dir / "video-editor-dark.png")

                # Cycle theme to Light (Dark -> Light is 1 click on theme button in top-right)
                click_rel(w - 300, 22)
                time.sleep(1.2)
                screenshot(win_id, out_dir / "video-editor-light.png")

                # Switch back to Video Studio and sample released memory
                click_rel(w * 0.44, 22)
                time.sleep(2.5)
                pss_back, _, _ = tree_mem(proc.pid)
                final_raw = log_path.read_text()
                results["nle_active"] = {
                    "nle_initialized": "NLE Video Editor runtime lazily initialized" in final_raw,
                    "nle_db_created": (prof / "data/framebridge-rust-studio/video-editor/nle.db").exists(),
                    "active_pss_mib": round(pss_nle / 1024, 2),
                    "after_leave_pss_mib": round(pss_back / 1024, 2),
                    "delta_vs_idle_mib": round((pss_nle - pss_k) / 1024, 2),
                }
            finally:
                proc.terminate()
                proc.wait(timeout=10)

        # 2. Disable-switch verification
        dprof = out_dir / "disabled-profile"
        denv = dict(os.environ, FRAMEBRIDGE_DISABLE_VIDEO_EDITOR="1")
        for k in ("data", "config", "cache"):
            d = dprof / k
            d.mkdir(parents=True, exist_ok=True)
            denv[f"XDG_{k.upper()}_HOME"] = str(d)
        dlog = out_dir / "disabled.log"
        with dlog.open("w") as log:
            dproc = subprocess.Popen([str(binary)], env=denv, stdout=log, stderr=log)
            try:
                dwin = wait_for_window(dproc)
                time.sleep(6)
                screenshot(dwin, out_dir / "disabled-mode.png")
                draw = dlog.read_text()
                results["disable_switch"] = {
                    "launched_ok": dproc.poll() is None,
                    "nle_initialized": "NLE Video Editor runtime lazily initialized" in draw,
                    "nle_db_created": (dprof / "data/framebridge-rust-studio/video-editor/nle.db").exists(),
                }
            finally:
                dproc.terminate()
                dproc.wait(timeout=10)

    (out_dir / "report.json").write_text(json.dumps(results, indent=2))
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    run_check(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
