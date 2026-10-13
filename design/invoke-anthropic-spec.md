# ComfyStudio design spec: parchment studio

Reference: `design/invoke-anthropic-reference.html`. Serve the project root and open `/design/invoke-anthropic-reference.html`. Fonts load from `node_modules`. The floating "Reference states" switcher is only for the mockup. Do not build it.

Direction: Invoke's workspace layout (left inspector, central image, right gallery, slim labeled rail) with Anthropic-style polish (warm parchment chrome, dark ink, clear type, one restrained clay accent). It is a dense working tool, not a landing page. Do not use Anthropic or Claude logos, wordmarks, or names in the UI.

Scope: presentation only. `useStudio`, `client`, `cache`, `workflows`, `demo`, `types`, Rust and Tauri stay unchanged. Every control below maps to existing `Studio` state or actions. Nothing new is invented: no layers, inpainting, boards, or canvas tools.

---

## 1. Principles

1. **Warm chrome, neutral image.** All chrome is warm parchment. The image sits in a hue-free well (`#2C2C2C`, `#141414` or `#BDBDBD`, from `settings.surround`) so warm UI never tints color judgement. Chrome never floats over the image except small labels.
2. **Clay means "make" or "live".** Use clay only for Generate, run progress, the running queue row, the rail run badge and the live queue chip. Favorites, selection and focus use ink.
3. **Flat, ruled regions, no cards.** Columns run full height and are separated by 1px rules. Sections inside panels are divided by hairlines, not boxed. Shadows appear only on drawers, dialogs, popovers and toasts.
4. **Serif is scarce.** Newsreader is used only for page titles in the toolbar, stage state headlines (empty, offline), empty-state headlines and the rail monogram. Prompts, captions and metadata use Mona Sans.
5. **Quiet motion.** Color transitions take 120ms. Chevrons rotate in 160ms. Progress width animates linearly over 200ms. Drawers use transform over 180ms. There are no entrance animations. Under `prefers-reduced-motion`, everything is instant.

## 2. Tokens (paste over the `:root` block in `src/styles.css`)

| Name | Hex | Role |
|---|---|---|
| Parchment | `#F2EFE7` | Chrome ground: toolbar, panels, status bar |
| Linen | `#E9E5DA` | Rail, segmented tracks, disabled Generate |
| Vellum | `#FBFAF6` | Fields, buttons, selected segment, dialogs |
| Ink | `#1B1A17` | Text, primary buttons, focus ring, slider fill |
| Kiln clay | `#B5583A` | Generate, progress, live run (white text 4.75:1) |
| Darkroom | `#2C2C2C` | Default image surround (zero hue) |

```css
:root {
  color-scheme: light;
  --parchment: #F2EFE7; --linen: #E9E5DA; --vellum: #FBFAF6; --ink: #1B1A17; --clay: #B5583A; --darkroom: #2C2C2C;
  --ink-2: #4F4B43;   /* secondary text 7.6:1 */
  --ink-3: #6E6959;   /* meta text 4.7:1, never under 11px */
  --rule: #DCD6C8; --rule-strong: #C3BBA9; --hover: #E4DFD2;
  --clay-hover: #A04B30; --clay-text: #9A4529; --clay-wash: rgba(181, 88, 58, .12);
  --ok: #3E7B52; --warn: #8F5E10; --fault: #A82E2A; --warn-wash: #F3E6C8;
  --surround-dark: #141414; --surround-light: #BDBDBD;
  --sans: 'Mona Sans Variable', ui-sans-serif, system-ui, sans-serif;
  --serif: 'Newsreader Variable', ui-serif, Georgia, serif;
  --mono: 'JetBrains Mono', ui-monospace, monospace;  /* JSON view and code input only */
  --s1: 4px; --s2: 8px; --s3: 12px; --s4: 16px; --s5: 20px; --s6: 24px; --s8: 32px;
  --r-xs: 3px; --r-sm: 6px; --r-md: 8px; --r-lg: 12px;
  --rail-w: 72px; --toolbar-h: 48px; --band-h: 32px;
  --inspector-w: 344px; --gallery-w: 304px; --stagebar-h: 40px; --status-h: 36px;
  --shadow-pop: 0 1px 2px rgba(27, 26, 23, .08), 0 12px 32px -8px rgba(27, 26, 23, .22);
  font: 450 13px/18px var(--sans); font-variant-numeric: tabular-nums;
  color: var(--ink); background: var(--parchment);
}
```

