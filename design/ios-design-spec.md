# Comfy Studio for iOS: design spec

Native Swift/SwiftUI client for a remote ComfyUI server. iOS 26 minimum, iPhone and iPad, light and dark by system trait. This is a design spec, not code. API names are given where they pin down a decision. Where a symbol or modifier may differ in the shipping SDK, the spec says "verify" and names the fallback.

Desktop source of truth for tokens and behavior: `src/styles.css`, `design/invoke-anthropic-spec.md`, `AGENTS.md`. Hex values below come from `styles.css` as it is today, which has drifted slightly from the older design brief (for example `--ink` is `#1b1a17` and `--rule` is `#e2ddd0`). The dark background is `#1e1d1b`.

## 0. Decisions at a glance

1. **Keep the identity, drop the machinery.** Parchment, vellum, ink and clay carry over exactly. Hairlines, hover states, rails, panels and the command palette do not.
2. **Two layers, as iOS 26 intends.** Content sits on parchment and vellum. Navigation and floating controls (tab bar, nav bar, bottom bars, Auto button) use system Liquid Glass and are never recolored. The single filled, custom-colored control is Generate.
3. **One accent: clay.** Desktop reserves clay for "make" and "live" and uses ink for selection. On a touch screen tint is the only feedback channel, and ink fails in dark mode (a white switch thumb on a cream track). So clay is the app tint. Filled clay surfaces stay rare: Generate and the live progress line.
4. **Fonts:** SF Pro for all UI, SF Mono for technical values, **Newsreader bundled for display only** (one static file). Mona Sans and JetBrains Mono are not bundled.
5. **Navigation:** `TabView` with three tabs (Studio, History, Settings), sidebar-adaptable on iPad. Connect is a gate and a sheet, not a tab.
6. **The preview is the hero.** A dark "well" inset in the parchment screen holds the developing image. A tap opens the same image in a viewer using the system zoom transition. When a run is active and you leave Studio, the preview follows you in the tab bar bottom accessory.
7. **No toasts.** Confirmation is a symbol swap on the control you just pressed, plus a haptic. Errors are inline banners or a detail sheet.

---

## 1. Design principles: what carries over

| Desktop principle | iOS | Notes |
|---|---|---|
| Warm parchment chrome, neutral image well | **Keep** | Well is `#2C2C2C` light, `#141414` dark. No surround picker (desktop already removed it). |
| Clay means make or live | **Keep, widened** | Filled clay: Generate, live progress line, running badge in the queue. Tinted clay: toggles, sliders, links, selected tab. See decision 3. |
| No hairlines between areas | **Keep** | Areas are separated by fill steps (parchment, vellum) and 16pt gaps. Native row separators inside an inset-grouped Settings card stay, tinted `Rule`. High Contrast adds a 1pt `RuleStrong` stroke on cards. |
| Serif is scarce | **Keep** | Newsreader only for large nav titles, the Connect hero, empty-state headlines, sheet titles. Prompts, captions, metadata are SF. |
| Quiet motion, no entrance animations | **Keep, softened** | Same durations and curves (section 5.7). No bounce, no spring overshoot anywhere. System transitions are left alone. |
| Sentence case, plain language, no em dashes | **Keep** | Applies to all copy in this spec. |
| Memorable moment is the developing preview | **Keep and extend** | Bigger stage, tap to full screen, follows you in the tab accessory. |
| Hover/focus rings, kbd hints, pointer density (32px fields, 13px text) | **Replace** | 44pt minimum targets, 17pt body, system focus and keyboard behavior. Hardware keyboard shortcuts exist on iPad (section 7.5). |
| Left rail, panels, drawers, resizable columns | **Replace** | Tab bar, sheets, NavigationSplitView, inspector. |
| Square-ish radii (6 to 12px) | **Replace** | Continuous corners, larger and concentric with the device (section 3.5). |
| Auto square beside Generate | **Adapted** | 52pt circle, glass, to match iOS 26 capsule and circle controls. |
| Edited-since-last-run clay dot on tabs | **Dropped** | System segmented control cannot carry a badge. |
| Appearance picker (Match system, Light, Dark) | **Dropped** | Follows the system trait only. |

---

## 2. Color

### 2.1 Tokens

Every color is an asset catalog color set (Any, Dark, plus High Contrast variants where listed), exposed as generated symbols (`Color.parchment`, and so on) and re-exported as `ShapeStyle` statics. No color is hard-coded in views. Names match the desktop CSS variables so the two codebases can be compared line by line.

| Token | Light | Dark | Role | iOS use |
|---|---|---|---|---|
| `Parchment` | `#F2EFE7` | `#1E1D1B` | Screen ground | Root background of every tab, sheet background (`presentationBackground`), `List`/`Form` background with `scrollContentBackground(.hidden)` |
| `Linen` | `#E9E5DA` | `#272522` | Inset track, disabled control fill | Disabled Generate, progress track, skeletons, empty thumbnail fill |
| `Vellum` | `#FBFAF6` | `#2A2825` | Card and field surface | Prompt card, LoRA card, `listRowBackground`, tag chips |
| `Lift` | `#FFFFFF` | `#34312D` | Elevated surface | Tag popover (hardware keyboard), menus we draw ourselves |
| `Ink` | `#1B1A17` | `#F1EDE3` | Primary text and icons | Root `foregroundStyle`; also `UINavigationBar` and `UITabBar` title attributes |
| `Ink2` | `#4F4B43` | `#C6C0B2` | Secondary text | Subheadlines, negative prompt text, slider labels |
| `Ink3` | `#6E6959` | `#938D7F` | Meta text | Footnotes, captions, placeholder, units. Never below 11pt. |
| `InkOff` | `#AAA28E` | `#5E594F` | Disabled glyphs | Disabled icons only (never text) |
| `Clay` | `#B5583A` | `#B5583A` | Filled clay | Generate fill (white text, 4.75:1), progress fill |
| `ClayPressed` | `#A04B30` | `#C4673F` | Pressed clay | Generate pressed state |
| `ClayText` | `#9A4529` | `#E8906A` | **App tint** | `.tint`, toggles, sliders, links, selected tab, tinted text and symbols (5.6:1 light, 6.9:1 dark on parchment) |
| `ClayWash` | `#EADBCF` | `#3B2B23` | Active tint fill | Auto on state, running queue row tile, "Temp" badge fill |
| `Spark` | `#C8643C` | `#C8643C` | Live accent | The breathing spark, progress line on the well (brighter than `Clay`, reads on the dark well) |
| `Rule` | `#E2DDD0` | `#37342E` | Separator | Inset-grouped row separators, dashed empty frame stroke (light) |
| `RuleStrong` | `#C9C1AE` | `#4B473F` | Strong separator | High Contrast stroke, picker borders |
| `Ok` | `#3E7B52` | `#72BD8C` | Success | Check states, connection dot |
| `Warn` | `#8F5E10` | `#DBA84A` | Caution | Reconnecting banner text, warnings |
| `WarnWash` | `#F3E6C8` | `#352B19` | Caution fill | Reconnecting banner fill |
| `WarnInk` | `#4A3608` | `#F0DBA8` | Text on `WarnWash` | Banner text |
| `Fault` | `#A82E2A` | `#EC7A74` | Error | Failed checks, run failed, destructive text |
| `Well` | `#2C2C2C` | `#141414` | Image well | Preview and result surround. Zero hue on purpose. |
| `OnWell` | `#F2F2F2` | `#F2F2F2` | Text on well | Empty-state headline in the well |
| `OnWellDim` | `#BDBDBD` | `#BDBDBD` | Secondary text on well | Step counts, captions in the well |
| `TagGeneral` | `#3F6EA3` | `#8FB4E3` | Tag chip dot | General tags |
| `TagCopyright` | `#86509A` | `#C79AD6` | Tag chip dot | Copyright tags. Other categories use `Ink3`. |

High Contrast overrides (asset catalog "High Contrast" slot, applied automatically):

| Token | Light HC | Dark HC |
|---|---|---|
| `Ink3` | `#4F4B43` | `#C6C0B2` |
| `ClayText` | `#7D3A22` | `#F2A07E` |
| `Rule` | `#C9C1AE` | `#4B473F` |

### 2.2 How they adapt

- **Appearance:** pure asset catalog Any/Dark. Nothing switches on `colorScheme` in view code except the preview blur logic's drop shadow strength.
- **Where the system draws, the system wins:** nav bar, tab bar, bottom bars, bottom accessory, menus, alerts, share sheet, keyboard, context menu previews. These are Liquid Glass or system materials. Do not tint them, do not set bar backgrounds, do not add `toolbarBackground`. Warmth comes from the content layer behind them.
- **Sheets** keep parchment: `presentationBackground(Color.parchment)` on every sheet and form-sized popover so a sheet does not flash system gray.
- **Root tint:** `ClayText`. Set on the root view and mirrored to `UIWindow.tintColor` so UIKit surfaces (the `UITextView` caret and selection handles, the `UIScrollView` viewer, alerts) match.
- **Text color:** root `foregroundStyle(Ink)`. Use `Ink2`/`Ink3` explicitly for secondary and tertiary. Do not use `.secondary`; it is cool gray on a warm ground.
- **Cards:** `Vellum` fill, no stroke, no shadow. The light-mode step from `Parchment` to `Vellum` is deliberately small. Separation comes from 16pt gaps. High Contrast adds a 1pt `RuleStrong` inside stroke.
- **Image content never gets color treatment.** The well is zero-hue so warm chrome does not bias color judgement of the render.

