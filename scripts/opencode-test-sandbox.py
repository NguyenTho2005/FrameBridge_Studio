#!/usr/bin/python3
"""Linux live-test launcher. Expose only the test project, public runtime and CA roots."""
import os
import sys
from pathlib import Path

project = Path(__file__).resolve().parent / "profile/data/framebridge-rust-studio/projects/package-fixture"
if not project.is_dir() or project.resolve() != project or not project.is_relative_to("/tmp"):
    sys.exit("Refusing to launch outside a temporary project")
binary = (Path.home() / ".opencode/bin/opencode").resolve(strict=True)
args = [
    "/usr/bin/bwrap", "--die-with-parent", "--unshare-pid", "--unshare-ipc",
    "--unshare-uts", "--clearenv", "--ro-bind", "/usr", "/usr",
    "--symlink", "usr/bin", "/bin", "--symlink", "usr/lib", "/lib",
    "--symlink", "usr/lib64", "/lib64", "--proc", "/proc", "--dev", "/dev",
    "--tmpfs", "/tmp", "--dir", "/home/test", "--setenv", "HOME", "/home/test",
    "--setenv", "PATH", "/usr/bin:/bin", "--setenv", "LANG", "C.UTF-8",
    "--ro-bind", str(binary), "/agent", "--bind", str(project), str(project),
    "--chdir", str(project),
]
for path in ["/etc/resolv.conf", "/etc/hosts", "/etc/nsswitch.conf", "/etc/ssl/certs"]:
    args.extend(["--ro-bind", str(Path(path).resolve()), path])
if "OPENCODE_CONFIG_CONTENT" in os.environ:
    args.extend(["--setenv", "OPENCODE_CONFIG_CONTENT", os.environ["OPENCODE_CONFIG_CONTENT"]])
if sys.argv[1:] == ["--verify-isolation"]:
    # This local check uses synthetic data rather than any real credential.
    canary = project.parents[4] / "host-canary"
    visible = project / "project-canary"
    if not canary.is_file() or not visible.is_file() or "FRAMEBRIDGE_SANDBOX_CANARY" not in os.environ:
        sys.exit("The isolation check requires both canary files and the environment canary")
    check = (
        'test "$HOME" = /home/test && '
        'test -z "${FRAMEBRIDGE_SANDBOX_CANARY+x}" && '
        'test ! -e "$1" && '
        'test -r "$2"'
    )
    os.execv(args[0], [*args, "/bin/sh", "-ec", check, "isolation-check", str(canary), str(visible)])
os.execv(args[0], [*args, "/agent", *sys.argv[1:]])
