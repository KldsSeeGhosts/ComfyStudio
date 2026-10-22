# Comfy Studio design spec: Apple pro app, Anthropic materials

This replaces `invoke-anthropic-spec.md` (parchment studio). The app now reads as a native Mac pro app (Pixelmator Pro, Photos, Xcode) with a neutral, Cursor-like palette: untinted grey surfaces, hairline edges, monochrome controls, Crail clay only while a run is live, and a serif for calm moments. Dark is the primary theme; light must be equally finished.

Scope: presentation and structure. `useStudio`, `client`, `cache`, `workflows`, `demo`, `types`, Rust, Tauri, the network allowlist and the write rules stay unchanged. Every control maps to existing `Studio` state or actions.

## 1. Principles

1. **Native before novel.** Use the shapes people know from macOS: a sidebar, a unified toolbar, an inspector, grouped inset lists, segmented controls, sheets and popovers. No web-app chrome (banners, hero headers, card grids for settings).
2. **Clay means live.** `--accent` appears only while the server is working: progress lines, the running tile and queue row, the developing spark and queue counts. Generate is the primary button (`--strong-bg`), switches, slider fill and the focus ring are monochrome (`--control-on`, `--focus-ring`), selection is neutral (`--fill-3`), and edited or unsaved dots use `--text-3`.
3. **Translucent fills, not borders.** Controls and selections are drawn with `--fill-1..3` and half-pixel edges. Separators are `--separator`. Avoid boxing content that a separator or spacing can group.
4. **The image well carries no hue.** `--well` is neutral in both themes so warm chrome never tints color judgment.
5. **Serif is for calm moments only.** `--font-serif` (New York on Mac, Source Serif 4 elsewhere) for empty states, offline and first-run headlines. Everything else is the UI face.
6. **Quiet motion.** Respond to actions (open, expand, confirm) in 120 to 320ms with `--ease-out`. No entrance animations on page content. The developing preview is the one memorable moment.
7. **Copy:** sentence case, plain verbs, no em dashes, no all-caps labels, no middle dots, no arrows appended to buttons. Join metadata with commas.

## 2. Tokens

All in `src/styles/tokens.css`. Use only these names in new CSS. The `--parchment`, `--ink`, `--rule` family at the bottom of that file are temporary aliases for unconverted styles and will be removed.

| Token | Role |
|---|---|
| `--surface-sidebar` | Sidebar, source lists and inspector (`#F7F7F7` / `#141414`) |
| `--surface-window` | Toolbar and content background (`#FFFFFF` / `#181818`) |
| `--surface-raised` | Composer, grouped lists, cards that must lift (`#FFFFFF` / `#1F1F1F`) |
| `--surface-overlay` | Popovers, sheets, menus |
| `--well`, `--well-ink` | Neutral image surround and text on it |
| `--fill-1/2/3` | Hover, pressed and track fills, neutral selection |
| `--separator`, `--separator-strong` | Lines |
| `--text-1..4` | Primary, secondary, tertiary, disabled |
| `--control-bg`, `--control-edge`, `--control-shadow` | Push buttons and pop-up buttons |
| `--field-bg`, `--field-edge` | Text fields |
| `--control-on`, `--control-knob` | Switches that are on and slider fill (monochrome) |
| `--strong-bg`, `--strong-text`, `--strong-hover` | Primary button |
| `--accent`, `--accent-hover`, `--accent-soft`, `--accent-text`, `--accent-wash`, `--on-accent`, `--focus-ring` | Clay |
| `--ok`, `--warn`, `--fault`, `--warn-wash`, `--warn-ink`, `--warn-line`, `--fault-wash` | Status |
| `--r-xs 4`, `--r-s 6`, `--r-m 8`, `--r-l 12`, `--r-xl 16` | Radii: kbd and tags, small fills, tiles, groups and popovers, sheets and the composer |
| `--shadow-1`, `--shadow-pop`, `--shadow-sheet` | Lifted rows, popovers, sheets |

Dark values live under `:root[data-theme='dark']`, never in a `prefers-color-scheme` query.

## 3. Type

`--font-ui` is SF Pro on Mac and Inter elsewhere. Sizes follow macOS:

| Use | Size/line, weight |
|---|---|
| Captions, kbd, tile meta | 11/14, 400 to 500 |
| Callout, secondary rows, field labels | 12/16, 400 to 500 |
| Body, controls, buttons | 13/18, 400; buttons 500 |
| Headline (section and group titles) | 13/18, 600 |
| Prompt text | 14/21, 400 |
| Title 3 (sheet and page section titles) | 15/20, 600 |
| Title 2 (page titles in content, detail names) | 17/22, 600, -0.01em |
| Serif headline (empty, offline, first run) | 22/28 serif, 500 |

