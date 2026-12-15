"""Build the unsigned M0 development FPK. Run from a workspace checkout."""
from pathlib import Path
import os
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
PKG = ROOT / "packaging/fnos"
TARGET = "x86_64-unknown-linux-musl"
DIST = ROOT / "dist"
if sys.platform != "linux":
    raise SystemExit("Package on Linux to preserve ELF and lifecycle script executable bits.")
fnpack = os.environ.get("FNPACK") or shutil.which("fnpack") or str(ROOT / ".tools/fnpack")
subprocess.run(["npm", "run", "build"], cwd=ROOT / "frontend", check=True)
subprocess.run(["cargo", "build", "--release", "--locked", "--target", TARGET], cwd=ROOT, check=True)
DIST.mkdir(exist_ok=True)
(PKG / "app/bin").mkdir(exist_ok=True)
for name in ("dst-panel", "dst-daemon"):
    shutil.copyfile(ROOT / "target" / TARGET / "release" / name, PKG / "app/bin" / name)
subprocess.run([sys.executable, str(ROOT / "scripts/jit_runtime.py")], check=True)
for folder in ("app/bin", "cmd"):
    for file in (PKG / folder).iterdir():
        if file.is_file():
            file.chmod(0o755)
subprocess.run([fnpack, "build", "--nosign", "-d", str(PKG)], cwd=DIST, check=True)
subprocess.run([sys.executable, str(ROOT / "scripts/verify.py"), str(DIST / "dstpanel.fpk")], check=True)
