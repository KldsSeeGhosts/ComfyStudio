# ComfyStudio

A native desktop client for a remote ComfyUI server. The app is Rust plus Rune
(`crates/`), GPU rendered with no webview. The server does the GPU work; this client
only talks to it.

The iPhone app in `ios/` is a separate SwiftUI app and shares no code with the desktop
client.

## Commands

Run from the repo root.

- `cargo check --workspace --all-targets` and `cargo test --workspace`
- `cargo run --bin comfy-studio` launches the app. Settings, Demo workspace gives
  simulated runs and preview frames with no server.
- `cargo build --release --locked --bin comfy-studio` writes `target/release/comfy-studio`.
- Headless scenes render deterministic PNGs:
  `cargo run --bin comfy-studio -- --scene studio-live --snap out.png --tree tree.json`.
  Scenes: `studio-live`, `studio-light`, `studio-sidebar`, `studio-empty`, `studio-tune`,
  `studio-chip`, `studio-settings`, `studio-fullscreen`, `studio-fullscreen-prompt`, `studio-fullscreen-tune`, `studio-vary`, `studio-animate`,
  `studio-compare`, `studio-tray`, `studio-detail`, `studio-actions-light`, `icon-sheet`,
  `studio-empty-light`, `server-light`,
  `studio-rail`, `studio-rail-light`, `node-graph`, `gallery`, `manager`, `server`,
  `studio-panel`, `studio-panel-light`, `studio-panel-details`, `studio-split`,
  `studio-split-open`, `studio-split-light`, `studio-viewer-panel`,
  `studio-viewer-loading`, `studio-offline`, `studio-stage-failed`, `studio-model-picker`,
  `studio-feed-panel`, `studio-inspect`, `studio-compact`, `studio-create-compare`,
  `studio-create-compare-light`, `studio-create-one`, `studio-create-compact`, `settings-updates`,
  `studio-update-ready`,
  `studio-switcher`, `studio-switcher-light`, `studio-switcher-more`, `studio-switcher-panel`,
  `studio-lora`, `studio-lora-light`, `studio-lora-off`,
  `studio-minimum`, `studio-minimum-light`, `studio-viewer-minimum` (the last three plus
  `studio-compact` and `studio-create-compact` are captured at `--size 920x640`).
- Windows installer: build the release exe, copy it to
  `dist-installers\Comfy-Studio-Windows-x64.exe`, then run
  `makensis packaging\windows\installer.nsi` for
  `dist-installers\Comfy-Studio-Windows-x64-setup.exe`.
  `scripts/install-windows.ps1` installs a local build for testing.
- macOS DMG, on a Mac: `./scripts/package-macos-dmg.sh dist-installers`.
- CI publishes the Windows installer to `build-N`. After each push to `main`, run
  `./scripts/publish-apple-release.sh --wait` on the Mac Studio from the released commit
  to attach the macOS DMG and unsigned iPhone IPA.

## Where things are

- `crates/comfy-core/src/client.rs`: the endpoint allowlist and the only network path,
  including the read-only GitHub release feed for desktop updates.
- `crates/comfy-studio-rune/src/updates.rs`: desktop updates from signed `build-N` GitHub
  releases: automatic checks, background download, Restart to update. A release folder
  feed exists only through `COMFY_STUDIO_UPDATE_FOLDER`. `docs/github-updates.md` covers
  the feed, signing and rollback. `.github/workflows/rune-release.yml` publishes Windows
  when `UPDATES_ENABLED` is true. `scripts/publish-apple-release.sh` adds the Apple assets.
- `crates/comfy-core/src/workflows.rs`: editor graph to run format conversion,
  `patch_editor_graph` write-back, controls, hashing, LoRA add and remove.
- `crates/comfy-core/src/capabilities.rs`: offline workflow action classification
  (Create, Vary, Edit, Upscale, Animate), model compatibility, source binding,
  clip metadata and take parameter diffs.
- `crates/comfy-core/src/prompt_head.rs`: a prompt's head (trigger and quality tags) and
  subject; switching workflows keeps the subject and takes the new workflow's head.
- `crates/comfy-core/src/sampling.rs`: sampling profiles for distilled model
  files (such as Anima Turbo), matched by model file name.
- `crates/comfy-core/src/`: also `tags.rs` (Danbooru CSV, ranking, insertion, prompt
  weight), `server_files.rs` (recipes, safe names, backup paths), `saved_state.rs`
  (canonical JSON), `demo.rs` and `types.rs`.