### 2.3 Contrast checks (to keep when values are tuned)

`Ink` on `Parchment` about 16:1. `Ink2` 7.6:1. `Ink3` 4.7:1 light, 5.0:1 dark. White on `Clay` 4.75:1. `ClayText` on `Parchment` 5.6:1 light; on `Vellum` still above 5:1. `OnWellDim` on `Well` above 7:1. Text smaller than 17pt never uses `Clay` (4.1:1 on parchment); it uses `ClayText`.

---

## 3. Typography

### 3.1 Font decision

| Desktop | iOS | Why |
|---|---|---|
| Mona Sans Variable (UI) | **SF Pro** (system) | Dynamic Type, optical sizing, Bold Text, and consistency with Liquid Glass bars that always render in SF. Two sans families side by side in a nav bar and a list looks like a bug. |
| Newsreader Variable (display) | **Newsreader, bundled, one file** | The serif is the one place the identity lives, and it is scarce. Cost is one file. New York (`.fontDesign(.serif)`) is the fallback if the file fails to load, and is acceptable in a pinch. |
| JetBrains Mono (numbers, code) | **SF Mono** (`.monospaced()`) and `.monospacedDigit()` | Same job, no bundle, scales with Dynamic Type. |

Bundle `Newsreader-Medium.ttf`: a static instance cut from the variable font at weight 500, optical size 28. Declare in `UIAppFonts`. License is SIL OFL; list it in Settings, About, Acknowledgements. Load with `Font.custom("Newsreader-Medium", size:, relativeTo:)` so it scales (confirm the PostScript name with `UIFont.fontNames(forFamilyName:)` after cutting the instance).

Never use Newsreader below 22pt. Never use it for editable text.

### 3.2 Scale

All sizes are Dynamic Type defaults at the Large setting. Use text styles, not fixed sizes, except Newsreader (which uses `relativeTo`).

| Role | Font | Where |
|---|---|---|
| Display L | `Newsreader-Medium` 34, `relativeTo: .largeTitle`, tracking -0.34 | Large nav titles (History, Settings), Connect hero |
| Display M | `Newsreader-Medium` 24, `relativeTo: .title2`, tracking -0.24 | Empty-state headlines, sheet titles, well headline |
| Title (inline nav) | `.headline` (17 semibold, SF) | Inline nav titles, workflow name |
| Heading | `.headline` | Card titles (LoRA name), settings row titles when emphasized |
| Section header | `.subheadline.weight(.semibold)`, `Ink2`, `textCase(nil)` | Form section headers. Sentence case, never all caps. |
| Body | `.body` (17) | Rows, fields, menus, buttons |
| Prompt | `.body`, `lineSpacing(2)` | Positive prompt. Negative prompt: `.subheadline`, `Ink2`. |
| Secondary | `.subheadline` (15), `Ink2` | Descriptions, row subtitles, model file info |
| Caption | `.footnote` (13), `Ink3` | Meta lines, footers, status line |
| Small | `.caption` (12), `Ink3` | Badges, tag counts, chip secondary |
| Floor | `.caption2` (11) | Only for tag post counts and the Temp badge. Nothing is smaller. |
| Numeric value | `.body.monospacedDigit()` | Steps, cfg, strength, run count, step counter, elapsed time |
| Technical | `.body.monospaced()` (SF Mono) | Seed, node ids, error text, server URL in the Server row |
| Generate label | `.headline` (17 semibold) | "Generate", "Stop" |
| Tab bar, bars, menus | System | Not customized |

Large navigation titles: set `UINavigationBarAppearance.largeTitleTextAttributes` to Newsreader 34 via `UIFontMetrics(forTextStyle: .largeTitle).scaledFont(for:)`, and inline `titleTextAttributes` to SF Pro semibold 17. Studio uses an inline title only (it is a workspace, not a document).

### 3.3 Tracking and weights

Newsreader gets the -0.01em tracking from desktop. SF Pro keeps system tracking. Weights used: regular (body), medium (numbers in sliders), semibold (headings, Generate). Under Bold Text, system weights step up automatically; Newsreader stays Medium.

### 3.4 Dynamic Type range

Everything scales to the largest accessibility size. Two components set caps to protect layout and are listed in section 8.

### 3.5 Spacing, radius, size tokens

- **Spacing:** 4, 8, 12, 16, 20, 24, 32. Screen margin 16 on compact width, 20 on regular. Card inner padding 16. Gap between cards 12. Section gap 24.
- **Radius (all `style: .continuous`):** Well 28. Card 20. Field and inner control 14. Thumbnail in list (72pt) 14. Image inside the well 10. Chip and Generate and badges: capsule. Auto: circle.
- **Minimum hit target:** 44x44. Generate dock controls: 52pt tall.
- **Row heights:** standard row min 52, history row 88, LoRA card header 52.

---

## 4. Screens

### 4.1 App structure

```
App
 ├─ ConnectGate            fullScreenCover when no active connection (first launch)
 ├─ TabView(.sidebarAdaptable)
 │   ├─ Tab "Studio"   camera.filters   NavigationStack
 │   ├─ Tab "History"  photo.stack      NavigationSplitView (iPad two column, iPhone stack)
 │   └─ Tab "Settings" gearshape        NavigationStack
 ├─ tabViewBottomAccessory   live run mini-player (not on Studio)
 └─ Sheets: Connections (Connect as sheet), Run details, Image info, Choice lists (iPad popover)
```

- `TabView` uses the iOS 18+ `Tab` API, `.tabViewStyle(.sidebarAdaptable)`, and `.tabBarMinimizeBehavior(.onScrollDown)`. Selected-tab tint is `ClayText`.
- Each tab owns its own `NavigationStack` path. Tab selection and paths are restored on launch (`@SceneStorage`).
- The app runs in one scene. iPad multitasking (Split View, Slide Over, Stage Manager) is supported through width-based layout, not device checks. Multiple windows are not offered.
- Connect is never a tab. First launch with no connection: full-screen gate. Otherwise reached from the connection button in Studio's nav bar and from Settings, Server. While disconnected the app stays usable: History reads from the local cache, Studio controls stay editable, Generate is disabled.

### 4.2 Connect

**Presentation:** `fullScreenCover` on first launch (no saved connection). A `sheet` with `.presentationDetents([.large])` and `.presentationSizing(.form)` otherwise. On iPad first launch the content is a centered column, max width 480, on parchment.

**Layout (top to bottom, in a scroll view, margins 20):**

1. Hero: `sparkle` symbol 40pt in `Spark`, 24pt gap, Display L "Connect to your studio", 8pt gap, `.body` `Ink2`: "Enter the address of your ComfyUI server. Over Tailscale it looks like 100.64.0.1:8188." Hero is omitted in the sheet variant (nav title "Servers" in Display L instead).
2. **Address card** (Vellum, radius 20, padding 16):
   - Field "Server address", placeholder `100.x.x.x:8188`, `TextField` with `.keyboardType(.URL)`, `.textInputAutocapitalization(.never)`, `.autocorrectionDisabled()`, `.textContentType(.URL)`, `.submitLabel(.go)`, value in `.monospaced()`. Row has a `server.rack` leading glyph (`Ink3`) and a trailing clear (`xmark.circle.fill`, `InkOff`) when non-empty.
   - Normalization on submit: no scheme becomes `http://`; no port becomes `:8188`; the field is rewritten so the user sees what is tested. A `https://` URL is accepted as typed.
   - Optional "Name" field below it, placeholder is the host. Same style, `.body`.
3. **Connect button:** full-width clay capsule, 52pt, label "Connect" (`.headline`, white), same pressed behavior as Generate. Disabled (Linen, `Ink3`) until the address parses.
4. **Checks card** (appears when a test starts, 240ms `.smooth` height reveal, rows stagger 80ms):

| Row | Title | Detail while idle | Symbol (idle) |
|---|---|---|---|
| 1 | Device network | "Your iPhone has a network path" | `wifi` |
| 2 | Server port | "Something answers on the port" | `cable.connector` |
| 3 | ComfyUI API | "The server speaks ComfyUI" | `curlybraces` |

   Row anatomy: 28pt leading status glyph, title `.body`, detail `.footnote` `Ink3`, optional fix line `.footnote` `Ink2` below. States:
   - **Waiting:** `circle` in `InkOff`.
   - **Checking:** `ProgressView()` small, 28pt box.
   - **OK:** `checkmark.circle.fill` in `Ok`; detail becomes the result ("Reached in 42 ms", "Port 8188 is open", "ComfyUI 0.40.0, 1 GPU").
   - **Failed:** `xmark.circle.fill` in `Fault`; detail turns `Fault`-tinted text with the cause; a fix line follows.
   - **Skipped:** `minus.circle` in `InkOff` (a check after a failure is not run).
   Checks run in order, 4s timeout each (network path via `NWPathMonitor`, port via `NWConnection` TCP, API via `GET /system_stats`). A "Cancel" text button replaces Connect while testing.