Numbers in columns use `font-variant-numeric: tabular-nums` (`.num`).

## 4. Shared controls (in `src/styles/base.css`)

- `.button` 28px push button; `.primary` slate/ivory; `.accent` clay (Generate only); `.ghost`; `.danger`; `[aria-pressed='true']` neutral fill.
- `.icon-button` 28px, transparent until hover.
- Fields are 28px with a 7px radius. Focus is a 3px clay halo.
- `.segmented` is a recessed track whose pressed or selected child is raised. Use it for any small set of exclusive choices.
- `.switch` (Apple proportions, clay when on), `.status-dot`, `.search-input`, `kbd`.
- `.result-tile`, `.media-placeholder`, `.tile-star`, `.media-tag`, `.tile-caption` for media everywhere.
- `.empty-state` (serif headline, icon tile, one action).

**Grouped inset list (System Settings pattern).** Use it for forms, server facts and settings:

```
.group  (surface-raised, radius 12, 0.5px edge)
  .group-row  (min-height 40, padding 8 14, label left, control right, separator between rows inset 14)
```

Page-specific files define their own group classes on top of these tokens.

## 5. Shell

```
┌──────────────┬────────────────────────────────────────────────┬──────────────┐
│ ● ● ●        │ ◧  Light studies ▾      [ ✦ Developing 5/28 ▬ ] │  ⌕  ☆  ◨     │ 52 unified toolbar
│ Studio       ├────────────────────────────────────────────────┼──────────────┤
│ Gallery      │  Fit 100%   title, meta            ↺ ⇩ ☆ ⤢ 🗑  │ Model        │
│ Workflows    │ ┌────────────────────────────────────────────┐ │ Size         │
│              │ │           neutral well, image              │ │ Sampling     │
│ Workflows    │ └────────────────────────────────────────────┘ │ Output       │
│  SDXL        │  ▢ ▢ ▣ ▢ ▢   filmstrip: queue, session          │ All inputs   │
│  Anima       │ ╭────────────────────────────────────────────╮ │              │
│              │ │ Describe the image…                        │ │              │
│ ● My server  │ │ Negative   Auto  ×1             [Generate] │ │              │
│ ⚙            │ ╰────────────────────────────────────────────╯ │              │
└──────────────┴────────────────────────────────────────────────┴──────────────┘
   228                         fluid                                  296
```

- **Sidebar** (`--surface-sidebar`): Studio, Gallery, Workflows; then the workflows for this server (switch with one click); then a footer with the server status (opens Server) and Settings (opens the Settings sheet, ⌘,). In demo mode the footer says so and offers to leave. Collapsible.
- **Unified toolbar** (`--surface-window`, drag region): sidebar toggle, the window title (workflow name with a menu on Studio, page name elsewhere), a centered activity capsule (status, step, progress line, queue count; click for the queue popover), then search (⌘K), save and the inspector toggle.
- **Studio**: the image viewer with a quiet viewer bar, a filmstrip of queued and session results, the prompt composer docked under it (Generate is the composer's send button), and the inspector on the right with grouped, collapsible sections.
- **Settings** is a sheet, not a page.
- Narrow windows: the inspector becomes an overlay below 1100px, the sidebar becomes an overlay below 860px, and phones (under 600px) get a bottom sheet for the inspector.

## 6. Pages

- **Gallery** (Photos): a quiet filter bar (search, Favorites, workflow, media, date, tile size, import history) and an edge-to-edge grid of tiles with small captions. No boxed cards.
- **Workflows** (Shortcuts and Finder): a source list of workflows on the left (rows with a glyph tile, name and meta) and a detail pane on the right (title 2 name, description, chips, actions, conversion notes as a warn block, controls overview as a grouped list).
- **Server** (System Settings): grouped inset lists for Connection, ComfyUI service, Hardware and Models, under a short page header with the connection state.
- **Settings sheet**: a narrow category list on the left (Connections, Appearance, Generation, Storage, Demo) and grouped lists on the right.
- **Dialogs** are sheets (`--surface-overlay`, radius 16, `--shadow-sheet`). The command palette works like Spotlight: a large field, grouped results, a neutral selected row. Result detail puts the image on the well with a metadata inspector beside it.