Delete `--spectrum`, `--sheet`, `--panel-shadow`, `--live`, `--focus`, every `backdrop-filter`, the radial stage gradient, the spectral `.print-frame` border, and the `.nav-badge` gradient.

**Radii by role:** 3px for kbd, thumbnails and tags. 6px for fields, buttons and segments. 8px for rail items, Generate, popovers and dropzones. 12px for dialogs and drawers. The image itself has no radius beyond 2px.

**Type scale (Mona Sans unless noted):**

| Use | Size/line | Weight |
|---|---|---|
| Kbd, tags, rail labels, tile meta | 11/14 | 500 to 540 |
| Field labels, section summaries, meta, status bar | 12/16 | 560 labels, 450 meta |
| Body, controls, buttons | 13/18 | 450, buttons 540 |
| Section titles (h3) | 13/18 | 640 |
| Prompt textarea | 14/21 | 430 |
| Generate label | 14/16 | 640 |
| Dialog title, settings section title | 16/22 | 640 |
| Toolbar page title (Newsreader, opsz auto) | 21/1 | 500, -0.01em |
| Stage/empty-state headline (Newsreader) | 22/28 | 500, -0.01em |

Use sentence case everywhere. No all-caps, no tracked eyebrow labels. Join meta with commas, not middle dots.

**Control states:**

- **Fields:** 32px tall, vellum background, `--rule-strong` border. Hover border `#A79E8A`. Focus-visible: ink border plus `0 0 0 1px var(--ink)`, with no glow. Invalid: `--fault` border plus 1px ring. Numbers are right-aligned.
- **Buttons:** default is vellum with `--rule-strong` border; hover goes to white. `.primary` is ink with parchment text. `.ghost` is transparent with ink-2 text and a `--hover` background on hover. Disabled is transparent with a `--rule` border and ink-3 text, never opacity alone.
- **Segmented controls:** linen track with 2px padding. Selected segment is vellum with a `--rule-strong` border and `0 1px 0 rgba(27,26,23,.06)`. Segment height 26px.
- **Slider:** 3px track with ink fill driven by the existing `--fill`, and a 14px vellum thumb with a 1.5px ink border.
- **Focus:** `:focus-visible { outline: 2px solid var(--ink); outline-offset: 2px }`. Inside `.stage`, the outline color is parchment.
- **Icon buttons:** 32px, or 28px in dense rows. `aria-pressed` gives an ink, filled glyph.

## 3. Layout

```
desktop >= 1440
┌────┬───────────────────────────────────────────────────────────────────────────┐
│ C  │ [demo band 32px, only in demo]                                            │
│    ├───────────────────────────────────────────────────────────────────────────┤
│Stu │ [≡ Light studies ▾ 7 nodes] | Graph  Save recipe      [⌕ Search ⌘K] Queue 0 ● host ▬ 8/24GB ⌨ │ 48
│Wor ├──────────────┬────────────────────────────────────────────┬───────────────┤
│Gal │ Prompt       │ Fit|100%  Compare   title, meta   ↺ ↓ ★ ⤢ ■■■ │ Queue  Clear │ 40
│Ser │ Model        ├────────────────────────────────────────────┤ Session|All|Fav │
│    │ Image  ▾     │                                            │ ▢ ▢ ▢         │
│    │ Sampling ▾   │        neutral image well (surround)       │ ▢ ▢ ▢         │
│    │ All inputs ▾ │            [batch thumbs]                  │ ▢ ▢ ▢         │
│    │[Generate ×1] ├────────────────────────────────────────────┤               │
│Set │ note         │ ● Ready / Developing  step  ▬▬▬  node  Stop │ Open gallery 12 │ 36
└────┴──────────────┴────────────────────────────────────────────┴───────────────┘
 72      344                    flexible (min 520)                     304
```

