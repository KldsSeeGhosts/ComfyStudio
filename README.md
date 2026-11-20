# ComfyStudio

A native desktop client for a remote ComfyUI server. Rust and Rune, GPU rendered, with
no webview. Models, Python, custom nodes and GPU execution stay on your existing server.

The app writes to the server only on an explicit Save, inside the `workflows/` and
`comfy-studio/` folders of the server's user data. It can start, stop and restart an
existing ComfyUI service over your own SSH connection, and delete media it generated
through the optional helper node.

## Build and run

Requires a Rust toolchain with the 2024 edition.

```bash
cargo run --bin comfy-studio
```

Settings, Demo workspace runs the app with simulated previews and no server.

Release build:

```bash
cargo build --release --locked --bin comfy-studio
```

Output: `target/release/comfy-studio` (`comfy-studio.exe` on Windows).

## Windows installer

```powershell
cargo build --release --locked --bin comfy-studio
New-Item -ItemType Directory -Force -Path dist-installers | Out-Null
Copy-Item target\release\comfy-studio.exe dist-installers\Comfy-Studio-Windows-x64.exe
makensis packaging\windows\installer.nsi
```

That writes `dist-installers\Comfy-Studio-Windows-x64-setup.exe`, a per-user installer
with an uninstaller and a Start Menu shortcut. The setup exe and the portable exe are
unsigned, so SmartScreen warns on first launch. `scripts/install-windows.ps1` installs a
local build without NSIS.

## macOS

On a Mac, `./scripts/package-macos-dmg.sh dist-installers` builds an ad-hoc signed
`Comfy Studio.app` and `Comfy-Studio-macOS-arm64.dmg`. Developer ID signing and
notarization are not configured.

## Design

`design/pixel-voyage-studio.md` is the current spec: a night harbour drawn in flat pixel
art, a full stage, a floating prompt composer, inline setting chips and a slide-over
Tune drawer. The app uses one Rune component kit with matching light and dark themes.

## Connect

First run opens Server with a blank address. Enter your ComfyUI URL and choose Connect.
No server is contacted before that. Credentials in URLs are rejected. Tailscale must be
connected separately.

Service controls need an SSH destination and the systemd user service name, for example
`myserver` and `comfyui.service`. The client uses your existing SSH configuration and
keys, requires a previously trusted host key, and never stores a password. On Windows,
the host `local` with a full path to a `.bat` or `.cmd` launcher controls a ComfyUI on
the same PC.

## Saving and deleting

Save offers three modes:

- Update a workflow loaded from the server. Values are written back into its editor
  file, the current file is copied to `comfy-studio/backups` first, and the save is
  offered only when the patched file converts back to the same prompt. Workflows with
  subgraphs, bypassed nodes or conversion notes are recipe-only.
- Save as a new ComfyUI workflow in `workflows/<name>.json`.
- Save as a recipe in `comfy-studio/recipes/<name>.json` with pinned controls and LoRA
  state.

New files never replace existing ones. There is no delete or move of workflow or recipe
files.

Generated media can be deleted through the optional helper in `server/comfy-studio-files`.
It only deletes an output or temporary file recorded for a Studio run, refuses symlinks
and fails closed. Installing it changes the server and needs a restart.

## Verification

```bash
cargo test --workspace
```

Headless scenes render real frames for visual checks:

```bash
cargo run --bin comfy-studio -- --scene studio-live --snap studio-live.png
```

Scenes: `studio-live`, `studio-light`, `studio-sidebar`, `studio-empty`, `studio-tune`,
`studio-chip`, `studio-settings`, `studio-fullscreen`, `node-graph`, `gallery`, `manager`, `server`.

## Structure

- `crates/comfy-core`: protocol allowlist, workflow conversion and write-back, tags,
  recipes and saved state.
- `crates/comfy-studio-rune`: the Rune desktop app.
- `ios/`: a separate SwiftUI iPhone client.
- `server/comfy-studio-files`: the optional delete helper.
- `packaging/windows` and `scripts`: installers.

[SECURITY.md](SECURITY.md) describes the trust model.
