# ComfyStudio

A desktop creative workspace for a remote ComfyUI server. Designed by Claude Code Opus 5.5 and implemented with Tauri 2, Rust, React and TypeScript.

Models, Python, custom nodes and GPU execution stay on your existing server. This client does not install models, change service configuration or expose your server publicly. It can start, stop and restart an existing systemd user service over your own SSH connection. Workflow and recipe files are written only when you choose Save, inside the `workflows` and `comfy-studio` folders of the server's user data. Generation and reference uploads are separate explicit server actions.

## Design

The current parchment studio was designed by Claude Code Opus 5.5 at high reasoning using the frontend-design skill and implemented in the application by Codex. It takes its workspace organization from InvokeAI, with Anthropic-inspired warm surfaces, ink typography and a restrained clay generation accent. This is an independent application, not affiliated with either project.

Full-height generation controls and a recent-results gallery frame a neutral image viewer. Workflow switching, graph inspection and recipe saving live in the toolbar. Session, All and Favorites views, compact parameter rows, responsive drawers and phone-sized navigation share the same visual system as the library and settings screens. Mona Sans is used for controls and prompts; Newsreader is limited to headings. Fonts are bundled locally. Styling uses a shared custom-CSS token system, not Tailwind.

`design/invoke-anthropic-spec.md` and `design/invoke-anthropic-reference.html` contain the design brief and non-shipped mockup. `design/reference.html` is an archived reference for an earlier layout. The working screens are implemented in `src/`.

## Run

```bash
cd ComfyStudio
npm install
npm run tauri -- dev
```

Build a native binary:

```bash
npm run tauri -- build --no-bundle
```

Linux output: `src-tauri/target/release/comfy-studio`. Run it in an existing graphical session. The build does not start the desktop.

The packaged Linux build is `src-tauri/target/release/bundle/appimage/Comfy Studio_0.1.0_amd64.AppImage`. Rebuild it with:

```bash
npm run tauri -- build --bundles appimage
```

Build on macOS with Rust and Xcode command-line tools installed:

```bash
npm install
npm run tauri -- build --bundles app
```

Build on the target OS. macOS bundles are ad-hoc signed and can be checked with `codesign --verify --deep --strict "src-tauri/target/release/bundle/macos/Comfy Studio.app"`. Developer ID signing, notarization and iPhone distribution are not configured in this version.

## Connect

First run opens Server with a blank address. Enter your ComfyUI URL and choose Save and connect. No server is contacted before that. Existing saved connection profiles are preserved. MagicDNS hostnames and HTTPS reverse-proxy prefixes are supported. Tailscale must be connected separately.

To enable service controls, open Server and enter an SSH destination and the systemd user service name, for example `myserver` and `comfyui.service`. The client uses your existing SSH configuration and keys, requires a previously trusted host key, and never stores a password. Automatic checks stop after an authentication or host-key denial. Linux systemd user services are the only service backend currently supported. You can also start ComfyUI manually on that server:

```bash
systemctl --user start comfyui.service
```

Live previews: every run asks the server for preview frames (Settings, Live previews), so no server flag is needed. Automatic uses basic color previews, or sharper TAESD previews when the decoder files are in ComfyUI's `models/vae_approx`. Starting ComfyUI with `--preview-method auto` also turns them on for other clients.

Open Workflows and choose **Load from server** to copy saved workflows and recipes onto this device. The client uses the default server user. Reloading never replaces a workflow that has edits you have not saved.

## Saving to the server

Press ⌘S in the Studio. Depending on the workflow you can:

- **Update** a workflow loaded from the server. Your edited values are written back into its original editor file, so layout, groups and notes are kept, and the current file is copied to `comfy-studio/backups` first. This is offered only when converting the patched file reproduces your recipe exactly. Workflows with subgraphs, bypassed nodes or other conversion notes are never written back.
- **Save as a new ComfyUI workflow** (`workflows/<name>.json`), which then appears in ComfyUI.
- **Save as a recipe** (`comfy-studio/recipes/<name>.json`): the run-format graph and pinned controls, available on every device and not listed by ComfyUI.
- **Keep on this device only.**

New files never replace existing ones; a name that already exists is refused. The studio cannot delete or move workflow or recipe files. A dot on the Save button and "edited" next to the workflow name mark changes that are not on the server yet. Updating an existing file requires its original server to be selected.

Updates check the server version before backup and again immediately before replacement. Changed or unverifiable files are refused. Recipe updates also create a backup. Use a new filename when other clients may be writing the same file: ComfyUI does not provide an atomic conditional-write API. Older recipes without a recorded revision must be saved as a new copy, or removed locally and reloaded before updating.

Generated media has a separate, optional delete helper in `server/comfy-studio-files`. It only deletes an output or temporary media file listed in the history of the specified Studio run, refuses symlinks, and fails closed when history cannot be verified. Safe directory-relative deletion requires a supported POSIX server, such as Linux or macOS; unsupported platforms report deletion as unavailable. Installing or updating this helper changes the server and requires an explicitly approved restart after checking the queue.

## Included

- Dynamic workflow controls from the server’s node definitions.
- API-format JSON imports, plus checked conversion of ordinary editor-format graphs.
- Prompt and negative prompt, image size, model selection, sampling, seed modes, reference upload/drop/paste.
- Danbooru tag suggestions in prompt fields, read from the server's ComfyUI-Autocomplete-Plus node (see below).
- Saved recipe snapshots, pinnable advanced controls, read-only graph and JSON inspection.
- Multiple queued runs, targeted interruption, pending-run cancellation, live progress and binary previews.
- Image/video/audio results, gallery search and filters, favorites, downloads, exact recipe reuse and reference reuse.
- Local settings, capped IndexedDB media cache, offline gallery metadata and viewed originals.
- Reconnection and reconciliation of submitted runs. Missing runs are labeled lost and never automatically resubmitted.
- Connection profiles, server statistics and model-folder browser.
- Command palette, keyboard shortcuts, responsive drawers and an explicit offline demo workspace.

