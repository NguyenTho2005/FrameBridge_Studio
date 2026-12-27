"""Measure an isolated Linux desktop process tree without driving the UI."""
import argparse
import json
import os
from pathlib import Path
import runpy
import tempfile
import time

helpers = runpy.run_path(str(Path(__file__).with_name("benchmark-soft-neo-idle.py")))
parser = argparse.ArgumentParser()
parser.add_argument("binary", type=Path)
parser.add_argument("out", type=Path)
parser.add_argument("--seconds", type=int, default=3600)
parser.add_argument("--display", type=int, default=286)
args = parser.parse_args()
args.out.mkdir(parents=True, exist_ok=True)

with tempfile.TemporaryDirectory(prefix="fb-idle-") as tmp, helpers["Display"](args.display, "1700x1100x24"):
    app = helpers["App"]([args.binary.resolve()], helpers["xdg_env"](Path(tmp)/"profile"), args.out/"startup.log")
    app.start(timeout=90)
    try:
        time.sleep(5)
        app.screenshot(args.out/"start.png")
        start = time.monotonic()
        with (args.out/"samples.jsonl").open("w") as log:
            while True:
                elapsed = time.monotonic() - start
                sample = helpers["tree_mem"](app.proc.pid)
                if not sample or app.proc.poll() is not None:
                    raise RuntimeError(f"Desktop process unavailable at {elapsed:.1f}s, exit={app.proc.poll()}")
                for proc in sample["processes"]:
                    try:
                        proc["threads"] = len(list(Path(f"/proc/{proc['pid']}/task").iterdir()))
                    except OSError:
                        proc["threads"] = None
                sample.update(seconds=elapsed, ticks_per_second=os.sysconf("SC_CLK_TCK"))
                print(json.dumps(sample), file=log, flush=True)
                if elapsed >= args.seconds:
                    break
                time.sleep(min(15, args.seconds-elapsed))
        app.screenshot(args.out/"end.png")
    finally:
        code = app.close_gracefully()
        if code:
            raise RuntimeError(f"Desktop exit {code}")
