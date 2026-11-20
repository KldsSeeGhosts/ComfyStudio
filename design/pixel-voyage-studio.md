# Pixel Voyage for Comfy Studio

This design is historical. The current desktop specification is [Comfy Studio redesign](studio-redesign.md).

Status: the design spec for the Rune app (`crates/comfy-studio-rune`). Implementers follow
this file and raise conflicts instead of improvising.

Comfy Studio is an image feed with a prompt bar, in the manner of Grok Imagine and
Midjourney. The identity is a night harbour: a deep navy canvas, a coral accent, a sparse
starfield, the pixel sailboat mark and the pixel wordmark. Everything else is soft and quiet.

Priorities, in order: the images, then the prompt, then everything else. When a control is
rarely touched, it moves behind one click.

## 1. Tokens and the component kit (`src/theme.rs`, `src/ui.rs`)

- One continuous canvas. `Palette.bg` and `Palette.panel` are the same colour, so the title
  strip, the rail and the page have no seams. `card` is one step lighter and `deep` one step
  darker. `line` is a faint hairline.
- `ink`, `muted` and `faint` are three type levels: ink for reading, muted for secondary
  text, faint for labels and hints.
- No hard frames and no offset shadows. `t.floating(el)` is the floating surface: `card`
  fill, a 1 px hairline and `t.soft_shadow()`. `t.framed` and `t.outlined` are hairline
  borders kept for older call sites.
- Radii: `R_SM` 8 for controls, `R_MD` 12 for tiles, cards and popovers, `R_LG` 22 for the
  composer.
- Type is Inter for all chrome and copy, Source Serif 4 for page titles and the greeting.
  Pixel type (`Type::PX`, `Type::PX_WORDMARK`) is for three things only: the wordmark,
  numeric readouts during a live run, and the art.
- Coral means act or live: Generate, the selected tile ring, focus, live progress. Brass
  means needs you: unsaved edits, queued counts, favourites. Sea means connected or done.
- `src/ui.rs` is the one component kit: `button` (`Primary`, `Secondary`, `Ghost`,
  `Danger`; `Sm`, `Md`), `icon_button`, `chip`, `badge`, `pixel_switch` (a rounded switch),
  `section_label`, `keycap`, `card_surface`, `toast_stack`. Labels are sentence case.
- Every colour comes from `Palette`, so the light theme works everywhere.

`src/shortcuts.rs` is the single chord table. `format_chord` renders a chord for the
platform, and keycaps come from `ui::keycap`.

## 2. Window

```
┌────────────────────────────────────────────────────────────────────────────┐
│ ⛵ Comfy Studio            Anima Portrait ⌄ •          [App|Graph] ● 16/24  _ □ × │
│ ▌✎                                                                         │
│  ▣   ┌──────┐ ┌──────┐ ┌──────┐ ┌──────┐ ┌──────┐                          │
│  ⑂   │ live │ │      │ │      │ │      │ │      │      the feed            │
│  ▦   │      │ └──────┘ │      │ └──────┘ │      │                          │
│  ▭   └──────┘          └──────┘          └──────┘                          │
│                  ╭──────────────────────────────────────╮                  │
│  ⌕               │ prompt                               │                  │
│  ☾               │ model  3:4  × 1  ⚙               (↑) │                  │
│  ⚙               ╰──────────────────────────────────────╯                  │
└────────────────────────────────────────────────────────────────────────────┘
```

### Title strip (44 px, transparent, no border)

- Leading: the boat mark and the pixel wordmark, clear of the macOS traffic lights.
- Centre: the current workflow as a quiet button with a chevron and a brass dot for unsaved
  edits. It opens the workflow switcher.
- Trailing, before the Windows caption buttons: the App mode / Node graph switch on the
  Studio page, then the activity chip. Idle is a sea dot. Live is a coral dot, "16/24" in
  pixel type and the queue count. Offline is a danger dot and "Offline". Pressing it opens
  the queue popover, whose job list scrolls while its actions stay in view.
