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

## Desktop updates from a folder

On Apple silicon Macs and Windows x64, open Settings, then Desktop updates. Choose
a trusted local folder or a share already mounted by the OS. The app remembers the
folder. Checks run only when you click **Check for updates**. When the folder offers
a newer build, click **Open installer**. The app copies the installer to a local
temporary folder, verifies its size and SHA-256, and opens the DMG or Setup. Quit
Comfy Studio before you finish installing. Use the usual Finder copy location or
the Windows Setup directory page, which remembers your previous install path.

Give each desktop release a positive, increasing `COMFY_STUDIO_BUILD_NUMBER` before
building. Use the same number when publishing those installers. The app compares
this number even when the display version stays the same. Use one increasing sequence
across any release channels that users may switch between. For existing installations
or unnumbered builds, install the first numbered package manually once before using
Desktop updates. For example, install build 1 manually and publish build 2 as the
first update.

Build and publish on macOS with Python 3.8 or later:

```bash
export COMFY_STUDIO_BUILD_NUMBER=2
./scripts/package-macos-dmg.sh dist-installers
python3 scripts/publish-desktop-update.py /Volumes/Releases macos-arm64 \
  dist-installers/Comfy-Studio-macOS-arm64.dmg --version 0.2.0
```

On Windows, set the number before running the Windows installer build above, then publish:

```powershell
$env:COMFY_STUDIO_BUILD_NUMBER = '2'
# Run the Windows installer build above before publishing.
py -3 scripts/publish-desktop-update.py 'R:\Comfy Studio' windows-x64 `
  dist-installers\Comfy-Studio-Windows-x64-setup.exe --version 0.2.0
```

Pass the display version from the workspace `Cargo.toml`. The publisher copies the
installer into the folder under a build-specific name and replaces its platform's
manifest after the copy is complete. Both platforms can use the same folder. Keep
write access limited to people you trust to publish installers. SHA-256 verifies
the copy against the manifest in that folder and provides no publisher signature.

## Design

`design/pixel-voyage-studio.md` is the current spec: a night harbour drawn in flat pixel
art, a full stage, a floating prompt composer, inline setting chips and a slide-over
Tune drawer. The app uses one Rune component kit with matching light and dark themes.

## Connect

First run opens Server with a blank address. Enter your ComfyUI URL and choose Connect.
No server is contacted before that. Credentials in URLs are rejected. Tailscale must be
connected separately.

For Linux service controls, enter the SSH destination and systemd user service name,
for example `myserver` and `comfyui.service`. The client uses your existing SSH
configuration, keys and trusted host key. For native Windows, use `windows-comfyui`
after installing the [Windows lifecycle controller](docs/windows-comfyui-lifecycle.md).
On Windows, `local` with a full path to a `.bat` or `.cmd` also supports a local launcher.
On iPhone, **Windows host control** uses a separately enrolled HTTPS broker. See the
[controller setup and iPhone enrollment](docs/windows-comfyui-lifecycle.md).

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

## License

MIT. See [LICENSE](LICENSE).
