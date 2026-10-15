# Comfy Studio for iOS

A native SwiftUI client for the same remote ComfyUI server as the Mac app. It shares no code with the Tauri app: the Swift side reimplements the wire behavior described in [ios-api-contract.md](ios-api-contract.md), and the look follows [../design/ios-design-spec.md](../design/ios-design-spec.md). The server does the GPU work; the phone talks to it over Tailscale.

## What it does

- Connect to a server, then pick a workflow from `workflows/` on the server.
- Edit the prompt, model and sampling controls, and LoRA cards. Generate, stop, or let Auto requeue when the queue empties.
- Live preview frames while a run is going, replaced by the finished image when it completes.
- History and queue, a full-size viewer, and Settings (live preview method, image output mode, tag suggestions).
- Delete generated files through the server helper node, only when `GET /comfy-studio/status` says it is installed.

Not on iOS: starting, stopping or restarting ComfyUI over SSH (the phone has no `ssh`), saving workflows or recipes back to the server, and the graph view.

## Layout

- `ios/Sources/`: the app. `ComfyClient.swift` is the only HTTP path, `ComfySocket.swift` the WebSocket and binary previews, `PromptTransform.swift` and `EditorGraph.swift` mirror `src/workflows.ts`, `StudioModel.swift` holds app state.
- `ios/project.yml`: the xcodegen spec. The `.xcodeproj` is generated from it and also committed.
- `ios/Resources/Assets.xcassets`: the app icon, rendered full-bleed from `src-tauri/icons/icon.svg` (the Mac icon) at 1024 px with no alpha. iOS applies its own corner mask.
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

Debug builds include simulator test hooks (`#if DEBUG` in `ConnectView.swift`). Launch with `SIMCTL_CHILD_SIM_COMFY_SERVER=<url>`, `SIMCTL_CHILD_SIM_COMFY_AUTOCONNECT=1` and optionally `SIMCTL_CHILD_SIM_COMFY_AUTOGENERATE=1` to connect and run unattended. Release builds do not contain them.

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

With the iPhone paired, build for the device with automatic signing (team `<apple-team-id>`, set in `project.yml`) and install with `xcrun devicectl device install app --device <udid> <path to .app>`. A free personal team expires after 7 days, and the first launch needs Settings > General > VPN & Device Management > trust.

## Running against the server

The phone needs Tailscale running to reach the server, and iOS asks for local network access on first connect. The server address is entered in the connect screen and stored on the device.