5. **Saved servers** (inset-grouped section, header "Saved servers" in section-header style; hidden if empty): row = `server.rack` glyph in a 32pt `Linen` rounded square, name `.body`, host `.footnote.monospaced()` `Ink3`, trailing: checkmark `checkmark` in `ClayText` on the active one, otherwise a 9pt status dot refreshed in the background (green reachable, gray unknown).
6. Footer actions: "Try the demo" text button (`ClayText`, `.body`) for the simulated workspace, centered, 24pt above the safe area. Kept because it is nearly free (already in the Mac app) and gives App Review a path without a server.

**Failure copy (sentence case, with fixes):**

| Failure | Cause line | Fix line |
|---|---|---|
| No network path | "Your iPhone is offline." | "Check Wi-Fi or cellular, then try again." |
| No path and address is in 100.64.0.0/10 | "Tailscale doesn't look connected." | "Open Tailscale and turn it on." |
| Port closed or timeout | "Nothing answered on {host}:{port}." | "Check that ComfyUI is running and the port is right." |
| Not ComfyUI | "The server answered, but not like ComfyUI." | "Check the port. ComfyUI usually uses 8188." |
| 401 or 403 | "The server refused the request." | "Access needs your attention on the server." |
| Local network denied (iOS) | "Local network access is off." | "Turn it on for Comfy Studio in Settings." with a button to the app's Settings page |

**Success handoff:** all three rows green, success haptic, hold 600ms so the confirmation registers, save the connection, dismiss the gate with the default cover transition. Failure: error haptic, the first failed row gets focus for VoiceOver.

**Saved connection interactions:** tap connects (runs the same 3 checks inline). Swipe trailing: Delete (`trash`, destructive, confirmation dialog). Swipe leading: Edit (`pencil`, tint `Ink2`). Context menu: Edit, Copy address (`doc.on.doc`), Delete. Only URL and name are stored; no credentials, no tokens.

Info.plist: `NSLocalNetworkUsageDescription` ("Comfy Studio connects to ComfyUI servers on your network."), `NSAllowsArbitraryLoads` or per-domain exceptions (ComfyUI is plain HTTP over Tailscale), `NSPhotoLibraryAddUsageDescription` ("Comfy Studio saves images you choose to your photo library.").

### 4.3 Studio

#### 4.3.1 Anatomy (iPhone portrait, 393 x 852)

```
┌────────────────────────────────────┐
│ 9:41                        ●●● ▮  │  status bar
│   ◉           Light studies ▾      │  nav bar, inline. leading: none. principal: workflow menu. trailing: connection button
│ ┌────────────────────────────────┐ │
│ │                                │ │  Well: 361 x ~300, radius 28, fill Well
│ │         ┌──────────┐           │ │
│ │         │  image   │           │ │  image: target aspect, aspect-fit, radius 10
│ │         └──────────┘           │ │
│ │   ▬▬▬▬▬▬▬▬▬░░░░░░░░░░░░░       │ │  progress line (3pt, inset 16, 12 from bottom)
│ └────────────────────────────────┘ │
│  Developing 14 / 28          6.2 s │  status line, 28pt, .footnote
│  [ Prompt |  Model  | Sampling ]   │  native segmented Picker
│ ┌────────────────────────────────┐ │
│ │ a quiet harbor at dawn, ...    │ │  prompt card (scrolls)
│ └────────────────────────────────┘ │
│  ┌─────────────────┬────┐  ┌────┐  │
│  │ ✧ Generate      │ ×4 │  │ ⟳  │  │  dock: Generate pill + run count segment, Auto circle
│  └─────────────────┴────┘  └────┘  │
│    [ camera.filters  photo.stack  gearshape ]   floating tab bar
└────────────────────────────────────┘
```

