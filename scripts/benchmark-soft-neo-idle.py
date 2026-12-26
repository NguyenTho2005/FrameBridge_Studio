#!/usr/bin/env python3
"""Idle RAM / RAF benchmark: before (v1.5.3 old UI) vs after (Soft Neo-Brutalism)."""
from __future__ import annotations
import argparse, json, os, pathlib, re, shutil, sys, time
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "test-artifacts/v1.1.0/scripts"))
from fb_native import App, Display, xdg_env  # noqa: E402
from e2e_common import seed_profile, seed_fixture_project  # noqa: E402

def tree_mem(root_pid):
    children={}; root=None
    for path in pathlib.Path("/proc").glob("[0-9]*/stat"):
        try:
            prefix,tail=path.read_text().rsplit(") ",1); pid_s,name=prefix.split(" (",1); fields=tail.split(); pid=int(pid_s)
            children.setdefault(int(fields[1]),[]).append((pid,name))
            if pid==root_pid: root=(pid,name)
        except Exception: pass
    if not root: return None
    tree=[root]
    for pid,_ in tree: tree.extend(children.get(pid,[]))
    rows=[]; total_pss=total_rss=total_fds=0
    for pid,name in tree:
        try:
            vals=dict(re.findall(r"^(Pss|Rss):\s+(\d+)", pathlib.Path(f"/proc/{pid}/smaps_rollup").read_text(), re.M))
            pss=int(vals.get("Pss",0)); rss=int(vals.get("Rss",0))
        except Exception: pss=rss=0
        try: fds=len(list(pathlib.Path(f"/proc/{pid}/fd").iterdir()))
        except Exception: fds=0
        total_pss+=pss; total_rss+=rss; total_fds+=fds
        try:
            fields=pathlib.Path(f"/proc/{pid}/stat").read_text().rsplit(") ",1)[1].split()
            cpu_ticks=int(fields[11])+int(fields[12])
        except (OSError, ValueError, IndexError):
            cpu_ticks=None
        rows.append({"cpu_ticks":cpu_ticks,"pid":pid,"name":name,"pss_kib":pss,"rss_kib":rss,"fds":fds})
    return {"total_pss_kib":total_pss,"total_rss_kib":total_rss,"total_fds":total_fds,"process_count":len(rows),"processes":rows}

def bench(binary, work, out, display, label, seed_zerotts=False):
    profile=work/"profile"
    entry={"binary":str(binary)}
    with Display(display,"1700x1100x24"):
        env=xdg_env(profile,{**os.environ,"FRAMEBRIDGE_BENCH_RAF":"1"})
        if binary.suffix==".AppImage": env["APPIMAGE_EXTRACT_AND_RUN"]="1"
        boot=App([binary],env,work/"boot.log"); boot.start(timeout=90); time.sleep(1.3); entry["bootExit"]=boot.close_gracefully()
        seed_profile(env,opencode=True); seed_fixture_project(env,"Idle Benchmark Fixture")
        app=App([binary],env,work/"app.log")
        try:
            t0=time.monotonic(); app.start(timeout=90); entry["mapped_ms"]=round((time.monotonic()-t0)*1000)
            app.resize(1440,900); time.sleep(5)
            entry["startup_5s"]=tree_mem(app.proc.pid)
            start=time.monotonic()
            app.screenshot(out/f"{label}-idle.png"); entry["screenshot"]=f"{label}-idle.png"
            time.sleep(25)
            entry["idle_30s"]=tree_mem(app.proc.pid)
            elapsed=time.monotonic()-start
            initial={p["pid"]:p["cpu_ticks"] for p in entry["startup_5s"]["processes"]}
            final={p["pid"]:p["cpu_ticks"] for p in entry["idle_30s"]["processes"]}
            if initial.keys()==final.keys() and None not in [*initial.values(),*final.values()]:
                entry["idleCpuPctOneCore"]=round(100*(sum(final.values())-sum(initial.values()))/os.sysconf("SC_CLK_TCK")/elapsed,3)
            raw=(work/"app.log").read_text(errors="replace")
            init=re.search(r"initialized in (\d+) ms", raw)
            raf=re.search(r"fb_raf_metrics (.*)", raw)
            entry["backend_setup_ms"]=int(init.group(1)) if init else None
            entry["raf_metrics"]=raf.group(1) if raf else None
            entry["exitStatus"]=app.close_gracefully()
        except Exception as exc:
            entry["error"]=f"{type(exc).__name__}: {exc}"
            try: entry["exitStatus"]=app.close_gracefully()
            except Exception: app.proc.terminate()
    return entry

def main():
    ap=argparse.ArgumentParser(); ap.add_argument("before",type=pathlib.Path); ap.add_argument("after",type=pathlib.Path); ap.add_argument("out",type=pathlib.Path); args=ap.parse_args()
    out=args.out.resolve(); out.mkdir(parents=True,exist_ok=True); work=pathlib.Path(f"/tmp/fb-softneo-idle-{os.getpid()}"); shutil.rmtree(work,ignore_errors=True); work.mkdir(parents=True)
    report={}
    host_display=os.environ.get("DISPLAY"); host_xauth=os.environ.get("XAUTHORITY")
    report["before"]=bench(args.before.resolve(), work/"before", out, 206, "before")
    if host_display: os.environ["DISPLAY"]=host_display
    if host_xauth: os.environ["XAUTHORITY"]=host_xauth
    report["after"]=bench(args.after.resolve(), work/"after", out, 207, "after")
    (out/"idle-benchmark.json").write_text(json.dumps(report,indent=2)+"\n")
    for k in ("before","after"):
        e=report[k]; print(k, "startupPssMiB", round(e.get("startup_5s",{}).get("total_pss_kib",0)/1024,2), "idle30PssMiB", round(e.get("idle_30s",{}).get("total_pss_kib",0)/1024,2), "fds", e.get("idle_30s",{}).get("total_fds"), "procs", e.get("idle_30s",{}).get("process_count"), "raf", e.get("raf_metrics"))
    return 0

if __name__=="__main__": raise SystemExit(main())
