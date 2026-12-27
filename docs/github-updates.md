# In-app updates from GitHub

Status: publishing on since build 42. Automatic checks and in-place installs added
2026-12-10 (see "Checking and installing").

## Summary

GitHub Actions runs Windows tests and builds the installer in parallel on pushes
to `main` and on pull requests. Both jobs must pass before publication.
When publishing is on, CI creates a numbered `build-N` release and marks it latest
with the Windows installer, its signed schema-1 manifest and `SHA256SUMS`. After each
push to `main`, run `scripts/publish-apple-release.sh` on the Mac Studio to add the
macOS DMG and signed manifest, unsigned iPhone IPA and AltStore source, and refresh
`SHA256SUMS`. The desktop app reads the newest release through the GitHub Releases API,
checks the Ed25519 signature on the manifest, downloads the installer, checks its size and
SHA-256, and installs it when the user clicks Restart to update. GitHub is the only
source the UI shows. A release folder feed remains for testing through the
`COMFY_STUDIO_UPDATE_FOLDER` environment variable, and a GitHub release downloaded into a
folder works with it unchanged.

## What existed

- `crates/comfy-studio-rune/src/updates.rs` read `update-macos-arm64.json` or
  `update-windows-x64.json` (schema 1) from a folder the user picked, copied the
  installer to a temporary folder, verified size and SHA-256, and refused builds that
  are not newer than the installed one.
- `build.rs` compiles `COMFY_STUDIO_BUILD_NUMBER` into the app. Unnumbered builds (0)
  never update.
- `scripts/publish-desktop-update.py` writes a manifest and the `build-N` installer name.
  Builds 2 to 5 were packaged and published by hand.
- `.github/workflows/rune-release.yml` built installers but published only on `v*` tags.

## Options

| | Release folder only | Rolling `main` prerelease | Numbered `build-N` releases (chosen) |
| --- | --- | --- | --- |
| How the app finds it | Folder the user picks | Fixed tag, assets replaced each build | `GET /repos/{repo}/releases/latest` |
| Asset availability | Publisher renames assets into place | Assets are replaced one by one | Windows assets appear with the release. Apple assets appear after the Mac publish |
| History and rollback | Manual | None. Old installers are gone | Each build stays downloadable |
| Needs GitHub | No | Yes | Yes |
| Prerelease handling | n/a | `releases/latest` skips prereleases, so the app would need the tag endpoint | Normal releases, `--latest` on each |

A rolling prerelease saves storage but makes every check race the upload. Numbered
releases cost about 50 MB per build and can be pruned by hand later.

The app uses the API's `releases/latest` answer, then downloads only assets whose
`browser_download_url` is exactly `https://github.com/{repo}/releases/download/build-N/{name}`.

## Checking and installing

- The app checks 8 seconds after launch, off the UI thread, then every 4 hours while it
  runs (`FIRST_CHECK_DELAY`, `CHECK_INTERVAL` in `updates.rs`). Check for updates in
  Settings runs one at once and pushes the next background check 4 hours out. Headless
  scenes never check.
- A newer build downloads and verifies in the background. The status then reads
  "Build N is ready", and a prompt at the top right offers Restart to update and Later.
  Later hides the prompt for that build; Settings keeps the Restart to update button.
  No checks run while an update waits.
- Offline, rate-limited and verification failures from checks show only in the Settings
  status line, never as toasts. A failed install shows one error toast and the current
  app keeps running.
- Settings shows the installed version and build, "Last checked" in local time (saved as
  `update_last_checked` in settings), the status, Check for updates and, when ready,
  Restart to update.
- Settings files from builds with the folder picker (`update_folder`, `update_source`)
  load with those keys dropped, so every install moves to GitHub.

macOS install, in `updates.rs`:

1. The running bundle is the `.app` around the executable. An app under
   `/AppTranslocation/` or in a folder the user cannot write is blocked before anything
   downloads, and the app explains once: move Comfy Studio to Applications and open it
   again.
2. Mount the verified DMG read-only (`hdiutil attach -readonly -nobrowse -noautoopen`)
   at a private mount point, `ditto` its one `.app` to `.Comfy Studio.app.incoming` next
   to the running bundle, and detach.
3. Check the copy: `CFBundleVersion` equals the release build, and
   `codesign --verify --deep --strict` passes. Remove `com.apple.quarantine`.
4. Swap the copy and the running bundle in one `renamex_np(RENAME_SWAP)` call, falling
   back to two renames that undo on failure. The old bundle becomes
   `.Comfy Studio.app.previous`.
5. Relaunch through Rune's `Tx::relaunch`, which runs `open -n` on the bundle path after
   this process exits. The new app removes `.previous` on its first check.

Any failure before the swap removes the staged copy and leaves the app untouched.

Windows install: the verified installer runs detached as
`setup.exe /S /RELAUNCH /D=<folder of the running exe>` and the app quits. The NSIS
script waits up to 30 seconds for `comfy-studio.exe` to unlock, installs per user, and
with `/RELAUNCH` starts the app again. The staged installer stays in the temp folder and
is removed a day later.

