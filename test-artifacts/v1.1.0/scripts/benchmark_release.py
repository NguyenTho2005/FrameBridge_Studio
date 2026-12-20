#!/usr/bin/env python3
"""Matched v1.0.0 vs v1.1.0 Linux runtime, memory, frame-timing, and size benchmark."""
from __future__ import annotations

import json
import os
import pathlib
import re
import shutil
import sqlite3
import subprocess
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from fb_native import App, Display, extract_deb  # noqa: E402
from e2e_common import ROOT, app_env, seed_profile, seed_fixture_project  # noqa: E402

ART = ROOT / "test-artifacts/v1.1.0/performance"
WORK = pathlib.Path("/tmp/fb110/perf")
OLD_DEB = ROOT / "dist-packages/framebridge-rust-studio_1.0.0_amd64.deb"
NEW_DEB = ROOT / "dist-packages/framebridge-rust-studio_1.1.0_amd64.deb"


def proc_rows(root_pid: int):
    rows = {}
    children = {}
    for path in pathlib.Path("/proc").glob("[0-9]*/stat"):
        try:
            raw = path.read_text()
            pid = int(path.parent.name)
            name = raw[raw.index("(") + 1 : raw.rindex(")")]
            fields = raw[raw.rindex(")") + 2 :].split()
            ppid = int(fields[1])
            ticks = int(fields[11]) + int(fields[12])
            rows[pid] = {"pid": pid, "name": name, "ppid": ppid, "ticks": ticks}
            children.setdefault(ppid, []).append(pid)
        except (OSError, ValueError, IndexError):
            pass
    tree = [root_pid] if root_pid in rows else []
    for pid in tree:
        tree.extend(children.get(pid, []))
    result = []
    for pid in tree:
        row = rows.get(pid)
        if not row:
            continue
        try:
            mem = pathlib.Path(f"/proc/{pid}/smaps_rollup").read_text()
            vals = dict(re.findall(r"^(Pss|Rss):\s+(\d+)", mem, re.M))
            row["pss_kib"] = int(vals.get("Pss", 0))
            row["rss_kib"] = int(vals.get("Rss", 0))
        except (OSError, ValueError):
            row["pss_kib"] = 0
            row["rss_kib"] = 0
        result.append(row)
    return result


def measure(argv, profile: pathlib.Path, label: str, settle: float = 12, sample: float = 3,
            env_extra: dict | None = None, fresh_check: bool = False):
    out = ART / "raw"
    out.mkdir(parents=True, exist_ok=True)
    env = app_env(profile, {**(env_extra or {}), "FRAMEBRIDGE_BENCH_RAF": "1"})
    # Avoid inheriting benchmark-time AppImage variables for DEB runs.
    for key in ("APPDIR", "APPIMAGE"):
        env.pop(key, None)
    env.pop("APPIMAGE_EXTRACT_AND_RUN", None)
    log_path = out / f"{label}.log"
    app = App(argv, env, log_path)
    try:
        app.start(timeout=60)
        mapped_ms = app.mapped_ms
        time.sleep(settle)
        first = {r["pid"]: r for r in proc_rows(app.proc.pid)}
        t0 = time.monotonic()
        time.sleep(sample)
        second = proc_rows(app.proc.pid)
        elapsed = time.monotonic() - t0
        clk = os.sysconf("SC_CLK_TCK")
        for row in second:
            prev = first.get(row["pid"])
            row["cpu_percent"] = round(100 * max(0, row["ticks"] - prev["ticks"]) / clk / elapsed, 3) if prev else None
        app.screenshot(out / f"{label}.png")
        log_text = log_path.read_text(errors="replace")
    finally:
        exit_status = app.close_gracefully()
    init = re.search(r"initialized in (\d+) ms", log_text)
    raf = re.search(r"fb_raf_metrics (.*)", log_text)
    breakdown = {}
    for row in second:
        name = row["name"]
        if "WebKitWebProcess" in name:
            key = "webkit_web_process"
        elif "WebKitNetworkProcess" in name:
            key = "webkit_network_process"
        elif row["pid"] == app.proc.pid:
            key = "rust_backend_root"
        elif name in ("bash", "sh", "zsh"):
            key = "pty_shell"
        else:
            key = f"other:{name}"
        breakdown[key] = {
            "pss_kib": breakdown.get(key, {}).get("pss_kib", 0) + row["pss_kib"],
            "rss_kib": breakdown.get(key, {}).get("rss_kib", 0) + row["rss_kib"],
        }
    result = {
        "label": label,
        "binary": str(argv[0]),
        "mapped_ms": mapped_ms,
        "backend_setup_ms": int(init[1]) if init else None,
        "frame_metrics": raf.group(1).strip() if raf else None,
        "settle_seconds": settle,
        "sample_seconds": sample,
        "exit_status": exit_status,
        "process_count": len(second),
        "total_pss_kib": sum(r["pss_kib"] for r in second),
        "total_rss_kib": sum(r["rss_kib"] for r in second),
        "breakdown": breakdown,
        "processes": second,
    }
    print(json.dumps({k: v for k, v in result.items() if k != "processes"}), flush=True)
    return result


