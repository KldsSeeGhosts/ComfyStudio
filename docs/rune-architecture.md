# Comfy Studio on Rune

How the desktop app is put together. Rune draws the whole window on the GPU; there is no
webview and no JavaScript.

## Stack

| Layer | Implementation |
|---|---|
| Window and rendering | `rune` (wgpu, Parley text, stepped motion) and `rune-kit` widgets |
| Component kit | `crates/comfy-studio-rune/src/ui.rs` plus `theme.rs` colors and type |
| Workflow and tag engine | `crates/comfy-core` |
| Network boundary | `crates/comfy-core/src/client.rs` allowlist, WebSocket, preview decoder and SSH service control |
| UI checks | Rune `Runtime` tests and deterministic headless frames (`--scene ... --snap ... --tree ...`) |

## Workspace

- `Cargo.toml`: workspace with `crates/comfy-core` and `crates/comfy-studio-rune`.
  The desktop crate pins `rune` and `rune-kit` to one commit of `anomalyco/rune`.
  The workspace patches `wgpu-hal`, `naga`, `winit`, `sctk-adwaita` and `parley_engine`
  at that same commit. Rune loads its AccessKit and tiny-skia-path forks directly.
- `crates/comfy-core`:
  - `client.rs`: endpoint allowlist (`/system_stats`, `/object_info`, `/history`,
    `/queue`, `/models`, `/view`, `/userdata` limited to `workflows/` and
    `comfy-studio/`, `/comfy-studio/{status,delete}`, the Danbooru tag CSV), size caps,
    binary preview decoding, and `systemctl --user` control over SSH with
    `BatchMode=yes`.
  - `workflows.rs`: prompt validation, editor graph conversion, `controls_for`,
    `bypass_nodes`, `apply_output_mode`, `add_lora`, `remove_lora`, `graph_layout` and
    `patch_editor_graph` write-back with verification.
  - `tags.rs`: Danbooru CSV parsing, ranking, caret token detection, tag insertion and
    prompt weight adjustment.
  - `server_files.rs` and `saved_state.rs`: recipes, safe names, backup paths and
    canonical JSON hashing.
  - `demo.rs`: simulated stats, definitions, tags and procedural artwork for offline and
    headless use.
- `crates/comfy-studio-rune` (`comfy-studio` binary):
  - `main.rs`: app spec, titlebar, key handling, root view, toasts and headless scenes.
  - `state.rs`: app state, worker messages, connection generations, queue, save modes
    and delete.
  - `theme.rs`, `ui.rs`, `shortcuts.rs`: palette, component kit, one shortcut table.
  - `shell_ui.rs`: topbar, sidebar, activity capsule and queue popover.
  - `stage.rs`: image well, live preview, results rail and result actions.
  - `composer.rs`: prompt fields, setting chips and their popovers.
  - `controls.rs`: the Tune drawer.
  - `dialogs.rs`: command palette, save, settings, shortcut sheet and confirmations.
  - `viewer.rs`: full screen viewer.
  - `library_views.rs`, `manager_views.rs`, `graph_view.rs`: gallery, workflows,
    server, manager and node graph pages.
  - `scenes.rs`, `brand.rs`, `icons.rs`, `pixel_icons.rs`: starfield, harbour art,
    wordmark and icons.

## State and safety

- Every server-scoped worker reply carries a `connection_gen` stamp. Replacing the
  connection drops replies from the previous server, and profile switches clear server
  results, workflows, queue and statistics.
- Connection URLs are validated before they are saved. Credentials, queries and
  fragments are rejected, and HTTP 401 or 403 stops retries.
- Editor write-back runs only when `patch_editor_graph` reports `verified`, only for
  workflows without bypassed nodes or conversion issues, and only on the server that
  loaded the workflow. Updates read and back up the existing file before writing.
- Stop and Restart ask first while runs are queued. Interrupt and generate clears the
  pending queue and interrupts before submitting the replacement prompt.
- Deletion goes through the helper node, only for media recorded by a Studio run, and
  only after a confirmation.

## Commands

```bash
cargo test --workspace
cargo run --bin comfy-studio
cargo build --release --locked --bin comfy-studio
```

Headless frames:

```bash
cargo run --bin comfy-studio -- --scene studio-live --snap studio-live.png
cargo run --bin comfy-studio -- --scene node-graph --snap node-graph.png --tree tree.json
```

Packaging:

```bash
makensis packaging/windows/installer.nsi          # Windows, after a release build
./scripts/package-macos-dmg.sh dist-installers     # macOS
```
