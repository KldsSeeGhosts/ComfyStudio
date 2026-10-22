# ComfyStudio

A desktop client for a remote ComfyUI server. Tauri 2 (Rust) shell, React 19 + TypeScript UI, plain CSS tokens. The server does the GPU work; this app only talks to it.

Claude Code reads this file because the repo has no `CLAUDE.md`. Do not add a `CLAUDE.md`, or it takes precedence and this file is ignored unless it imports `@AGENTS.md`.

## Commands

Run from the repo root on the Mac Studio. Put Rust on the PATH first: `export PATH="/opt/homebrew/opt/rustup/bin:$PATH"` (Homebrew `rustup` is keg-only).

- `npm install`, `npm run check` (tsc), `npm test` (vitest), `cd src-tauri && cargo test`, `python3 -m unittest server/test_comfy_studio_files.py` (route tests need aiohttp, so run them with the server's `.venv/bin/python` from a temp copy)
- `npm run dev` serves the UI at http://127.0.0.1:1426 with a dev bridge to the server. Settings, Demo workspace gives simulated runs and preview frames with no server.
- Build: `npm run tauri -- build --bundles app`
- Install: quit the app, then
  `rm -rf "/Applications/Comfy Studio.app" && ditto "src-tauri/target/release/bundle/macos/Comfy Studio.app" "/Applications/Comfy Studio.app" && codesign --force --deep -s - "/Applications/Comfy Studio.app"`
  Builds now ad-hoc sign the complete bundle. Verify with `codesign --verify --deep --strict` before installing. Re-signing after copying remains safe for older bundles. The app is not notarized.
- To check dark mode in a browser preview, use the moon button in the toolbar, or emulate `prefers-color-scheme: dark` with Appearance set to Match system.

## Where things are

- `src-tauri/src/lib.rs`: the only network path in the Mac app. Endpoint allowlist, WebSocket, binary preview decoding.
- `vite.config.ts`: dev-only bridge that must mirror the allowlist in `lib.rs`.
- `ios/`: the native SwiftUI iPhone app, separate from the Tauri app and sharing no code with it. Its own network layer is `ios/Sources/ComfyClient.swift` and `ComfySocket.swift`, following `docs/ios-api-contract.md`. Build, unsigned IPA and install steps are in `docs/ios.md`.
- `src/useStudio.ts`: app state, server refresh, WebSocket events, generate, load and save to server.
- `src/workflows.ts`: editor-graph to run-format conversion, `patchEditorGraph` (write-back), hashing, controls.
- `src/serverFiles.ts`: server file helpers, recipe format, safe names, backup paths.
- `src/App.tsx`: layout state, toolbar, command palette, Save dialog, Settings sheet, shortcuts. `src/Shell.tsx`: sidebar (pages, this server's workflows, server status, Settings) and the toolbar's activity capsule with its queue popover. `src/StudioView.tsx`: image viewer, live preview, results strip, prompt composer (Generate is its send button) and the inspector of generation controls.
- `src/tags.ts`: Danbooru tag CSV parsing, search ranking, caret token and insertion (pure, tested). `src/PromptField.tsx`: the prompt textarea and its suggestion popover.
- `server/comfy-studio-files/`: the optional helper node for the ComfyUI server. It adds `GET /comfy-studio/status` and `POST /comfy-studio/delete`, the only way the app can delete files. `scripts/mock-comfy.mjs` emulates it (`COMFY_STUDIO_TEST_HELPER=0` simulates a server without it).
- Server control: `server_service` in `lib.rs` (mirrored by `/__comfy/service` in `vite.config.ts`) starts, stops, restarts or checks ComfyUI over the user's own SSH. Each connection profile has an optional `ssh` host and systemd user `service`. The only remote commands are `systemctl --user is-active|start|stop|restart <unit>`, with the host and unit validated to plain characters, `BatchMode=yes` (never prompts, never accepts an unknown host key) and no stored credentials. A refused login or host key failure stops automatic status checks. On Windows, the host `local` with the full path of a `.bat` or `.cmd` launcher as the service controls a ComfyUI on the same PC (`local_service`): it starts the launcher detached and finds or stops ComfyUI by its venv python running `main.py` from that folder. The Server page has the ComfyUI service panel; the offline screen offers Start ComfyUI; the palette has Start, Restart and Stop. Stop and Restart ask first when runs are queued.
- `src/chrome.ts`: macOS window chrome. The window uses the overlay title bar (`titleBarStyle: Overlay` in `tauri.conf.json`), so the traffic lights float over the UI. The sidebar's top row sits under them (its brand label hides there), and when the sidebar is hidden the toolbar pads 84px on the left except in full screen. The toolbar, sidebar top row and page titles carry `data-tauri-drag-region`, which needs the `core:window:allow-start-dragging` capability. Full screen image view (⌘⇧F) also puts the window into native full screen through `core:window:allow-set-fullscreen`, and leaves it only if it entered it. Light position is `x: 18, y: 28`: on macOS 26 the buttons are 16pt and their top edge lands at `y - 10`, so that centers them on the 52px toolbar.
- `src/LibraryViews.tsx`: workflows and gallery pages. `src/DetailViews.tsx`: result details and the read-only graph. `src/ServerViews.tsx`: the Server page and the Settings sheet content.
- `src/styles/`: all styling, driven by CSS variables. `tokens.css` (palette, type, radii, shadows), `base.css` (shared controls), then one file per area: `shell.css`, `studio.css`, `library.css`, `settings.css`, `dialogs.css`. `design/apple-pro-spec.md` is the current design spec; the older files in `design/` are history.

## The server

- kidsseeghosts, ComfyUI 0.40.0 at `http://<your-comfyui-host>:8188` over Tailscale. Single-user storage.
- It runs as the systemd user unit `comfyui.service`, started with `--preview-method auto`. Reach it with `ssh kidsseeghosts` (pinned host keys). Its login shell is fish, so send scripts with `ssh kidsseeghosts 'bash -s' <<'EOF'`.
- Never bypass SSH host key verification. If it fails, stop and ask. Check `/queue` is empty before restarting the service.
- Previews: every run sends `extra_data.preview_method` (Settings, Live previews), so they work without the launch flag. TAESD decoders are not installed, so Automatic gives basic color previews.

## Rules

- The app writes to the server only on an explicit Save, and only to `workflows/` and `comfy-studio/` JSON files. New files use `overwrite=false` and never replace an existing file. Replacing a ComfyUI workflow copies the old file to `comfy-studio/backups` first. There is no delete or move of workflows or recipes. If you widen this, change `lib.rs`, `vite.config.ts` and their tests together.
- Image outputs (Settings, Image outputs): `workflow` runs each workflow as written, `save` turns PreviewImage into SaveImage under `ComfyStudio/<workflow>`, `preview` turns SaveImage into PreviewImage. `applyOutputMode` rewrites only the prompt submitted for a run, never the stored workflow, so write-back is unaffected. A workflow that ends in PreviewImage writes temp files that ComfyUI clears on restart.
- The one delete: media files this app generated (history `extra_data.studio_workflow` is set), type `output` or `temp`, through the helper node. `lib.rs` and `vite.config.ts` allow exactly those two helper routes and check the delete body (one file, no path separators). The helper repeats the checks, refuses symlinks and non-media files, requires `application/json`, and removes the run from ComfyUI history when its last file goes. The UI asks first and only offers Delete when `GET /comfy-studio/status` says the helper is installed.
- Installing the helper changes the server and needs a restart, so confirm with the user first. Check `/queue` is empty, then `rsync -a --exclude __pycache__ server/comfy-studio-files/ kidsseeghosts:AiStack/ComfyUI/custom_nodes/comfy-studio-files/` and `systemctl --user restart comfyui.service`.
- Tag suggestions read one extra route, `GET /autocomplete-plus/csv/danbooru/tags/base` (Autocomplete-Plus node on the server, 1.5 MB). It is allowlisted exactly in `lib.rs` and `vite.config.ts`. The 100 MB co-occurrence file and the node's POST routes stay blocked.
- Write back into an editor workflow only when `patchEditorGraph` reports `verified`. Never save a guessed mapping. Workflows with subgraphs, bypassed nodes or conversion issues are recipe-only.
- When testing against the real server, use clearly named temp files and remove them afterwards. Do not overwrite the user's own workflows (SDXL, Anima, Anima2 and others).
- Network access stays inside the allowlist. The one non-HTTP path is the SSH service control above; widen it only in `lib.rs` and `vite.config.ts` together, with tests. No credentials in URLs, settings or the repo. The iOS app does not enforce the allowlist in code; it must only call routes the allowlist permits, so when you widen the allowlist or the write rules, update `ios/Sources/ComfyClient.swift` and `docs/ios-api-contract.md` too. It has no SSH service control.
- Use CSS variables for every color so light and dark both work. The palette is chosen in Settings, Appearance (Match system, Light, Dark) or the toolbar's moon and sun button; `applyTheme` in `chrome.ts` sets `data-theme` on the root (before first paint in `main.tsx`) and the window theme (`core:window:allow-set-theme`). Dark colors live under `:root[data-theme='dark']`, never in a `prefers-color-scheme` query. Keep new UI quiet: the memorable moment is the developing preview.
- UI copy and docs: sentence case, plain language, no em dashes.
- Git: commit and push only when asked. Work on a branch unless told to go straight to `main`. End commit messages with the attribution trailer the harness provides.

## State and ideas

Done: image output mode (follow workflow, always save, preview only), Temp badge and Storage row on results, delete generated images through the server helper, Spark icon, system dark theme, live preview styling, per-run preview method, Save to server (update, new workflow, recipe), unsaved-edit tracking, recipe loading, Danbooru tag suggestions, Auto (requeue when the queue empties), collapsible side panels (persisted), full screen image view that follows new results, live preview toggle, Generate doubles as Stop, LoRA "None" (per-workflow `bypassed` node ids; `bypassNodes` rewires the submitted prompt around them, the stored prompt keeps the LoRA, saved in recipes but not in ComfyUI workflow files). Apple pro app redesign (`design/apple-pro-spec.md`): source-list sidebar with one-click workflow switching (⌘⌥S hides it), unified toolbar with an activity capsule (status, progress, queue popover), prompt composer under the image with Generate as its send button, results strip with queued runs first (⌘J), inspector of collapsible groups (Model, Size, Sampling, Image output, Pinned, All inputs; ⌘E, ⌘⌥1–7 jump to a group, open state persisted, a clay dot on groups edited since the last run), Settings as a sheet (⌘,), ⌘1–4 for Studio, Gallery, Workflows, Server. LoRA cards with an on/off switch and strength sliders. The image well is one fixed neutral surround (no picker). The palette is neutral grey with hairline edges and monochrome controls (Cursor-like); Generate is monochrome, and clay appears only while a run is live (progress, the running tile, the developing spark, queue counts). Start, stop and restart ComfyUI over SSH (systemd user service).

Possible next: service control for non-systemd setups (launchd, Docker, Windows over SSH), TAESD decoders on the server for sharper previews, rename and delete for server recipes, a graph editor (large; the graph is read-only today), mobile packaging.