def make_active_base(binary: pathlib.Path):
    """Build one seeded profile (fixture video + terminal open) then copy for both binaries."""
    base = WORK / "active-base"
    if base.exists():
        shutil.rmtree(base)
    profile = base / "profile"
    env = app_env(profile)
    for key in ("APPDIR", "APPIMAGE", "APPIMAGE_EXTRACT_AND_RUN"):
        env.pop(key, None)
    boot = App([binary], env, WORK / "active-bootstrap.log")
    boot.start(timeout=60)
    time.sleep(1.3)
    boot.close_gracefully()
    seed_profile(env, opencode=True, layout={
        "sidebarOpen": True, "sidebarWidth": 252, "agentWidth": 350,
        "agentOpen": True, "mediaOpen": True, "mediaWidth": 276,
        "timelineHeight": 208, "terminalOpen": True, "terminalHeight": 224,
        "reducedMotion": False, "language": "en", "themeMode": "dark",
    })
    seed_fixture_project(env, "Active Benchmark Project")
    return base


def main():
    ART.mkdir(parents=True, exist_ok=True)
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(parents=True)
    old_bin = extract_deb(OLD_DEB, WORK / "old-deb")
    new_bin = extract_deb(NEW_DEB, WORK / "new-deb")
    report = {"old_binary_sha256": subprocess.check_output(["sha256sum", str(old_bin)], text=True).split()[0],
              "new_binary_sha256": subprocess.check_output(["sha256sum", str(new_bin)], text=True).split()[0],
              "scenarios": {}}

    with Display(134, screen="1500x1000x24"):
        # Matched idle benchmark: fresh dedicated profile per binary.
        for version, binary in (("1.0.0", old_bin), ("1.1.0", new_bin)):
            profile = WORK / f"idle-{version}"
            report["scenarios"][version] = {
                "idle_first_launch": measure([binary], profile, f"{version}-idle-first-launch",
                                             settle=12, sample=3, fresh_check=True),
                "idle_second_launch": measure([binary], profile, f"{version}-idle-second-launch",
                                              settle=12, sample=3),
            }

        # Matched active benchmark on copied identical seeded profiles (video + terminal open).
        base = make_active_base(old_bin)
        for version, binary in (("1.0.0", old_bin), ("1.1.0", new_bin)):
            dst = WORK / f"active-{version}" / "profile"
            shutil.copytree(base / "profile", dst)
            report["scenarios"][version]["active_media_terminal"] = measure(
                [binary], dst, f"{version}-active-media-terminal", settle=12, sample=4
            )

    # Artifact size metrics.
    def du_bytes(path):
        return int(subprocess.run(["du", "-sb", str(path)], capture_output=True, text=True).stdout.split()[0])

    sizes = {
        "binary": {"1.0.0": old_bin.stat().st_size, "1.1.0": new_bin.stat().st_size},
        "packages": {
            "1.0.0": {p.name: p.stat().st_size for p in sorted((ROOT / "dist-packages").glob("*1.0.0*"))},
            "1.1.0": {p.name: p.stat().st_size for p in sorted((ROOT / "dist-packages").glob("*1.1.0*"))},
        },
        "frontend_dist_bytes": du_bytes(ROOT / "dist") if (ROOT / "dist").exists() else None,
        "frontend_assets": {p.name: p.stat().st_size for p in sorted((ROOT / "dist/assets").glob("*"))} if (ROOT / "dist/assets").exists() else {},
    }
    report["sizes"] = sizes
    (ART / "benchmark-report.json").write_text(json.dumps(report, indent=2))
    # Concise summary table.
    for version in ("1.0.0", "1.1.0"):
        for name, data in report["scenarios"][version].items():
            print(f"{version} {name}: pss={data['total_pss_kib']/1024:.1f} MiB rss={data['total_rss_kib']/1024:.1f} MiB "
                  f"mapped={data['mapped_ms']}ms init={data['backend_setup_ms']}ms frames={data['frame_metrics']}")
    print(json.dumps(sizes, indent=2))


if __name__ == "__main__":
    main()