## Release layout

CI publishes:

- `Comfy-Studio-Windows-x64-build-N-setup.exe` and `update-windows-x64.json` (+ `.sig`)
- `SHA256SUMS`

The Mac publisher adds:

- `Comfy-Studio-macOS-arm64-build-N.dmg` and `update-macos-arm64.json` (+ `.sig`)
- `Comfy-Studio-iOS-build-N.ipa`, `Comfy-Studio-icon.png` and `altstore-source.json`

It also replaces `SHA256SUMS` with checksums for all other release assets. The macOS
update and the latest AltStore source become available once the Mac upload finishes.
The manifests are unchanged schema 1, written by the same publisher script, so
`gh release download build-N -D <folder>` produces a valid release folder.

## Build numbers

`COMFY_STUDIO_BUILD_NUMBER = github.run_number + BUILD_NUMBER_OFFSET` (offset defaults to
0). The workflow keeps its file name, `rune-release.yml`, because `run_number` counts per
workflow file. It was at 38 on 2026-12-10, so the next build is above the hand-made
build 5 with no offset. If the file is ever renamed, set `BUILD_NUMBER_OFFSET` to the last
published number. A new repository restarts `run_number` at 1, so moving the source to
one needs `BUILD_NUMBER_OFFSET` of 38 or more. Re-running a run reuses its number, and the publish job refuses a
number that is not above the latest `build-*` release. Pull request runs build
unnumbered apps.

The Apple publisher uses the CI release's build number and requires the release tag
to point to the checked-out commit.

## Integrity

1. TLS to `api.github.com`, `github.com` and GitHub's asset host.
2. Ed25519 signature over the exact manifest bytes. CI signs the Windows manifest
   using the `UPDATE_SIGNING_KEY` secret. The Mac publisher signs the macOS manifest
   using the local signing key. Both use `openssl pkeyutl -sign -rawin`, confirm the key
   matches `UPDATE_PUBLIC_KEY`, verify the signature and write it in base64 to
   `update-<platform>.json.sig`. The app verifies it with `ring` against the compiled-in
   public key.
3. The manifest's `build` must equal the tag number, its `platform` must match the
   computer, and the installer must be listed at the signed size.
4. The installer download stops at the signed size and must match the signed SHA-256
   before anything installs it. Manifests are capped at 4 KiB and signatures at 256 bytes.
5. Older and equal builds are refused, so an old signed release cannot downgrade anyone.

The signature means a leaked release token or an edited release cannot ship code. Anyone
who can change a workflow on `main` can read the signing secret, so protect `main`.
minisign was not needed: OpenSSL is on every runner and `ring` is already in the
dependency tree through rustls.

A build without `COMFY_STUDIO_UPDATE_PUBLIC_KEY` cannot use the GitHub source. Settings
says it cannot verify releases and offers no check.

Key rotation: installed apps trust only the key they were built with. A new key means
every computer installs one build by hand.

## Repository visibility

`KldsSeeGhosts/ComfyStudio` is public so the apps and AltStore can download release assets
without credentials. Both publishers use that repository for the standard release.
CI can still publish Windows to a separate public repository using `UPDATE_RELEASE_REPO`
and an `UPDATE_RELEASE_TOKEN` scoped to that repository with Contents read and write.
The Apple publisher uses the public source repository because its release tag must
resolve to the source commit.

## Running the builds

Ubuntu runners assign the build number and publish the release. Windows runners
run the tests and package the app. The optional `WINDOWS_RUNNER`
variable selects a self-hosted Windows runner for pushes and manual runs. Pull
requests always use hosted runners. Apple builds run locally because hosted macOS
jobs repeatedly stalled waiting for a runner.

On the Mac Studio, check out the exact commit pushed to `main` and run:

```sh
./scripts/publish-apple-release.sh --wait
```

Use an Apple silicon Mac with Rust, Xcode with the iOS SDK, Homebrew `openssl@3`,
Python 3 and an authenticated GitHub CLI with release upload access. The script reads
`UPDATE_PUBLIC_KEY` from the repository. Set `COMFY_STUDIO_UPDATE_PUBLIC_KEY` to use
the same value from the environment. The signing key defaults to
`~/.local/share/comfystudio/keys/update-signing.pem`. Set `COMFY_STUDIO_SIGNING_KEY` to
use a different key file.

By default the script finds the published build for HEAD. Use `--build N` to pick
the release explicitly, or `--wait` to poll while CI publishes it. Use `--skip-ios`
or `--skip-macos` to publish one platform. `--dry-run` runs the builds and verification,
then prints the proposed upload and checksum list. A rerun replaces the selected
Apple assets and updates the checksums.

## macOS Gatekeeper without notarization

The DMG is ad hoc signed, not notarized.

- First install from a browser: the download carries `com.apple.quarantine`, so macOS
  blocks the app. Open it once from System Settings, Privacy and Security, "Open
  anyway", or run `xattr -dr com.apple.quarantine "/Applications/Comfy Studio.app"`.
