#!/usr/bin/python3
"""Sample native FrameBridge startup and Linux process-tree resources on X11."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import time

import gi

gi.require_version("Gdk", "3.0")
gi.require_version("GdkX11", "3.0")
from gi.repository import Gdk, GdkX11


def process_tree(root_pid):
    children = {}
    root = None
    for path in Path("/proc").glob("[0-9]*/stat"):
        try:
            prefix, tail = path.read_text().rsplit(") ", 1)
            process_id, name = prefix.split(" (", 1)
            fields = tail.split()
            pid = int(process_id)
            entry = (pid, name, int(fields[11]) + int(fields[12]))
            children.setdefault(int(fields[1]), []).append(entry)
            if pid == root_pid:
                root = entry
        except (OSError, ValueError, IndexError):
            continue
    if root is None:
        raise RuntimeError("The application exited before sampling")
    tree = [root]
    for pid, _, _ in tree:
        tree.extend(children.get(pid, []))
    return tree


def memory(pid):
    try:
        values = dict(re.findall(r"^(Pss|Rss):\s+(\d+)", Path(f"/proc/{pid}/smaps_rollup").read_text(), re.M))
        return {"pss_kib": int(values["Pss"]), "rss_kib": int(values["Rss"])}
    except (OSError, KeyError):
        return {"pss_kib": None, "rss_kib": None}


def wait_for_window(process):
    for _ in range(500):
        result = subprocess.run(["wmctrl", "-lp"], text=True, capture_output=True, check=False)
        windows = result.stdout.splitlines()
        for row in windows:
            cols = row.split(maxsplit=4)
            if len(cols) > 2 and cols[2] == str(process.pid):
                return cols[0]
        if process.poll() is not None:
            raise RuntimeError(f"Application exited with status {process.returncode}")
        time.sleep(0.02)
    raise RuntimeError("No mapped window for the application process")


def window_size(window_id):
    result = subprocess.check_output(["xwininfo", "-id", window_id], text=True)
    width = re.search(r"^\s+Width:\s+(\d+)", result, re.M)
    height = re.search(r"^\s+Height:\s+(\d+)", result, re.M)
    if not width or not height:
        raise RuntimeError("Unable to read native window dimensions")
    return int(width[1]), int(height[1])


def screenshot(window_id, path):
    window = GdkX11.X11Window.foreign_new_for_display(Gdk.Display.get_default(), int(window_id, 16))
    width, height = window_size(window_id)
    scale = max(1, window.get_scale_factor())
    image = Gdk.pixbuf_get_from_window(window, 0, 0, width // scale, height // scale)
    if image is None:
        raise RuntimeError("Unable to capture the native window")
    image.savev(str(path), "png", [], [])


def run(binary, env, output, label, settle, sample_seconds):
    log_path = output / f"{label}.log"
    with log_path.open("w") as log:
        started = time.monotonic()
        process = subprocess.Popen([str(binary)], env=env, stdout=log, stderr=log)
        try:
            window_id = wait_for_window(process)
            mapped_ms = round(1000 * (time.monotonic() - started))
            time.sleep(settle)
            first = {pid: ticks for pid, _, ticks in process_tree(process.pid)}
            sample_start = time.monotonic()
            time.sleep(sample_seconds)
            second = process_tree(process.pid)
            elapsed = time.monotonic() - sample_start
            rows = []
            for pid, name, ticks in second:
                cpu = 100 * (ticks - first[pid]) / os.sysconf("SC_CLK_TCK") / elapsed if pid in first else None
                rows.append({"pid": pid, "name": name, "cpu_percent": cpu, **memory(pid)})
            screenshot(window_id, output / f"{label}.png")
            raw = log_path.read_text()
            backend = re.search(r"initialized in (\d+) ms", raw)
            frames = re.search(r"fb_raf_metrics (.*)", raw)
            report = {
                "scenario": label, "mapped_ms": mapped_ms,
                "backend_setup_ms": int(backend[1]) if backend else None,
                "frame_metrics": frames[1] if frames else None,
                "tree": rows,
                "total_pss_kib": sum(row["pss_kib"] or 0 for row in rows),
                "total_rss_kib": sum(row["rss_kib"] or 0 for row in rows),
            }
            print(json.dumps(report), flush=True)
        finally:
            process.terminate()
            process.wait(timeout=10)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path, help="Directory for reports and screenshots")
    parser.add_argument("--profile", required=True, type=Path, help="Dedicated benchmark XDG root")
    parser.add_argument("--settle", type=float, default=12)
    parser.add_argument("--sample-seconds", type=float, default=3)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, FRAMEBRIDGE_BENCH_RAF="1")
    for name in ("data", "config", "cache"):
        directory = args.profile.resolve() / name
        directory.mkdir(parents=True, exist_ok=True)
        env[f"XDG_{name.upper()}_HOME"] = str(directory)
    for label in ("first-launch", "second-launch"):
        run(args.binary.resolve(), env, args.output, label, args.settle, args.sample_seconds)


if __name__ == "__main__":
    main()
