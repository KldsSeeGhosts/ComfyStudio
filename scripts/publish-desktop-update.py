#!/usr/bin/env python3
"""Publish a manually built desktop installer to a trusted local release folder."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import tempfile


PACKAGES = {
    "macos-arm64": (
        "Comfy-Studio-macOS-arm64.dmg",
        "Comfy-Studio-macOS-arm64-build-{build}.dmg",
    ),
    "windows-x64": (
        "Comfy-Studio-Windows-x64-setup.exe",
        "Comfy-Studio-Windows-x64-build-{build}-setup.exe",
    ),
}


def publish(folder, platform, installer, version, build):
    source_name, asset_template = PACKAGES[platform]
    if installer.name != source_name or not installer.is_file():
        raise ValueError(f"Expected an existing {source_name} installer.")
    folder.mkdir(parents=True, exist_ok=True)
    manifest_name = f"update-{platform}.json"
    manifest_path = folder / manifest_name
    lock = folder / f".{manifest_name}.lock"
    lock.mkdir()
    try:
        if manifest_path.exists():
            previous = json.loads(manifest_path.read_text(encoding="utf-8"))
            previous_build = previous.get("build") if isinstance(previous, dict) else None
            if (
                type(previous_build) is not int
                or not 1 <= previous_build <= 0xFFFFFFFF
                or previous.get("schema") != 1
                or previous.get("platform") != platform
            ):
                raise ValueError(f"Existing {manifest_name} is invalid.")
            if build <= previous_build:
                raise ValueError(f"Build {build} must be newer than published build {previous_build}.")

        asset = asset_template.format(build=build)
        with tempfile.TemporaryDirectory(prefix=".desktop-update-", dir=folder) as temp:
            staged_asset = Path(temp) / asset
            digest = hashlib.sha256()
            size = 0
            with installer.open("rb") as source, staged_asset.open("wb") as copy:
                while chunk := source.read(1024 * 1024):
                    copy.write(chunk)
                    digest.update(chunk)
                    size += len(chunk)
                copy.flush()
                os.fsync(copy.fileno())
            if size == 0:
                raise ValueError("The installer is empty.")

            manifest = {
                "schema": 1,
                "platform": platform,
                "version": version,
                "build": build,
                "asset": asset,
                "size": size,
                "sha256": digest.hexdigest(),
            }
            staged_manifest = Path(temp) / manifest_name
            with staged_manifest.open("w", encoding="utf-8") as file:
                json.dump(manifest, file, indent=2)
                file.write("\n")
                file.flush()
                os.fsync(file.fileno())
            os.replace(staged_asset, folder / asset)
            os.replace(staged_manifest, manifest_path)
    finally:
        lock.rmdir()

    print(f"Published {version} (build {build}) for {platform} to {manifest_path}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("platform", choices=PACKAGES)
    parser.add_argument("installer", type=Path)
    parser.add_argument("--version", required=True, help="Display version compiled into the installer")
    args = parser.parse_args()
    if not re.fullmatch(r"[0-9][A-Za-z0-9.+-]{0,63}", args.version):
        parser.error("invalid display version")
    try:
        build = int(os.environ["COMFY_STUDIO_BUILD_NUMBER"])
        if not 1 <= build <= 0xFFFFFFFF:
            raise ValueError()
    except (KeyError, ValueError):
        parser.error("set COMFY_STUDIO_BUILD_NUMBER to the installer build number")
    try:
        publish(args.folder, args.platform, args.installer, args.version, build)
    except (OSError, ValueError) as error:
        parser.exit(1, f"Could not publish desktop update. {error}\n")


if __name__ == "__main__":
    main()