Editor graphs containing custom subgraphs or ambiguous widget serialization require **API-format export from ComfyUI**. Import does not guess or silently drop execution dependencies. The three ordinary saved image workflows on this host are covered by conversion tests; the three subgraph workflows are flagged for API export.

The graph is read-only, so only input values can be changed and saved. Full graph editing, custom-node frontend extensions, inpainting, X/Y grids, cloud sync and native mobile packaging are not included yet. This is a first functional version, not a replacement for every ComfyUI frontend feature.

## Tag suggestions

Prompt and negative prompt fields suggest Danbooru tags for the comma-separated tag you are typing. Arrow keys choose, Tab or Enter inserts, Escape closes. Matches come from tag names first, then aliases (including Japanese, Chinese and Korean names), and show post counts and a category dot. Tags already in the prompt are dimmed. Inserted tags get a trailing comma, and parentheses are escaped so `miku_(vocaloid)` is not read as a weight. `<lora:...>` syntax is left alone.

The list is the `danbooru_tags.csv` that the [ComfyUI-Autocomplete-Plus](https://github.com/newtextdoc1111/ComfyUI-Autocomplete-Plus) custom node keeps on the server (about 32,000 tags, 1.5 MB). The studio reads it once per session through `GET /autocomplete-plus/csv/danbooru/tags/base`, so nothing comes from the internet and the studio never downloads its own copy. Without that node, suggestions stay off and Settings, Tag suggestions says how to install it. Settings also turns suggestions off and chooses spaces (`long hair`) or underscores (`long_hair`). The related-tags file and LoRA or embedding completion are not used.

## Privacy and storage

Native networking goes through Rust, without disabling web security or enabling server-wide CORS. Only bundled local UI has native capabilities. Credentials in server URLs are rejected. HTTP/WebSocket authentication denials stop retries until you explicitly retry. JSON requests and workflow imports are capped at 8 MiB, JSON responses at 64 MiB and reference image uploads at 64 MiB.

The viewer caps media at 128 MiB and raster images at 64 million pixels. Larger originals can be downloaded without displaying them. Native downloads stream to a staging file and only replace the selected destination after completion. Cached downloads use raw binary IPC rather than numeric JSON arrays. Gallery tiles reuse cached 384px thumbnails; video and audio tiles do not download originals. Transfers shared by multiple views cancel when their last consumer leaves.

Gallery renders only nearby rows, including in large libraries. Search stays responsive while filtering; arrow keys move between images and Home/End jump to the first/last result. Thumbnail loading admits at most two complete download/decode pipelines, uses background workers where supported, and keeps a bounded 16 MiB/160-entry small-thumbnail memory cache. Browsing tiles caches the thumbnail, not each full-resolution source; opening an original still caches it for offline use. The first view of an uncached image still needs its original from ComfyUI. These are device-local caches, not preview backups on the server.

Navigation, dialogs, drawers, controls and image arrivals use short transitions. The system's reduced-motion preference disables animations and transitions.

Workflows are stored as individual IndexedDB records. Existing localStorage workflows migrate only after a durable write, with the old copy preserved on failure. Settings, favorites and the last 100 run records per server remain in local webview storage. Gallery metadata is capped at 1,000 server runs. Viewed originals and thumbnails share a 256 MB cache by default, configurable in Settings. Unviewed originals and evicted media still need the server. Favorites are device-local.

## Verification

```bash
npm test
npm run build
npm run check:bridge
cargo test --manifest-path src-tauri/Cargo.toml
python3 -m pip install -r server/requirements-test.txt
python3 -B -m unittest server/test_comfy_studio_files.py
```

For protocol testing without inference:

```bash
npm run test:server
npm run dev
```

Set the development client’s server to `http://127.0.0.1:18188`. The test server only simulates queue/progress/results in memory. Browser development runs through a loopback-only Vite bridge; that bridge is not shipped in the installed application.

Settings also has **Demo workspace**, visibly labeled throughout. It makes no server requests and uses labeled vector artwork, not generated user images.

The initial verification passed 13 TypeScript tests and 4 Rust tests. Browser protocol checks covered workflow loading, two queued runs, progress/previews, result metadata, exact seed recall, favorites and cached gallery access with the test server stopped. The Linux binary and AppImage stayed running during headless startup smoke checks. The real ComfyUI service was left stopped, so live GPU inference and macOS behavior remain unverified.

The parchment redesign passes the same 13 TypeScript tests and 4 Rust tests and builds as a Linux AppImage. The working UI was visually checked at 1512, 1280, 1024, 768 and 390 pixels wide, including drawers, an offline connection, gallery filtering, favorites, comparison, result details, keyboard focus, live demo previews, progress and targeted cancellation. These are browser layout checks, not native iOS or macOS verification.

The current security, correctness and performance audit is itemized in [AUDIT.md](AUDIT.md), including regression coverage, deployment requirements and remaining release risks. [SECURITY.md](SECURITY.md) describes the trust model and reporting process. The GitHub verification workflow checks three native platforms after these changes are pushed; signing, notarization, a private reporting channel and an open-source license still need owner configuration.
