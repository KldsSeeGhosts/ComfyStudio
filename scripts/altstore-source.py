#!/usr/bin/env python3
"""Write an AltStore or SideStore source file for an unsigned iPhone build.

The source lists one IPA attached to a GitHub release. AltStore and SideStore sign the
IPA on the phone with the user's own Apple ID, so nothing here needs an Apple account.
"""

import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import plistlib
import re
import zipfile

BUNDLE_ID = "com.kidsseeghosts.comfy-studio"
SOURCE_NAME = "altstore-source.json"


def release_url(repo, tag, name):
    return f"https://github.com/{repo}/releases/download/{tag}/{name}"


def app_info(ipa):
    """AltStore rejects an IPA whose bundle disagrees with the source, so read it."""
    with zipfile.ZipFile(ipa) as archive:
        names = [
            name
            for name in archive.namelist()
            if re.fullmatch(r"Payload/[^/]+\.app/Info\.plist", name)
        ]
        if len(names) != 1:
            raise ValueError("Expected one app bundle in the IPA.")
        info = plistlib.loads(archive.read(names[0]))
    if info.get("CFBundleIdentifier") != BUNDLE_ID:
        raise ValueError(f"Expected bundle {BUNDLE_ID}.")
    return info["CFBundleShortVersionString"], info["CFBundleVersion"], info["MinimumOSVersion"]


def source(repo, tag, ipa, icon):
    version, build, min_os = app_info(ipa)
    digest = hashlib.sha256(ipa.read_bytes()).hexdigest()
    return {
        "name": "Comfy Studio",
        "identifier": f"{BUNDLE_ID}.source",
        # The newest release always carries the current source file.
        "sourceURL": f"https://github.com/{repo}/releases/latest/download/{SOURCE_NAME}",
        "apps": [
            {
                "name": "Comfy Studio",
                "bundleIdentifier": BUNDLE_ID,
                "developerName": "Comfy Studio",
                "subtitle": "Remote ComfyUI studio",
                "localizedDescription": "Run your ComfyUI workflows from your phone.",
                "iconURL": release_url(repo, tag, icon),
                "versions": [
                    {
                        "version": version,
                        "buildVersion": build,
                        "date": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
                        "downloadURL": release_url(repo, tag, ipa.name),
                        "size": ipa.stat().st_size,
                        "sha256": digest,
                        "minOSVersion": min_os,
                    }
                ],
                "appPermissions": {"entitlements": [], "privacy": {}},
            }
        ],
        "news": [],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("ipa", type=Path)
    parser.add_argument("--repo", required=True, help="Public owner/name that hosts the release")
    parser.add_argument("--tag", required=True)
    parser.add_argument("--icon", default="Comfy-Studio-icon.png", help="Icon asset name")
    args = parser.parse_args()
    name = r"[A-Za-z0-9][A-Za-z0-9._+-]{0,127}"
    if not re.fullmatch(r"[A-Za-z0-9-]{1,39}/[A-Za-z0-9_][A-Za-z0-9._-]{0,99}", args.repo):
        parser.error("invalid repository")
    if not (re.fullmatch(name, args.tag) and re.fullmatch(name, args.ipa.name)
            and re.fullmatch(name, args.icon)):
        parser.error("invalid tag or asset name")
    try:
        data = source(args.repo, args.tag, args.ipa, args.icon)
    except (OSError, KeyError, ValueError, zipfile.BadZipFile, plistlib.InvalidFileException) as error:
        parser.exit(1, f"Could not write the AltStore source. {error}\n")
    args.output.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
    build = data["apps"][0]["versions"][0]["buildVersion"]
    print(f"Wrote {args.output} for build {build}")


if __name__ == "__main__":
    main()
