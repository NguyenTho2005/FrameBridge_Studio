#!/usr/bin/env python3
"""Post-build AppImage optimizer for FrameBridge Studio.

Tauri's linuxdeploy plugin bundles the full system GStreamer plugin set and the complete
libav* dependency closure (needed for rare audio/video formats such as speech synthesis
engines, AV1/HEVC encoders, capture/network plugins). FrameBridge only needs local media
playback in WebKitGTK (H.264/AAC, Opus/Vorbis, VP8/VP9, MP3, FLAC, WAV) — NLE export uses
the external FFmpeg binary, not these bundled libraries.

This script extracts a built AppImage, keeps the verified local-playback GStreamer subset,
computes the ELF dependency closure from remaining binaries/plugins, replaces duplicate
identical shared libraries with relative symlinks, removes GIR typelibs (unused by the
Rust/GTK application), canonicalizes the desktop entry name to the application
identifier (matching AppStream launchable), and repacks with appimagetool (zstd level 22).

Usage:
  python3 scripts/optimize-appimage.py SOURCE.AppImage OUTPUT.AppImage
"""
from __future__ import annotations

import hashlib
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
from pathlib import Path

# Curated GStreamer plugins required for WebKitGTK local video/audio playback,
# NLE/code-video preview, thumbnails/audio previews, and basic subtitles/effects.
KEEP_PLUGINS = {
    "libgstcoreelements.so",
    "libgstplayback.so",
    "libgstapp.so",                 # appsink/appsrc required by WebKitGTK and Tauri asset source
    "libgsttypefindfunctions.so",
    "libgstautodetect.so",
    "libgstaudioconvert.so",
    "libgstaudioresample.so",
    "libgstaudiorate.so",
    "libgstaudioparsers.so",
    "libgstvideoconvertscale.so",
    "libgstvideorate.so",
    "libgstvideofilter.so",
    "libgstvideoparsersbad.so",
    "libgstrawparse.so",
    "libgstvolume.so",
    "libgstpango.so",
    "libgstsubparse.so",
    "libgstsubenc.so",
    "libgstgtk.so",
    "libgstgdkpixbuf.so",
    "libgstopengl.so",
    "libgstximagesink.so",
    "libgstxvimagesink.so",
    "libgstpulseaudio.so",
    "libgstalsa.so",
    "libgstgio.so",
    "libgstisomp4.so",
    "libgstmatroska.so",
    "libgstogg.so",
    "libgstvorbis.so",
    "libgstopus.so",
    "libgstopusparse.so",
    "libgstflac.so",
    "libgstwavparse.so",
    "libgstmpg123.so",
    "libgstvpx.so",
    "libgsttheora.so",
    "libgstfaad.so",
    "libgstopenh264.so",
    # HEVC/H.265, AV1 and ProRes playback were supported by the original full bundle.
    "libgstde265.so",
    "libgstaom.so",
    "libgstlibav.so",
    "libgstpng.so",
    "libgstjpeg.so",
    "libgstwebp.so",
    "libgstid3tag.so",
    "libgstid3demux.so",
    "libgstaudiofx.so",
    "libgstaudiomixer.so",
    "libgstequalizer.so",
    "libgstspectrum.so",
    "libgstremovesilence.so",
    "libgstcompositor.so",
    "libgstvideobox.so",
    "libgstvideocrop.so",
    "libgstvideomixer.so",
    "libgstalpha.so",
    "libgstdeinterlace.so",
    "libgstinterlace.so",
    "libgstimagefreeze.so",
    "libgstclosedcaption.so",
    "libgstdebugutilsbad.so",       # provides fakevideosink used by WebKit audio-only preview paths
    "libgstttmlsubs.so",
    "libgsttauriasset.so",
}

RE_NEEDED = re.compile(r"\(NEEDED\)\s+Shared library: \[(.+?)\]")
RE_SONAME = re.compile(r"\(SONAME\)\s+Library soname: \[(.+?)\]")


def run(cmd, **kwargs):
    return subprocess.run(cmd, check=True, text=True, capture_output=True, **kwargs)


def read_dynamic(path: Path):
    """Returns (needed list, soname) using readelf; None if not an ELF file/error."""
    try:
        with open(path, "rb") as f:
            if f.read(4) != b"\x7fELF":
                return None
        out = run(["readelf", "-d", str(path)]).stdout
        needed = RE_NEEDED.findall(out)
        son = RE_SONAME.search(out)
        return needed, son.group(1) if son else None
    except Exception:
        return None