- Below 1180 px the workflow name truncates sooner and the switch reads "App" and "Graph".
- The whole strip is a drag region.

### Rail (56 px, canvas colour, no border)

Page buttons from the top: Create, Gallery, Workflows, Models, Server. The active page has a
`card` pill, an ink icon and a coral bar on its leading edge. At the bottom: command
palette, theme toggle, settings.

### Workflow switcher

A floating panel under the workflow button: the workflow list with source badge, unsaved
dot, rename and close, a `+` for a new tab, and the server card. It opens from the button
or Ctrl/Cmd+B and closes on Esc, an outside press, or a pick. It mounts above the page's own
overlays.

## 3. Studio (App mode)

### Feed

A scrolling masonry grid of result tiles, newest first, edge to edge with 24 px side padding
and 12 px gaps. Columns follow the pane width: about 3 at 920 px, 5 at 1440 px, 8 at
2560 px. The feed mounts the newest 96 results; a last tile opens the Gallery for the rest.

- A tile is the image at its own aspect ratio (clamped between 0.45 and 2.4), radius
  `R_MD`, no frame. The selected tile has a coral ring and shows the prompt line and the
  action pill: favourite, reuse prompt, reuse all inputs, variations, use as input, open
  detail, delete.
- Press selects. Double press, or the expand action, opens the detail view for that tile.
  Left and Right move the selection and scroll it into view.
- Live and queued runs are the first tiles. The live tile shows the developing preview, a
  1 px coral scan line and a pill with the step count in pixel type. Double press opens it
  full screen.

### Composer

One floating pill (`t.floating`, `R_LG`, at most 760 px wide), 20 px above the bottom of
the pane, over the feed. The feed fades out under it and keeps enough bottom padding to
scroll clear.

1. Tag suggestions as soft pills above the text while typing.
2. The prompt, Inter 16 px, one to six rows.
3. The negative prompt as a second field labelled "Avoid", shown when it is switched on or
   has text.
4. One row of ghost buttons: Model, Aspect, Count, Settings. Trailing: Stop with the queue
   count while anything runs, and the round coral Generate button.

Settings is one popover: Steps and CFG, Seed, LoRAs, Pinned controls, switches for Negative
prompt, Auto queue and "Select new images as they finish", then "All controls" (the Tune
drawer) and "Interrupt and generate". Number editors snap to the control's step and range.

### Empty state

With no results and nothing queued, the greeting ("What shall we paint tonight?" at night,
"What shall we paint today?" by day), a one-line hint and the composer sit in the centre of
the page. The composer moves to the bottom when the first run starts.

### Tune drawer

A sheet from the trailing edge with every control of the workflow. Esc or an outside press
closes it. Nothing in it is needed for the common path.

## 4. Detail view (`viewer.rs`)

A modal over the whole window. The image is fitted on the left with chevrons at its edges.
The info column on the right (340 px, 280 px below 1100 px) holds the full prompt, the
negative prompt, the recorded parameters and file name, and the actions: Reuse prompt, Reuse
all inputs, Prompt text only, Seed only, Make variations, Use as input image, Favourite,
Delete. During a followed live run the image is the preview and the column is hidden.

## 5. Other pages

A serif title, sentence-case section labels and `card_surface` cards. The Gallery uses the
same frameless tile and masonry as the feed, with search, filters and compare. Delete is
offered only where `StudioApp::can_delete_result` allows it.

## 6. Motion

Panels and drawers use Rune's springs. The scan line and step readouts are stepped. Reduced
motion removes twinkle, shimmer and the scan line animation.

## 7. What must not change

Network rules, the allowlist, write rules and every behaviour in `AGENTS.md`. Test keys used
by `main.rs` tests (`studio-app-mode`, `generate-button`, `workflow-tabs-bar`,
`node-graph-page`, `graph-node-5`, `gallery-page`, `workflows-page`, `manager-page`,
`server-page`, `fullscreen-viewer`, `filmstrip`, `image-well`, `prompt-composer`,
`positive-prompt-field`) keep existing on the matching element.
