# Comfy Studio for iOS

A native SwiftUI client for the same remote ComfyUI server as the desktop app. It shares no code with the Rune app: the Swift side reimplements the wire behavior described in [ios-api-contract.md](ios-api-contract.md), and the look follows [../design/ios-design-spec.md](../design/ios-design-spec.md). The server does the GPU work; the phone talks to it over Tailscale.

## What it does

- Connect to a server, then pick a workflow from `workflows/` on the server.
- Edit Prompt and Avoid with Danbooru tag suggestions above the keyboard. Tap a suggestion or use the arrow keys and Tab or Return on a hardware keyboard. Escape dismisses suggestions, then closes the keyboard. Settings shows when the tag list is unavailable and lets you retry. Edit also has Workflow, Model with searchable model and LoRA lists, and Sampling with size presets, steps, CFG, sampler, scheduler and seed controls.
- The app has three tabs: Create, Gallery and Settings.
- Create follows the desktop Create page: a neutral canvas with one cobalt accent, a fixed header with the workflow menu, what is running and the connection dot, the newest image or the live run large, and a strip of recent takes under it. Tap a take in the strip to show it large with its workflow and time, and tap Newest (or Live) to go back; touch and hold one to compare it with the take shown large. Folded, the composer floats under the strip with the workflow tabs, the prompt, Edit, the run count, Stop, Auto and Generate. Unfolded, the Edit pane sits beside the picture with the workflow tabs pinned at its top, and each column scrolls on its own under the header. Switching workflow or model keeps the Prompt and Avoid drafts. The run row at the top of Edit says what is running and what the next run will change; Auto waits for a typing pause before it queues the next run.
- Generate 1 to 16 runs at once, stop the current run or clear the queue (touch and hold Stop, or the "N waiting" chip), or let Auto keep generating: turning it on with nothing running starts the first run, and it requeues whenever the queue empties. Stop, Stop and clear queue, or a failed run turn Auto off.
- Live preview frames while a run is going, with the step count and a progress line on the hero, replaced by the finished image when it completes. Outside Create the run shows in the tab bar accessory (iOS 26.1 and later).
- Gallery shows every take as a grid grouped by day, with filters for favorites and workflow and a search over prompts. The queue sits on top while anything runs. The viewer pages within what the filters show and supports pinch and double-tap zoom, Favorite, Save to Photos and Share. Compare puts the take beside another one, splits the two at a line you drag, or toggles between them. Favorites are kept on this device.
- Results are ordered newest first and keep that order across refreshes (submit time, then the server's queue number, then the file name).
- The viewer follows new images while the newest one is on screen, so Auto and batch runs play through in full screen. Paging back to an older image stops following until you page forward again, and a "1 new image" pill jumps back to the newest.
- The viewer's prompt button and a take's touch-and-hold menu offer Use this prompt, Reuse run settings and Vary (the same settings with a new seed each run), and go back to Create. Use this prompt copies Prompt and Avoid into the active workflow where those fields are available. Reuse run settings loads the recorded workflow and seed into an editable draft and turns Auto off. Generate runs the draft using the current output setting. The touch-and-hold menu also has Favorite, Save to Photos, Share and Delete.
- A local notification when a run this device queued finishes while the app is in the background (Settings, Notifications). See the limits below.
- The server address and settings are kept on the device, and a saved server reconnects on launch.
- Reconnecting keeps the gallery and the prompt you were writing; only a different server starts fresh. When the WebSocket drops or the app comes back from the background, the app reconnects at once and reads the queue and history again, so a run that finished meanwhile no longer reads as running and Auto carries on. A server that can't be reached shows why, with Connect, and pulling down on Gallery tries again. Coming back to the app retries too. The connection dot in the Create header opens a menu with the server and Reconnect, and the server row in Settings opens Connect to change the address.
- Delete generated files through the server helper node, only when `GET /comfy-studio/status` says it is installed.

Desktop also has local projects and result lineage, source-aware Vary, Edit, Upscale and Animate, a four-image Compare tray with a split view and settings differences, clip playback, workflow and recipe saving, a graph view, and ComfyUI service control over SSH.

## iPhone Duo, iPad and wide windows

Create picks its layout from the space its window has (`StudioLayout` in `StudioSplit.swift`), never from the device, orientation, idiom or size class, as Apple's iPhone Duo guidance asks:

- Under 600pt wide (iPhone, iPhone Duo folded, Slide Over): one column under the fixed header. The take fits the space above the recent strip at its own aspect, and the composer sits under the strip. Nothing in this column scrolls vertically, so the take never slides under the header. Edit opens as a panel at 0.55 height, so the picture stays visible above it while you edit, with its step pill and live line. At the large detent, or with the keyboard up, the picture becomes a 64pt monitoring strip under the panel's grabber (48pt thumbnail, step count, Stop); tapping the thumbnail drops the panel back to 0.55. Generate, Auto and Stop sit in a bottom bar above the keyboard, so typing never covers them.
- 600pt and wider (iPhone Duo unfolded, iPad, iPhone landscape): two panes under the same header. Leading: the take large and the recent strip. Trailing, 340pt (380pt from 900pt): the workflow tabs pinned at the top, then the Edit sections (run row, Prompt, Avoid, Workflow, Model, sampling) in their own scroll view, with Auto, Stop and Generate pinned at the bottom. The header is drawn by Create, not the system navigation bar, so scrolling the Edit pane can neither hide it nor move the picture pane. Size is measured ignoring the keyboard, so the layout never flips while typing and the picture pane keeps its live line.

Tapping the hero opens the viewer whenever there is a take or a run, finished or still developing: a live run is the viewer's first page. The hero and viewer pages name their state in words, offline, loading, couldn't load, file missing, run failed, with Connect, Try again or Remove from history where one applies. A run with no step preview yet, queued, starting or with previews off, puts nothing over the picture: the last finished take stays up until the new one replaces it, with the thin progress line along the bottom edge, or the developing dither when there is no take yet. The viewer's bottom bar has an Edit button that opens the same sheet over the picture, beside Compare.

Nothing uses `UIScreen.main`, orientation or size class checks, and no hinge API: Apple's page names none, and the hinge and point sizes on third-party sites are not in Apple's docs.

Build with Xcode 27.1 or later. Apps built with the iOS 26 SDK show letterboxed in the middle of the Duo's inner display, and the 27.0 SDK leaves the status bar strip. Starting with SDK 27.1, the system tab bar and toolbars move to a vertical bar below the status bar on the inner display. The Create composer stays inside the safe area. The deployment target is iOS 26.0.

Test in the iPhone Duo simulator in Xcode 27.1 (folded and unfolded), and in the resizable simulator dragged across 600pt.

## Run notifications

ComfyUI has no push, so notifications come from the app itself. When you leave the app during a run, it asks iOS for background time (`beginBackgroundTask`), and the WebSocket keeps listening. A run that finishes in that window posts one notification, with its first image attached when it made one, which updates in place for later runs. The title counts the images the runs actually saved ("Your image is ready", "3 images are ready"); runs that made no image say "Your run finished" or "2 runs finished". iOS usually allows about 30 seconds, so a run that finishes later shows up in Create and Gallery when you return, without a notification. Coming back clears the notification and resyncs the queue, so a run that finished while the app was suspended no longer reads as running. The app asks for permission after the first run you finish on this phone with the app open, or when you turn on notifications in Settings.

## Layout

- `ios/Sources/`: the app. `ComfyClient.swift` is the only HTTP path, `ComfySocket.swift` the WebSocket and binary previews, `PromptTransform.swift` and `EditorGraph.swift` mirror `src/workflows.ts`, `StudioModel.swift` holds app state, `StudioSplit.swift` the width-based layout, the Edit pane, run row and monitoring strip, `Stage.swift` the status row, hero and grid, `Composer.swift` the prompt and run controls, `RunNotifier.swift` run notifications and background time.
- `ios/project.yml`: the xcodegen spec. The `.xcodeproj` is generated from it and also committed.
- `ios/Resources/Assets.xcassets`: the app icon, the desktop ring and take mark (`design/studio-redesign.md`, section 2) rendered full-bleed at 1024 px with no alpha. iOS applies its own corner mask.
- `ios/comfy-studio/Info.plist`: allows plain HTTP (`NSAllowsArbitraryLoads`) because the server is `http://` over Tailscale. That is fine for personal use and would not pass App Store review.

## Build

Requires Xcode and `xcodegen`. After editing `project.yml`, regenerate:

```sh
cd ios
xcodegen generate
```

Simulator build:

```sh
xcodebuild -project comfy-studio-ios.xcodeproj -scheme comfy-studio \
  -destination 'generic/platform=iOS Simulator' -configuration Debug build CODE_SIGNING_ALLOWED=NO
```

Fixture tests (stage state mapping over 661 items, draft diff, and a clock measure of
the state mapping) run on a simulator with the tests scheme:

```sh
xcodebuild test -project comfy-studio-ios.xcodeproj -scheme comfy-studio-tests \
  -destination 'id=<simulator-udid>' CODE_SIGNING_ALLOWED=NO
```

Debug builds include simulator test hooks (`#if DEBUG` in `ConnectView.swift`). Launch with `SIMCTL_CHILD_SIM_COMFY_SERVER=<url>`, `SIMCTL_CHILD_SIM_COMFY_AUTOCONNECT=1` and optionally `SIMCTL_CHILD_SIM_COMFY_AUTOGENERATE=1` to connect and run unattended. Release builds do not contain them.
Use `SIMCTL_CHILD_SIM_COMFY_TAB=0|1|2` for Create, Gallery or Settings (DEBUG only).

## Unsigned IPA for a signing service

Signing services such as Signulous re-sign the app with their own certificate, so build it unsigned:

```sh
cd ios
xcodebuild -project comfy-studio-ios.xcodeproj -scheme comfy-studio \
  -destination 'generic/platform=iOS' -configuration Release \
  -derivedDataPath /path/to/derived build \
  CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO CODE_SIGN_IDENTITY=""

mkdir -p Payload && ditto "/path/to/derived/Build/Products/Release-iphoneos/Comfy Studio.app" "Payload/Comfy Studio.app"
zip -qry ../dist-ios/Comfy-Studio.ipa Payload && rm -rf Payload
```

`dist-ios/` is gitignored. The IPA has no signature and no embedded profile, so it will not install by itself. The minimum iOS version is 26.0.

## Install straight from this Mac

With the iPhone paired, build for the device with automatic signing (put `DEVELOPMENT_TEAM = <your team ID>` in the gitignored `ios/Config/Signing.local.xcconfig`) and install with `xcrun devicectl device install app --device <udid> <path to .app>`. A free personal team expires after 7 days, and the first launch needs Settings > General > VPN & Device Management > trust.

## Running against the server

The phone needs Tailscale running to reach the server, and iOS asks for local network access on first connect. The server address is entered in the connect screen and stored on the device.