| Viewport | Rail | Inspector | Stage | Gallery panel |
|---|---|---|---|---|
| ≥1440 | 72px with labels | 344px | fluid | 304px, 3 columns |
| 1200 to 1439 | 72px with labels | 320px | fluid | 252px, 2 columns |
| 900 to 1199 | 72px with labels | 320px | fluid | Overlay drawer from the right, 304px. Opened by a toolbar grid button or ⌘J (`shelfOpen`) |
| 600 to 899 | 56px, icons only; labels become `sr-only` with title tooltips | Overlay drawer from the left, 360px. Opened by a toolbar sliders button or ⌘E (`recipeOpen`) | full | drawer as above |
| < 600 | Bottom tab bar, 60px plus safe area, labels visible, active marker on top edge | Bottom sheet at 82dvh, top radius 12 | full; stagebar shows Compare and actions only; surround and zoom hidden | drawer (full width) |

On phones, a `.mobile-bar` sits between the status bar and the tab bar: `[Edit] [Generate] [×N]` at 40px tall. The toolbar hides the command trigger and shortcut icon there, shows the workflow name without meta, and reduces the connection chip to a dot. The command palette stays available from the queue chip menu and ⌘K.

Drawers use `--shadow-pop` and have no scrim on tablet, plus Escape and a close button. The phone bottom sheet uses a `rgba(27,26,23,.32)` scrim.

## 4. Regions

**Rail (`nav.rail`):**

- Linen background with a right rule.
- Top: a 48px slot holding a 30px ink square with a parchment Newsreader "C". It is a typographic monogram, not a logo, and links to Studio.
- Items: icon 19px over an 11px label, 8px radius.
- Active item: vellum fill, inset `--rule-strong`, and a 3px ink bar on the left edge.
- Order: Studio, Workflows, Gallery, Server, then a spacer, then Settings.
- The run count badge on Studio is clay with white text.

**Toolbar (`header.toolbar`, 48px):**

- Left side on Studio: the workflow switcher (glyph tile, name 13/620, meta "N nodes, N controls" 11px, chevron), a divider, then ghost buttons for Graph and Save recipe.
- Left side on other pages: the page title in Newsreader at 21px.
- Right side: the command trigger (280px at ≥1440, 220px below that, icon only below 1200), the queue chip ("Queue N", clay text when anything is running, toggles the gallery and queue drawer), the connection chip, the gallery drawer toggle below 1200, and the shortcuts icon.
- Connection chip: status dot, then profile name or "Demo workspace", then a 44px VRAM meter with "used / total". The meter is hidden below 1200. Clicking it opens Server.

**Demo band (32px, above toolbar):**

- Warm wash `#F3E6C8`, text `#4A3608`.
- Copy: "**Demo workspace.** Results are labeled SVG illustrations, not generations. No server requests or GPU jobs." plus a "Return to your server" button.
- Short copy below 600px: "Illustrations only, no GPU jobs." with an "Exit demo" button.
- Also mark demo results in the stage with a "Demo illustration" tag at the top right, so it doesn't cover the artwork's own "Demo study N" pill.

**Inspector (left, `aside.inspector`):**

- A scroll area plus a sticky dock. Sections are full-bleed and separated by `--rule`, with 16px side padding.
- Section header: 40px, h3 13/640 on the left, a 12px ink-3 summary on the right, and a chevron on collapsible sections.

Sections, in order:

1. **Prompt** (always open, no chevron). Summary shows the source node, e.g. "Text prompt #2".
   - Positive prompt: textarea at 14/21, min-height 116px, max 320px, resize vertical. Its label is `sr-only` because the section title names it.
   - Negative prompt: labeled, 13/19 in ink-2, min-height 60px.
2. **Reference images**, only when the workflow has them. Each one is a dashed 8px-radius dropzone, 64px tall.
   - Delete the "No reference image input in this workflow" note.
3. **Model**, only when present. These are Sampling-group controls whose key matches `/(ckpt|unet|clip|vae|lora|model)_name/`.
4. **Image** (open by default). Summary is "W × H".
   - Aspect ratios in a fill-width segmented control: 1:1, 4:3, 3:4, 2:3, 16:9, 9:16. Add 2:3, since 832×1216 is the demo and SDXL portrait default. Below 340px, drop the glyphs.
   - Width and height as a two-column pair with "W" and "H" prefixes inside the field.
   - Other Image controls (batch, length, frames) as rows.
