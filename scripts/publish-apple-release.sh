#!/usr/bin/env bash
set -euo pipefail

usage() {
    cat <<'EOF'
Usage: scripts/publish-apple-release.sh [--build N] [--wait] [--dry-run]
                                       [--skip-ios | --skip-macos]

Build and attach Apple artifacts to the published build-N release for HEAD.
Without --build, find the latest numbered release for HEAD.
--wait polls until CI publishes the release.
--dry-run builds and verifies the assets and prints the upload list and checksums.
EOF
}

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

build=""
wait_for_release=false
dry_run=false
skip_ios=false
skip_macos=false
while (( $# )); do
    case "$1" in
        --build)
            if ! [[ ${2:-} =~ ^[1-9][0-9]{0,9}$ ]] || (( $2 > 4294967295 )); then
                fail "--build requires a positive build number up to 4294967295."
            fi
            build="$2"
            shift
            ;;
        --wait) wait_for_release=true ;;
        --dry-run) dry_run=true ;;
        --skip-ios) skip_ios=true ;;
        --skip-macos) skip_macos=true ;;
        -h|--help) usage; exit 0 ;;
        *) fail "Unknown argument $1. See --help." ;;
    esac
    shift
done

[[ "$skip_ios" == false || "$skip_macos" == false ]] || fail "Select at least one Apple platform."
[[ "$(uname -s)" == Darwin ]] || fail "Run this script on a Mac."
export PATH="$HOME/.cargo/bin:$PATH"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"
repo="KldsSeeGhosts/ComfyStudio"
head_commit="$(git rev-parse HEAD)"

# GitHub Actions records the source commit as the target of each numbered release.
filter='.[] | select((.draft or .prerelease) | not) | select(.tag_name | test("^build-[1-9][0-9]*$"))'
if [[ -n "$build" ]]; then
    filter="$filter | select(.tag_name == \"build-$build\")"
    requested="build-$build"
else
    filter="$filter | select(.target_commitish == \"$head_commit\")"
    requested="a numbered release for HEAD ($head_commit)"
fi

while :; do
    release_builds="$(gh api --paginate "repos/$repo/releases?per_page=100" \
        --jq "$filter | .tag_name | sub(\"^build-\"; \"\")")"
    build="$(printf '%s\n' "$release_builds" | sort -nr | sed -n '1p')"
    [[ -z "$build" ]] || break
    [[ "$wait_for_release" == true ]] ||
        fail "CI has not published $requested. Run again after it publishes, or use --wait."
    printf 'Waiting for CI to publish %s.\n' "$requested"
    sleep 15
done

tag="build-$build"
release_commit="$(gh api "repos/$repo/commits/$tag" --jq .sha)"
[[ "$head_commit" == "$release_commit" ]] ||
    fail "$tag targets $release_commit, but HEAD is $head_commit. Check out the release commit."
printf 'Building Apple artifacts for %s at %s.\n' "$tag" "$head_commit"

mkdir -p dist-installers
work="$(mktemp -d "$root/dist-installers/apple-release.XXXXXX")"
feed="$work/feed"
existing="$work/existing"
mount="$work/dmg-mount"
mounted=false
cleanup() {
    if [[ "$mounted" == true ]]; then
        hdiutil detach "$mount" || return 1
    fi
    rm -rf "$work"
}
trap cleanup EXIT
mkdir "$feed" "$existing"

export COMFY_STUDIO_UPDATE_REPO="$repo"
export COMFY_STUDIO_BUILD_NUMBER="$build"

