# Pixel Voyage for Comfy Studio

Status: the finalized design spec for the Rune app (`crates/comfy-studio-rune`). It replaces
`apple-pro-spec.md` for that app. Owner of design decisions: the orchestrator. Implementers
follow this file and raise conflicts instead of improvising.

Comfy Studio joins Shina and the CPA dashboard: a night harbour drawn in flat pixel art, with
reading text left clean. The reference implementation is Shina (`D:\AiStack\refs\shina`,
especially `docs/ui/pixel-voyage.md`, `src/ui.rs`, `src/brand.rs`, `src/pixel_icons.rs`).
Borrow its patterns and code freely; it is the same author's Rune app.

Priorities, in order: the image, then the prompt, then everything else. Beauty and ease of use
beat feature density. When a control is rarely touched, it moves behind one click.

The Studio layout is Grok Imagine / Midjourney style: a full stage, a floating composer,
inline quick-chips, and a slide-over Tune drawer. There is no permanent right inspector.

## 1. Tokens and the component kit (`src/theme.rs`, `src/ui.rs`)

- `StudioTheme.p: Palette`: `bg` (window, sidebar, top bar), `panel` (main pane), `card`
  (composer, menus, cards), `deep` (image well, logs), `ink`, `muted`, `faint`, `line`,
  `frame`, `field_line`, `shadow`, `slider_fill` (neutral slider tracks, never coral),
  `coral` (+`coral_bg`, `on_coral`), `brass` (+`on_brass`), `sea` (+`sea_bg`), `danger`
  (+`danger_bg`), `ok`, `warn`, scene colours `sky_top`, `sky_bottom`, `star`, `water`,
  `water_deep`, `crest`.
- `ink` / `muted` / `faint` are three distinct type levels: ink for reading, muted for
  secondary text, faint for ids, hints and section labels.
- Older fields (`live`, `well`, `ok`, ...) map onto the palette and are `#[allow(dead_code)]`
  until Wave 1 removes them. Prefer `t.p.*` in new code.
- `Type::PX` (11 px Departure Mono, tabular), `Type::PX_LABEL` (11 px, tracked, used
  UPPERCASE), `Type::PX_BIG` (22 px), `Type::TITLE`, `Type::HERO`, `Type::HEADING` (Source
  Serif 4), `Type::BODY`, `Type::LABEL`, `Type::SMALL`, `Type::PROMPT` (Inter).
- `t.framed(el)`: 2 px frame + hard 2/2/0 shadow, for pressable or floating things.
  `t.outlined(el)`: 1 px frame, for informative chips. No blur shadows anywhere. Radii 4 to 6.
- `pixel_icons::*` (24 grid Pixelarticons, `pub static`): use them for every icon. `icons.rs`
  keeps only glyphs Pixelarticons lacks (draw those on the same 2-unit grid).
- `brand::boat`, `brand::distant_sail`, `brand::pixels(night)`: the sailboat mark.

`src/ui.rs` is the one canonical component kit. Use its builders instead of drawing local
copies: `button` (variants `Primary`, `Secondary`, `Ghost`, `Danger`; sizes `Sm`, `Md`),
`icon_button`, `chip`, `badge` (`Neutral`, `Live`, `Ok`, `Warn`, `Danger`), `pixel_switch`,
`section_label`, `keycap`, `card_surface`, `toast_stack`. Everything takes `&StudioTheme`
and a generic `S`, so the module has no `crate::state` import.

Coral means "act / live": Generate, the selected-row marker, focus, live progress, the
selected thumbnail, an open or active chip. Brass means "needs you" (queued count, warnings,
favourites). Sea means "working / connected / done". Sliders, switches-off, cards and all
other chrome stay ink, muted, faint, frame and `slider_fill`.

Pixel type is for chrome only: section labels, counts, chip values, step timers, keycaps,
status words, the wordmark. Never for prompts, workflow names, body copy or errors.

### Toasts

`toast_stack` floats bottom-right. A toast is a `card` with a 4 px tone accent bar on its
leading edge (sea for info, ok for success, danger for error), the message in `Type::SMALL`,
an optional coral outlined action button (`ToastAction`), and a `x` close. Nothing else in
the app draws its own toast.

### Shortcuts

`src/shortcuts.rs` is the single table (`all_shortcuts`) of every chord, grouped for the
sheet. `format_chord` renders a chord for the platform: `mod` is `⌘` on macOS and `Ctrl+`
elsewhere, `alt` is `⌥` / `Alt+`, `shift` is `⇧` / `Shift+`, `enter` is `↵`. Keycaps come
from `ui::keycap`, which calls `format_chord`. Windows never shows a `⌘` glyph.

## 2. Window