5. **Sampling** (open by default). Summary is "{steps} steps, {sampler_name}".
   - Rows use a 92px label column plus a control column. Ranged numbers show a slider plus a 64px number field.
   - Seed is followed by Random / Fixed / +1 each run as a fill segment aligned to the control column.
6. **Pinned controls** (compact rows), only when pinned controls exist.
7. **All inputs by node** (closed by default). Summary shows the count. Node rows are 30px with the `#id` in ink-3.
8. Problems row (`recipe-warning`): warn wash, "N things to review before running", links to Workflows.

**Generate dock** (sticky, top rule, 12px 16px 14px padding):

- `[Generate ⌘↵]` at 44px plus a 72px runs select.
- Generate is clay with white 14/640 text and a translucent kbd.
- While running, the label changes to "Queue another", with "Adds behind the running job" in 11px underneath. An ink-20% fill sweeps the button at the run's percent. The button stays clickable, matching current behavior.
- Disabled: linen background with ink-3 text.
- Note line (12px ink-3): the existing `dock-note` copy, with "N changed" as an underlined ink-2 link that toggles the changes list.

**Stage column:** three grid rows.

- **Stagebar (40px, chrome, bottom rule):** Fit and 100% segment, Compare as a ghost button, a centered title, then icon buttons for Reuse (R), Download, Favorite (F) and Details, then surround swatches (18px squares; selected one gets a 2px parchment plus 1.5px ink ring).
  - Title: strong name plus "W × H, seed N, X.Xs simulated / on the server" in 12px ink-3.
  - Swatches replace the text "Grey/Dark/Light" pills.
  - Actions are disabled with no result. The title is hidden while running.
- **Stage well:** surround color with 24px padding. The image is centered and object-contain with a `1px rgba(0,0,0,.3)` outline and no shadow.
  - A 2px clay progress line runs along the top edge while running.
  - The batch strip sits under the image, inside the well, as 40×52 thumbnails. The active one gets a darkroom gap plus a 1.5px light ring.
  - Small tags (11px, `rgba(20,20,20,.78)`, 3px radius, top right) are used only for "Live preview, step N", "Demo illustration" and "Previous result" in compare mode.
- **Status bar (36px, chrome, top rule, `role=status aria-live=polite`):** dot plus strong state ("Ready", "Developing", "Run complete", "Run failed", "Run stopped", "Not connected"), detail text, a progress track (max 360px, 4px, clay fill) while running, the current node right-aligned in ink-3, and a "Stop Esc" button at 26px.
  - This replaces `DevelopingStrip`. Delete the 40 `frame-cell`s, since the stage already shows the latest preview.

**Gallery panel (right, `aside.gpanel`):**

- **Queue block:** a 40px header with "Queue" and either "✓ Clear" or "N runs".
  - Rows have a 34px percent or position tile (clay wash when running), a one-line prompt at 12.5px, "Running / Waiting (simulated)" in 11px, and a 28px remove or stop button.
  - Lost runs show as warn-wash rows with "Recall recipe" and "Dismiss".
- **Results:** a fill segment for "Session N", "All" and "Favorites", then the thumbnail grid.
  - Grid: 3 columns with 6px gaps, tiles at the 832/1216 aspect, 3px radius, and a darkroom background while loading.
  - The selected tile gets a 2px parchment plus 2px ink ring. Favorites get a dark chip with a parchment star.
- **Footer:** an "Open gallery" ghost button with the total count.

## 5. Stage states (all real; the reference shows result, running with preview, empty, offline and the demo band)

| State | Condition | Stage content | Status bar | Dock |
|---|---|---|---|---|
| Result | `selected` | Image, batch, tags | ok dot, "Run complete", "4.2 s on the server" | Generate |
| Running with preview | `progress.state==='running' && lastPreview` | Latest preview frame, "Live preview, step N" tag, top clay line | live dot, "Developing", "Step N of M", track, node, Stop | "Queue another" with fill |
| Running, no preview yet | running with no frame | Dashed frame at canvas aspect: "Waiting for the first preview", "Step N of M" | as above | as above |
| Empty, connected | no selection | Dashed frame at canvas aspect with size label under it. Headline "Your next image appears here", body, "View latest result" (if any) or "Open server workflows" | "Ready", "Preview frames appear as the image develops" | Generate |
| Offline / connecting / denied | `connection !== 'connected'` | Wifi-off icon. Headline "Can’t reach {name}" / "Finding your studio" / "Access needs your attention". Body (existing copy), a two-row check list (Device network, ComfyUI API), "Retry now" (parchment fill) and "Connection settings" | fault dot, "Not connected" | Disabled, note "Recipe stays editable while offline" |
| Demo | `settings.demo` | Any of the above plus the demo band and a "Demo illustration" tag. Labels read "Simulate run" and "(simulated)" | "Demo, no GPU used" | "Simulate run" |