- In-app updates: the app writes the DMG itself, and processes that are not
  quarantine-aware do not add `com.apple.quarantine`. The installer also strips the
  attribute from the copied app, so the relaunch should open with no prompt. Confirm it
  on the first real update.
- Each ad hoc build has a new code hash, so macOS may ask again for permissions it ties
  to the signature, such as local network access.

Notarization needs a paid Apple Developer membership and would remove all of this.

## Windows SmartScreen

The installer is unsigned and installs per user without elevation.

- First install from a browser: Windows adds the Mark of the Web, so SmartScreen shows
  "Windows protected your PC". Choose More info, then Run anyway.
- In-app updates: the app writes the installer itself without a `Zone.Identifier`
  stream, so SmartScreen's download reputation check does not apply. Defender still
  scans it. Also unverified on hardware until the first real update.

Code signing (for example Azure Trusted Signing) would remove the first-install prompt.

## Rollback

The app never installs an older build, so rollback moves forward:

1. Stop the spread: `gh release edit build-N --prerelease` (or delete the release). The
   previous release becomes latest, and apps still on older builds stop seeing build N.
2. Revert on `main`. CI publishes the Windows build from the reverted code. Run the
   Mac publisher from that commit to attach its Apple builds.
3. A computer that must go back right away reinstalls an older DMG or installer by hand.
   The installers themselves do not check numbers.

## iPhone

Without the App Store, the options are:

- TestFlight: needs a paid Apple Developer Program membership and App Store Connect API
  credentials in Actions secrets. Internal testers get updates automatically, builds
  expire after 90 days, and it is the best experience. If your Apple team (set in the
  gitignored `ios/Config/Signing.local.xcconfig`) is a paid membership, TestFlight is the
  better route.
- SideStore or AltStore with a free Apple ID: the phone re-signs the IPA with the
  user's own Apple ID. Apps expire after 7 days and need a refresh, and a free ID allows
  three sideloaded apps. Both read a source JSON and offer updates from it. The IPA and
  source must be at public URLs, so this has the same visibility requirement as the
  desktop feed. Check that the current SideStore release supports iOS 26 before relying
  on it.
- Signulous and similar paid signing services register the device on their developer
  certificate and install over the air. They cost money, use their own app library rather
  than a source feed, and certificates can be revoked.
- AltStore PAL is EU only and needs a registered developer, so it does not apply.

Signulous signs the unsigned IPA from the GitHub release for installation. The Mac
publisher builds the IPA and uses `scripts/altstore-source.py` to write
`altstore-source.json` for SideStore and AltStore. The source takes the version, build,
and minimum iOS version from the IPA's Info.plist. Its URL is
`https://github.com/{repo}/releases/latest/download/altstore-source.json`.

## Network allowlist

`crates/comfy-core/src/client.rs` adds `GithubReleaseClient`, separate from the ComfyUI
client and the `endpoint` allowlist:

- `GET https://api.github.com/repos/{owner}/{name}/releases/latest`, no redirects,
  1 MiB cap, no credentials.
- `GET https://github.com/{owner}/{name}/releases/download/{tag}/{asset}`, only for the
  configured repository and only when the release lists that exact URL.
- Redirects from that download are followed (up to three) only to HTTPS on
  `release-assets.githubusercontent.com` or `objects.githubusercontent.com`, default
  port, no user info.

Tests: `github_update_feed_allowlist_is_exact` and the ignored live check
`github_release_download_follows_only_asset_redirects` (run with `--ignored`).

## Turning it on

1. Make the source repository public for desktop updates and the AltStore source.
2. Set up the Windows runner and the Mac publisher as described under "Running the
   builds".
3. Use the current signing key for an existing feed. To set up a new feed, create the
   key on the Mac Studio outside the repository:

   ```sh
   umask 077
   openssl="$(brew --prefix openssl@3)/bin/openssl"
   key="$HOME/.local/share/comfystudio/keys/update-signing.pem"
   mkdir -p "$(dirname "$key")"
   (set -C; "$openssl" genpkey -algorithm ed25519 > "$key")
   "$openssl" pkey -in "$key" -pubout -outform DER | tail -c 32 | "$openssl" base64 -A
   gh secret set UPDATE_SIGNING_KEY < "$key"
   gh variable set UPDATE_PUBLIC_KEY --body "<the base64 line printed above>"
   ```

   Keep the local key for the Apple publisher and keep an offline backup.
4. Releases: the publish job asks for `contents: write` itself, so the repository's
   read-only default workflow permission can stay as it is. No branch protection rule
   may block the workflow from creating `build-*` tags.
5. Run `gh variable set UPDATES_ENABLED --body true`. After the next push to `main`,
   run the Apple publisher from that commit to complete the release.
6. First install on each computer, once: download the DMG or setup exe from the
   `build-N` release in a browser and install it, accepting the Gatekeeper or SmartScreen
   prompt above. Builds 2 to 5 have no GitHub source, but their release folder source
   can take the CI build: `gh release download build-N -D <folder>` and check that
   folder. Builds 42 and 43 check GitHub but only open the installer: click Check for
   updates, then Open installer, and finish the DMG copy or Setup by hand once.
7. After that, updates arrive on their own.
