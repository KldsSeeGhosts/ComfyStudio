# Comfy Studio on Rune

This document describes the native Rust + Rune architecture on the `rune-rewrite` branch, replacing the Tauri 2 + React 19 webview shell with Anomaly's GPU-rendered `rune` and `rune-kit` crates while expanding Comfy Desktop parity.

## Stack comparison

| Layer | Legacy (`main`) | Rune Rewrite (`rune-rewrite`) |
|---|---|---|
| Window & rendering | Tauri 2 webview (WKWebView / WebView2) + DOM/CSS | Native `rune` (Metal / wgpu uber-quad pipeline, Parley text, 120 Hz analytic springs) |
| Component & shell kit | React 19 + Lucide + hand-authored CSS tokens | `rune-kit` (`SplitView`, `TabStrip`, `Toolbar`, `Sidebar`, `Select`, `SegmentedControl`, `Dialog`, `Popover`, `TextArea`) |
| Workflow & tag engine | TypeScript (`src/workflows.ts`, `src/tags.ts`, `src/savedState.ts`) | Pure Rust in `crates/comfy-core` |
| Network & security boundary | `src-tauri/src/lib.rs` IPC bridge + `vite.config.ts` dev mirror | `crates/comfy-core/src/client.rs` (same endpoint allowlist, size caps, binary preview decoder, and `BatchMode=yes` SSH service control) |
| Visual & UI testing | Vitest + Happy DOM | Native `Runtime` unit tests + deterministic headless GPU snapshots (`--scene <name> --snap out.png --tree tree.json`) |

## Workspace layout

- `Cargo.toml`: Root Cargo workspace (`resolver = "3"`) with `crates/comfy-core` and `crates/comfy-studio-rune`, pinned directly to `https://github.com/KldsSeeGhosts/rune.git` (`rev = "9a486a46..."`) including its `[patch.crates-io]` `wgpu-hal` and `winit` crates so fresh clones and CI runners build standalone.
- `crates/comfy-core`: Pure Rust library with zero UI dependencies:
  - `client.rs`: Strict ComfyUI endpoint allowlist (`/system_stats`, `/object_info`, `/history`, `/queue`, `/models`, `/view`, `/userdata` restricted to `workflows/` and `comfy-studio/`, `/comfy-studio/{status,delete}`, `/autocomplete-plus/csv/danbooru/tags/base`), cancellable asset transfers, WebSocket reconnect loop, binary latent preview frame decoding, and SSH `systemctl --user` control.
  - `workflows.rs`: API workflow validation, editor-graph (`nodes`/`links`) conversion, `controls_for` grouping, seed modes, node bypass rewiring (`bypass_nodes`), `apply_output_mode`, `add_lora` / `remove_lora`, and topological/editor `graph_layout`.
  - `saved_state.rs` & `server_files.rs`: Iterative bounded canonical JSON serializer (`sha256:v1:...`), cross-platform `safe_name`, backup path formatting, and recipe serialization.
  - `tags.rs`: Danbooru CSV parser, 4-tier prefix/word/alias/substring ranker, caret token detection, and tag insertion.
  - `demo.rs`: Simulated GPU stats, node definitions, tags, and procedural RGBA artwork generator for offline & headless verification.
- `crates/comfy-studio-rune`: Native Rune desktop binary (`comfy-studio`):
  - `theme.rs`: Neutral monochrome dark/light `Kit` palette, untinted `--well` surround, typed Comfy wire colors, and Crail clay live accent (`oklch(0.66, 0.145, 42.0)`) reserved exclusively for active runs.
  - `shell_ui.rs`: Unified macOS overlay titlebar (`traffic_lights: (16, 25)`), `App Mode` / `Node Graph` segmented switcher, centered live `ActivityCapsule` with queue `Popover`, draggable multi-workflow `TabStrip`, and collapsible source-list `Sidebar`.
  - `studio_view.rs`: Studio App Mode (viewer bar, neutral image well with `SurfaceFit::Fit`, horizontal session filmstrip, prompt composer with inline Danbooru tag completion pills and `⌘↵` Generate/Stop, and collapsible inspector with LoRA cards, aspect presets, seed/output modes, and control pinning).
  - `graph_view.rs`: Interactive Nodes 2.0-style GPU canvas (`El::live_offset` + `El::live_scale` with `tx.live_only()` 120 Hz pan/pinch, cubic Bézier `Shape` wires, node search dim-filtering, draggable node headers, inline widget pills, and per-node bypass switches).
  - `library_views.rs`: Gallery grid with search/favorites filtering and Workflows & Templates manager.
  - `manager_views.rs`: Comfy Desktop parity tabs for ComfyUI-Manager V4 extensions, server Model Library browser, Environment Snapshots & Rollback, Server Logs, and Launch Argument presets (`ArgsBuilder`).
  - `dialogs.rs`: Spotlight-style Command Palette (`⌘K`), Save Recipe dialog (`⌘S`), and Preferences sheet (`⌘,`).

## Commands

Put Homebrew `rustup` on `PATH` first:

```sh
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
```

- Run all unit and headless UI tests:
  ```sh
  cargo test --workspace
  ```
- Launch the native Rune desktop app:
  ```sh
  cargo run --release --bin comfy-studio
  ```
- Render deterministic headless PNG snapshots or accessibility/layout trees for any scene (`studio-live`, `studio-light`, `node-graph`, `gallery`, `manager`, `server`):
  ```sh
  cargo run --bin comfy-studio -- --scene studio-live --snap /tmp/studio-live.png
  cargo run --bin comfy-studio -- --scene node-graph --snap /tmp/node-graph.png --tree /tmp/tree.json
  ```
- Package a signed macOS `.dmg` locally:
  ```sh
  ./scripts/package-macos-dmg.sh dist-installers
  ```
- Build `.dmg` (macOS), `.exe` + `setup.exe` (Windows NSIS), and Linux binaries on GitHub Actions, or publish a GitHub Release:
  ```sh
  gh workflow run rune-release.yml --ref rune-rewrite -f publish_release=true -f release_tag=v0.2.0-rune
  ```
