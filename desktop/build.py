"""Build the native Blood desktop app with the Blood toolchain."""
import argparse
import os
from pathlib import Path
import platform
import plistlib
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
ASSETS = ROOT / "crates" / "comfy-studio-rune" / "assets"
MAC = sys.platform == "darwin"
OUT = HERE / "out"
APP = OUT / "Comfy Studio Blood.app"


def run(*args):
    subprocess.run(args, cwd=HERE, check=True)


def build(check):
    if not ((MAC and platform.machine() == "arm64") or sys.platform == "win32"):
        raise SystemExit("Build on an Apple silicon Mac or Windows x64.")
    blood = os.getenv("BLOOD") or shutil.which("blood")
    if not blood:
        raise SystemExit("Install Blood 0.0.22 or set BLOOD to its executable.")
    if not subprocess.check_output([blood, "--version"], text=True).startswith("blood 0.0.22 "):
        raise SystemExit("This desktop build requires Blood 0.0.22.")
    if MAC:
        os.environ.setdefault("MACOSX_DEPLOYMENT_TARGET", "15.0")
        os.environ.setdefault("BLOOD_CC", subprocess.check_output(["xcrun", "-f", "clang"], text=True).strip())
    elif os.getenv("BLOOD_CC"):
        os.environ["PATH"] = str(Path(os.environ["BLOOD_CC"]).parent) + os.pathsep + os.environ["PATH"]
    resource = APP / "Contents/Resources" if MAC else OUT
    binary = APP / "Contents/MacOS/comfy-studio" if MAC else OUT / "comfy-studio.exe"
    resource.mkdir(parents=True, exist_ok=True)
    binary.parent.mkdir(parents=True, exist_ok=True)
    run(blood, "pkg", "fetch", "--no-color")
    run(blood, "check", "studio", "--no-color")
    if check:
        run(blood, "test", "studio", "--all-reaching", "--no-color")
    run(blood, "build", "studio.main", "-o", binary, "--no-color")
    sounds = resource / "Sounds"
    sounds.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        synth = Path(tmp) / ("effects" if MAC else "effects.exe")
        run(blood, "build", "studio.effects.main", "-o", synth, "--no-color")
        run(synth, sounds)
    for file in ["illustration.json", "fonts/Newsreader-Variable.ttf", "fonts/OFL-Newsreader.txt"]:
        shutil.copy(ASSETS / file, resource)
    shutil.copy(ROOT / "ios/Resources/temporary-nodes.txt", resource)
    shutil.copytree(ROOT / "crates/comfy-core/starters", resource / "starters", dirs_exist_ok=True)
    if MAC:
        shutil.copy(ASSETS / "icons/icon.icns", resource)
        info = dict(CFBundleExecutable=binary.name, CFBundleName="Comfy Studio Blood",
                    CFBundleIdentifier="com.kidsseeghosts.comfy-studio.blood",
                    CFBundleIconFile="icon.icns", CFBundlePackageType="APPL",
                    CFBundleVersion="0.2.0", CFBundleShortVersionString="0.2.0",
                    LSMinimumSystemVersion="15.0", NSHighResolutionCapable=True,
                    ATSApplicationFontsPath=".")
        with (APP / "Contents/Info.plist").open("wb") as out:
            plistlib.dump(info, out)
        run("codesign", "--force", "--sign", "-", APP)
        run("codesign", "--verify", "--strict", APP)
    print(f"Built {binary}")
    return binary


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--test", action="store_true")
    parser.add_argument("--demo", action="store_true")
    options = parser.parse_args()
    executable = build(options.test)
    if options.demo:
        run(executable, "--demo")