Stage text sits on the surround, so it uses surround-aware greys: headline `#F2F2F2`, body `#BDBDBD`, and dark text on the light surround. Keep `--on-surround` and `--on-surround-dim`.

## 6. Secondary pages (one system)

- **Shared structure:**
  - The page title lives in the toolbar. Delete the large `page-header` h1 and the slogan paragraphs ("A private workspace…", "One GPU on the tailnet…", "Your ComfyUI graphs, each turned into…").
  - Content sits in `.page-inner` (max-width 1280, padding 16/24/32), starting with a filter or action bar (8px gaps, bottom rule) and a 12px ink-3 count line where useful.
- **Gallery:**
  - Bar: search (max 360px), Favorites toggle, three selects, and the tile size slider (keep it), with "Import server history" pushed right.
  - Grid: contact sheet with `repeat(auto-fill, minmax(var(--size), 1fr))`, 20/14px gaps. Replace CSS columns masonry so tile order stays row-major and predictable.
  - Caption: 2-line prompt at 13/18, meta "workflow, date" at 12px ink-3, and a 28px star.
  - "Load more" is a full-width default button.
- **Workflows:**
  - Left list (300px) of 48px rows: glyph tile, name 13/600, meta "server, 7 nodes". The status is an ok check or a warn-wash chip reading "Needs API export".
  - Right detail: name in Mona 18/640, the source line, chips (3px radius, linen), the action row (Open in Studio as primary ink, Inspect graph, export and remove icons), conversion notes as a warn-wash block, and the controls overview as a ruled table.
  - The import hint is a dashed 8px dropzone.
- **Server:** use the Settings section pattern (260px label column plus content, hairline separators) instead of the `.panel` cards.
  - Connection: form, checks list, privacy note.
  - Hardware: device name 16/640, VRAM meter, `dl` rows.
  - Models: folder select plus search, then a ruled list with a 3px linen extension chip.
- **Settings:** keep the existing 2-column sections. Profiles go in one vellum list box with ruled rows. Surround options are swatch buttons (96×56 swatch plus label; selected gets an ink border plus 1px ring).
- **Dialogs:**
  - Vellum, 12px radius, `--shadow-pop`, `::backdrop` at `rgba(27,26,23,.32)` with no blur. Header is 48px with a 16/640 title.
  - Command palette: 560px wide, 40px search, 36px rows. The selected row gets a linen background with an ink 2px left bar. Group names are 11px ink-3. Kbd on the right.
  - Result detail: neutral stage on the left (surround), 360px parchment metadata on the right.
    - Prompt at 14/21 in Mona, not serif.
    - Facts as `dl` rows.
    - "Reuse exact settings" in primary ink. "Reuse with a new seed", "Use as reference", Download and Favorite as default buttons.
    - "Remove from this device’s gallery" as a fault-colored text button.
  - Graph view: linen canvas, node cards in vellum with a `--rule-strong` border and 6px radius, links at 1.5px `#A79E8A`. The executing node gets a 3px clay left border; the selected node gets an ink 2px ring.
- **Error notice:** fixed bottom-right, 360px, vellum, `--shadow-pop`, 3px `--fault` left border, title 13/640.
- **Toast:** ink background with parchment text, 8px radius, bottom center above the status bar.

## 7. JSX changes mapped to modules

Keep existing class names where a restyle is enough (`.button`, `.icon-button`, `.control`, `.result-tile`, `.queue-row`). Mockup `.btn` = `.button` and `.icon-btn` = `.icon-button`. New wrapper classes are listed per module.