def directory_bytes(root: Path) -> int:
    total = 0
    for p in root.rglob("*"):
        if p.is_file() and not p.is_symlink():
            try:
                total += p.stat().st_size
            except OSError:
                pass
    return total


def canonicalize_desktop_entry(root: Path) -> dict:
    """Rename Tauri's productName-based desktop entry to the application identifier.

    Tauri 2.13.x writes ``usr/share/applications/FrameBridge Studio.desktop`` and a matching
    root symlink. The canonical freedesktop/AppStream launchable id is
    ``io.framebridge.ruststudio.desktop``. Keep one consistent desktop entry and relative root
    symlink; do not touch package/product names.
    """
    app_dir = root / "usr/share/applications"
    canonical_name = "io.framebridge.ruststudio.desktop"
    legacy_name = "FrameBridge Studio.desktop"
    canonical = app_dir / canonical_name
    legacy = app_dir / legacy_name
    renamed = False
    if legacy.is_file():
        if canonical.exists():
            canonical.unlink()
        legacy.rename(canonical)
        renamed = True
    elif not canonical.is_file():
        candidates = sorted(app_dir.glob("*.desktop")) if app_dir.is_dir() else []
        if len(candidates) != 1:
            raise RuntimeError(f"Expected one desktop entry in {app_dir}, found {candidates}")
        candidates[0].rename(canonical)
        renamed = True

    root_canonical = root / canonical_name
    root_legacy = root / legacy_name
    if root_legacy.is_symlink() or root_legacy.exists():
        root_legacy.unlink()
    if root_canonical.is_symlink() or root_canonical.exists():
        root_canonical.unlink()
    root_canonical.symlink_to(f"usr/share/applications/{canonical_name}")

    # Ensure the AppImage also carries the AppStream metainfo whose launchable id matches
    # the canonical desktop entry (Tauri's AppImage bundler only includes the DEB/RPM files).
    metainfo_installed = False
    source_meta = Path(__file__).resolve().parents[1] / "src-tauri/packaging/io.framebridge.ruststudio.metainfo.xml"
    if source_meta.is_file():
        meta_dir = root / "usr/share/metainfo"
        meta_dir.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source_meta, meta_dir / "io.framebridge.ruststudio.metainfo.xml")
        metainfo_installed = True
    return {
        "desktopEntry": f"usr/share/applications/{canonical_name}",
        "desktopEntryRenamedFromProductName": renamed,
        "rootDesktopSymlink": canonical_name,
        "metainfoInstalled": metainfo_installed,
    }


def fix_gstreamer_hook(root: Path) -> dict:
    """Ensure APPDIR is resolved before exporting GST_PLUGIN_SCANNER paths.

    linuxdeploy-plugin-gstreamer.sh runs before linuxdeploy-plugin-gtk.sh, which is where
    APPDIR is initialized for extracted AppImage runs. Exporting GST_PLUGIN_SCANNER_1_0
    with an empty APPDIR breaks external plugin scanning (causing GST_PLUGIN_SCANNER warnings).
    """
    hook = root / "apprun-hooks/linuxdeploy-plugin-gstreamer.sh"
    if not hook.is_file():
        return {"gstreamerHookFixed": False}
    content = (
        "#! /bin/bash\n"
        'APPDIR="${APPDIR:-${this_dir:-$(dirname "$(readlink -f "$0")")}}"\n'
        'export APPDIR\n'
        'export GST_REGISTRY_REUSE_PLUGIN_SCANNER="no"\n'
        'export GST_PLUGIN_SYSTEM_PATH_1_0="${APPDIR}/usr/lib/gstreamer-1.0"\n'
        'export GST_PLUGIN_PATH_1_0="${APPDIR}/usr/lib/gstreamer-1.0"\n'
        'export GST_PLUGIN_SCANNER_1_0="${APPDIR}/usr/lib/gstreamer1.0/gstreamer-1.0/gst-plugin-scanner"\n'
        'export GST_PLUGIN_SCANNER="${GST_PLUGIN_SCANNER_1_0}"\n'
        'export GST_PTP_HELPER_1_0="${APPDIR}/usr/lib/gstreamer1.0/gstreamer-1.0/gst-ptp-helper"\n'
    )
    hook.write_text(content, encoding="utf-8")
    os.chmod(hook, 0o755)
    return {"gstreamerHookFixed": True}


