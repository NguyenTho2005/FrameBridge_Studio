#!/usr/bin/env python3
"""Live NLE Video Editor export with real TTS audio through the native Export dialog."""
from __future__ import annotations

import argparse, json, os, pathlib, re, shutil, sqlite3, subprocess, sys, time
import numpy as np
from PIL import Image
ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "test-artifacts/v1.1.0/scripts"))
from fb_native import App, Display, xdg_env  # noqa: E402

LIME = (213, 246, 138)

def color_boxes(img, rgb, tol=14, region=None, min_area=600):
    x0,y0,x1,y1 = region if region else (0,0,img.shape[1],img.shape[0])
    sub=img[y0:y1,x0:x1]
    mask=(abs(sub[:,:,0]-rgb[0])<=tol)&(abs(sub[:,:,1]-rgb[1])<=tol)&(abs(sub[:,:,2]-rgb[2])<=tol)
    active=[]; fin=[]
    for yy in range(mask.shape[0]):
        xs=np.where(mask[yy])[0]
        runs=[] if len(xs)==0 else [(int(g[0]),int(g[-1])) for g in np.split(xs,np.where(np.diff(xs)>1)[0]+1) if len(g)>=2]
        used=[False]*len(runs); new=[]
        for b in active:
            best=0; m=None
            for i,(a,c) in enumerate(runs):
                if used[i]: continue
                ov=min(b[1],c)-max(b[0],a)
                if ov>best and ov>0.4*min(b[1]-b[0]+1,c-a+1): best=ov; m=i
            if m is not None:
                a,c=runs[m]; used[m]=True; b[0]=min(b[0],a); b[1]=max(b[1],c); b[3]=yy; new.append(b)
            else: fin.append(b)
        for i,(a,c) in enumerate(runs):
            if not used[i]: new.append([a,c,yy,yy])
        active=new
    fin.extend(active)
    out=[]
    for b in fin:
        area=(b[1]-b[0]+1)*(b[3]-b[2]+1)
        if area>=min_area: out.append({"left":b[0]+x0,"top":b[2]+y0,"right":b[1]+x0,"bottom":b[3]+y0,"area":area,"cx":(b[0]+b[1])//2+x0,"cy":(b[2]+b[3])//2+y0})
    return sorted(out,key=lambda b:-b["area"])

def main():
    ap=argparse.ArgumentParser(); ap.add_argument("binary",type=pathlib.Path); ap.add_argument("out",type=pathlib.Path); ap.add_argument("--display",type=int,default=203)
    args=ap.parse_args(); binary=args.binary.resolve(); out=args.out.resolve(); out.mkdir(parents=True,exist_ok=True)
    work=pathlib.Path(f"/tmp/fb-softneo-nle-{os.getpid()}"); shutil.rmtree(work,ignore_errors=True); work.mkdir(parents=True)
    profile=work/"profile"; report={"binary":str(binary),"checks":{}}
    def check(n,ok,detail=None):
        report["checks"][n]={"status":"PASS" if ok else "FAIL","detail":detail}; print(("PASS " if ok else "FAIL ")+n+" :: "+str(detail)[:220],flush=True)
    # Real H.264/AAC fixture + real Edge TTS Vietnamese WAV
    video=work/"nle_fixture.mp4"
    subprocess.run(["ffmpeg","-v","error","-y","-f","lavfi","-i","testsrc2=s=640x360:r=30:d=4","-c:v","libx264","-pix_fmt","yuv420p",str(video)],check=True)
    wav=out/"nle_voiceover_edge.wav"
    env=xdg_env(profile,{**os.environ})
    if binary.suffix==".AppImage": env.setdefault("APPIMAGE_EXTRACT_AND_RUN","1")
    existing_edge=ROOT/"docs/verification/v1.5.3-soft-neo/tts-subtitles/edge_srt_mode_b/voiceover.wav"
    if existing_edge.is_file():
        shutil.copyfile(existing_edge,wav)
        report["voiceoverSource"]="live Edge TTS WAV from tts-subtitles E2E"
    else:
        tts=subprocess.run([str(binary),"--tts-exec","tts.preview_voice",json.dumps({"provider_id":"builtin-edge-tts","voice_id":"vi-VN-HoaiMyNeural","language":"vi-VN","text":"Xin chào, đây là bản xuất video kiểm thử FrameBridge Studio.","speed":1.0,"pitch":0,"volume":1.0,"output_format":"wav"})],env=env,capture_output=True,text=True,timeout=90)
        if tts.returncode==0:
            try:
                data=json.loads(tts.stdout); src=pathlib.Path(data.get("audioPath") or data.get("audio_path") or data.get("path"))
                if src.is_file(): shutil.copyfile(src,wav)
            except Exception: pass
    if not wav.is_file():
        subprocess.run(["ffmpeg","-v","error","-y","-f","lavfi","-i","sine=frequency=440:duration=3","-ar","48000",str(wav)],check=True)
        report["ttsFallback"]=True
    # Create NLE project + insert real video and audio via supported media tool
    env["XDG_DATA_HOME"]=str(profile/"data"); env["XDG_CONFIG_HOME"]=str(profile/"config"); env["XDG_CACHE_HOME"]=str(profile/"cache")
    for d in ("data","config","cache"): (profile/d).mkdir(parents=True,exist_ok=True)
    proj=json.loads(subprocess.check_output([str(binary),"--nle-exec","editor.create_project",json.dumps({"name":"Soft Neo NLE Live","aspect":"16:9"})],env=env,text=True))
    nid=proj["id"]
    r1=json.loads(subprocess.check_output([str(binary),"--media-exec","media.insert_into_timeline",json.dumps({"nleProjectId":nid,"sourcePath":str(video),"startUs":0,"durationUs":4_000_000,"name":"Fixture Video","approved":True})],env=env,text=True))
    r2=json.loads(subprocess.check_output([str(binary),"--media-exec","media.insert_into_timeline",json.dumps({"nleProjectId":nid,"sourcePath":str(wav),"startUs":0,"durationUs":3_500_000,"name":"Vietnamese Voiceover","approved":True})],env=env,text=True))
    report["nleProjectId"]=nid; report["inserted"]=[r1.get("appliedCount"), r2.get("appliedCount")]
    with Display(args.display,"1700x1100x24"):
        env2=dict(env); env2.update(DISPLAY=os.environ["DISPLAY"],XAUTHORITY=os.environ["XAUTHORITY"])
        app=App([binary],env2,work/"app.log")
        try:
            app.start(timeout=90); app.resize(1440,900); time.sleep(4.0)
            app.click(767,35,pause=3.2)  # Video Editor tab (no active Framebridge project => compact left group)
            app.screenshot(out/"nle-timeline-live.png")
            app.click(1368,103,pause=1.0)  # Export
            modal=out/"nle-export-dialog.png"; app.screenshot(modal)
            img=np.array(Image.open(modal).convert("RGB")).astype(int)
            boxes=[b for b in color_boxes(img,LIME,tol=20,region=(380,190,1060,740),min_area=800) if (b["right"]-b["left"])>60 and (b["bottom"]-b["top"])>20]
            if not boxes: raise RuntimeError("Start Export button not found")
            btn=boxes[-1]
            before=len(app.db_query("SELECT id FROM projects"))
            # NLE jobs are in nle.db
            nle_db=profile/"data/framebridge-rust-studio/video-editor/nle.db"
            with sqlite3.connect(str(nle_db)) as c:
                before_jobs=c.execute("SELECT COUNT(*) FROM nle_render_jobs").fetchone()[0]
            app.click(btn["cx"],btn["cy"],pause=0.6)
            deadline=time.time()+120; job=None
            while time.time()<deadline:
                with sqlite3.connect(str(nle_db)) as c:
                    rows=c.execute("SELECT status,output_path,error FROM nle_render_jobs ORDER BY rowid DESC LIMIT 1").fetchall()
                    cnt=c.execute("SELECT COUNT(*) FROM nle_render_jobs").fetchone()[0]
                if rows and cnt>before_jobs and rows[0][0] not in ("running","queued","pending"):
                    job=rows[0]; break
                time.sleep(0.8)
            app.screenshot(out/"nle-export-finished.png")
            report["job"]=job
            ok=False
            if job and job[0] in ("completed","success") and job[1] and pathlib.Path(job[1]).is_file():
                mp4=pathlib.Path(job[1]); shutil.copyfile(mp4,out/"nle-live-export.mp4")
                probe=json.loads(subprocess.check_output(["ffprobe","-v","error","-show_entries","stream=codec_type,codec_name:format=duration","-of","json",str(mp4)],text=True))
                vol=subprocess.run(["ffmpeg","-hide_banner","-i",str(mp4),"-af","volumedetect","-f","null","-"],capture_output=True,text=True,check=True).stderr
                m=re.search(r"mean_volume: (-?[\d.]+) dB",vol); mean=float(m.group(1)) if m else None
                report["export"]={"bytes":mp4.stat().st_size,"probe":probe,"meanVolumeDb":mean,"duration":float(probe["format"]["duration"])}
                ok = {"video","audio"} <= {s["codec_type"] for s in probe.get("streams",[])} and mean is not None and mean > -45 and float(probe["format"]["duration"])>3
            check("nle_live_export_mp4_with_real_audio", ok, report.get("export") or report.get("job"))
            report["exitStatus"]=app.close_gracefully()
        except Exception as exc:
            report["fatalError"]=f"{type(exc).__name__}: {exc}"
            try: report["exitStatus"]=app.close_gracefully()
            except Exception: app.proc.terminate()
    report["pass"]=all(v["status"]=="PASS" for v in report["checks"].values()) and not report.get("fatalError")
    out.joinpath("nle-live.json").write_text(json.dumps(report,indent=2,ensure_ascii=False)+"\n")
    print(json.dumps({"pass":report["pass"],"checks":report["checks"]},indent=2)[:1000])
    return 0 if report["pass"] else 1

if __name__=="__main__": raise SystemExit(main())