**`App.tsx`**
- Root becomes `<div className="app" data-demo>` with grid columns `var(--rail-w) 1fr`. Children:
  - `<nav className="rail">`: monogram plus the `NAVIGATION` links. Move the Settings entry after `<span className="spacer"/>`. Labels are always rendered.
  - `<div className="workspace">`: demo band, `<header className="toolbar">`, then `.main-content`.
- Delete `BrandMark` (the spectral SVG). Replace it with `<a className="monogram"><span aria-hidden>C</span></a>` with `aria-label="ComfyStudio, open Studio"`.
- Toolbar left: when `studio.page==='studio'`, render a new `WorkflowSwitch` with `onClick={() => setModal('workflow')}`, plus Graph (`setGraph(studio.active)`) and Save recipe (`setModal('save')`) ghost buttons, plus an inspector toggle (`setRecipeOpen`) shown below 900px. Otherwise render `<h1 className="page-title">{label}</h1>`.
- Toolbar right: the command trigger (as today), the queue chip (`activeRuns`; `onClick` sets the Studio page and `setShelfOpen(v => !v)`), the connection chip (reuse the host-pill logic, restyled), a gallery toggle below 1200px, and the shortcuts icon.
- Shortcut dialog labels: "Generation controls ⌘E" and "Gallery and queue ⌘J". Keybindings are unchanged.

**`StudioView.tsx`**
- `<main className="studio-view">` with three columns: `<Recipe>` (class `inspector`), `<section className="stage-col">` and `<aside className="gpanel">`. Move `surround-${...}` from `main` onto the `.stage` element. Keep the `recipe-open` and `shelf-open` hooks for drawers.
- `Recipe`:
  - Remove the `recipe-head` workflow switch and head actions (they moved to the toolbar). Drop the `onSwitch`, `onSave` and `onGraph` props. Add an `.inspector-head` with "Generation controls" and a close button, shown only in drawer mode.
  - Section the controls as in §4. `const isModel = (c: Control) => c.group === 'Sampling' && /(ckpt|unet|clip|vae|lora|model)_name/.test(c.key)` splits Model from Sampling.
  - Render width and height as `.pair`. Add the `['2:3', 2/3, 14, 21]` aspect entry.
  - Restyle `generate-dock` as above. When `progress.state==='running'`, set `style={{'--run': percent + '%'}}` and render the "Queue another" label and sub line.
- Replace `.stage-tools` (floating pills) with `.stagebar`. Surround becomes three swatch buttons, each with `aria-pressed` and a title.
- `image-label`: keep the button that opens details, but move it to the stagebar title. Show a `.tag` "Demo illustration" when `selected.server === DEMO_SERVER`.
- Running without a preview: reuse the `.print-frame` markup with the new copy. Remove `crop-marks` decoration.
- Replace `DevelopingStrip` with `StatusBar`, keeping the same data and Stop logic but without `frame-cells`.
- Move `batch-strip` inside `.stage`, below the plate.
- Shelf becomes `.gpanel`: `QueuePanel` (compact rows), then `const [view, setView] = useState<'session'|'all'|'favorites'>('session')`.
  - The list is `visibleSession`, `studio.results`, or `studio.results.filter(r => studio.favorites.includes(r.id))`.
  - Show 24 items, then "Open gallery".
  - Empty session message: "New results collect here. Older runs are in the Gallery."

**`components.tsx`**
- `ControlInput`:
  - Non-prompt, non-image controls get class `control row`: a 92px label column, with slider and number inside `.number-field.with-range` at 64px.
  - Prompt stays stacked.
  - Remove the `control-origin` dot, since the section summary shows the source node.
  - The image dropzone copy stays.
- `Dialog`, `EmptyState` and `Media`: markup is unchanged; they are restyled only. The `EmptyState` h2 uses Newsreader at 22px.

**`LibraryViews.tsx`**
- Remove the `page-header` blocks in `WorkflowsView` and `GalleryView`. Move their actions into the first `.filters` / `.page-actions` bar. Keep the gallery count as the `.count-line`.
- `GalleryView`: replace `gallery-masonry` (CSS columns) with a CSS grid using `style={{'--size': size + 'px'}}`. Captions as in §6.
- `ResultDetail` and `GraphView`: class hooks are unchanged; apply the §6 styles. Remove serif from `.detail-prompt p`.