def prune_appdir(root: Path) -> dict:
    lib = root / "usr/lib"
    gst = lib / "gstreamer-1.0"
    removed_plugins = []
    kept_plugins = []
    if gst.is_dir():
        for p in sorted(gst.glob("*.so")):
            if p.name in KEEP_PLUGINS:
                kept_plugins.append(p.name)
            else:
                p.unlink()
                removed_plugins.append(p.name)
    # GIR typelibs are only for dynamic-language bindings; the Rust/GTK/WebKit runtime does not load them.
    gir = lib / "girepository-1.0"
    removed_gir = False
    if gir.is_dir():
        shutil.rmtree(gir)
        removed_gir = True

    # Prune non-runtime docs, headers, static libs, and unused locales (keep en* & vi*).
    removed_doc_bytes = 0
    for rel in [
        "usr/share/doc",
        "usr/share/man",
        "usr/share/info",
        "usr/share/gtk-doc",
        "usr/include",
    ]:
        target = root / rel
        if target.is_dir():
            removed_doc_bytes += directory_bytes(target)
            shutil.rmtree(target)
    locale_dir = root / "usr/share/locale"
    removed_locales = 0
    if locale_dir.is_dir():
        for entry in list(locale_dir.iterdir()):
            if not entry.is_dir():
                continue
            name = entry.name.lower()
            if name.startswith("en") or name.startswith("vi"):
                continue
            removed_doc_bytes += directory_bytes(entry)
            shutil.rmtree(entry)
            removed_locales += 1
    for p in list(root.rglob("*")):
        if p.is_file() and not p.is_symlink() and p.suffix in {".a", ".la"}:
            try:
                removed_doc_bytes += p.stat().st_size
                p.unlink()
            except OSError:
                pass

    # Deduplicate identical shared libraries that linuxdeploy copied as independent files.
    duplicates_replaced = 0
    groups = {}
    for p in lib.iterdir():
        if p.is_file() and not p.is_symlink() and ".so" in p.name:
            digest = hashlib.sha256(p.read_bytes()).hexdigest()
            groups.setdefault(digest, []).append(p)
    for files in groups.values():
        if len(files) < 2:
            continue
        names = {p.name: p for p in files}
        chosen = None
        for p in files:
            info = read_dynamic(p)
            soname = info[1] if info else None
            if soname and soname in names:
                chosen = names[soname]
                break
        if chosen is None:
            chosen = sorted(files, key=lambda p: (len(p.name), p.name), reverse=True)[0]
        for p in files:
            if p == chosen:
                continue
            rel = os.path.relpath(chosen, p.parent)
            p.unlink()
            p.symlink_to(rel)
            duplicates_replaced += 1

    # ELF dependency closure: keep only libraries reachable from remaining binaries, plugins and modules.
    roots = []
    for p in root.rglob("*"):
        if p.is_symlink() or not p.is_file():
            continue
        if p.parent == lib:
            continue
        if read_dynamic(p) is not None:
            roots.append(p)

    def resolve_name(name: str):
        cand = lib / name
        if cand.exists():
            try:
                return cand.resolve()
            except OSError:
                return None
        return None

    needed_files = set()
    queue = []

    def add_needed_of(path: Path):
        info = read_dynamic(path)
        if not info:
            return
        for name in info[0]:
            target = resolve_name(name)
            if target and target not in needed_files:
                needed_files.add(target)
                queue.append(target)

    for r in roots:
        target = r.resolve()
        if target.is_file() and target not in needed_files:
            needed_files.add(target)
            queue.append(target)
    while queue:
        add_needed_of(queue.pop())

    removed_libs = []
    removed_lib_bytes = 0
    keep_subdirs = {"gstreamer-1.0", "gstreamer1.0", "gdk-pixbuf-2.0", "gio", "gtk-3.0", "x86_64-linux-gnu"}
    for p in list(lib.iterdir()):
        if p.name in keep_subdirs:
            continue
        if p.is_dir():
            continue
        if p.is_symlink():
            if p.resolve() not in needed_files:
                p.unlink()
            continue
        if p.is_file() and p.resolve() not in needed_files:
            removed_lib_bytes += p.stat().st_size
            p.unlink()
            removed_libs.append(p.name)

    # AppImage extraction may leave restrictive directory modes; appimagetool requires readable tree.
    for dp, dns, fns in os.walk(root):
        os.chmod(dp, 0o755)
        for fn in fns:
            fp = os.path.join(dp, fn)
            if os.path.islink(fp):
                continue
            st = os.stat(fp)
            mode = st.st_mode
            if mode & stat.S_IXUSR:
                os.chmod(fp, 0o755)
            else:
                os.chmod(fp, 0o644)

    return {
        "pluginsKept": len(kept_plugins),
        "pluginsRemoved": len(removed_plugins),
        "girepositoryRemoved": removed_gir,
        "nonRuntimeDocsBytesRemoved": removed_doc_bytes,
        "unusedLocalesRemoved": removed_locales,
        "duplicateLibraryFilesReplacedWithSymlinks": duplicates_replaced,
        "unneededLibrariesRemoved": len(removed_libs),
        "unneededLibraryBytesRemoved": removed_lib_bytes,
        "appdirUncompressedBytes": directory_bytes(root),
    }