- `crates/comfy-studio-rune/src/`:
  - `main.rs`: app spec, key handling, root view, `--export-brand` and headless scenes.
  - `state.rs`: app state, server refresh, WebSocket events, queue, save and delete.
  - `actions.rs` (action arming, capability cache, source preparation), `projects.rs`
    (local project persistence and lineage), `media.rs` (disk clip cache and video
    players), `compare.rs` (compare tray and Side by side, Split, Toggle modal).
  - `settings.rs`, `theme.rs` (neutral studio palette and Inter type), `ui.rs` (the one
    component kit), `shortcuts.rs` (the one chord table).
  - `shell_ui.rs` (title strip, project switcher, icon rail, workflow switcher, activity
    chip), `stage.rs` (take tiles and the justified rows the Gallery uses),
    `studio_view.rs` (the Create page), `create_view.rs` (Create's side by side stage,
    take bar and strip of this prompt's takes), `composer.rs` (adaptive prompt bar, settings popover), `controls.rs` (Tune
    drawer) and `dialogs.rs` (palette, save, settings, confirmations).
  - `viewer.rs` (detail view), `library_views.rs`, `manager_views.rs`, `graph_view.rs`,
    `brand.rs`, `icons.rs` and `dither.rs` (the Bayer dot shader behind empty, loading and
    offline states).
- `design/studio-redesign.md` is the current design spec. The older files in `design/`
  are history.
- `server/comfy-studio-files/`: the optional helper node. It adds
  `GET /comfy-studio/status` and `POST /comfy-studio/delete`, the only way the app can
  delete files.
- `packaging/windows/installer.nsi`: the NSIS per-user installer.
  `crates/comfy-studio-rune/assets/icons/` holds the app icons.

## The server

- Your GPU host runs ComfyUI and is reached over a private network such as Tailscale,
  for example `http://<your-comfyui-host>:8188`. The app ships with no server address;
  enter yours once in Server settings.
- Host-specific values (address, SSH destination, install paths, launch flags) are in
  `AGENTS.local.md` at the repo root. It is gitignored; read it when present and never
  copy its values into tracked files.
- Never bypass SSH host key verification. If it fails, stop and ask. Check `/queue` is
  empty before restarting ComfyUI.
- Previews: every run sends `extra_data.preview_method` (Settings, Live previews), so
  they work without the launch flag. TAESD decoders are not installed, so Automatic
  gives basic color previews.

## Rules

- Network access stays inside the allowlist. Widen it only in
  `crates/comfy-core/src/client.rs` with tests, and update `ios/Sources/ComfyClient.swift`
  and `docs/ios-api-contract.md` in the same change when the iOS app may use the route.
  No credentials in URLs, settings or the repo.
- The app writes workflow and recipe JSON to the server only on an explicit Save, and
  only to `workflows/` and `comfy-studio/` JSON files. New files use `overwrite=false`
  and never replace an existing file. Replacing a ComfyUI workflow copies the old file to
  `comfy-studio/backups` first. There is no delete or move of workflows or recipes.
- Source image carry-forward uses ComfyUI annotated output/temp filenames in place for
  core `LoadImage` nodes with no write. When a workflow uses a non-core image loader or
  the server rejects an annotated reference, the app may upload the source take once via
  `POST /upload/image` with fixed `subfolder=comfy-studio` and name
  `cs-<sha256-12>.<ext>` (no `overwrite` field), caching the returned `input_ref`.
- Write back into an editor workflow only when `patch_editor_graph` reports `verified`.
  Never save a guessed mapping. Workflows with subgraphs, bypassed nodes or conversion
  issues are recipe-only.
- The one delete: media files this app generated (history `extra_data.studio_workflow`
  is set), type `output` or `temp`, through the helper node, after a confirmation. The
  UI offers Delete only when `GET /comfy-studio/status` says the helper is installed.
- Installing the helper changes the server and needs a restart, so confirm with the
  user first. Check `/queue` is empty, then copy `server/comfy-studio-files/` into
  `custom_nodes/comfy-studio-files/` of the ComfyUI install on your GPU host and restart
  ComfyUI detached.
- Theme: every color comes from `StudioTheme` and `Palette` in `theme.rs` so light and
  dark both work. Neutral grey canvas, single cobalt accent, Inter Variable only, no
  hard frames or offset shadows; floating surfaces use `t.floating`.
- UI copy and docs use sentence case, plain language and no em dashes.
- Keep the test keys used by `main.rs` and the headless scene names working.
- Git: commit and push only when asked. Work on a branch unless told to go straight to
  `main`.

## State and ideas

Done: native Rune desktop client on `main`; Pixel Voyage design with an image feed, a
floating prompt pill with one settings popover, a detail view, an icon rail and a
slide-over Tune drawer; one
component kit and one shortcut table; server profile switching with connection
generations that drop stale replies; verified editor write-back with backups; recipes;
LoRA cards; gallery compare; local launcher logs; NSIS and DMG packaging.

Possible next: code signing and notarization, TAESD decoders on the server for sharper
previews, rename and delete for recipes, a graph editor, mobile packaging.