**Vertical budget (iPhone 6.1"):** nav 44 below 59 safe top, tab bar zone about 83 at the bottom. Remaining about 666. Well = clamp(40% of available height, 220, 400), about 270 to 300 on this device. Status line 28. Segmented control 32 plus 12 above and below. Controls scroll area takes the remainder (about 220 to 250 plus the dock overlay). The dock (52 + 8 + 8) floats over the scroll area with `scrollEdgeEffectStyle(.soft, for: .bottom)`.

**Nav bar:**
- Principal: `Menu` styled as the title. Label is workflow name (`.headline`, one line, truncating middle) + `chevron.up.chevron.down` (`.caption2`, `Ink3`). Menu lists server workflows (checkmark on active), "Refresh list" (`arrow.clockwise`). Switching workflows shows nothing intermediate; controls cross-fade 220ms.
- Trailing: connection button, a `Button` with 44pt target. Glyph changes shape, not just color, so it is not color-only:
  - connected: `circle.fill` 10pt `Ok`
  - reconnecting: `arrow.triangle.2.circlepath` `Warn`, rotating
  - offline: `wifi.slash` `Fault`
  Tap opens a `popover` (compact: `.presentationCompactAdaptation(.popover)`) with server name, URL (mono), ComfyUI version, GPU name, VRAM used (`.footnote.monospacedDigit()`), "Switch server" (opens Connect sheet), "Retry now" when offline.
- Leading: empty on iPhone. iPad: `sidebar.trailing` toggle for the history inspector goes trailing, left of the connection button.

**Well:**
- Frame: width = screen width - 32, height as above, radius 28, fill `Well`. A parchment frame comes from the 16pt screen margin; no stroke.
- Image: fits inside the well with 16pt padding; aspect from the current Width and Height controls so the frame exists before the first preview and never reflows. Radius 10, no shadow (`Well` against image reads fine); in light mode a 1pt `black.opacity(0.3)` inside stroke on the image edge.
- Progress line: 3pt capsule, inset 16 horizontally, 12 from the well bottom, track `white.opacity(0.14)`, fill `Spark`. Present only while a run is active.
- Tags (11 to 12pt, `rgba(20,20,20,.78)` capsule, `OnWell` text, top trailing, 10pt inset): "Demo illustration", "Previous result" (after stop), "Preview" (while a low-fi frame is up and the final has not arrived). One at a time.
- Batch strip: when a run produced more than one image, a row of 36 x 48 thumbnails (radius 6, 8pt gap) sits inside the well above the progress line area, centered, active one with a 1.5pt `OnWell` ring. Horizontal swipe on the well also moves between batch images (paging, `scrollTargetBehavior(.paging)`).
- Tap anywhere opens the viewer (section 4.5). During a run the viewer shows the live preview.
- Long press: context menu with the image as preview: Save to Photos, Share, Copy prompt, Reuse settings.

**Status line** (`.footnote`, 28pt, margins 16, one line, `monospacedDigit` for numbers):
- Idle with result: dot `Ok` + "Done" + right "4.2 s" (`Ink3`).
- Idle empty: "Ready" `Ink3`.
- Queued: `clock` + "Queued, 2 ahead".
- Running: "Developing 14 / 28" + right elapsed. If the server reports a node before sampling: node title ("Loading checkpoint", "Encoding prompt") replaces the step counter.
- Stopped: "Stopped at step 14".
- Failed: `exclamationmark.triangle.fill` `Fault` + "Run failed" + trailing "Details" button (opens run details sheet).
- Offline: replaced by the offline banner (section 6.8) and reads "Not connected".

**Controls (segmented picker + scroll area):**
- A native `Picker(.segmented)` with "Prompt", "Model", "Sampling". Persisted. Sticky below the status line.
- Below: `ScrollView` with 16pt margins, 12pt card gaps, `scrollDismissesKeyboard(.interactively)`.
- Switching tabs: content cross-fades 160ms (`.snappy`), scroll offset resets to top. No horizontal swipe between tabs (it fights sliders).
- Edge: at accessibility Dynamic Type sizes the segmented control becomes a `Menu` button (section 8).

**Prompt tab:**
1. **Positive prompt card.** `Vellum`, radius 20, padding 16. `UITextView`-backed editor (section 6.4). Min height 132 (about 5 lines), grows to 40% of screen height then scrolls. Placeholder "Describe the image" in `Ink3`. Top-left small label? None; the segmented tab names it.
2. **Negative prompt card** below, 12pt gap. Label "Avoid" (`.footnote`, `Ink3`) inside the card top, field `.subheadline` `Ink2`, min height 72. Collapses into a single 52pt row "Negative prompt" with `chevron.right` when empty; expands in 220ms on tap.
3. **Reference images**: not in v1 (section 9).

**Model tab:**
1. **Model card.** One row per model-like control the workflow has (checkpoint, UNet, VAE, text encoder). Row: title `.footnote` `Ink3` ("Model"), value `.body` one line truncating middle, trailing `chevron.up.chevron.down`. Tap opens the choice list (section 6.6). Min height 64.
2. **LoRA cards** (section 6.2), one per LoRA node, 12pt gaps, under a section label "LoRAs" (`.subheadline.semibold`, `Ink2`) with a count in `Ink3`.
3. If none: LoRA section omitted entirely, no empty state.

**Sampling tab** (a single card with rows, no separators, 16pt padding, rows separated by 20pt gaps):
1. **Size** (`Size` group): aspect menu row ("Aspect ratio", value `2:3`, menu of 1:1, 4:3, 3:4, 2:3, 3:2, 16:9, 9:16), then Width and Height rows as steppers (step 64) with tap-to-type numbers. Changing size animates the well frame (320ms `.smooth`) so the next image's shape is visible before generating.
2. **Steps**: slider row (section 6.5), range from the workflow, default step 1.
3. **CFG scale**: slider row, step 0.5.
4. **Sampler**: choice row (list has more than 10 entries, so it pushes a searchable list).
5. **Scheduler**: choice row (short, so a menu).
6. **Seed** (section 6.5): value, dice button, mode segmented (Random, Fixed, +1 each run).
7. **More**: any other numeric or choice control the workflow exposes (denoise, batch size) using the same row components, under a "More" disclosure (collapsed by default).

**Dock** (`safeAreaInset(edge: .bottom)`, no background; scroll-edge effect behind it):
- `HStack(spacing: 10)`: Generate control (flex) + Auto circle. Side margins 16, bottom gap 8 above the tab bar. Component spec in section 6.1.
- **Hides** (slides down 24pt and fades, 220ms) whenever a text field or the prompt editor is first responder, so the suggestion strip sits directly under the field. Returns 220ms after the keyboard goes away. Hardware keyboard: stays visible (⌘Return generates).

**Keyboard behavior in Studio:** when the prompt gains focus, the well collapses to a 72pt tall strip (full width, radius 20) that shows the current image cropped to fill, with the progress line if running, over 320ms `.smooth`. It re-expands on dismiss. This keeps the field and suggestions on screen on a 4.7" phone as well. Return inserts a newline; there is no submit-on-return in the prompt.

#### 4.3.2 iPhone landscape (compact height)

Two panes in an `HStack`:
- Leading: the well, width 52% of the safe width, full height minus the status line, margins 16. Status line below it.
- Trailing: segmented picker, controls scroll, dock pinned at the bottom of this pane (not full width).
- The tab bar uses the system landscape layout (labels collapse). `tabBarMinimizeBehavior(.onScrollDown)` frees height as the controls scroll.
- Keyboard up: the well hides entirely, the controls pane takes the full width.

#### 4.3.3 iPad

Layout is chosen by container width (so Split View, Slide Over, and Stage Manager work), measured with a `GeometryReader` at the Studio root.

| Container width | Layout | Detail |
|---|---|---|
| under 600 | **Phone layout** | Identical to section 4.3.1. Applies to Slide Over, narrow Stage Manager windows, iPhone. |
| 600 to 899 | **Two panes** | Controls pane leading, fixed 380. Well pane trailing, flexible (min 300). Top tab bar from `.sidebarAdaptable`. History inspector off by default. |
| 900 to 1199 | **Two panes + optional inspector** | Controls 400, well flexible (min 420). Sidebar can be shown. `inspector` available as an overlay sheet-like column. |
| 1200 and up | **Three panes** | Sidebar (system, 280, collapsible) + Controls 400 + Well flexible (min 420) + **History inspector** 320 shown by default. If the well would drop under 420, the inspector hides itself. |

- **Sidebar:** `.tabViewStyle(.sidebarAdaptable)`. The system provides the sidebar toggle, the top tab bar in narrower widths, and edit mode. Sidebar sections: the three tabs. A "Servers" section lists saved connections for quick switching (leading status dot, name).
- **Inspector:** `.inspector(isPresented:)` on the Studio root with `.inspectorColumnWidth(min: 280, ideal: 320, max: 380)`. Contents: the same queue section and compact result list as the History tab (section 4.4), single column, thumbnails 56pt. Toggle in the nav bar (`sidebar.trailing`). In compact width the system turns the inspector into a sheet, which is acceptable for the 600 to 899 range.
- **Controls pane:** no segmented control. Prompt, Model, Sampling become three stacked sections with section headers (`.subheadline.semibold`), a single scroll view, dock pinned to the bottom of the pane as a floating glass-backed group (the Generate control is the same size, width fills the pane minus 32).
- **Well pane:** the well fills the pane (margin 24, radius 28). The image fits with 24pt padding. Status line below the well. Batch strip above the status line when applicable. Tap opens the viewer as `fullScreenCover` (immersive) rather than a push.
- **Choice lists** (model, sampler) open as `popover` (360 x 480) anchored to the row on iPad regular, instead of a pushed list.
- **Pointer and keyboard:** `.hoverEffect(.lift)` on Generate and chips, right click opens the same context menus, shortcuts in section 7.5.
- **Orientation:** portrait iPad (834 wide) uses the 600 to 899 row; the controls pane never goes under 360.

### 4.4 History

**Purpose:** the session's queue and results. "Session" means everything this device generated or the server's recent history for this connection (read from `/history`, merged with the local cache).

**Structure:** `NavigationSplitView`.
- Compact width (iPhone, narrow iPad): the sidebar column is the list and the detail pushes the viewer (collapsed stack behavior). Tab bar hides when the viewer is pushed (`toolbarVisibility(.hidden, for: .tabBar)`).
- Regular width: two columns. Sidebar column 360 (list); detail column is the viewer shown inline (chrome as the viewer's own bottom bar; no dismiss).

**List (large title "History" in Newsreader, `.searchable` over prompt text):**

1. **Queue section** (only while any run is running or waiting; section header "Queue", footer none). One row per run:
   - Leading 40pt tile: running = circular progress ring (3pt stroke, `Spark`, track `Linen`) with the percentage in `.caption.monospacedDigit()`; waiting = position number in `.body.monospacedDigit()` on `Linen`.
   - Title: one-line prompt, `.subheadline`. Subtitle: "Running, step 14 of 28" or "Waiting" (`.footnote`, `Ink3`).
   - Trailing: `xmark.circle.fill` button (`InkOff`), 44pt target, cancels (or stops, for the running one).
   - Row fill `Vellum`; running row has `ClayWash` fill and the ring.
   - Swipe trailing: "Cancel" (`xmark`, destructive style without confirmation; the run is cheap to redo).
   - Lost runs (server restarted) show a `WarnWash` row with "Run lost" and a "Retry" button.
2. **Results section** (header "This session", count in `Ink3`; later sections by day when older than today):
   - Row height 88: 72pt thumbnail (radius 14, aspect fill, `Linen` while loading), 2-line prompt `.subheadline`, meta `.footnote` `Ink3` ("832 x 1216, 28 steps, 4.2 s"), a "Temp" badge (`.caption2`, `ClayWash` capsule, `ClayText`) when the file is a preview-only output.
   - The newest finished row gets a 600ms `ClayWash` fade from full to none when it arrives, so a result landing while you scroll is noticed without a toast.
   - Toolbar: a `Menu` (`ellipsis.circle`) with "View as" (List, Grid; `list.bullet`, `square.grid.2x2`) and "Clear session list" (`trash`, confirmation, local only). Grid mode is a `LazyVGrid(columns: [.adaptive(minimum: 110)], spacing: 4)` with square-cropped 8pt-radius cells and no captions.
3. **Pull to refresh:** `.refreshable` reloads `/queue` and `/history`.
4. **Empty state:** `ContentUnavailableView` with Display M "Nothing here yet" (custom label font), description "Images you generate appear here." (`.body`, `Ink2`), action "Go to Studio" (bordered, `ClayText`). Search empty uses the system `ContentUnavailableView.search`.
5. **Row interactions:** section 7.3.

### 4.5 Viewer

A pushed destination (iPhone: from Studio and History; iPad History: inline detail). iPad Studio presents it as `fullScreenCover`.

**Transition:** the source (well image or list thumbnail) is `matchedTransitionSource(id:in:)`; the viewer uses `.navigationTransition(.zoom(sourceID:in:))`. The system provides interactive swipe-down dismissal. Under Reduce Motion the system falls back to a fade.

**Chrome (all system):**
- Background: black. `containerBackground(.black, for: .navigation)`. This is the one place pure black is correct.
- Nav bar: inline, system back chevron, centered title is the date (`.footnote`, e.g. "Today 4:12 pm"). Trailing: `info.circle`.
- Bottom bar (`ToolbarItemGroup(placement: .bottomBar)`, glass): Save to Photos (`square.and.arrow.down`), Share (`square.and.arrow.up`, a `ShareLink`), Reuse settings (`arrow.counterclockwise`), Delete (`trash`, only when the server helper reports installed, and only for files this app generated).
- Tap on the image toggles all bars (`toolbarVisibility`) over 200ms. Chrome auto-hides never; it is user toggled.

**Image view:** a `UIScrollView` wrapped in a `UIViewRepresentable` for true pinch physics. Minimum scale 1 (aspect-fit), maximum 8x, double-tap toggles fit and 3x about the tap point, content is `UIImageView` using `kCGImageSourceCreateThumbnailAtIndex` downsampling to the Settings image size cap (section 4.6). Show the cached thumbnail instantly, then crossfade (200ms) to the full image when decoded.

**Paging:** a horizontal `ScrollView` with `scrollTargetBehavior(.paging)` over the session's results. While the current page is zoomed above 1x, the outer scroll is disabled (`scrollDisabled`).

**Live item:** when opened during a run from Studio, the first page is the "live run" page. It shows the same developing preview treatment as the well (section 5) at full width, with the progress line at the bottom, and swaps to the final image in place. Bottom bar items are disabled until the final arrives.

**Info sheet** (`info.circle`): `.sheet` with detents `[.medium, .large]`, drag indicator visible, parchment background. Content:
- Display M "Details" is not shown; the sheet starts with the prompt: `.body`, selectable, with a "Copy" button (`doc.on.doc`, swaps to `checkmark` for 1.6s on tap).
- Negative prompt, same style, `Ink2`.
- A `Grid` of facts, label `.footnote` `Ink3`, value `.body.monospacedDigit()`: Model, Sampler, Scheduler, Steps, CFG, Seed (mono, with copy), Size, Workflow, Time, Storage (Saved or Temp).
- LoRAs with strengths if any.
- Buttons at the bottom: "Reuse exact settings" (clay capsule, 52pt), "Reuse with a new seed" (`Linen` capsule, `Ink`).

**Save to Photos:** `PHPhotoLibrary.requestAuthorization(for: .addOnly)` on first tap. Saves the original file data. Success: button symbol swaps `square.and.arrow.down` to `checkmark` (`.contentTransition(.symbolEffect(.replace))`) for 1.6s, success haptic. Denied: an `alert` "Photos access is off" with "Open Settings" and "Cancel". Failure: inline banner at the top of the viewer.

**Delete:** `confirmationDialog` anchored to the button: "Delete from the server?" message "This removes the image from ComfyUI. This can't be undone." Destructive "Delete image", cancel. After delete the viewer moves to the next page (or pops if none), warning-style haptic.

### 4.6 Settings

`Form` (inset grouped) in a `NavigationStack`, large title "Settings" (Newsreader). Background `Parchment` with `scrollContentBackground(.hidden)`, rows on `Vellum`. Section headers in the sentence-case style from section 3. On iPad regular width the form is centered and capped at 640pt (readable width).

| Section | Row | Control | Detail |
|---|---|---|---|
| **Server** | Active server | Navigation row, `server.rack`, name + URL (`.footnote.monospaced()` `Ink3`), status glyph | Opens Connect sheet |
| | ComfyUI | Static | Version, GPU name, "VRAM 4.1 / 24 GB" (`monospacedDigit`) |
| | Server file helper | Static, trailing status | Installed: `checkmark.seal.fill` `Ok` + version. Not installed: `minus.circle` `Ink3`. Unknown (offline): "Not checked". Footer: "The helper lets this app delete images it generated. It is installed from Comfy Studio on your Mac." Delete actions appear only when installed. |
| **Generation** | Live preview | `Picker` (menu): Automatic, Fast color, Sharp (TAESD), Off | Maps to `auto`, `latent2rgb`, `taesd`, `none` sent as `extra_data.preview_method`. Footer under the picker: "Sharp previews need TAESD decoders on the server. Without them, Automatic shows basic color previews." |
| | Image outputs | Single-select list, 3 rows with subtitles | **Follow the workflow**: "Runs each workflow as written." **Always save**: "Previews are saved to the server's output folder." **Preview only**: "Nothing is saved; images are temporary and cleared when ComfyUI restarts." |
| | Image size limit | `Picker` (menu): 2048 px, 4096 px, Original | Longest edge when downloading and decoding images for viewing. Default 4096. Footer: "Save to Photos always uses the original." |
| **Prompt** | Tag suggestions | `Toggle` | Danbooru tags from the server |
| | Insert tags with | `Picker` (segmented): Spaces, Underscores | Visible when suggestions are on |
| **Storage** | Image cache | Value in mono ("148 MB"), "Clear" button (`ClayText`) | Confirmation dialog; clears the thumbnail and image cache, not the server |
| **About** | Version, build | Static | |
| | Acknowledgements | Navigation row | Lists Newsreader (SIL OFL) and other licenses |

There is no appearance row. Light and dark follow the system trait. Haptics follow the system haptic setting; there is no in-app haptics toggle.

---

## 5. The live preview moment

The one place the app is allowed to be theatrical, and even here it is quiet: nothing bounces, nothing scales, and the image itself is never decorated.

### 5.1 Presentation

- **Stage:** the well (section 4.3.1). The frame for the image has the target aspect from the first moment of the run, so the layout never shifts.
- **Frame source:** the binary WebSocket preview events (JPEG, PNG, or WebP; 8-byte header already stripped by the shared decoder). Decode off the main thread with ImageIO, hand the `CGImage` to a `UIImageView` hosted in the SwiftUI well. Do not publish every frame through `@Published` state; push frames to the layer view directly and publish only progress and phase.
- **Scaling:** `contentMode = .scaleAspectFit`, `layer.magnificationFilter = .linear`, `minificationFilter = .trilinear`. Low-resolution latent previews are upscaled 4x to 8x; the soft interpolation is the look.

### 5.2 States

| State | Visible | Detail |
|---|---|---|
| Idle, no result | Dashed frame | 1.5pt dashed stroke `white.opacity(0.18)` (dark well) at the target aspect, radius 10. Centered Display M "Your next image appears here" in `OnWell`, `.footnote.monospacedDigit()` size label "832 x 1216" in `OnWellDim` below the frame. |
| Idle, with result | Last image | Fits the frame, radius 10. |
| Queued, no frame | Dashed frame + `clock` | Caption "Waiting in the queue" in `OnWellDim`. |
| Running, no frame yet | Frame + spark | `sparkle` 28pt `Spark`, `.symbolEffect(.breathe)` repeating; caption: current node title or "Waiting for the first preview" (`OnWellDim`). Progress line indeterminate (sweep, 1.2s `easeInOut`, repeats) until the first `progress` event. |
| Developing | Live frames | Section 5.3. Tag "Preview" top trailing. |
| Settling | Final image | Section 5.4. |
| Stopped | Last frame, held | Opacity 0.75, saturation 0.8, blur 8 (animated 600ms `easeInOut`). Caption "Stopped at step 14". Next run replaces it. |
| Failed | Last frame, held | Same hold, plus the status line error. |

### 5.3 Developing: frames and progression

- **Frame arrival:** each new frame cross-dissolves over the old one in 120ms (`UIView.transition(with:duration:options:.transitionCrossDissolve)` with `.allowUserInteraction`). Frames that arrive faster than 120ms apart coalesce: keep only the newest. Never queue frames.
- **Softening:** while developing, apply a Gaussian blur to the frame view with radius `r = 8 * (1 - p)` points, where `p = step / maxSteps`. If the decoded frame is already at least 60% of the display pixel width (high-fidelity previews such as TAESD), `r = 0`. Animate radius changes with `.linear(duration: 0.4)`.
- **Saturation:** `0.8 + 0.2 * p`, same animation. Desktop uses 0.85 at the start of settle; 0.8 reads better against the dark well.
- **Progress line:** width follows `p`, animated `.linear(duration: 0.2)` per update, matching the desktop 200ms progress.
- **Spark:** not shown once the first frame is up.
- **Step readout:** in the well the status line carries the step count. In the full-screen viewer, where there is no status line, the "Preview" tag reads "Step 14" instead.
- **Haptics:** none during development. A buzzing phone while an image forms would ruin it.

### 5.4 Completion handoff

1. The `executed` event arrives. The last preview frame stays on screen; the view never goes blank.
2. The final image is fetched (`/view`, downsampled to the size cap) and decoded off-thread.
3. On decode: the final image cross-fades over the last frame in **420ms** with `timingCurve(0.16, 1, 0.3, 1)`, while blur goes to 0 and saturation to 1 over **500ms** `easeOut`. This is the desktop "settle" (blur 6 to 0, 0.8s) tightened for a smaller stage.
4. At the start of the cross-fade: `.success` haptic (suppressed when the app is not active; coalesced to one per 1.5s so a queue of runs does not machine-gun). The progress line fades out over 200ms. The status line changes to "Done" with the elapsed time. The tag "Preview" fades out.
5. The new item appears at the top of History and is registered as the Studio selection. The well image is `matchedTransitionSource` for the viewer, so tapping it opens with the zoom transition continuously from where the image sits.
6. If the viewer is open on the live page, the live page swaps in place to the final image with the same cross-fade, then the bottom bar items enable.
7. With **Auto** on and the queue empty, the next run starts immediately; the well goes back to Running state with the previous result held until the first frame of the new run arrives (hold look: 600ms to blur 8, saturation 0.8, opacity 0.75, then replaced by the first preview). No flash of the dashed placeholder.

### 5.5 Leaving Studio mid-run

`tabViewBottomAccessory` (enabled only when a run is active and the selected tab is not Studio; use `tabViewBottomAccessory(isEnabled:)` if the SDK exposes it, otherwise render nothing when inactive). Contents, one row, 56pt:
- 40 x 40 live preview thumbnail (radius 8, the same coalescing frame view, no blur).
- Title `.subheadline.semibold` "Developing", subtitle `.caption.monospacedDigit()` `Ink3` "14 of 28".
- A 2pt `Spark` progress line along the bottom edge of the accessory.
- Trailing `stop.fill` button (44pt) that stops the run (rigid impact haptic).
- Tap the body: switches to the Studio tab.
- On completion: the thumbnail cross-fades to the final image and the title becomes "Done" for 2.5s, then the accessory hides (220ms). With `tabBarMinimizeBehavior(.onScrollDown)` the system moves it inline into the collapsed bar.

### 5.6 Reduce Motion

- No blur ramp, no saturation ramp, no breathing spark (static `sparkle`).
- Frames swap instantly (no cross-dissolve) under Reduce Motion.
- Completion: plain 200ms cross-fade, no settle blur.
- Progress line still animates width (it is information, not decoration) but without the indeterminate sweep: indeterminate state shows a static 30% segment.
- Zoom transition: system fade fallback.

### 5.7 Motion tokens (carried over from `--motion-*`)

| Token | Value | Use |
|---|---|---|
| fast | 120ms | Press feedback, frame cross-dissolve, chip insert |
| ui | 220ms | Show/hide dock, banners, collapse and expand cards, status line text swap |
| reveal | 320 to 420ms | Well resize, size changes, settle cross-fade |
| ease-out | `timingCurve(0.16, 1, 0.3, 1)` | Reveals, settle |
| ease-press | `timingCurve(0.2, 0.8, 0.2, 1)` | Press and release |
| layout | `.smooth(duration: 0.32)` | Any layout change SwiftUI animates |
| snappy | `.snappy(duration: 0.25)` | Toggles, segmented content swaps |

Rules: no `.bouncy`, no spring with overshoot, no scale-up entrance animations. Everything above respects Reduce Motion by dropping to opacity-only or instant.

---

## 6. Components

### 6.1 Generate control (dock)

**Composition:** one clay capsule with two zones, plus a separate Auto circle.

```
 ┌──────────────────────────┬──────┐   ┌──────┐
 │  ✧  Generate             │ ×4 ⌃⌄│   │  ⟳   │
 └──────────────────────────┴──────┘   └──────┘
        Generate zone         count      Auto (52 circle)
```

- Height 52, corner capsule. Fill `Clay`. Text and symbols white. Content `.headline`.
- **Generate zone:** `sparkle` (17pt) + "Generate", centered in the remaining width, 8pt gap. Min width 140.
- **Count zone:** 72pt wide, separated by a 1pt inset line `white.opacity(0.2)`. Shows `×4` in `.body.monospacedDigit()` plus `chevron.up.chevron.down` (`.caption2`, 75% white). Tapping opens a `Menu` with an inline `Picker`: 1, 2, 3, 4, 6, 8, 12, 16. Selection haptic.
- **Top highlight:** a 1pt inside stroke at the top edge, `white.opacity(0.22)` fading over 12pt, and a soft drop shadow (`ink.opacity(0.18)`, y 1, radius 2; dark mode `black.opacity(0.4)`). This is the clay feel.
- **Pressed:** fill `ClayPressed`, scale 0.98, 120ms `ease-press`. No scale overshoot on release.
- **Disabled:** fill `Linen`, text `Ink3`, count divider `RuleStrong`. No opacity-only disabling. Disabled reasons: offline, workflow has conversion issues, no prompt in a workflow that requires one. The reason is exposed as the accessibility hint and in the status line.
- **Running:** the control becomes **Stop**.
  - Fill changes to `Ink` (light `#1B1A17`, dark `#F1EDE3`), text to `Parchment`; the label is `stop.fill` + "Stop".
  - A `Clay` progress fill runs from the leading edge to `p` of the Generate zone, 200ms `.linear`. The count zone remains tappable and shows remaining queued count `×3` (changing it changes the next batch).
  - Transition from Generate to Stop: label and fill cross-fade over 220ms with `contentTransition(.interpolate)`; no resize.
  - Long press opens a menu: "Stop this run" (`stop.circle`), "Stop and clear queue" (`xmark.circle`, destructive).
- **Auto circle:** 52pt, `glassEffect(.regular.interactive())` in a circle. Symbol `arrow.triangle.2.circlepath` 20pt `Ink2`. On: `glassEffect(.regular.tint(Clay.opacity(0.35)))`, symbol `ClayText`, `symbolEffect(.rotate)` while a run is active (Reduce Motion: static). Toggle haptic: selection.
- **Hit areas:** the full capsule zones, not just glyphs.
- **Dynamic Type:** section 8.

### 6.2 LoRA card

```
┌────────────────────────────────────┐
│ ▸ aesthetic_v3.safetensors     (●) │  header 52: name (.headline, middle truncation), Toggle (tint ClayText)
│                                    │
│ Model                       0.80   │  .footnote Ink3 label, mono value
│ ───────────●───────────────        │  Slider, tick at default (1.0) and 0
│ Text encoder                1.00   │
│ ───────────────●───────────        │
└────────────────────────────────────┘
```

- `Vellum`, radius 20, padding 16, internal row gap 12.
- Header: name (tap opens the LoRA choice list), `Toggle` with `labelsHidden`, aligned trailing. Name uses `Ink` when on, `Ink3` when off.
- Strength rows: label `.footnote` `Ink3` on the left, value `.footnote.monospacedDigit()` `Ink2` on the right (tap to type, `.decimalPad`), slider beneath. Range -2 to 2 (or the workflow's), step 0.05, default value from the workflow. Use the iOS 26 slider tick API to mark the default and zero; if it differs in the shipping SDK, drop the ticks and keep the haptic (section 7.4).
- Off state: sliders collapse out (220ms `.snappy`, opacity + height), card shrinks to header height. Matches desktop "off hides strengths".
- Toggle: selection haptic. The "off" value is the per-workflow `bypassed` list; it is not a zero strength.
- Context menu on the card: "Reset strength" (`arrow.counterclockwise`), "Copy name" (`doc.on.doc`).
- VoiceOver: card is `accessibilityElement(children: .contain)`; the toggle reads "aesthetic v3, LoRA, on".

### 6.3 Segmented controls

- **Native `Picker(.segmented)`** everywhere: Studio tab switch, seed mode, tag insert style, Settings. No custom segmented control. The iOS 26 control has a Liquid Glass thumb; do not restyle it.
- Option text is short (max 10 characters at default size). If an option set is wider than the container at the current Dynamic Type size, switch to a `Menu` (picker style `.menu`) automatically via `ViewThatFits`.
- Selected state has no custom tint; the system draws it.

### 6.4 Prompt editor and tag suggestions (touch)

**Editor:** a `UITextView` in `UIViewRepresentable`, not `TextEditor`, because tag suggestions need the caret range and exact replacement. (`TextEditor` with selection in iOS 26 is acceptable only if verified to give reliable token ranges.)

- Font: `.body` with `lineSpacing(2)` (via paragraph style), `Ink`, tint `ClayText` (caret and selection), `autocorrectionType = .no`, `autocapitalizationType = .none`, `smartQuotesType = .no`, `smartDashesType = .no`, spell check off. Inset 0 (the card provides the padding).
- Auto-grow: height follows content between the min height and 40% of the screen, then scrolls.

**Suggestion model:** token = text between the previous comma (or start) and the caret, trimmed. Search starts at 2 characters. Ranking and the CSV are the shared pure logic from `tags.ts`. Up to 12 results.

**Touch presentation: keyboard suggestion strip.** An `inputAccessoryView` hosting a SwiftUI strip, 44pt tall, `Parchment` fill (not glass; the keyboard is not glass), pinned to the top of the keyboard:

```
 ┌───────────────────────────────────────────────┬────┐
 │ ● long hair  1.2M │ ● long hair ribbon 3k │ …  │ ⌄  │
 └───────────────────────────────────────────────┴────┘
```
- Chips in a horizontal `ScrollView` (no indicators), 8pt gaps, 12pt leading inset, snap to leading edge on new results. Chip height 36, capsule, `Vellum` fill, 12pt horizontal padding.
- Chip content: a 7pt category dot (`TagGeneral`, `TagCopyright`, or `Ink3`), tag text `.subheadline` `Ink` (with the matched prefix `.semibold`), post count `.caption2.monospacedDigit()` `Ink3` ("1.2M", "3k").
- Trailing fixed 44 x 44 button: `keyboard.chevron.compact.down` (`Ink2`) to dismiss the keyboard.
- Tap a chip: replaces the token with the tag (spaces or underscores per Settings), appends ", " when the caret was at the end, moves the caret after it, selection haptic, chip strip updates to empty. Duplicate tags already in the prompt are shown with `Ink3` text and a `checkmark` and still insertable.
- When there are no suggestions the strip shows only the dismiss button (the bar stays so the keyboard height does not jump).
- Strip updates with a 150ms debounce; results swap without animation.

**Hardware keyboard presentation: caret popover.** When a hardware keyboard is attached (the strip is not shown by iOS), show the desktop tag popover as a SwiftUI popover anchored to the caret rect: `Lift` fill, radius 14, max width 320, max 6 rows of 44pt, padding 4. Rows: dot, tag, count right-aligned. Keys: up/down move, Return or Tab accepts, Escape dismisses. The selected row has a `Linen` fill and a 2pt `Ink` leading bar (as the desktop palette rows do).

**Long text:** no counter, no limit. Pasted text strips rich formatting.

### 6.5 Sliders and numeric rows

**Slider row anatomy** (min height 64):
- Line 1: label (`.body`, `Ink`) left, value right (`.body.monospacedDigit()`, `Ink2`). Tapping the value turns it into an inline text field (`.numberPad` or `.decimalPad`), selects all, shows a keyboard "Done" toolbar item; committing clamps to the range and snaps to the step.
- Line 2: `Slider(value:in:step:)`, tint `ClayText`, full width, 8pt below the label row.
- Steps: 1 to 150 (workflow range), step 1. cfg: 1 to 30, step 0.5. LoRA strengths: step 0.05. Denoise: 0 to 1, step 0.01.
- Accessibility: `accessibilityAdjustableAction` increments by one step; large increments with the rotor-friendly `accessibilityValue` including units ("28 steps", "cfg 7.0").

**Seed row:**
- Value: `.body.monospaced()`, `lineLimit(1)`, `minimumScaleFactor(0.7)`, selectable (long press shows "Copy"). Tap to edit (`.numberPad`).
- A lock glyph (`lock.fill`, `.caption`, `Ink3`) precedes the value when mode is Fixed or +1.
- Trailing: dice button, `dice` 22pt, 44pt target, rolls a new random seed now. Rigid impact haptic at light intensity (0.6). It switches mode to Fixed only if the mode was Random and the user then edits the number manually; the dice alone never changes the mode.
- Below: `Picker(.segmented)` with "Random", "Fixed", "+1 each run".
- Footer text in `.footnote` `Ink3` under the picker, 4pt gap: "A new seed every run." / "Uses this seed every run." / "Adds one to the seed after each run."

**Choice rows (model, VAE, sampler, scheduler, LoRA name):**
- Row: title `.footnote` `Ink3`, value `.body`, trailing `chevron.up.chevron.down` for menus or `chevron.right` for pushed lists.
- Rule: 10 options or fewer opens a `Menu` with an inline `Picker` (checkmark on the current value). More than 10 pushes (compact) or presents a popover (regular) `ChoiceListView`: `.searchable`, a `List` grouped by folder prefix when names contain `/` or `\`, each row name `.body` (middle truncation) plus size or type `.footnote` `Ink3` when known, checkmark `checkmark` in `ClayText` on the current one. Choosing dismisses with a selection haptic.

### 6.6 Cards

- Fill `Vellum`, radius 20, no stroke, no shadow. Padding 16.
- Used by: prompt, negative prompt, model row group, LoRA, sampling group, connect form.
- Section labels live outside the card, 8pt above it, `.subheadline.semibold` `Ink2`.
- In inset-grouped Settings the system card is used with `listRowBackground(Vellum)`.

### 6.7 Empty states

Use `ContentUnavailableView` with a custom label: the title is Newsreader Display M (not the default SF), description `.body` `Ink2`, icon omitted unless useful. Add an action only when there is something to do.

| Place | Title | Description | Action |
|---|---|---|---|
| History, no results | Nothing here yet | Images you generate appear here. | Go to Studio |
| History, search empty | System search empty state | | |
| Studio well, idle | Your next image appears here | (size label) | none |
| Model tab, no LoRAs | (omitted) | | |
| Connect, no saved servers | (hero is the empty state) | | |
| Studio, no workflow loaded | No workflow yet | Choose a workflow from the menu above. | Choose workflow (opens the title menu) |

### 6.8 Offline banner and connection states

**Banner:** a `safeAreaInset(edge: .top)` row inside Studio and History (not a window-level overlay), margins 16, height 44, radius 14, 8pt gap below the nav bar. It animates in with `move(edge: .top)` + opacity, 220ms.

| State | Fill | Content |
|---|---|---|
| Reconnecting | `WarnWash`, text `WarnInk` | `ProgressView` small + "Reconnecting to {name}". Retry backoff: 1s, 2s, 4s, 8s, then every 15s while the app is active. No button; the cause is transient. |
| Offline | `WarnWash`, text `WarnInk`, left border 3pt `Fault` | `wifi.slash` + "Can't reach {name}" + trailing "Retry" text button (`ClayText`). |
| Access denied | same | `lock.slash` + "Access needs your attention". Trailing "Details" → Connection popover. |
| Server busy / restarting | same | "ComfyUI is restarting". |

While in these states: Generate shows the disabled style and its accessibility hint explains why; controls stay editable; History shows cached items; the Studio status line reads "Not connected" with a `Fault` dot glyph that also changes shape (`wifi.slash`).

On returning to the app after backgrounding (the WebSocket is dead): show Reconnecting immediately, reconcile with `/queue` and `/history`, and drop any "running" runs that no longer exist as "Run lost" rows.

### 6.9 Error presentation

| Error | Presentation |
|---|---|
| Run failed or node error | Status line turns into `exclamationmark.triangle.fill` + "Run failed" + "Details". Tapping opens a `.sheet` (detents `.medium`, `.large`, parchment): Display M "Run failed", the node title and id in `.subheadline.monospaced()`, the server's message in a selectable `.footnote.monospaced()` block on `Linen` (radius 14, padding 12), "Copy error" (symbol swaps to `checkmark`), "Close". Error haptic when the failure arrives. |
| Validation error on submit (missing model, invalid value) | Same sheet, titled "Can't run this workflow", with a list of problem controls. Each row is a button that scrolls to that control and focuses it (dismisses the sheet). |
| Image failed to load | Thumbnail shows `photo` glyph on `Linen` with a tiny `exclamationmark.circle.fill`; viewer shows "Couldn't load this image" with a "Try again" button. |
| Save to Photos denied | `alert` with "Open Settings". |
| Delete failed | Inline banner at the top of the viewer, `Fault` accent. |
| Anything needing a decision | `alert` or `confirmationDialog`. Never an alert for information. |

### 6.10 Native replacements: stock beats custom

| Need | Use | Not |
|---|---|---|
| Tab navigation | `TabView` + `Tab`, `.sidebarAdaptable` | Custom rail or tab bar |
| Lists with swipe | `List` + `swipeActions` | `ScrollView` + custom drag |
| Pickers | `Picker` (`.menu`, `.segmented`, `.navigationLink`) | Custom dropdowns |
| Toggles | `Toggle` | Custom switch |
| Sliders | `Slider` | Custom track and thumb |
| Search | `.searchable` | Custom field |
| Confirmation | `confirmationDialog`, `alert` | Custom dialogs |
| Share | `ShareLink` | Custom sheet |
| Details | `.sheet` with detents | Custom drawers |
| Haptics | `.sensoryFeedback` | `UIFeedbackGenerator` instances unless needed |
| Zoom/pan | `UIScrollView` wrapper | `MagnifyGesture` + manual pan |
| Text editing | `UITextView` wrapper | `TextEditor` (no reliable caret range) |
| Progress | `ProgressView`; custom capsule only for the well and Generate fill | |
| Multi-pane iPad | `.sidebarAdaptable`, `NavigationSplitView`, `.inspector` | `HStack` hacks (except Studio's controls/well pair, which is a fixed `HStack`) |

---

## 7. Interaction and gestures

### 7.1 Tap targets

44 x 44 minimum for every control, including list thumbnails and small glyph buttons (extend with `contentShape`). Slider thumbs use the system size. Chips are 36pt tall with 8pt of surrounding touchable gap (the scroll view padding makes it effectively 44).

### 7.2 Gesture map

| Surface | Gesture | Result |
|---|---|---|
| Well | Tap | Open viewer (live page when running) |
| Well | Long press | Context menu (image as preview): Save to Photos, Share, Copy prompt, Reuse settings |
| Well | Horizontal swipe | Previous/next batch image |
| Generate | Tap | Run (or Stop when running) |
| Generate | Long press while running | Menu: Stop this run, Stop and clear queue |
| Run count | Tap | Menu of counts |
| Auto | Tap | Toggle |
| Controls | Vertical scroll | Scroll; keyboard dismisses interactively |
| Slider value | Tap | Type a value |
| LoRA name | Tap | Choice list |
| LoRA card | Long press | Context menu |
| Tag chip | Tap | Insert |
| History row | Tap | Open viewer (push, zoom) |
| History row | Swipe leading | Reuse settings (full swipe performs) |
| History row | Swipe trailing | Delete (destructive, last), Save to Photos |
| History row | Long press | Context menu with image preview: Reuse settings, Copy prompt, Save to Photos, Share, Delete |
| Queue row | Swipe trailing | Cancel |
| History | Pull down | Refresh |
| Viewer | Single tap | Toggle chrome |
| Viewer | Double tap | Toggle fit / 3x at tap point |
| Viewer | Pinch / pan | Zoom 1x to 8x |
| Viewer | Swipe down at 1x | Interactive dismiss (system zoom transition) |
| Viewer | Swipe left/right at 1x | Previous/next result |
| Tab bar | Scroll content down | Minimize tab bar (and accessory goes inline) |

No horizontal swipe between control tabs, no shake-to-undo, no edge-swipe conflicts (the system back gesture stays intact in pushed screens).

### 7.3 History swipe actions in detail

- **Leading, full-swipe enabled:** `Reuse` (`arrow.counterclockwise`, tint `ClayText`). It loads the run's prompt and parameters into Studio, switches to the Studio tab, and shows the status "Settings from history loaded" for 2.5s. If the stored workflow differs from the active one, the workflow is switched too.
- **Trailing:** `Delete` (`trash`, `.destructive`) then `Save` (`square.and.arrow.down`, tint `Ink2`). Full swipe is **not** enabled on Delete. Delete confirms via `confirmationDialog` only when the helper is installed (it deletes from the server). Without the helper, Delete reads "Remove" and only removes the row from the local list (no confirmation, it is reversible by pull to refresh).
- Save runs the Save to Photos flow; the row flashes `ClayWash` once on success.

### 7.4 Haptics

All via `.sensoryFeedback` unless noted. Never haptic during preview development.

| Event | Feedback | Notes |
|---|---|---|
| Tap Generate | `.impact(flexibility: .soft)` | |
| Stop pressed | `.impact(flexibility: .rigid)` | |
| Run complete (app active) | `.success` | Max one per 1.5s |
| Run failed | `.error` | |
| Connection check all green | `.success` | Once |
| Connection check failed | `.error` | Once |
| Connection lost while in the app | `.warning` | Once per loss |
| Toggle (LoRA, Auto, Settings) | `.selection` | System toggles already do this; do not double it |
| Slider integer / step crossing | `.selection` | Only when the value actually changes, throttled to 20 per second; none on release |
| Slider crosses default or zero | `.impact(flexibility: .rigid, intensity: 0.6)` | |
| Tag inserted | `.selection` | |
| Run count / menu choice | `.selection` | |
| Dice (seed roll) | `.impact(flexibility: .rigid, intensity: 0.6)` | |
| Save to Photos success | `.success` | |
| Delete performed | `.warning` | |
| Reuse settings | `.impact(flexibility: .soft)` | |

### 7.5 Keyboard handling

- **Prompt focus:** well collapses to a 72pt strip; dock hides; suggestion strip is the input accessory; the scroll view scrolls so the caret line sits at least 24pt above the strip. The prompt card is the scroll anchor (`scrollPosition`, `anchor: .center`).
- **Dismiss:** interactive scroll dismissal, the strip's `keyboard.chevron.compact.down`, tapping the status line, or the Done toolbar item in numeric keyboards. Tapping outside any field does not dismiss (it would fight sliders).
- **Numeric fields** (`.numberPad` has no decimal): use `.decimalPad` for cfg and strengths; both have a keyboard toolbar item "Done" (bold) on the trailing edge.
- **Return key:** newline in prompts; `Go` in the server address; `Done` in single-line numeric fields.
- **iPad / hardware keyboard shortcuts** (`keyboardShortcut`, shown in the iPad shortcut overlay): ⌘Return Generate or Stop, ⌘. Stop, ⌘1 Studio, ⌘2 History, ⌘3 Settings, ⌘R Reuse settings (viewer), ⌘S Save to Photos (viewer), ⌘F search in History, Escape closes viewer and popovers.

---

## 8. Accessibility

### 8.1 Dynamic Type

- All text uses text styles. Layout is tested at every size from Extra Small to AX5.
- **Studio, AX sizes (`dynamicTypeSize.isAccessibilitySize`):**
  - Well height drops to a fixed 180pt (never proportional), then 120 at AX4 and AX5. Tap still opens the viewer for a proper look.
  - The segmented picker becomes a `Menu` button spanning the width: "Prompt, tab 1 of 3" with `chevron.up.chevron.down`.
  - The dock stacks vertically via `ViewThatFits`: Generate pill full width, then a row of count and Auto below. Dock height grows; the scroll area keeps a bottom inset equal to the dock height.
  - LoRA cards and slider rows stack label above value above slider; values never truncate (wrap to a second line).
  - Seed value allows two lines at AX sizes (no minimum scale factor).
- **Caps (the only places):** the status line and the Generate label are capped at `.accessibility2`, because they sit in fixed-height chrome; the full text is always available via VoiceOver and the Details sheet. The nav bar title scales with the system.
- **History rows:** at AX sizes the thumbnail moves above the text (vertical row), thumbnail 120pt.
- **Tag strip:** chips grow to 44pt tall and the strip to 52pt at AX sizes.
- Newsreader text uses `relativeTo` and scales; titles wrap rather than truncate.

### 8.2 VoiceOver

| Element | Label | Value / hint / traits |
|---|---|---|
| Well (idle) | "Preview" | Value "No image yet". Hint "Double tap to open." |
| Well (running) | "Preview, developing" | Value "Step 14 of 28, 50 percent". Trait `updatesFrequently`. Progress announced via `AccessibilityNotification.Announcement` only at 25, 50, 75 percent, not per step. |
| Well (result) | Truncated prompt (first 100 chars) | Value "832 by 1216, done". Actions: "Open", "Save to Photos", "Share", "Reuse settings". |
| Run complete | | Announcement "Image ready" (queued behind, never interrupting). |
| Generate | "Generate" | Value "{n} images". Hint "Starts a run." Disabled hint explains the reason ("Not connected"). |
| Stop (same control) | "Stop" | Hint "Stops the current run." Trait `startsMediaSession` is not used. Actions: "Stop and clear queue". |
| Run count | "Images per run" | Value "4". Adjustable. |
| Auto | "Auto" | Toggle value on/off. Hint "Queues another run when the queue is empty." |
| Connection button | "Server connection" | Value "Connected to {name}" / "Reconnecting" / "Offline". |
| Slider | "{label}" | Adjustable, value with units |
| Seed | "Seed" | Value the number read as digits; separate "Roll a new seed" button; segmented mode announced as "Random, selected". |
| Tag chip | "{tag}" | Value "{count} posts". Hint "Inserts this tag." Suggestion count announced when it changes ("5 tag suggestions"), debounced. |
| LoRA card | "{name}, LoRA" | Toggle inside; sliders labeled "{name} model strength" |
| History row | Prompt + "832 by 1216, 4.2 seconds" | Actions mirror swipe actions (VoiceOver uses `accessibilityAction`). |
| Queue ring | "Run {n}" | Value "Running, 50 percent" / "Waiting, position 2" |
| Connection check rows | "{title}, {state}" | Failed state includes the cause and fix text. |

Focus order in Studio: nav title, connection button, well, status line, tab control, controls, dock. After a failed connection test, focus moves to the first failed row. After a run fails, focus moves to the status line.

### 8.3 Other accessibility settings

- **Reduce Motion:** section 5.6. Also: banners fade instead of sliding, the segmented content swap is instant, and `symbolEffect` rotations stop.
- **Reduce Transparency:** system glass becomes solid; our content layer is already solid.
- **Increase Contrast:** High Contrast color slots (section 2.1) plus 1pt `RuleStrong` card strokes.
- **Differentiate Without Color:** every color-coded state also changes the glyph shape (connection button, check rows, tag categories use the text, not the dot, as the carrier).
- **Bold Text:** honored by system fonts.
- **Button Shapes:** honored for text buttons (the system adds underlines).
- **Voice Control:** every control has a short visible or spoken name ("Generate", "Stop", "Seed", "Roll seed").
- **Switch Control / full keyboard access:** all gestures have button equivalents (swipe actions mirrored in context menus; viewer paging has next/previous in the accessibility actions).
- **Tap targets in the viewer:** the bottom bar buttons are standard bar items (44pt).

---

## 9. What we deliberately drop for v1 mobile

| Dropped | Why |
|---|---|
| Command palette (⌘K) | Touch has menus, tabs, search and shortcuts. iPad gets keyboard shortcuts instead. |
| Graph editor and graph viewer | Large, read-only on desktop already, poor on a phone. |
| Workflow import, save to server, save recipe, recipes | Write-back and file safety rules stay a desktop concern. The mobile app only reads workflows and runs them. |
| Workflows page, workflow management | Replaced by the title menu in Studio. |
| Gallery page, "Import server history", favorites, compare mode | History covers the session; favorites and compare need more space and are not in scope. |
| Surround picker, theater/full-screen window mode | One neutral well; the viewer is the full-screen mode. |
| Reference images / image inputs | Needs a `PhotosPicker` flow and upload handling; first candidate for v1.1. |
| Server page: model browser, hardware dashboard, VRAM meter | Reduced to the connection popover and the Settings Server rows. |
| SSH start/stop/restart ComfyUI | No `ssh` on iOS. |
| Appearance picker, custom accent | System trait only. |
| Tab "edited since last run" clay dot | Not possible on the native segmented control. |
| Multi-window and multiple scenes | iPad multitasking is supported through resizing, not additional scenes. |
| Live Activities, Dynamic Island, widgets, notifications, Shortcuts / App Intents | The WebSocket does not survive backgrounding, so out-of-app progress needs push infrastructure the server does not have. Candidates for v1.1: a "Generate again" App Intent and a Home Screen widget. |
| Per-user cache size setting | Fixed policy plus a "Clear" button. |
| Resizable columns, drawers, hover affordances | Replaced by system idioms. |

---

## 10. Assumptions to confirm

1. **Workflows.** Studio controls come from the workflow chosen in the title menu (same conversion logic as desktop). Mobile v1 does not edit, import or save workflows.
2. **"Image size cap"** is treated as a download and decode limit for viewing (longest edge, 2048, 4096, Original). If the intent was a cap on generated dimensions, it belongs as a maximum on the Size controls in the Sampling tab instead.
3. **Demo workspace** stays as the "Try the demo" path on the Connect screen (good for App Review and first-run).
4. **Newsreader** is bundled as a single static instance (about 100 to 150 KB). If the app size or licensing review objects, switch Display roles to `.fontDesign(.serif)` (New York) with the same sizes and tracking; nothing else changes.
5. **iOS 26 API names to verify at implementation:** `tabViewBottomAccessory(isEnabled:)`, `tabBarMinimizeBehavior`, `scrollEdgeEffectStyle`, slider tick content, `glassEffect` tint and interactivity. Fallbacks: no accessory (the Studio status is the only live indicator), ordinary bars, no ticks, `Material` for the Auto circle.
6. **Haptics policy:** system haptics setting is the only switch. If testers find the slider haptics noisy, drop the per-step selection feedback first.