def find_appimagetool(work: Path) -> Path:
    env_tool = os.environ.get("APPIMAGETOOL")
    if env_tool and Path(env_tool).is_file():
        return Path(env_tool)
    cache = Path.home() / ".cache/tauri/linuxdeploy-plugin-appimage-x86_64/linuxdeploy-plugin-appimage.AppImage"
    if cache.is_file():
        tools_dir = work / "appimagetool-extract"
        tools_dir.mkdir(parents=True, exist_ok=True)
        run([str(cache), "--appimage-extract"], cwd=tools_dir)
        cand = tools_dir / "squashfs-root/appimagetool-prefix/usr/bin/appimagetool"
        if cand.is_file():
            return cand
    raise RuntimeError(
        "appimagetool not found. Set APPIMAGETOOL=/path/to/appimagetool or build once with pnpm tauri build."
    )


def main():
    if len(sys.argv) != 3:
        print("usage: optimize-appimage.py SOURCE.AppImage OUTPUT.AppImage", file=sys.stderr)
        sys.exit(2)
    source = Path(sys.argv[1]).resolve()
    output = Path(sys.argv[2]).resolve()
    if not source.is_file():
        print(f"source AppImage not found: {source}", file=sys.stderr)
        sys.exit(1)
    before = source.stat().st_size
    work = Path(tempfile.mkdtemp(prefix="fb-appimage-opt-"))
    try:
        run([str(source), "--appimage-extract"], cwd=work)
        appdir = work / "squashfs-root"
        if not appdir.is_dir():
            raise RuntimeError("AppImage extraction did not produce squashfs-root")
        # Extract-and-run creates the staging root with private permissions.
        for directory, _, _ in os.walk(appdir):
            Path(directory).chmod(0o755)
        stats = prune_appdir(appdir)
        stats.update(canonicalize_desktop_entry(appdir))
        stats.update(fix_gstreamer_hook(appdir))
        appimagetool = find_appimagetool(work)
        tool_bin = appimagetool.parent
        env = dict(os.environ)
        env["PATH"] = f"{tool_bin}:{env.get('PATH', '')}"
        env["ARCH"] = "x86_64"
        tmp_out = work / "optimized.AppImage"
        run(
            [
                str(appimagetool),
                "-n",
                "--comp",
                "zstd",
                "--mksquashfs-opt",
                "-Xcompression-level",
                "--mksquashfs-opt",
                "22",
                str(appdir),
                str(tmp_out),
            ],
            env=env,
        )
        output.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(tmp_out, output)
        os.chmod(output, 0o755)
        after = output.stat().st_size
        stats["inputBytes"] = before
        stats["outputBytes"] = after
        stats["bytesSaved"] = before - after
        stats["percentReduction"] = round((before - after) * 100.0 / before, 2)
        # Validate that the optimized AppImage still executes its CLI version path.
        env_check = dict(os.environ, APPIMAGE_EXTRACT_AND_RUN="1")
        ver = run([str(output), "--version"], env=env_check).stdout.strip()
        stats["versionCheck"] = ver
        import json

        print(json.dumps(stats, indent=2))
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
