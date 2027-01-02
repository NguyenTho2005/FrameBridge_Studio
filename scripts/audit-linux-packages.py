#!/usr/bin/env python3
"""Content, metadata and runtime-path audit for final Linux packages (DEB/RPM/AppImage)."""
from __future__ import annotations

import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
DIST = pathlib.Path(os.environ.get("FRAMEBRIDGE_PACKAGE_DIR", ROOT / "dist-packages")).resolve()
VERSION = json.loads((ROOT / "package.json").read_text())["version"]
CANONICAL_DESKTOP = "io.framebridge.ruststudio.desktop"
LEGACY_DESKTOP = "FrameBridge Studio.desktop"


def run(cmd, **kwargs):
    return subprocess.run(cmd, check=True, capture_output=True, **kwargs)


def clean_names(names):
    return [n.lstrip("./") for n in names if n.strip() and not n.endswith("/")]


def main():
    out_path = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else None
    deb = DIST / f"framebridge-rust-studio_{VERSION}_amd64.deb"
    rpm = DIST / f"framebridge-rust-studio-{VERSION}-1.x86_64.rpm"
    ai = DIST / f"framebridge-rust-studio_{VERSION}_amd64.AppImage"
    res = {"version": VERSION, "packages": {}, "checks": {}}
    tmp = pathlib.Path(tempfile.mkdtemp(prefix="fb-pkg-audit-"))
    try:
        deb_tar = run(["dpkg-deb", "--fsys-tarfile", str(deb)]).stdout
        deb_verbose = run(["tar", "-tvf", "-"], input=deb_tar).stdout.decode(errors="replace")
        deb_files = []
        for line in deb_verbose.splitlines():
            if line.startswith("-"):
                parts = line.split(None, 5)
                if len(parts) == 6:
                    deb_files.append(parts[5])
        deb_files = clean_names(deb_files)
        res["packages"]["deb"] = {"fileCount": len(deb_files), "files": deb_files, "bytes": deb.stat().st_size}

        rpm_dir = tmp / "rpm"
        rpm_dir.mkdir()
        run(["7z", "x", "-y", str(rpm), f"-o{rpm_dir}"])
        cpio = next(rpm_dir.glob("*.cpio"))
        cpio_bytes = cpio.read_bytes()
        cpio_list = run(["cpio", "-it"], input=cpio_bytes).stdout.decode(errors="replace")
        rpm_files = [f for f in clean_names(cpio_list.splitlines()) if "." in pathlib.Path(f).name]
        res["packages"]["rpm"] = {"fileCount": len(rpm_files), "files": rpm_files, "bytes": rpm.stat().st_size}

        ai_dir = tmp / "ai"
        ai_dir.mkdir()
        run([str(ai), "--appimage-extract"], cwd=ai_dir)
        appdir = ai_dir / "squashfs-root"
        all_files = []
        for p in appdir.rglob("*"):
            if p.is_file() and not p.is_symlink():
                all_files.append(p.relative_to(appdir).as_posix())
        plugins = sorted(p.name for p in (appdir / "usr/lib/gstreamer-1.0").glob("*.so"))
        res["packages"]["appimage"] = {
            "fileCount": len(all_files),
            "extractedBytes": sum(p.stat().st_size for p in appdir.rglob("*") if p.is_file() and not p.is_symlink()),
            "gstreamerPlugins": len(plugins),
            "gstreamerPluginNames": plugins,
            "girepositoryPresent": (appdir / "usr/lib/girepository-1.0").exists(),
            "bytes": ai.stat().st_size,
        }

        banned = re.compile(
            r"(framebridge\.db|nle\.db|settings\.json|credentials?|tokens?\.json|password|id_rsa|id_ed25519|"
            r"\.ssh/|\.gnupg/|\.env$|\.mp4$|\.mov$|\.mkv$|node_modules/|\.git/|src-tauri/target|test-artifacts/)",
            re.I,
        )
        image_ok = re.compile(r"(\.png$|\.jpg$|\.jpeg$|\.svg$|\.ico$|\.webp$)", re.I)

        def suspicious(files):
            hits = []
            for f in files:
                if banned.search(f):
                    hits.append(f)
                elif image_ok.search(f) and not ("icons" in f or "pixmaps" in f or "webkit" in f.lower() or f.endswith("FrameBridge Studio.png")):
                    hits.append(f)
            return hits[:20]

        hits = {k: suspicious(v) for k, v in [("deb", deb_files), ("rpm", rpm_files), ("appimage", all_files)]}
        res["suspiciousFiles"] = hits
        res["checks"]["noUserDataOrCredentialFiles"] = all(len(v) == 0 for v in hits.values())

        deb_x = tmp / "deb"
        deb_x.mkdir()
        run(["dpkg-deb", "-x", str(deb), str(deb_x)])
        rpm_root = tmp / "rpmroot"
        rpm_root.mkdir()
        subprocess.run(["cpio", "-idm", "--quiet"], cwd=rpm_root, input=cpio_bytes, check=True)
        bins = {
            "deb": deb_x / "usr/bin/framebridge-rust-studio",
            "rpm": rpm_root / "usr/bin/framebridge-rust-studio",
            "appimage": appdir / "usr/bin/framebridge-rust-studio",
        }
        rt = {}
        for k, b in bins.items():
            d = run(["readelf", "-d", str(b)]).stdout.decode()
            rpath = re.findall(r"\((?:RPATH|RUNPATH)\).*?\[(.*?)\]", d)
            needed = re.findall(r"\(NEEDED\).*?\[(.*?)\]", d)
            data = b.read_bytes()
            proj_hits = [s.decode() for s in [b"/home/tho/VIDEO-EDITOR", b"/home/tho/FrameBridge", b"/home/tho/.hermes"] if s in data]
            rt[k] = {
                "rpathRunpath": rpath,
                "neededCount": len(needed),
                "projectBuildPathEmbedded": proj_hits,
                "cargoRegistryPanicPathMetadataPresent": b"/home/tho/.cargo/registry" in data,
            }
            rt[k]["rpathIsRelativeOriginOnly"] = all(x.startswith("$ORIGIN") for x in rpath)
        res["runtimePathCheck"] = rt
        res["checks"]["noBuildHostRuntimeDependency"] = all(
            (not v["projectBuildPathEmbedded"]) and (not v["rpathRunpath"] or v["rpathIsRelativeOriginOnly"]) for v in rt.values()
        )

        meta_rel = "usr/share/metainfo/io.framebridge.ruststudio.metainfo.xml"
        meta = (ROOT / "src-tauri/packaging/io.framebridge.ruststudio.metainfo.xml").read_text()
        meta_ok = '<launchable type="desktop-id">io.framebridge.ruststudio.desktop</launchable>' in meta
        res["desktopMetadata"] = {
            "metainfoLaunchableMatchesCanonicalDesktop": meta_ok,
            "deb": {"canonical": f"usr/share/applications/{CANONICAL_DESKTOP}" in deb_files, "legacyAbsent": f"usr/share/applications/{LEGACY_DESKTOP}" not in deb_files, "metainfo": meta_rel in deb_files},
            "rpm": {"canonical": f"usr/share/applications/{CANONICAL_DESKTOP}" in rpm_files, "legacyAbsent": f"usr/share/applications/{LEGACY_DESKTOP}" not in rpm_files, "metainfo": meta_rel in rpm_files},
            "appimage": {
                "canonical": (appdir / f"usr/share/applications/{CANONICAL_DESKTOP}").is_file(),
                "legacyAbsent": not (appdir / f"usr/share/applications/{LEGACY_DESKTOP}").exists(),
                "rootSymlink": (appdir / CANONICAL_DESKTOP).is_symlink(),
                "legacyRootAbsent": not (appdir / LEGACY_DESKTOP).exists() and not (appdir / LEGACY_DESKTOP).is_symlink(),
                "metainfo": (appdir / meta_rel).is_file(),
            },
        }
        res["checks"]["canonicalDesktopAndAppStreamMetadata"] = meta_ok and all(
            all(v.values()) for v in res["desktopMetadata"].values() if isinstance(v, dict)
        )

        required_codec_plugins = {
            "libgstopenh264.so", "libgstfaad.so", "libgstaom.so", "libgstde265.so", "libgstlibav.so",
            "libgstvpx.so", "libgstopus.so", "libgstopusparse.so", "libgstvorbis.so", "libgstflac.so",
            "libgstmpg123.so", "libgstwavparse.so", "libgstisomp4.so", "libgstmatroska.so", "libgstogg.so",
            "libgstdebugutilsbad.so",
        }
        res["checks"]["requiredCodecPluginsPresentInAppImage"] = required_codec_plugins.issubset(set(plugins))
        res["checks"]["girepositoryRemoved"] = not res["packages"]["appimage"]["girepositoryPresent"]
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    text = json.dumps(res, indent=2)
    if out_path:
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(text + "\n")
    print(json.dumps({"checks": res["checks"], "packages": {k: {kk: vv for kk, vv in v.items() if kk != "files" and kk != "gstreamerPluginNames"} for k, v in res["packages"].items()}, "desktopMetadata": res["desktopMetadata"]}, indent=2))
    return 0 if all(res["checks"].values()) else 1


if __name__ == "__main__":
    sys.exit(main())