**`ServerViews.tsx`**
- Remove the `page-header` and slogan copy. Convert `server-layout` and `.panel` into `.settings-section`-style rows (Connection, Hardware, Models). Keep all fields, checks, the VRAM meter and the model browser.
- `SettingsView`: remove the header. Restyle the sections. Surround buttons get swatch markup (already `<i className="surround-*">`).

**`styles.css`**
- Replace the tokens and base. Remove serif from `.prompt-input` (line ~187), `.queue-row p` (~347), `.caption-prompt` (~434) and `.detail-prompt p` (~562).
- Remove all `backdrop-filter`, `--spectrum` and radial gradients. Rewrite the breakpoints to 1439, 1199, 899 and 599 as in §3.
- Keep `@media (prefers-reduced-motion)`.

**`main.tsx`** (optional): the `newsreader/opsz-italic.css` import is unused under this spec and can be dropped. All fonts are already bundled locally.

## 8. Critique against the brief (revisions made)

- **Plan v1 used Newsreader for prompts and captions** to signal "Anthropic". That repeats the rejected serif-prompt look. Revised: serif is limited to the toolbar page title, stage and empty headlines, and the monogram.
- **v1 floated the stage tools and status over the image** (carried over from Prism). This breaks the chrome and image separation and reads as glass. Revised: a solid chrome stagebar and status bar frame the well, and only tiny labels overlay the image.
- **v1 used clay for favorites, links and selection.** The accent became decoration. Revised: clay means make or live only; selection and favorites use ink.
- **v1 boxed each inspector group as a rounded card.** That is the SaaS-card kit. Revised: flat, full-bleed sections with hairlines and summaries in the header, as in Invoke's accordions.
- **v1 kept the large page headers with slogans.** That is editorial chrome, and the user wants a tool. Revised: the title moves to the toolbar and content starts with actions and filters.
- **The 40-cell frame strip** was busy, duplicated the stage preview and cost vertical space. Removed in favor of a 36px status bar.
- **Risk: a parchment UI tints color judgement.** Mitigated by the hue-free surround, which is user-selectable as before.
- **Remaining deliberate choice:** this is a light theme, as the user asked for an Anthropic-like look. The image well stays dark grey by default, which is how Lightroom-class tools handle a light UI. A dark chrome variant is out of scope.

## 9. Implementation checklist (priority order)

1. **P0, tokens and base:** replace `:root`, fields, buttons, segments, focus, kbd and scrollbars. Remove spectrum, glass and serif prompt usages.
2. **P0, frame:** vertical labeled rail, toolbar (workflow switch, Graph, Save, command, queue chip, connection chip), demo band. Delete `BrandMark`.
3. **P0, studio grid:** inspector 344, stage fluid, gallery 304. Stagebar, neutral well with surround on `.stage`, status bar replacing `DevelopingStrip`.
4. **P0, states:** result, running with and without preview, empty, offline/connecting/denied and demo, all as in §5. Verify demo labels in the band, stage tag, status bar and Generate.
5. **P1, inspector sections:** Prompt, Reference, Model split, Image (pair, 2:3), Sampling rows with seed segment, Pinned, All inputs, problems row. Restyle the Generate dock, including the running fill.
6. **P1, gallery panel:** compact queue, Session/All/Favorites segment, 3-column grid, Open gallery.
7. **P1, secondary pages:** remove page headers and slogans. Gallery grid contact sheet; Workflows list/detail; Server and Settings as ruled sections; dialogs, palette, result detail, graph, error and toast.
8. **P2, responsive:** 1439, 1199 (gallery drawer), 899 (icon rail, inspector drawer), 599 (bottom tabs, bottom sheet, mobile bar, short demo copy).
9. **P2, polish:** motion durations, reduced motion, `text-wrap: balance` on headlines, tabular numbers.
10. **Verify:**
    - `npm run build` and the existing vitest suite.
    - Screenshots at 1512, 1280, 1024, 768 and 390 in demo mode, plus offline (point a profile at an unreachable URL; don't start ComfyUI).
    - Keyboard-tab through the rail, toolbar, inspector, dock, stagebar and gallery, and check the focus rings are visible on both chrome and stage.
    - Contrast spot-check: ink-3 on parchment ≥ 4.5:1, white on clay ≥ 4.5:1.
