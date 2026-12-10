# In-app updates from GitHub

Status: publishing on since build 42. Automatic checks and in-place installs added
2026-12-10 (see "Checking and installing").

## Summary

Every push to `main` builds the macOS DMG, the Windows installer and the unsigned iPhone
IPA in GitHub Actions. When publishing is on, the workflow creates a numbered release
`build-N` holding the installers, signed schema-1 manifests, an AltStore source file and
`SHA256SUMS`. The desktop app reads the newest release through the GitHub Releases API,
checks the Ed25519 signature on the manifest, downloads the installer, checks its size and
SHA-256, and installs it when the user clicks Restart to update. GitHub is the only
source the UI shows. A release folder feed remains for testing through the
`COMFY_STUDIO_UPDATE_FOLDER` environment variable, and a CI release downloaded into a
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
| Atomic publish | Yes (publisher renames into place) | No. Assets are deleted and re-uploaded one by one, so a check can see a new manifest with an old installer | Yes. A release appears with all its assets |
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

Each `build-N` release has:

- `Comfy-Studio-macOS-arm64-build-N.dmg` and `update-macos-arm64.json` (+ `.sig`)
- `Comfy-Studio-Windows-x64-build-N-setup.exe` and `update-windows-x64.json` (+ `.sig`)
- `Comfy-Studio-iOS-build-N.ipa`, `Comfy-Studio-icon.png` and `altstore-source.json`,
  when the iPhone build succeeded
- `SHA256SUMS`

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

Manual builds after this point must use a number above the latest CI build, or installed
apps will treat them as older.

## Integrity

1. TLS to `api.github.com`, `github.com` and GitHub's asset host.
2. Ed25519 signature over the exact manifest bytes. The workflow signs with
   `openssl pkeyutl -sign -rawin` using the `UPDATE_SIGNING_KEY` secret and writes the
   base64 signature to `update-<platform>.json.sig`. The app verifies it with `ring`
   against `UPDATE_PUBLIC_KEY`, which is compiled in. The workflow checks that the secret
   and the variable form a pair before it signs.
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

`gh repo view` reports `KldsSeeGhosts/ComfyStudio` as private. Unauthenticated API and
download requests to a private repository return 404, and the app sends no token. Two
ways to keep tokens out of the app:

1. Make `KldsSeeGhosts/ComfyStudio` public. Releases need no extra token and hosted
   runners for public repositories cost nothing. This is the chosen route;
   [public-release-audit.md](public-release-audit.md) records the review and the
   remaining manual steps.
2. Keep the source private and publish to a separate public repository that holds only
   releases, for example `KldsSeeGhosts/ComfyStudio-releases`. The workflow uses a
   fine-grained personal access token limited to that one repository with Contents read
   and write, stored as the `UPDATE_RELEASE_TOKEN` Actions secret. The app is built with
   `COMFY_STUDIO_UPDATE_REPO` set to the public repository.

Putting a read token in the app, its settings or the Keychain is ruled out: anyone with
the binary could read it.

## Running the builds

- Runs 36 (2026-11-25) and 37 (2026-11-29) never started. GitHub reported failed
  payments or a spending limit.
- Run 38 started 2026-12-10 at 10:25 AM EST. Windows and Linux passed, and at 10:40 AM
  the macOS job was cancelled because no hosted macOS arm64 runner picked it up
  ("capacity constraints").
- On a private repository, macOS minutes are billed at a multiple of Linux minutes, and
  each publishing run uses two macOS jobs (desktop and iPhone) and one Windows job. On a
  public repository, standard GitHub-hosted runners, including `macos-latest` (arm64)
  and `windows-latest`, are free.

The jobs run on hosted `macos-latest` and `windows-latest` by default. The optional
`MACOS_RUNNER` and `WINDOWS_RUNNER` repository variables replace them with
self-hosted runner labels for pushes to `main` and manual runs only. Pull requests
always use hosted runners, because on a public repository anyone can open a pull request
and its code would otherwise run on your machine. Avoid a self-hosted runner on a
machine that runs other production services, and on the GPU host, where a build
competes with generation. A spare Mac is the better self-hosted choice.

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
2. Revert on `main`. The next run publishes build N+1 with the old code.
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

Decision: the iPhone build installs through Signulous, which signs the unsigned IPA
from the release assets. The AltStore source stays because it costs nothing: one script
and one workflow step with no secrets, so SideStore remains an option. What is
implemented needs no account: the workflow builds the
unsigned IPA and `scripts/altstore-source.py` writes `altstore-source.json`, reading the
version, build and minimum iOS from the IPA's own Info.plist because AltStore rejects a
mismatch. The source URL is
`https://github.com/{repo}/releases/latest/download/altstore-source.json`. The iPhone app
makes no new network requests, so `ios/Sources/ComfyClient.swift` and
`docs/ios-api-contract.md` are unchanged.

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

1. Choose where releases live: make the repository public, or create a public releases
   repository with one commit (a README is enough), set the `UPDATE_RELEASE_REPO`
   variable to it, and store a fine-grained token for only that repository (Contents
   read and write) as the `UPDATE_RELEASE_TOKEN` secret.
2. Make sure Actions can run macOS jobs: billing in good standing, or a self-hosted
   runner with its label in `MACOS_RUNNER` (and `WINDOWS_RUNNER` if wanted).
3. Create the signing key on a trusted computer, outside the repository:

   ```sh
   openssl genpkey -algorithm ed25519 -out update-signing.pem
   openssl pkey -in update-signing.pem -pubout -outform DER | tail -c 32 | base64
   gh secret set UPDATE_SIGNING_KEY < update-signing.pem
   gh variable set UPDATE_PUBLIC_KEY --body "<the base64 line printed above>"
   ```

   Keep an offline backup of `update-signing.pem` (a password manager works), then delete
   the file.
4. Releases: the publish job asks for `contents: write` itself, so the repository's
   read-only default workflow permission can stay as it is. No branch protection rule
   may block the workflow from creating `build-*` tags.
5. `gh variable set UPDATES_ENABLED --body true`, then merge this branch to `main`.
6. First install on each computer, once: download the DMG or setup exe from the
   `build-N` release in a browser and install it, accepting the Gatekeeper or SmartScreen
   prompt above. Builds 2 to 5 have no GitHub source, but their release folder source
   can take the CI build: `gh release download build-N -D <folder>` and check that
   folder. Builds 42 and 43 check GitHub but only open the installer: click Check for
   updates, then Open installer, and finish the DMG copy or Setup by hand once.
7. After that, updates arrive on their own.
