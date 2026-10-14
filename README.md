# ComfyStudio

A desktop creative workspace for a remote ComfyUI server. Designed by Claude Code Opus 5.5 and implemented with Tauri 2, Rust, React and TypeScript.

Models, Python, custom nodes and GPU execution stay on your existing server. This client does not install models, start ComfyUI, change service configuration or expose your server publicly. It writes to your server only when you choose Save, and only inside the `workflows` and `comfy-studio` folders of the server's user data.

## Design

The current parchment studio was designed by Claude Code Opus 5.5 at high reasoning using the frontend-design skill and implemented in the application by Codex. It takes its workspace organization from InvokeAI, with Anthropic-inspired warm surfaces, ink typography and a restrained clay generation accent. This is an independent application, not affiliated with either project.

Full-height generation controls and a recent-results gallery frame a neutral image viewer. Workflow switching, graph inspection and recipe saving live in the toolbar. Session, All and Favorites views, compact parameter rows, responsive drawers and phone-sized navigation share the same visual system as the library and settings screens. Mona Sans is used for controls and prompts; Newsreader is limited to headings. Fonts are bundled locally. Styling uses a shared custom-CSS token system, not Tailwind.

`design/invoke-anthropic-spec.md` and `design/invoke-anthropic-reference.html` contain the design brief and non-shipped mockup. `design/reference.html` is an archived reference for an earlier layout. The working screens are implemented in `src/`.

## Run

```bash
cd /home/<user>/AiStack/ComfyStudio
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

Build on the target OS. macOS signing/notarization and iPhone distribution are not configured in this version.

## Connect

The first connection is prefilled with `http://<your-comfyui-host>:8188`, the current Tailscale address of `kidsseeghosts`. Change it in Server if the address changes. MagicDNS hostnames and HTTPS reverse-proxy prefixes are supported. Tailscale must be connected separately.

The existing server is intentionally left unchanged. To start it yourself:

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

New files never replace existing ones; a name that already exists is refused. The studio cannot delete or move server files. A dot on the Save button and "edited" next to the workflow name mark changes that are not on the server yet.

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

Native networking goes through Rust, without disabling web security or enabling server-wide CORS. Only bundled local UI has native capabilities. Credentials in server URLs are rejected. HTTP/WebSocket authentication denials stop retries until you explicitly retry.

Settings, workflows, favorites and the last 100 run records per server are stored in the app’s local webview storage. Gallery metadata is capped at 1,000 server runs. Viewed originals use a 256 MB cache by default, configurable in Settings. Unviewed originals and evicted media still need the server. Favorites are device-local.

## Verification

```bash
npm test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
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

Known pre-existing demo limitation: the simulator stops its timer after its first completed run, so additional demo jobs can remain pending until the workspace is reloaded. The redesign leaves that simulator and real-server execution logic unchanged.