if [[ "$skip_macos" == false ]]; then
    public_key="${COMFY_STUDIO_UPDATE_PUBLIC_KEY:-}"
    if [[ -z "$public_key" ]]; then
        public_key="$(gh variable get UPDATE_PUBLIC_KEY --repo "$repo")"
    fi
    [[ -n "$public_key" ]] || fail "Set UPDATE_PUBLIC_KEY or COMFY_STUDIO_UPDATE_PUBLIC_KEY."
    export COMFY_STUDIO_UPDATE_PUBLIC_KEY="$public_key"

    openssl="$(brew --prefix openssl@3)/bin/openssl"
    [[ -x "$openssl" ]] || fail "Install Homebrew openssl@3 to sign the macOS update manifest."
    key="${COMFY_STUDIO_SIGNING_KEY:-$HOME/.local/share/comfystudio/keys/update-signing.pem}"
    [[ -r "$key" ]] || fail "The signing key is unreadable at $key."
    public_pem="$work/update-signing.pub"
    "$openssl" pkey -in "$key" -pubout -out "$public_pem"
    derived="$("$openssl" pkey -pubin -in "$public_pem" -outform DER | tail -c 32 | "$openssl" base64 -A)"
    [[ "$derived" == "$public_key" ]] || fail "The signing key does not match the configured update public key."

    scripts/package-macos-dmg.sh "$work"
    dmg="$work/Comfy-Studio-macOS-arm64.dmg"
    hdiutil verify "$dmg"
    mkdir "$mount"
    hdiutil attach -readonly -nobrowse -noautoopen -mountpoint "$mount" "$dmg"
    mounted=true
    bundle_build="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' \
        "$mount/Comfy Studio.app/Contents/Info.plist")"
    hdiutil detach "$mount"
    mounted=false
    [[ "$bundle_build" == "$build" ]] ||
        fail "The DMG app has CFBundleVersion $bundle_build. Expected $build."
    printf 'Verified the DMG and CFBundleVersion %s.\n' "$bundle_build"

    version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | sed -n '1p')"
    python3 scripts/publish-desktop-update.py "$feed" macos-arm64 "$dmg" --version "$version"

    for manifest in "$feed"/update-*.json; do
        raw="$work/$(basename "$manifest").raw"
        "$openssl" pkeyutl -sign -inkey "$key" -rawin -in "$manifest" -out "$raw"
        "$openssl" pkeyutl -verify -pubin -inkey "$public_pem" \
            -rawin -in "$manifest" -sigfile "$raw"
        { "$openssl" base64 -A -in "$raw"; echo; } > "$manifest.sig"
        printf 'Signed and verified %s.\n' "$(basename "$manifest")"
    done
fi

if [[ "$skip_ios" == false ]]; then
    derived="$work/ios"
    xcodebuild -project ios/comfy-studio-ios.xcodeproj -scheme comfy-studio \
        -configuration Release -sdk iphoneos -destination 'generic/platform=iOS' \
        -derivedDataPath "$derived" ARCHS=arm64 CURRENT_PROJECT_VERSION="$build" \
        CODE_SIGNING_ALLOWED=NO build
    stage="$work/ipa"
    mkdir -p "$stage/Payload"
    cp -R "$derived/Build/Products/Release-iphoneos/Comfy Studio.app" "$stage/Payload/"
    ipa="$feed/Comfy-Studio-iOS-build-$build.ipa"
    (cd "$stage" && zip -qry "$ipa" Payload)
    unzip -tq "$ipa"
    cp crates/comfy-studio-rune/assets/icons/icon.png "$feed/Comfy-Studio-icon.png"
    python3 scripts/altstore-source.py "$feed/altstore-source.json" "$ipa" \
        --repo "$repo" --tag "$tag"
fi

gh release download "$tag" --repo "$repo" --dir "$existing" --pattern '*'
cp "$feed"/* "$existing/"
rm -f "$existing/SHA256SUMS"
(
    cd "$existing"
    shopt -s dotglob
    shasum -a 256 -- *
) > "$feed/SHA256SUMS"

if [[ "$dry_run" == true ]]; then
    printf 'Would upload to %s/%s:\n' "$repo" "$tag"
    (cd "$feed" && printf '  %s\n' *)
    printf '\nSHA256SUMS\n'
    cat "$feed/SHA256SUMS"
else
    gh release upload "$tag" "$feed"/* --clobber --repo "$repo"
fi