The app draws its own titlebar (`rune::Titlebar::new(44.0)`, set in `main.rs`). On Windows
Rune draws the minimize, maximize and close buttons at the trailing edge; on macOS the
traffic lights sit at the leading edge. Read `cx.chrome_insets()` and keep clear of
`leading` and `trailing`. Mark empty parts of the bar with `.window_drag()`.

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ [▤] ⛵ Comfy Studio │ Studio  Gallery  Workflows  Server │ ● Step 16/24 ▮▮▮▯ │ ⌕ ☾ │ _ □ × │  44 px, bg
├────────────┬─────────────────────────────────────────────────────────────────┤
│ WORKFLOWS 3 + │                                                              │
│▌SDXL Studio│                       stage (starfield)                          │
│ Anima      │                 ┌─────────────────────┐                          │
│ Flux       │                 │      the image      │ ◀ results rail           │
│            │                 └─────────────────────┘   (vertical, right)      │
│ RECENT     │        ┌─────────── composer deck ───────────┐                   │
│ ...        │        │ prompt ...                          │                   │
│ ┌────────┐ │        │ [Model▾][1024²][28 steps][CFG 6.5]… [Generate ⌘↵] │     │
│ │● Server│ │        └─────────────────────────────────────┘                   │
│ └────────┘ │                                                                 │
│ ~~sea~~~~~ │                                                                 │
└────────────┴─────────────────────────────────────────────────────────────────┘
```

### Top bar (44 px, `p.bg`, 1 px `line` below)

- Leading: sidebar toggle, the boat mark (22 px tile from `brand::pixels`) and the wordmark
  "Comfy Studio" in `Type::PX_BIG` scaled to fit (Shina's brand row).
- Page tabs: Studio, Gallery, Workflows, Server, in `Type::LABEL`. The active tab gets ink
  text and a 2 px coral underline flush with the bar's bottom edge. App mode and Node graph
  become a small two-segment pixel switch shown only on the Studio page, next to the tabs.
- Centre: the activity chip. Idle: a sea dot and "READY" (`PX_LABEL`). Live: coral dot,
  "STEP 16/24" and an 8-block pixel progress bar; click opens the queue popover. Offline:
  danger dot and "OFFLINE" with a Start action when a launcher is set.
- Trailing (before the caption buttons): command palette (search glyph), theme toggle
  (moon/sun), settings. No other buttons.

### Sidebar (`p.bg`, 236 px, collapsible)

- `WORKFLOWS` label with count and a `+` (new tab). Rows: icon, name (Inter), source chip in
  `PX` (`STARTER`, `SERVER`, `RECIPE`). Selected row: `card` fill and a 3 px coral bar on the
  leading edge (Shina's `[aria-current]`). Unsaved edits: a brass dot.
- `RECENT` label: the last 6 results as 28 px pixel-framed thumbnails in a grid.
- Footer: a framed server card (status dot, server name, "Connected, 7.0 / 24 GB" or
  "Offline", Start button when offline) and below it the pixel sea strip (Shina's
  `sh-sea-img`: two water bands with crest dashes, 27 px tall), drawn with fills.

## 3. Studio (App mode)

The layout adapts between 920 px and 2560 px window widths. Controls live on the composer
deck and in the Tune drawer.

- Below 920 px the sidebar collapses to icons only and the results rail becomes a bottom
  filmstrip.
- 920 to 1440 px: the standard layout shown below.
- Above 1440 px the stage stays centred and the composer stops growing at 880 px; extra
  width is starfield, not bigger controls. Up to 2560 px the results rail can widen to 96 px
  and thumbnails to 72 px; nothing else stretches.

### Stage

- Fills the pane on `p.panel` with a sparse pixel starfield (3 px squares in `faint`,
  `frame` and one `brass`, a few twinkling with stepped opacity; static under reduced motion).
  Day theme: no stars, a soft `sky_bottom` tint.
- The image sits centred in a `framed` box (2 px frame, hard shadow) on `p.deep`, fitted. The
  frame turns coral while a run is live. Double click or F opens full screen.
- Over the image's top-left corner on hover: a `PX` meta chip ("1024×1024 · 6.2 S"); top-right
  on hover: favourite, reuse prompt, full screen, as pixel icon buttons on `card`.
- Empty state (no results): a pixel harbour scene (sky gradient bands, stars, crescent moon,
  the boat from `brand::boat` scaled ×4 on the sea strip) in a framed banner, under it a
  `Type::HERO` line "What shall we paint tonight?" (day: "What shall we paint today?") and a
  one-line hint "Write a prompt below and press Generate."
- Live: the developing preview replaces the image; a 1 px coral scan line steps down the
  frame with the progress; under the frame a 24-block pixel progress bar with
  "STEP 16 / 24 · 4.1 S" in `PX`.

### Results rail

A vertical strip on the stage's trailing edge, 76 px wide, scrolling: queued runs first (a
`coral_bg` tile with the boat glyph and "LIVE" or a brass "QUEUED"), then results, newest on
top. Thumbnails 60 px, `outlined`; the selected one gets a 2 px coral frame. A small
"N MORE" chip at the end opens the Gallery. Selecting uses `select_result`.

### Composer deck

A `framed` card (`p.card`, radius 6), centred, max 880 px wide, floating over the bottom of
the stage with 16 px margin. Focus turns its frame coral (Shina's composer).

1. Tag suggestions: a row of pixel chips above the text when typing (existing behaviour).
2. The prompt (`Type::PROMPT`, 2 to 6 rows, grows). Negative prompt: a second field revealed
   by the "−" chip, with a `PX_LABEL` "AVOID" prefix.
3. The chip row. Each chip is `ui::chip`: 28 px tall, 1 px `line` border, a `PX` value;
   coral border and `coral_bg` fill when its popover is open or the value is active. Click
   opens a popover editor anchored to it:
   - Model (checkpoint name, shortened): popover with a searchable list.
   - LoRAs ("2 LORAS"): popover listing each LoRA with an on/off switch, a strength slider
     and remove, plus "Add LoRA" with search.
   - Size ("1024×1024"): popover with aspect tiles (1:1, 3:4, 4:3, 16:9, 9:16) drawn as
     pixel rectangles, and width/height fields.
   - Steps ("28 STEPS"), CFG ("CFG 6.5"): popover with a slider and a number field.
   - Seed ("RANDOM" / "FIXED 4208" / "+1"): segmented control and number field.
   - Pinned controls appear as extra chips in the same style.
   - "TUNE" chip (wrench icon) opens the Tune drawer.
   Trailing: batch count "×1" stepper chip, Auto queue toggle (loop icon, coral when on),
   and Generate.
4. Generate: `ui::button` with `ButtonVariant::Primary` (the framed 2 px coral treatment),
   `on_coral` text "Generate" and a `ui::keycap("mod+enter")` keycap; pressed state
   translates 2/2 and drops the shadow. While live it becomes "Stop" (danger frame) showing
   the queue count.

### Tune drawer

A sheet that slides in from the trailing edge over the stage (360 px, `p.card`, `framed`),
dismissed with Esc or clicking outside. Groups use `ui::section_label` headers (no coral
dash): MODEL, LORAS, SIZE, SAMPLING, OUTPUT (image output mode, live preview), PINNED, ALL
INPUTS. Rows are a label, the node title in `faint` `Type::SMALL`, and one compact editor
(slider for numbers with range, select for enums, `ui::pixel_switch` for booleans). Sliders
use `slider_fill` for their track. The pin toggle is a small pixel pin, visible on hover and
when pinned. Nothing in the drawer is required for the common path.

## 4. Full screen viewer

Keep the behaviour (`viewer.rs`). Restyle: `p.deep` backdrop with the starfield, the image
fitted with no frame, the bottom control capsule `framed` on `card` with pixel chevrons,
"3 / 12" in `PX`, a FOLLOW pixel switch, close. The top progress becomes a 24-block pixel bar
with "STEP 16 / 24". "New image" is a brass `framed` pill.

## 5. Other pages (CPA dashboard style)

Each page: a `Type::TITLE` heading on the pane, `ui::section_label` headings in `faint` (no
coral dash), content in `ui::card_surface` cards.

- Gallery: masonry-like grid of `outlined` tiles, the selected one coral-framed; hover shows
  a `PX` caption. Filter chips at the top (ALL, FAVOURITES, SAVED, TEMP). Detail opens the
  full screen viewer.
- Workflows: cards with a pixel graph glyph, name, node count in `PX`, source chip, Open.
- Server: a hero banner like the CPA dashboard's harbour scene, a lighthouse (the server) with
  its lamp coral when connected, dark when offline, and boats for loaded models drawn from
  `brand::distant_sail`; beside it the connection form and service controls. Below: SYSTEM
  (GPU, VRAM bar in pixel blocks, versions) and MODELS cards.
- Node graph: `p.deep` canvas with a 3 px dot grid in `line`, nodes as `framed` cards with a
  `sea_bg` header, wire colours from `wire_color`.
- Dialogs, palette, popovers, menus: `framed` on `card`, radius 6, titles in
  `Type::HEADING`, keycaps via `ui::keycap`. Switches are `ui::pixel_switch` only: square
  (radius 4, 1 px frame, coral track when on, square thumb).

## 6. Motion

Stepped, not eased, for pixel things: twinkles, the scan line, progress blocks (`steps`).
Panels and the drawer use Rune's springs. Respect reduced motion everywhere: no twinkle, no
scan line animation, instant drawer.

## 7. What must not change

Network rules, the allowlist, write rules and every behaviour in `AGENTS.md`. Test keys used
by `main.rs` tests (`studio-app-mode`, `generate-button`, `workflow-tabs-bar`,
`node-graph-page`, `graph-node-5`, `gallery-page`, `workflows-page`, `manager-page`,
`server-page`, `fullscreen-viewer`, `filmstrip`, `image-well`, `prompt-composer`,
`positive-prompt-field`) keep existing on the matching surface.
