# ComfyStudio

Comfy Studio is a native desktop client for a remote ComfyUI server. Models, Python,
custom nodes and GPU execution stay on your server.

## Blood desktop preview

Blood 0.0.22 powers the desktop interface, workflow engine, ComfyUI HTTP client,
job queue, tag search and file handling. The native renderer uses Metal or Direct3D.
Build on Apple silicon with macOS 15 or later, or Windows x64. The build script
requires Python 3, Blood and Clang. Set `BLOOD` and `BLOOD_CC` to their executable
paths if needed.

```sh
python3 desktop/build.py --test --demo
```

The Mac app is `desktop/out/Comfy Studio Blood.app`. On Windows keep
`desktop/out/comfy-studio.exe` with its font, license, illustration library,
`temporary-nodes.txt`, `Sounds` and `starters` directories.
The demo uses procedural prints and skips saved preferences. For a normal session,
open the app, enter a ComfyUI origin such as `http://your-host:8188` under
Settings and choose Connect. The HTTP client supports IPv4 and TLS 1.3.

- Settings has separate motion and sound controls. The build synthesizes seven
  short effects in Blood. Continuous generation plays a start cue and finite
  batches chime once when the last take arrives.
- Filter Workflows by Create, Edit, Upscale or Video. Starters with missing nodes
  or models appear last and show the first missing dependency. Select
  **Load server workflows and recipes** to request server files. Import accepts
  local ComfyUI JSON or a PNG with prompt metadata.
- Select the dice beside the fields to reroll between takes. Use Ctrl or Command
  with the up and down arrows to change tag weights. Settings accepts JSON libraries
  such as `{"pose":{"Reading":"sitting, holding a book"}}`.
- Tune opens on Essentials. Choose All inputs to see the complete workflow.
  Family matches use filenames. All LoRAs shows the full selection.
- Choose **Animate** on a still for an image-to-video starter, or use **Workflows**
  → **Video** for Wan 2.2 text to video. Image starters cover Wan 2.2, LTX 2.5
  and MiniMax H3. Motion includes camera prompts and duration presets aligned
  to each model's frame counts. Demo mode simulates camera motion.
- **MiniMax H3 Turbo loop** uses the same still at both ends. **MiniMax H3 Turbo
  video** leaves the last frame open. Both use the H3 FL2V 8-step Turbo LoRA at
  full strength, with audio and 24 fps. Choose 1024×576 or 768×1120 in Motion
  and 124, 148 or 196 frames (about 5, 6 or 8 seconds). For a fixed view, choose
  **Locked**. The original **MiniMax H3 Video** uses 20 steps and fits the source.
- Video requires workflow output settings. ComfyUI saves clips on the server.
  Studio retrieves MP4, MOV, WebM and MKV clips up to 256 MiB. Save clip exports
  the original file. Play in video player writes a temporary copy for the system
  player. Studio requests its removal on exit.
- History is scoped to the current connection. The client verifies its own job
  identifier and ticket before fetching results. Stop ends continuous generation
  and removes the current pending job. A running job can still finish.

## Rune desktop release

The released client uses Rust and Rune. The packaging and update commands below
apply to that client.

The app writes to the server only on an explicit Save, inside the `workflows/` and
`comfy-studio/` folders of the server's user data. It can start, stop and restart an
existing ComfyUI service over your own SSH connection, and delete media it generated
through the optional helper node.

## Optional art workflows

Install the [14 art workflows](server/workflow-pack/README.md) once on the ComfyUI
server. Desktop and iPhone read the same API files. The pack includes Anima,
Krea, Moss, Qwen lighting and expression edits, and transparent sprite cutouts.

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

## Desktop updates

On Apple silicon Macs and Windows x64, numbered builds update themselves from this
repository's signed `build-N` GitHub releases. The app checks a few seconds after launch
and every four hours, and downloads and verifies a newer build in the background. When
it is ready, a small prompt offers **Restart to update** or **Later**. On a Mac the app
replaces its own bundle and opens again; on Windows the installer runs silently and
starts the app when it is done. Settings, Desktop updates shows the installed build, the
last check, the status and **Check for updates**.

The Mac app must run from a folder it can write to, such as `/Applications`. Opened
straight from a downloaded DMG or from Downloads, macOS runs it from a read-only copy and
the app asks you to move it first.

CI numbers builds and publishes the Windows installer. After each push to `main`, run
`./scripts/publish-apple-release.sh --wait` on a Mac from the released commit to attach
the macOS DMG and unsigned iPhone IPA. `docs/github-updates.md` covers the feed,
signing and rollback. To test a build before it is published, put a release folder
(`gh release download build-N -D <folder>`, or
`scripts/publish-desktop-update.py`) in `COMFY_STUDIO_UPDATE_FOLDER` before launching the
app. That folder feed checks the manifest's size and SHA-256 but has no signature, so
use it only with folders you control.

## Watch a run

In Create or the viewer, press H or choose Focus to hide the controls. For window
full screen, press Control-Command-F on Mac or F11 on Windows and Linux. Generate
forever keeps the last finished image up until the next one loads. Arrow keys browse
older takes. Return to the newest take to resume following.

Click the picture in Create to show or hide the settings panel, or press `/` to edit
the prompt. Press H outside a text field to return to the previous layout. On iPhone,
tap the viewer image to hide or show controls.

## Choose a workflow

Click a picture in Workflows to open it in Create. Keep subject puts the current subject
after the new workflow's style tags. Turn it off to load the destination prompt instead.
The workflow supplies its own negative prompt, model, LoRAs and sampling settings.

Right-click a take in Gallery and choose Use as workflow cover to set its preview.
Without a custom cover, Studio prefers the server comparison picture, then the latest
favorite, then the latest still. Right-click a workflow to change the cover source.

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

Desktop and iPhone submit temporary images only, including Run as saved.
Both check the node list in `ios/Resources/temporary-nodes.txt`. Unknown nodes
and persistent outputs such as `SaveVideo` block the run. ComfyUI writes
previews to its temp directory and controls cleanup. Anyone with access to
the same server may still see its files and history. Use a separate ComfyUI
instance with separate storage if other software monitors that server.
The clients can retain prompts and project metadata. Explicit exports and
user-selected input uploads are separate from generation.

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
