# Comfy Studio redesign: project feed, takes and actions

Status: the design spec for the next version of the Rune app (`crates/comfy-studio-rune`)
and the capability layer in `crates/comfy-core`. It replaces `design/pixel-voyage-studio.md`.
Implementers follow this file and raise conflicts instead of improvising. Where a value is
given (a hex colour, a size, a key, a label), use that value.

Vocabulary used throughout:

- A take is one result in a project: an image or a clip, with the graph and settings that
  made it.
- An action is what the prompt bar is about to do: Create, Vary, Edit, Upscale or Animate.
- The source is the take an action starts from.
- A project is a named feed of takes on one server.

Everything marked "verified" was read in the Rune source at rev `9a486a4` or in this repo.
The working tree moved its Rune pin to rev `6ba947e` while this was written; the signatures
this spec names (`clip_rounded`, `outline`, `on_drag`, `on_hover_change`, `on_layout`,
`hover_group`, `group_opacity`, `focus_ring`, `anchored`, `aspect_fit`, `pixels_fit`,
`linear_gradient`, `video`, `Player::file`, `set_app_icon`, colour icons with
`currentColor`) are present at that rev too. Everything marked "check on the server" needs
one live run on the GPU host before merge.

## 1. Product direction and deliberate departures

### What the app is now

Comfy Studio is a neutral studio for making and iterating on images and clips with the
local ComfyUI server. One project feed, one prompt bar. Every take carries four actions
(Vary, Edit, Animate, Rerun) and the prompt bar reshapes itself around the take you picked.
The node graph stays one press away and every take keeps the exact graph that made it.

Priorities, in order: the takes, the next action on a take, the prompt, everything else.

### What we abandon from Pixel Voyage, and why

| Abandoned | Why |
| --- | --- |
| Navy night harbour canvas (`#0b101d`, `#151d30`) | A blue canvas tints how every image reads. A studio that shows photography, illustration and video needs a neutral surround. |
| Coral and brass accents | They belong to the harbour story. Coral also sat too close to skin tones and warm images. |
| Pixel sailboat mark, sparkle `icon.svg` | The boat says nothing about generative media and turns to noise at 16 px. The sparkle is the generic "AI" glyph. |
| Starfield canvas, harbour banner, sea strip (`scenes.rs`) | Decoration behind the work. It competes with the takes. |
| Departure Mono pixel type in chrome | It read as a retro game skin. Step counts and sizes read faster in tabular Inter. |
| Pixelarticons (`pixel_icons.rs`) | Chunky 2 px block icons blur at 16 px on a 1.5x display and clash with soft surfaces. |
| Source Serif 4 titles and the greeting ("What shall we paint tonight?") | Storybook tone. The new voice is plain and quiet. |
| One workflow as the frame of the app | The title strip and composer assumed one text to image preset. The app now routes five actions to whichever workflows can do them. |
| "Reuse prompt", "Reuse all inputs", "Make variations", "Use as input image" as the tile actions | Four ways to say "iterate". Replaced by Vary, Edit, Animate, Rerun with the source carried for you. |

### What we keep

The masonry feed and its column maths, the floating composer, the Tune drawer, the detail
view structure, the workflow switcher, the queue popover, tag completion, prompt weights,
prompt history, verified write-back, recipes, safe delete, connection generations, every
network rule and every test key in section 8.

### What we take from Krea

- A neutral, colour-accurate workspace. Chrome is grey with zero chroma, so the only colour
  on screen comes from the takes and one accent.
- Low-noise, tactile chrome. Hairlines instead of frames, soft shadows only under things
  that float, controls that are quiet until hovered.
- Clear modes. The current action is always named, tinted and switchable in one place.
- Asset-centric work. You act on a take, not on a file path. The source follows you into
  the prompt bar as a thumbnail.

### What we take from Midjourney

- The Create feed. Newest first, live runs at the top, one continuous scroll.
- Actions on the tile. Hover a take and Vary, Edit, Animate and Rerun are there. Vary and
  Rerun run on press.
- A prompt bar that adapts to the selected image. Pick an action on a take and the bar shows
  that take, the workflows that can do the action and only the controls that matter.
- Fast comparison. Add takes to a tray from the feed and compare them in place.

### What we leave behind from both

No community feed, no credits, no personalization codes, no realtime canvas, no asset
manager with folders. ComfyUI on the RTX 5090 is the only backend.

### The signature

Two things carry the identity. First, the take: a rounded square in the accent colour. It
is the dot in the mark, the selection ring on a tile, the A and B tags in Compare. Second,
the developing tile: the live preview resolving under a thin progress line with a tabular
step readout. Nothing else in the chrome asks for attention.

## 2. Brand mark, app icon and icons

### The mark: ring and take

An open ring releases a rounded square. The ring is the C of Comfy, a lens, and the loop
you iterate in. The square is a take leaving it. Two shapes, no thin detail, one colour
accent. It reads at 16 px as "C with a blue dot" and nothing else in the dock looks like it.

Geometry on a 128 unit grid (y grows downward):

| Part | Geometry | Fill |
| --- | --- | --- |
| Tile | rounded rectangle 0,0 128 x 128, corner radius 29 | vertical gradient `#2a2a2a` at the top to `#0e0e0e` at the bottom |
| Rim | 2 unit stroke centred on the rounded rectangle 1,1 126 x 126, radius 28 | white at 12% opacity |
| Ring | centre (60, 64), outer radius 45, inner radius 27, opening of 84 degrees centred on the positive x axis (42 degrees each side), ends cut along the radius | `#f4f4f4` |
| Take | rounded square 85,49 30 x 30, corner radius 8.5 (centre 100, 64) | `#5571ff` |

Paint order: tile, rim, ring, take. The take overlaps nothing; it sits in the opening.

### `crates/comfy-studio-rune/assets/icons/icon.svg`

Replace the file with exactly this:

```svg
<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 128 128">
  <defs>
    <linearGradient id="tile" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#2a2a2a"/>
      <stop offset="1" stop-color="#0e0e0e"/>
    </linearGradient>
  </defs>
  <rect width="128" height="128" rx="29" fill="url(#tile)"/>
  <rect x="1" y="1" width="126" height="126" rx="28" fill="none" stroke="#ffffff" stroke-opacity="0.12" stroke-width="2"/>
  <path d="M93.44 33.89A45 45 0 1 0 93.44 94.11L80.06 82.07A27 27 0 1 1 80.06 45.93Z" fill="#f4f4f4"/>
  <rect x="85" y="49" width="30" height="30" rx="8.5" fill="#5571ff"/>
</svg>
```

This markup was rendered at 16, 20, 24, 32, 48, 64 and 128 px on dark and light backgrounds
while writing this spec. The rim keeps the tile visible on a dark taskbar.

### `brand.rs`

Delete the sailboat, the scenes and `distant_sail`. The new module has three things.

1. Constants.

```rust
pub const TILE_TOP: Rgb = rgb(0x2a2a2a);
pub const TILE_BOTTOM: Rgb = rgb(0x0e0e0e);
pub const RING: Rgb = rgb(0xf4f4f4);
pub const TAKE: Rgb = rgb(0x5571ff);
pub const RING_CENTER: [f32; 2] = [60.0, 64.0];
pub const RING_OUTER: f32 = 45.0;
pub const RING_INNER: f32 = 27.0;
pub const RING_GAP_HALF_DEG: f32 = 42.0;
pub const TAKE_RECT: [f32; 4] = [85.0, 49.0, 30.0, 30.0];
pub const TAKE_RADIUS: f32 = 8.5;
pub const TILE_RADIUS: f32 = 29.0;
```

2. The title strip glyph, drawn without the tile so it sits on the canvas. Two statics,
   because the take colour follows the theme and the ring follows the text colour. Rune
   draws a body that mixes `currentColor` with its own colours as a colour icon whose
   `currentColor` parts take the element colour (verified, `text/color_icon.rs`).

```rust
pub static MARK_DARK: Icon = Icon {
    name: "MARK_DARK",
    view: 128.0,
    body: r##"<path d="M93.44 33.89A45 45 0 1 0 93.44 94.11L80.06 82.07A27 27 0 1 1 80.06 45.93Z" fill="currentColor"/><rect x="85" y="49" width="30" height="30" rx="8.5" fill="#5571ff"/>"##,
};
pub static MARK_LIGHT: Icon = Icon {
    name: "MARK_LIGHT",
    view: 128.0,
    body: r##"<path d="M93.44 33.89A45 45 0 1 0 93.44 94.11L80.06 82.07A27 27 0 1 1 80.06 45.93Z" fill="currentColor"/><rect x="85" y="49" width="30" height="30" rx="8.5" fill="#3a57e8"/>"##,
};
```

   In the title strip: `icon(mark, 22.0).color(p.ink)` where `mark` is `MARK_DARK` in the
   dark theme and `MARK_LIGHT` in the light theme. No tile, no border, no clip. Remove
   `boat_mark` from `shell_ui.rs`.

3. The raster generator, used for `rune::set_app_icon` and for every exported file.

```rust
/// Straight (not premultiplied) RGBA, `size` x `size`. `scale` is 1.0 for a full-bleed
/// tile and 0.8046875 for the macOS icon grid (824 of 1024), centred with a clear margin.
pub fn rgba(size: u32, scale: f32) -> Vec<u8>
```

   Algorithm, so the raster matches the SVG:

   - Supersample 4 x 4 per pixel. For pixel (px, py) and sub-sample (i, j), the point in
     device space is `((px + (i + 0.5) / 4) , (py + (j + 0.5) / 4)) * 128 / size`. Map it into
     mark space with `u = (d - 64) / scale + 64` on both axes.
   - Rounded rectangle test with centre c, half extents b and radius r:
     `q = abs(u - c) - (b - r)`; inside when
     `length(max(q, 0)) + min(max(q.x, q.y), 0) - r <= 0`.
   - Tile: rounded rectangle c (64, 64), b (64, 64), r 29. Colour is the byte-wise linear mix
     of `TILE_TOP` and `TILE_BOTTOM` by `u.y / 128`.
   - Rim: inside the tile and outside the rounded rectangle c (64, 64), b (62, 62), r 27.
     Blend white over the tile colour at 12%.
   - Ring: `d = length(u - RING_CENTER)`, inside when `27 <= d <= 45` and
     `abs(atan2(u.y - 64, u.x - 60)) > 42 degrees`. Colour `RING`.
   - Take: rounded rectangle c (100, 64), b (15, 15), r 8.5. Colour `TAKE`.
   - A sub-sample outside the tile contributes nothing. The pixel alpha is the covered
     fraction; the pixel colour is the mean of the covered sub-samples.

   Tests: the pixel at mark point (100, 64) is `TAKE`; (15, 64) is `RING`; (60, 64) is the tile
   gradient; (2, 2) is transparent; `rgba(16, 1.0)` has at least 6 pixels within 24 of
   `TAKE` per channel.

### App icon at run time and exported files

- `main.rs`: `rune::set_app_icon(rgba_to_png(256, 256, &brand::rgba(256, 1.0)))` on Windows
  and `brand::rgba(512, 0.8046875)` at 512 on macOS. Rune asks for a PNG of 256 px or more
  on Windows (verified, `platform/app_icon.rs`).
- Fix `rgba_to_png` first. It writes one stored deflate block with a `u16` length
  (`main.rs`, `let len = raw.len() as u16`), which is only correct below 65,536 bytes. Split
  the raw scanlines into stored blocks of at most 65,535 bytes, set the final-block bit on
  the last one, and keep the single Adler-32 over all of it. Add a test that encodes a
  256 px image and checks the IDAT length and the trailer.
- Add `comfy-studio --export-brand <dir>`, handled in `main()` before `App::new`. It writes
  and exits:

| File | Content |
| --- | --- |
| `icon.png` | 1024 px, scale 1.0 |
| `32x32.png`, `128x128.png`, `128x128@2x.png` | 32, 128, 256 px, scale 1.0 |
| `icon.ico` | 16, 20, 24, 32, 40, 48, 64 and 128 px as 32-bit BGRA bitmaps with an empty AND mask, and 256 px as PNG, all scale 1.0 |
| `icon.icns` | scale 0.8046875. PNG chunks `ic11` 32, `ic12` 64, `ic07` 128, `ic13` 256, `ic08` 256, `ic14` 512, `ic09` 512, `ic10` 1024 |

  Run it into `crates/comfy-studio-rune/assets/icons/` and commit the files. `build.rs`,
  `installer.nsi`, `install-windows.ps1` and `package-macos-dmg.sh` keep reading the same
  paths, so they need no change.

### Icons: `icons.rs` replaces `pixel_icons.rs`

Delete `pixel_icons.rs` and `assets/icons-LICENSE.txt` (the Pixelarticons licence). The new
set is drawn for this app: 24 unit grid, 1.5 unit stroke, round caps and joins, no fill,
live area 3 to 21. Rune inherits `fill`, `stroke`, `stroke-width`, `stroke-linecap` and
`stroke-linejoin` from a group and reads `path`, `rect`, `circle`, `polygon` (verified,
`text/icon.rs`).

```rust
macro_rules! line_icon {
    ($name:ident, $body:expr) => {
        pub static $name: Icon = Icon {
            name: stringify!($name),
            view: 24.0,
            body: concat!(
                r#"<g fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</g>"
            ),
        };
    };
}
```

Draw icons at 14, 16, 18 or 20 pt only. 16 is the default, 18 in the rail, 14 on media
pills and in dense rows, 20 in empty states. Solid parts are written `F`, which stands for
`fill="currentColor" stroke="none"`.

| Name | Body |
| --- | --- |
| `PLUS` | `<path d="M12 5v14M5 12h14"/>` |
| `MINUS` | `<path d="M5 12h14"/>` |
| `CLOSE` | `<path d="M6 6l12 12M18 6L6 18"/>` |
| `CHECK` | `<path d="M5 12.5l4.5 4.5L19 7.5"/>` |
| `CHEVRON_DOWN` | `<path d="M6 9l6 6 6-6"/>` |
| `CHEVRON_UP` | `<path d="M6 15l6-6 6 6"/>` |
| `CHEVRON_LEFT` | `<path d="M15 6l-6 6 6 6"/>` |
| `CHEVRON_RIGHT` | `<path d="M9 6l6 6-6 6"/>` |
| `MORE` | `<circle cx="5.5" cy="12" r="1.4" F/><circle cx="12" cy="12" r="1.4" F/><circle cx="18.5" cy="12" r="1.4" F/>` |
| `DOT` | `<circle cx="12" cy="12" r="4" F/>` |
| `SEARCH` | `<circle cx="11" cy="11" r="6.25"/><path d="M15.6 15.6L20 20"/>` |
| `CREATE` | `<path d="M12.5 4H7a3 3 0 0 0-3 3v10a3 3 0 0 0 3 3h10a3 3 0 0 0 3-3v-5.5"/><path d="M18 3v6M15 6h6"/>` |
| `GALLERY` | `<rect x="4" y="4" width="7" height="7" rx="2"/><rect x="13" y="4" width="7" height="7" rx="2"/><rect x="4" y="13" width="7" height="7" rx="2"/><rect x="13" y="13" width="7" height="7" rx="2"/>` |
| `WORKFLOWS` | `<rect x="3.5" y="4" width="7" height="6" rx="1.75"/><rect x="13.5" y="14" width="7" height="6" rx="1.75"/><path d="M10.5 7H13a4 4 0 0 1 4 4v3"/>` |
| `GRAPH` | `<circle cx="6" cy="6" r="2.25"/><circle cx="6" cy="18" r="2.25"/><circle cx="18" cy="12" r="2.25"/><path d="M8.25 6C12.5 6 11.5 12 15.75 12M8.25 18C12.5 18 11.5 12 15.75 12"/>` |
| `MODELS` | `<path d="M12 3.5l7.5 4.25v8.5L12 20.5l-7.5-4.25v-8.5z"/><path d="M4.5 7.75L12 12l7.5-4.25M12 12v8.5"/>` |
| `SERVER` | `<rect x="4" y="4.5" width="16" height="6.5" rx="2"/><rect x="4" y="13" width="16" height="6.5" rx="2"/><circle cx="7.75" cy="7.75" r="1" F/><circle cx="7.75" cy="16.25" r="1" F/>` |
| `SUN` | `<circle cx="12" cy="12" r="3.75"/><path d="M12 3v2M12 19v2M3 12h2M19 12h2M5.64 5.64l1.41 1.41M16.95 16.95l1.41 1.41M18.36 5.64l-1.41 1.41M7.05 16.95l-1.41 1.41"/>` |
| `MOON` | `<path d="M20 14.2A8 8 0 0 1 9.8 4 8 8 0 1 0 20 14.2z"/>` |
| `SETTINGS` | `<path d="M12 3l7.8 4.5v9L12 21l-7.8-4.5v-9z"/><circle cx="12" cy="12" r="3"/>` |
| `SLIDERS` | `<path d="M4 7.5h8.5M17.5 7.5H20M4 16.5h2.5M11.5 16.5H20"/><circle cx="15" cy="7.5" r="2.5"/><circle cx="9" cy="16.5" r="2.5"/>` |
| `VARY` | `<path d="M4 12h3.5c3.5 0 3-5 6.5-5h5.5M7.5 12c3.5 0 3 5 6.5 5h5.5"/><path d="M17 4.5L19.5 7 17 9.5M17 14.5l2.5 2.5-2.5 2.5"/>` |
| `EDIT` | `<path d="M4 20l1-4.5L15.5 5a2.12 2.12 0 0 1 3 3L8 18.5z"/><path d="M13.5 7l3.5 3.5"/>` |
| `ANIMATE` | `<rect x="3.5" y="5" width="17" height="14" rx="3"/><path d="M10.25 9.25v5.5L15 12z"/>` |
| `UPSCALE` | `<rect x="4" y="12" width="8" height="8" rx="2"/><path d="M13.5 4.5h6v6M19.5 4.5L13 11"/>` |
| `RERUN` | `<path d="M19.5 12a7.5 7.5 0 1 1-2.2-5.3l2.2 2.2"/><path d="M19.5 4.4v4.5H15"/>` |
| `STAR` | `<polygon points="12.00,3.90 14.17,9.51 20.18,9.84 15.52,13.64 17.05,19.46 12.00,16.20 6.95,19.46 8.48,13.64 3.82,9.84 9.83,9.51" fill="currentColor"/>` |
| `STAR_OFF` | the same polygon without the `fill` attribute |
| `COMPARE` | `<rect x="3.5" y="5" width="17" height="14" rx="3"/><path d="M12 2.5v19"/>` |
| `EXPAND` | `<path d="M9 4H5.5A1.5 1.5 0 0 0 4 5.5V9M15 4h3.5A1.5 1.5 0 0 1 20 5.5V9M20 15v3.5a1.5 1.5 0 0 1-1.5 1.5H15M9 20H5.5A1.5 1.5 0 0 1 4 18.5V15"/>` |
| `MINIMIZE` | `<path d="M9 4v3.5A1.5 1.5 0 0 1 7.5 9H4M15 4v3.5A1.5 1.5 0 0 0 16.5 9H20M20 15h-3.5a1.5 1.5 0 0 0-1.5 1.5V20M9 20v-3.5A1.5 1.5 0 0 0 7.5 15H4"/>` |
| `TRASH` | `<path d="M4.5 7h15M9.5 7V5.5A1.5 1.5 0 0 1 11 4h2a1.5 1.5 0 0 1 1.5 1.5V7M6.5 7l.8 11.1A2 2 0 0 0 9.3 20h5.4a2 2 0 0 0 2-1.9L17.5 7M10 11v5M14 11v5"/>` |
| `COPY` | `<rect x="8.5" y="8.5" width="11.5" height="11.5" rx="2.5"/><path d="M15.5 8.5v-2A2.5 2.5 0 0 0 13 4H6.5A2.5 2.5 0 0 0 4 6.5V13a2.5 2.5 0 0 0 2.5 2.5h2"/>` |
| `STOP` | `<rect x="6.5" y="6.5" width="11" height="11" rx="2.5" F/>` |
| `ARROW_UP` | `<path d="M12 19V5M6 11l6-6 6 6"/>` |
| `PLAY` | `<path d="M8 5.5v13l10.5-6.5z" fill="currentColor"/>` |
| `PAUSE` | `<rect x="7" y="5.5" width="3.5" height="13" rx="1.25" F/><rect x="13.5" y="5.5" width="3.5" height="13" rx="1.25" F/>` |
| `IMAGE` | `<rect x="3.5" y="4.5" width="17" height="15" rx="3"/><circle cx="9" cy="10" r="1.75"/><path d="M4.5 17.5l4-4a1.5 1.5 0 0 1 2.1 0l5.9 5.9M14 16.5l1.4-1.4a1.5 1.5 0 0 1 2.1 0l2.9 2.9"/>` |
| `FILM` | `<rect x="4" y="4" width="16" height="16" rx="3"/><path d="M8 4v16M16 4v16M4 9h4M4 15h4M16 9h4M16 15h4"/>` |
| `FOLDER` | `<path d="M3.5 7.5A2.5 2.5 0 0 1 6 5h3.2a2 2 0 0 1 1.5.7l1 1.1a2 2 0 0 0 1.5.7H18a2.5 2.5 0 0 1 2.5 2.5v6.5A2.5 2.5 0 0 1 18 19H6a2.5 2.5 0 0 1-2.5-2.5z"/>` |
| `LAYERS` | `<path d="M12 3.5l8.5 4.25L12 12 3.5 7.75z"/><path d="M3.5 12l8.5 4.25L20.5 12M3.5 16.25l8.5 4.25 8.5-4.25"/>` |
| `CHIP` | `<rect x="6.5" y="6.5" width="11" height="11" rx="2.25"/><rect x="10" y="10" width="4" height="4" rx="1"/><path d="M9.5 3.5v3M14.5 3.5v3M9.5 17.5v3M14.5 17.5v3M3.5 9.5h3M3.5 14.5h3M17.5 9.5h3M17.5 14.5h3"/>` |
| `CLOCK` | `<circle cx="12" cy="12" r="8"/><path d="M12 7.5V12l3 2"/>` |
| `ALERT` | `<path d="M12 4.5L20.5 19h-17z"/><path d="M12 10v4"/><circle cx="12" cy="16.4" r="1" F/>` |
| `INFO` | `<circle cx="12" cy="12" r="8"/><path d="M12 11.5v4.5"/><circle cx="12" cy="8.2" r="1" F/>` |
| `TERMINAL` | `<rect x="3.5" y="4.5" width="17" height="15" rx="3"/><path d="M7.5 9.5l3 2.5-3 2.5M12.5 14.5h4"/>` |
| `EYE` | `<path d="M2.75 12S6 5.75 12 5.75 21.25 12 21.25 12 18 18.25 12 18.25 2.75 12 2.75 12z"/><circle cx="12" cy="12" r="2.75"/>` |
| `PIN` | `<path d="M9 4h6l-1 5.5 3 3.5H7l3-3.5z"/><path d="M12 13v7"/>` |
| `PIN_ON` | `<path d="M9 4h6l-1 5.5 3 3.5H7l3-3.5z" fill="currentColor"/><path d="M12 13v7"/>` |
| `ARCHIVE` | `<rect x="3.5" y="4.5" width="17" height="4.5" rx="1.5"/><path d="M5 9v8a2.5 2.5 0 0 0 2.5 2.5h9A2.5 2.5 0 0 0 19 17V9M10 13h4"/>` |
| `WRENCH` | `<path d="M14.6 6.4a4.5 4.5 0 0 0-5.9 5.9L4 17v3h3l4.7-4.7a4.5 4.5 0 0 0 5.9-5.9l-2.9 2.9-2.4-.6-.6-2.4z"/>` |
| `SIDEBAR` | `<rect x="3.5" y="4.5" width="17" height="15" rx="3"/><path d="M9.5 4.5v15"/>` |
| `GRID` | `<rect x="4" y="4" width="16" height="16" rx="3"/><path d="M12 4v16M4 12h16"/>` |
| `DIFF` | `<path d="M12 4.5v8M8 8.5h8M8 18h8"/>` |
| `SWAP` | `<path d="M4 8.5h14M14.5 5L18 8.5 14.5 12M20 15.5H6M9.5 12L6 15.5 9.5 19"/>` |
| `SEED` | `<rect x="4" y="4" width="16" height="16" rx="3.5"/><circle cx="8.75" cy="8.75" r="1.1" F/><circle cx="15.25" cy="15.25" r="1.1" F/><circle cx="12" cy="12" r="1.1" F/>` |
| `LINEAGE` | `<path d="M9 14L4.5 9.5 9 5M4.5 9.5H14a5.5 5.5 0 0 1 5.5 5.5v4"/>` |
| `COMPOSE` | `<path d="M11 5H7a3 3 0 0 0-3 3v9a3 3 0 0 0 3 3h9a3 3 0 0 0 3-3v-4"/><path d="M10 14l.6-3L18 3.6a1.7 1.7 0 0 1 2.4 2.4L13 13.4z"/>` |

Aliases, so call sites stay readable: `REFRESH` and `RELOAD` are `RERUN`, `PACKAGE` is
`ARCHIVE`, `FILTER` is `SLIDERS`, `MONITOR` is `SERVER`, `PENCIL` is `EDIT`, `SEND` is
`ARROW_UP`, `BRANCH` is `GRAPH`.

Where each new icon is used: `CREATE`, `GALLERY`, `WORKFLOWS`, `MODELS`, `SERVER` in the
rail. `VARY`, `EDIT`, `ANIMATE`, `UPSCALE`, `RERUN` for the actions, everywhere. `COMPARE`
for the tray and tile, `EXPAND` for detail, `GRAPH` for the mode switch and "Open in graph",
`LAYERS` for projects, `CHIP` for the model chip and the GPU readout, `SLIDERS` for the
composer settings, `SETTINGS` for app settings, `LINEAGE` for "made from", `FILM` and `PLAY`
for clips, `SEED` for the seed row.

Tests in `icons.rs`: every body parses to at least one drawable element; no body contains a
`#` colour, so every icon stays a monochrome mask; every number in every body is between 0
and 24.

## 3. Visual design system and tokens (`theme.rs`, `ui.rs`)

### Principles

- The canvas is neutral grey, equal red, green and blue in every surface. No tinted greys.
- One accent, cobalt. It means act (the primary button), picked (selection, focus) and live
  (a run in progress). It is the colour of the take in the mark.
- Anything drawn on top of media uses the media overlay tokens, which are the same in both
  themes, because a take can be any colour.
- Text inside a control that has a hover state is `ink` or `muted`, never `faint`. `faint`
  is for static labels and hints.

### Palette

`Palette` in `theme.rs` gets these fields. `Palette::dark()` and `Palette::light()` replace
`night()` and `day()`. Alpha is written as the last two hex digits, as `rune::color::hex`
reads it.

| Token | Dark | Light | Use |
| --- | --- | --- | --- |
| `canvas` | `#101010` | `#f3f3f3` | Window, title strip, rail, pages |
| `raised` | `#181818` | `#ffffff` | Cards, queued tiles, inputs in the light theme |
| `floating` | `#1f1f1f` | `#ffffff` | Composer, popovers, drawers, dialogs, toasts |
| `well` | `#080808` | `#e8e8e8` | Behind media, logs, code, slider and segmented tracks |
| `ink` | `#f2f2f2` | `#141414` | Reading text, active icons |
| `muted` | `#a8a8a8` | `#595959` | Secondary text, resting icons |
| `faint` | `#8a8a8a` | `#616161` | Static labels, hints, placeholders |
| `line` | `#ffffff14` | `#00000014` | Hairlines, card and popover borders |
| `line_strong` | `#ffffff26` | `#00000026` | Input borders, switch track off, dividers that must show |
| `hover` | `#ffffff0f` | `#0000000d` | Hover fill |
| `press` | `#ffffff1a` | `#00000017` | Pressed and active fill |
| `accent` | `#4762f0` | `#3a57e8` | Primary button fill, switch on, focus ring |
| `accent_hover` | `#3d56d9` | `#2f49cf` | Primary button hover |
| `accent_press` | `#344bc2` | `#2840b8` | Primary button pressed |
| `accent_text` | `#93a5ff` | `#2f49cf` | Accent as text or icon, selection ring |
| `accent_bg` | `#4762f029` | `#3a57e81a` | Open chip, selected row tint |
| `on_accent` | `#ffffff` | `#ffffff` | Text and icons on `accent` |
| `live` | `#93a5ff` | `#2f49cf` | Run in progress: dot, progress fill, step text |
| `ok` | `#4cc38a` | `#176b42` | Connected, done, saved |
| `warn` | `#e5a13a` | `#7a4f00` | Needs you: unsaved edits, missing model, starting |
| `favorite` | `#f2c94c` | `#7a5600` | Favourite star in chrome |
| `danger` | `#ff7b72` | `#b42a23` | Delete, failed, offline |
| `danger_bg` | `#3a1b19` | `#fbe6e3` | Danger button fill |
| `tint_vary` | `#7fb6f5` | `#175f9e` | Vary badge and tab |
| `tint_edit` | `#b79cf2` | `#5e3bb5` | Edit badge and tab |
| `tint_upscale` | `#5fc9b8` | `#0b6b5e` | Upscale badge and tab |
| `tint_animate` | `#f08fb4` | `#a62a5c` | Animate badge and tab |
| `shadow` | `#000000` | `#000000` | Shadow colour before alpha |

Media overlay tokens, identical in both themes:

| Token | Value | Use |
| --- | --- | --- |
| `glass` | `#0000009e` | Pills and badges on media (62% black) |
| `glass_ink` | `#ffffff` | Text and icons on `glass` |
| `glass_muted` | `#e0e0e0` | Secondary text on `glass` and on the tile scrim |
| `glass_hover` | `#ffffff` | Fill of a media pill under the pointer, with `#101010` content |
| `media_favorite` | `#f2c94c` | Favourite star on media |
| `media_progress` | `#ffffff` | Progress line on media, over a `#00000066` track |
| `scrim_bottom` | `#000000b8` | End of the tile's bottom gradient (72% black) |

Helpers on `StudioTheme`:

- `tint(action) -> (fg, bg)`. `Create` returns `(p.muted, p.hover)`. The others return the
  tint token and the same colour at 16% alpha in the dark theme, 10% in the light theme.
- `backdrop()` is `p.canvas.alpha(0.97)`, the fill behind the detail and compare views.

Keep the old field names out of the code. Mapping for the migration: `bg` and `panel` become
`canvas`; `card` becomes `raised` for in-page cards and `floating` for anything that
floats; `deep` becomes `well`; `coral` becomes `accent` (fills) or `accent_text` (text,
rings); `coral_bg` becomes `accent_bg`; `on_coral` becomes `on_accent`; `brass` becomes
`warn` or `favorite`; `sea` becomes `ok`; `sea_bg` becomes `raised`; `frame` and
`field_line` become `line_strong`; `slider_fill` becomes `ink`. Delete `sky_*`, `star`,
`water*`, `crest`, `on_brass` and the legacy fields on `StudioTheme` (`well_border`,
`live_wash`, `fault`, `canvas_bg`, `canvas_grid`, `node_bg`, `node_header`), `hard_shadow`
and `framed`.

`Kit::from_palette` takes `bg: p.canvas, fg: p.ink, accent: p.accent`, then
`kit.c.border_focus = p.accent_text`, `kit.radius.sm = 8`, `md = 12`, `lg = 16`.

Graph wires (`wire_color`): `MODEL` is `tint_edit`, `CLIP` is `warn`, `VAE` is `danger`,
`CONDITIONING` is `accent_text`, `LATENT` is `tint_animate`, `IMAGE` is `ok`, `VIDEO` and
`MASK` are `tint_upscale`, anything else is `muted`. The graph canvas fill is `well`, the
dot grid is `line`, node bodies are `raised`, node headers are `floating`, the executing
node has an `accent_text` border.

### Contrast, computed (WCAG 2.1 relative luminance)

Text tokens against every surface they sit on. All are 4.5:1 or better.

| Token | Dark: canvas | raised | floating | well | Light: canvas | raised | well |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `ink` | 17.00 | 15.86 | 14.72 | 17.89 | 16.60 | 18.42 | 15.04 |
| `muted` | 8.00 | 7.47 | 6.93 | 8.42 | 6.31 | 7.00 | 5.72 |
| `faint` | 5.51 | 5.14 | 4.77 | 5.80 | 5.58 | 6.19 | 5.05 |
| `accent_text`, `live` | 8.22 | 7.67 | 7.12 | 8.65 | 6.36 | 7.06 | 5.76 |
| `ok` | 8.59 | 8.02 | 7.44 | 9.04 | 5.88 | 6.53 | 5.33 |
| `warn` | 8.60 | 8.02 | 7.45 | 9.05 | 6.42 | 7.13 | 5.82 |
| `favorite` | 11.99 | 11.19 | 10.39 | 12.62 | 5.99 | 6.65 | 5.43 |
| `danger` | 7.55 | 7.04 | 6.54 | 7.94 | 5.74 | 6.37 | 5.20 |
| `tint_vary` | 8.98 | 8.38 | 7.78 | 9.45 | 5.98 | 6.63 | 5.41 |
| `tint_edit` | 8.20 | 7.65 | 7.10 | 8.63 | 6.84 | 7.58 | 6.19 |
| `tint_upscale` | 9.54 | 8.91 | 8.27 | 10.05 | 5.77 | 6.40 | 5.23 |
| `tint_animate` | 8.42 | 7.86 | 7.29 | 8.86 | 6.09 | 6.76 | 5.52 |

Pairs that are not plain text on a surface:

| Pair | Ratio |
| --- | --- |
| `on_accent` on `accent`, dark and light | 4.91, 5.66 |
| `on_accent` on `accent_hover`, dark and light | 5.95, 7.06 |
| Tinted badge text on its own 16% tint, worst dark surface (`floating`) | 5.00 or better |
| Tinted badge text on its own 10% tint, light `canvas` and `raised` | 4.92 or better |
| `accent_text` on `accent_bg` over `floating`, dark and light | 6.11, 6.11 |
| `muted` on `hover` over `floating`, dark | 5.87 |
| `muted` on `hover` over `well`, light | 5.11 |
| `danger` on `danger_bg`, dark and light | 6.17, 5.32 |
| `glass_ink` on `glass` over a pure white image | 6.19 |
| `glass_muted` on `glass` over a pure white image | 4.69 |
| `#101010` on `glass_hover` | 19.03 |

Two rules follow from the numbers. Tinted badges never sit on `well` in the light theme.
`faint` never sits on a `hover` fill.

### Surfaces

| Surface | Fill | Border | Shadow | Radius |
| --- | --- | --- | --- | --- |
| Canvas | `canvas` | none | none | none |
| Raised card | `raised` | 1 px `line` | none | 12 |
| Floating: popover, menu, toast | `floating` | 1 px `line` | `E2` | 12 |
| Floating: composer | `floating` | 1 px `line`, `accent_text` at 60% while a prompt field has focus | `E3` | 20 |
| Floating: dialog, drawer | `floating` | 1 px `line` | `E3` | 16 |
| Media well | `well` | none | none | 12 on tiles, 16 in detail and compare |
| Focus ring | `.focus_ring(2.0, 2.0, p.accent_text)` on every pressable element | | | |
| Selection ring on a tile | `.outline(2.0, 2.0, p.accent_text)`: 2 px ring, 2 px of canvas between ring and tile | | | |

The composer is an opaque card, not blurred glass. An opaque surface keeps snapshots
deterministic and keeps the colours of the takes under it from bleeding into the chrome.
`t.floating(el)` stays as the helper: `floating` fill, 1 px `line`, `E2`. Add
`t.floating_lg(el)` with `E3`. `t.outlined(el)` stays as a 1 px `line` border.

### Elevation

`Shadow` values, colour is `p.shadow` at the given alpha.

| Name | x | y | blur | spread | Alpha dark | Alpha light | Use |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `E1` | 0 | 1 | 2 | 0 | 0.40 | 0.08 | Slider thumb, switch thumb, segmented thumb |
| `E2` | 0 | 8 | 24 | 0 | 0.50 | 0.12 | Popovers, menus, toasts, compare tray |
| `E3` | 0 | 16 | 48 | 0 | 0.55 | 0.16 | Composer, dialogs, drawers |

No other shadows. No offset hard shadows, no glows, no gradients on chrome. The only
gradients are the scrim over a tile, the feed fade under the composer and the mark's tile.

### Type

Inter Variable is the only bundled family. Remove `SourceSerif4Variable.ttf` and
`DepartureMono-Regular.otf` from `assets/fonts/` and from `FONTS`, and remove
`SERIF_FAMILY` and `PIXEL_FAMILY`. The secondary family in `AppSpec::families` stays
`"Cascadia Mono, Consolas"` and is used for server logs and raw JSON only.

| `Type::` | Size / line | Weight | Tracking | Features | Use |
| --- | --- | --- | --- | --- | --- |
| `TITLE` | 22 / 28 | 600 | -0.30 | | Page titles, the empty project name |
| `HEADING` | 15 / 22 | 600 | -0.10 | | Dialog, drawer and card titles |
| `PROMPT` | 16 / 24 | 400 | -0.12 | | The prompt field |
| `BODY` | 14 / 21 | 400 | -0.10 | | Reading text, the detail view prompt uses 15 / 23 |
| `LABEL` | 13 / 18 | 500 | -0.08 | | Buttons, chips, tabs, menu rows |
| `SMALL` | 12 / 16 | 450 | 0 | | Captions, meta lines, toasts |
| `SECTION` | 12 / 16 | 500 | 0.10 | | Section labels, in `faint` |
| `WORDMARK` | 13 / 18 | 600 | -0.10 | | "Comfy Studio" in the title strip |
| `NUM` | 12 / 16 | 500 | 0 | `'tnum' 1` | Steps, sizes, seeds, frames, fps, timers, VRAM |
| `NUM_SM` | 11 / 14 | 500 | 0 | `'tnum' 1` | Badges on media |
| `NUM_LG` | 13 / 18 | 500 | 0 | `'tnum' 1` | Values in steppers and the parameter table |

Delete `Type::PX`, `PX_LABEL`, `PX_WORDMARK`, `PX_BIG` and `HERO`. Every numeric readout
that can change while you watch it uses a `NUM` style, so digits do not shift.

Copy rules: sentence case everywhere, no all caps, no em dashes, no exclamation marks.
Numbers with units take a space ("5.0 s", "24 fps", "1024 × 1024", "11.2 / 32 GB"), except
scale ("4×"). Body lines stay at 80 characters or fewer; the detail column and the diff
table are 340 px wide for that reason.

### Radii, spacing and sizes

| Constant | Value | Use |
| --- | --- | --- |
| `R_XS` | 6 | Keycaps, badges, menu rows, segmented thumb |
| `R_SM` | 8 | Buttons, chips, inputs, source thumbnail |
| `R_MD` | 12 | Tiles, cards, popovers, toasts |
| `R_LG` | 16 | Dialogs, drawers, media in detail and compare |
| `R_XL` | 20 | The composer |
| pill | half the height | Media pills, the primary action, the compare tray, the activity capsule |

Spacing uses a 4 px grid: 2, 4, 6, 8, 12, 16, 20, 24, 32, 40, 48. Control heights are 20
(badges), 24 (keycaps, small buttons on toasts), 28 (small buttons, media pills, tabs), 32
(default buttons, inputs, menu rows), 36 (the primary action and the composer control
strip) and 40 (rail buttons). Feed constants do not change: `MIN_TILE` 252, `GAP` 12,
`SIDE_PAD` 24, `MAX_COLUMNS` 8, `FEED_LIMIT` 96.

### Motion

- Hover and press fills use Rune's default fade. The tile overlay fades with
  `group_opacity(0.0, 1.0)` under `hover_group()`, as today.
- Popovers, dialogs, the detail view and the compare view use `token_motion(k.motion.overlay)`.
  Drawers keep their spring.
- The live tile's progress line changes width with the step. The shimmer on a tile with no
  preview yet is `LoopSpec::opacity(3.6, 0.0, 0.70, 1.0)`. The live dot pulses with
  `LoopSpec::opacity(1.6, 0.0, 0.45, 1.0)`.
- Clips play on hover. Nothing else moves on its own.
- Reduced motion: no shimmer, no pulse, no overlay motion tokens, and clips do not play on
  hover. A clip plays only after a press on its play button.
- No entrance animation on tiles, no parallax, no animated backgrounds.

### Component kit (`ui.rs`)

`ui.rs` stays the one place shared chrome is drawn and stays generic over the app state.
It may import `comfy_core::types::ActionKind`. Every pressable has `role`, `label`, a focus
ring and `Cursor::Pointer`. Disabled is 45% opacity, `Cursor::NotAllowed`, no handler, and a
`help` tooltip that says why.

| Builder | Spec |
| --- | --- |
| `button(label, variant, size, disabled, t, on_press)` | Heights `Sm` 28 (px 10), `Md` 32 (px 12), `Lg` 36 (px 16). Radius 8. Text `LABEL`. `Primary`: `accent` fill, `on_accent` text, hover `accent_hover`, press `accent_press`. `Secondary`: `raised` fill, 1 px `line_strong`, `ink` text, hover adds `hover`. `Ghost`: no fill, `muted` text, hover `hover` fill and `ink` text. `Danger`: `danger_bg` fill, `danger` text, hover mixes 12% `danger` into the fill. |
| `button_icon(glyph, label, variant, size, ...)` | The same with a 16 pt leading icon and a 6 px gap. |
| `icon_button(glyph, tip, active, disabled, t, on_press)` | 32 x 32, radius 8, icon 16 in `muted`. Hover: `hover` fill, `ink` icon. `active`: `press` fill, `ink` icon. A `Sm` variant is 28 x 28 with a 14 pt icon. |
| `media_pill(glyph, label, t, on_press)` | For controls on top of media. Height 28, radius 14, `glass` fill, 14 pt icon and `LABEL` text in `glass_ink`, px 10, gap 5. With an empty label it is a 28 x 28 circle. Hover: `glass_hover` fill with `#101010` content. Focus ring `#ffffff`. |
| `media_badge(text, dot)` | Height 20, radius 6, px 7, `glass` fill, `NUM_SM` in `glass_ink`. An optional 6 px dot leads it. Not pressable. |
| `chip(label, value, active, open, disabled, t, on_press)` | The composer control. Height 30, px 9, gap 6, radius 8, no fill, content in `muted`. Hover: `hover` fill, `ink` content. `open` or `active`: `accent_bg` fill, `accent_text` content. A leading icon is added by the caller. |
| `badge(label, tone, t)` | Height 20, px 8, radius 6, `SMALL` at weight 500. `Neutral`: `muted` on `hover`. `Live`: `live` on `accent_bg`. `Ok`, `Warn`, `Danger`: the token as text on the token at 16% (dark) or 10% (light). |
| `action_badge(action, t)` | A `badge` using `t.tint(action)` with the action's 14 pt icon. |
| `segmented(labels, selected, t, on_pick)` | Track height 28, padding 2, radius 8, `well` fill in the dark theme and `press` in the light theme. Thumb: radius 6, `floating` fill, 1 px `line`, `E1`. Text `LABEL`: selected `ink`, others `muted`. Segments share the width equally unless `fit` is set. Replaces `rune_kit::SegmentedControl`, `dialogs::pixel_segmented` and `shell_ui::mode_seg`. |
| `tabs(items, selected, t, on_pick)` | Quiet text tabs. Height 28, px 10, radius 8, `LABEL`. Resting `muted`; hover `hover` fill; selected takes `t.tint(action)` as text and fill. A disabled tab is `faint` at 45% with a tooltip. |
| `switch(on, disabled, t, on_toggle)` | Track 32 x 18, radius 9. Off: `line_strong` track. On: `accent` track. Thumb 14 px circle, `#ffffff`, `E1`, 2 px inset. Replaces `pixel_switch` and `controls::pixel_switch_el`. |
| `slider(value, min, max, step, t, on_change)` | Track height 4, radius 2, `line_strong`. Filled part `ink`. Thumb 14 px circle, `#ffffff`, 1 px `line_strong`, `E1`. The hit area is 20 px tall and uses `on_drag`: `value = min + (drag.x / drag.w) * (max - min)`, snapped to `step`, clamped. Left and Right move by one step when focused. Replaces the 12 tick bar in `composer::settings_number` and `controls::pixel_slider`. |
| `stepper(value_text, t, on_dec, on_inc, on_edit)` | A 28 x 28 minus button, the value in `NUM_LG` centred in at least 44 px, a 28 x 28 plus button. Pressing the value starts the typed edit that `begin_number_edit` already provides. Replaces `controls::pixel_step_btn`. |
| `field` | Text inputs keep `rune_kit::TextInput`. Height 32, radius 8, fill `well` in the dark theme and `raised` in the light theme, 1 px `line_strong`, focus border `accent_text`. Placeholder in `faint`. |
| `menu_row(label, detail, selected, t, on_press)` | Height 32, px 8, radius 6, `LABEL` in `ink`, `detail` in `SMALL` `muted` on the trailing side. Hover `hover` fill. Selected shows a 14 pt `CHECK` in `ink` and nothing else. No accent fill in lists. |
| `card_surface(t, child)` | `raised`, 1 px `line`, radius 12, no shadow. |
| `section_label(label, t)` | `SECTION` in `faint`. |
| `keycap(chord, t)` | Height 20, px 6, radius 5, `hover` fill, `NUM_SM` in `muted`. |
| `progress(frac, t)` | Height 3, radius 1.5, `line_strong` track, `live` fill. On media use `media_progress` over `#00000066`. |
| `toast_stack(...)` | Width 340, bottom right, 8 px gap. Each toast: `floating`, 1 px `line`, `E2`, radius 12, padding 12. Leading 16 pt icon: `INFO` in `accent_text`, `CHECK` in `ok`, `ALERT` in `danger`. Message `SMALL` in `ink`. The action is a `Ghost` `Sm` button. Close is a 24 x 24 icon button. The coloured leading bar is gone. |
| `empty_state(glyph, title, body, action)` | Centred column, 20 pt icon in `faint`, `HEADING` title, `SMALL` body in `muted` (at most 2 lines, 44 characters wide), optional `Secondary` button. Used by every page with nothing to show. |

Other pages (Gallery, Workflows, Models, Server) keep their structure. They change only by
using the new tokens, the `TITLE` style for their titles and the kit above.

## 4. Application shell and navigation (`shell_ui.rs`)

```
┌────────────────────────────────────────────────────────────────────────────────────────┐
│ ◖▪ Comfy Studio / Harbour study ⌄ / Text to image ⌄      [Create│Graph]    ● 16/24 +2  ─ □ ×│
├────┬───────────────────────────────────────────────────────────────────────────────────┤
│ ▣  │  All  Favorites                                                         128 takes │
│ ▦  │  ┌─────────┐ ┌─────────┐ ┌─────────┐ ┌─────────┐ ┌─────────┐                     │
│ ⑂  │  │ live    │ │         │ │ ▶ 5.0 s │ │         │ │         │                     │
│ ⬡  │  │ 16 / 24 │ │         │ └─────────┘ │         │ └─────────┘                     │
│ ▭  │  └─────────┘ └─────────┘             └─────────┘                                 │
│    │                ╭───────────────────────────────────────────────╮                 │
│    │                │ [thumb] Create  Vary  Edit  Upscale  Animate ×│                 │
│ ⌕  │                │ prompt                                        │                 │
│ ☾  │                │ workflow  model  strength  ×2  ⚙     [ Vary ] │                 │
│ ⬢  │                ╰───────────────────────────────────────────────╯                 │
└────┴───────────────────────────────────────────────────────────────────────────────────┘
```

### Title strip (44 px, `key("topbar")`, drag region, no border, `canvas`)

It reads as a path: app, project, workflow. Then the mode switch in the centre, then
activity.

Leading, left to right, `pl = chrome.leading.max(12)`, 8 px gaps:

1. The mark: `icon(MARK_DARK or MARK_LIGHT, 22.0).color(p.ink)`.
2. "Comfy Studio" in `WORDMARK`, `ink`. Hidden below 1180 px of strip width.
3. A slash: "/" in `LABEL`, `faint`. Hidden with the wordmark.
4. The project pill, `key("project-pill")`: height 28, px 8, radius 8, hover `hover`. Content:
   the project name in `LABEL` `ink` (truncate at 200 px, 120 px below 1180), then
   `CHEVRON_DOWN` 12 pt in `faint`. Tooltip "Switch project". Press opens the project
   switcher.
5. A slash.
6. The workflow indicator, `key("sidebar-toggle")`, same shape as the project pill. Content:
   the active workflow's name in `LABEL` `muted` (truncate at 220 px, 130 px below 1180),
   `CHEVRON_DOWN`, and a 6 px `warn` dot when it has unsaved edits. Tooltip "Workflows
   (Ctrl+B)". Press toggles the workflow switcher, as today. The active workflow is always
   the one the current action will run (section 5).

Centre, absolutely centred in the window, Studio page only: the mode switch,
`key("workspace-mode-switch")`, a `ui::segmented` with "Create" and "Graph", each with a
14 pt icon (`CREATE`, `GRAPH`), width 168. Ctrl or Cmd+G toggles it and returns to the
Studio page from any other page, as today.

Trailing, `pr = chrome.trailing.max(8)`: the activity capsule, `key("activity-capsule")`,
height 28, pill, px 10, gap 8, hover `hover`. Press opens the queue popover, as today.

| State | Content |
| --- | --- |
| Idle, connected | 6 px `ok` dot. At 1320 px or wider: `CHIP` 14 pt in `faint` and "RTX 5090 · 11.2 / 32 GB" in `NUM` `muted`. |
| Running | 6 px `live` dot (pulsing), "16 / 24" in `NUM` `ink`, a 40 x 3 `progress`, and "+2" in a neutral badge when more runs wait. |
| Starting | 6 px `warn` dot, "Starting" in `SMALL` `muted`. |
| Offline | 6 px `danger` dot, "Offline" in `SMALL` `danger`, then the existing "Start" button when the profile can start the service. |
| Failed | 6 px `danger` dot, "Failed" in `SMALL` `danger`. |
| Demo | As idle, with a `Warn` badge "Demo" after the text. |

The GPU name is `stats.devices[0].name` with "NVIDIA GeForce " and any trailing
parenthesis removed. VRAM is `(vram_total - vram_free)` and `vram_total` in GiB. Refresh
`/system_stats` on connect, after each run finishes and when the popover opens. The queue
popover keeps its content and gains a first row: the GPU name, a `progress` bar of VRAM in
use and the "11.2 / 32 GB" figure. `demo_stats()` changes to "NVIDIA GeForce RTX 5090
(Demo)" with 32 GiB total and 20.8 GiB free.

### Rail (72 px, `canvas`, no border)

Each page is an 18 pt icon with its name under it in `NUM_SM`, 52 px tall, radius 12, so the
rail never needs to open over the page to say what it holds (it used to expand on hover, and
on Windows the expanded panel covered the page). The active page has the matched
`rail-active-pill` fill and `rail-active-bar`. The three utility buttons at the bottom stay
icon only and name themselves in a tooltip.

| Position | Label and key | Icon | Goes to |
| --- | --- | --- | --- |
| Top 1 | Create, `top-tab-Create` | `CREATE` | `Page::Studio` |
| Top 2 | Gallery, `top-tab-Gallery` | `GALLERY` | `Page::Gallery` |
| Top 3 | Workflows, `top-tab-Workflows` | `WORKFLOWS` | `Page::Workflows` |
| Top 4 | Models, `top-tab-Models` | `MODELS` | `Page::Manager` |
| Top 5 | Server, `top-tab-Server` | `SERVER` | `Page::Server` |
| Bottom 1 | Command palette, `toolbar-palette` | `SEARCH` | opens the palette |
| Bottom 2 | Appearance, `toolbar-theme` | `SUN` in dark, `MOON` in light | toggles the theme |
| Bottom 3 | Settings, `toolbar-settings` | `SETTINGS` | opens settings |

### Project switcher

A `t.floating` panel, width 320, radius 12, anchored under `project-pill`
(`Side::Bottom`, `Align::Start`, gap 6), with a scrim that closes it. `key("project-popover")`.

- Header: `section_label("Projects")` and the count.
- One row per project on this server, newest activity first, `key("project-row-{id}")`,
  height 44: a 32 x 32 thumbnail of its newest take (radius 6, `well` when empty), the name
  in `LABEL`, "42 takes" in `SMALL` `muted`, a `CHECK` on the active one. On the active row,
  a 24 px `EDIT` button renames it through the existing rename dialog pattern.
- Footer row `key("project-new")`: `PLUS` and "New project". It creates "Untitled project"
  (then "Untitled project 2", and so on), switches to it and opens the rename field.
- Picking a project switches the feed, clears the source and the compare tray, and closes
  the panel. Esc and an outside press close it.

Milestone 1 has create, rename and switch. Removing a project and moving takes between
projects come later.

### Workflow switcher (the existing panel, `key("sidebar")`)

Same anchor, width 340. Changes:

- A search field at the top (`workflow-switcher-search`).
- Rows keep `key("sb-wf-{id}")` inside `key("workflow-tabs-bar")`. Each row shows the name
  and, on the trailing side, the `action_badge` for each action the workflow supports. A
  workflow that cannot run shows a `Warn` badge with the reason ("Missing nodes", "Needs a
  mask", "Needs a video").
- The selected row has a `press` fill and `ink` text. No accent bar.
- Picking a workflow that supports the current action makes it that action's workflow.
  Picking one that does not switches the prompt bar to that workflow's first action. If that
  action needs a source and none is attached, the selected still take is attached; with no
  still take selected the prompt bar goes to Create and a toast says "Pick a take, then
  choose Vary, Edit, Upscale or Animate."
- The server card at the foot stays, restyled with the tokens above.

### The graph stays one press away

- The mode switch and Ctrl or Cmd+G, as today. `key("node-graph-page")` and
  `key("graph-node-{id}")` do not change.
- "Open in graph" on a take (tile More menu, detail view, compare view) calls
  `open_result_in_graph(result_id)`: it adds a workflow tab with
  `id = "take-{prompt_id}"`, `name = "{workflow} (take)"`, `source = WorkflowSource::Result`
  and the take's stored prompt, selects it, and switches to `WorkspaceMode::Graph`. If the
  tab already exists it is selected. It is a copy; editing it never changes the take.
- "Open in graph" in the composer's workflow menu opens the workflow the prompt bar is
  about to run, with the source already bound, so the graph shows exactly what will run.

### Shortcuts added to `shortcuts.rs`

All need a selected tile and no focused text field, except the last.

| Id | Chord | Does |
| --- | --- | --- |
| `take-vary` | `v` | Vary the selected take |
| `take-edit` | `e` | Edit the selected take |
| `take-animate` | `a` | Animate the selected take |
| `take-upscale` | `u` | Upscale the selected take |
| `take-rerun` | `r` | Rerun the selected take |
| `take-favorite` | `s` | Toggle favourite |
| `take-compare` | `c` | Add to or remove from the compare tray |
| `compare-open` | `shift+c` | Open the compare view |
| `take-graph` | `g` | Open the selected take in the graph |
| `source-detach` | `esc` | With a source attached and no overlay open, back to Create |

`mod+e` keeps opening the Tune drawer.

## 5. Workflow capability engine and action compatibility (`comfy-core`)

All of this is pure, synchronous and tested in `comfy-core`. The Rune crate asks questions
and renders answers. New code goes in `crates/comfy-core/src/capabilities.rs`
(`workflows.rs` is 2,686 lines already) and is re-exported from `workflows.rs` with
`pub use crate::capabilities::*;`.

### Types (`types.rs`)

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionKind {
    #[default]
    Create,
    Vary,
    Edit,
    Upscale,
    Animate,
}
```

| | `label()` | `cta()` | `lineage_label()` | `running_label()` | `needs_source()` | Icon |
| --- | --- | --- | --- | --- | --- | --- |
| `Create` | Create | Generate | (none) | Generating | no | `CREATE` |
| `Vary` | Vary | Vary | Variation | Varying | yes | `VARY` |
| `Edit` | Edit | Edit | Edit | Editing | yes | `EDIT` |
| `Upscale` | Upscale | Upscale | Upscaled | Upscaling | yes | `UPSCALE` |
| `Animate` | Animate | Animate | Animated | Animating | yes | `ANIMATE` |

Rerun is not an `ActionKind`. It repeats a take's own action with a new seed.

`GenerationResult` gains these fields, all `#[serde(default)]` so old data loads:

```rust
pub action: ActionKind,          // what made this take
pub parent: Option<String>,      // result id of the source take
pub project: Option<String>,     // project id; None means the default project
pub animated: bool,              // a clip or an animated image
pub frame_rate: Option<f32>,
pub frame_count: Option<u32>,
pub input_ref: Option<String>,   // cached LoadImage value for using this take as a source
```

`duration_secs` stays and keeps meaning render time. Label it "Render time" in the UI.
Clip length is `frame_count / frame_rate`.

### Reading a workflow: `classify(prompt) -> Capabilities`

```rust
pub struct Capabilities {
    pub actions: Vec<ActionKind>,          // empty when blocked
    pub output: Option<MediaKind>,
    pub source_slot: Option<ImageSlot>,
    pub extra_image_slots: Vec<ImageSlot>,
    pub blocked: Option<Blocked>,
    pub family: ModelFamily,
}
pub struct ImageSlot { pub node_id: String, pub key: String, pub class_type: String, pub core_loader: bool }
pub enum Blocked { NoOutput, NeedsMask, NeedsVideoInput, NeedsSeveralImages }
```

`classify` takes the run-format `Prompt` after `bypass_nodes` has removed bypassed nodes. It
needs no node definitions, so it works offline and on imported JSON. `lc` below is the
node's `class_type` in lower case. Every rule is a fixed string test, so the same graph
always gets the same answer.

Step 1, the output kind.

- Video when any node's `lc` contains `savevideo`, `savewebm`, `saveanimated` or
  `videocombine`. That covers `SaveVideo`, `SaveWEBM`, `SaveAnimatedWEBP`,
  `SaveAnimatedPNG` and `VHS_VideoCombine`. `CreateVideo` only builds a clip for
  `SaveVideo`, so it needs no rule.
- Otherwise image when any node's `lc` contains `saveimage` or `previewimage`.
- Otherwise `blocked = NoOutput`.

Step 2, the inputs.

- An image loader is a node whose `lc` contains `loadimage`, does not contain `mask`, and
  has a string `image` input. This matches today's `has_image_input`.
- `blocked = NeedsVideoInput` when any node's `lc` contains `loadvideo`.
- `blocked = NeedsMask` when any node's `lc` contains `loadimagemask`, or any input in the
  graph links to output slot 1 (the mask) of an image loader. Milestone 1 has no mask
  painter, and a generated image has no alpha to stand in for one.
- With more than one image loader, score each and take the highest as the source slot. Add
  100 when its `_meta.title` in lower case contains `source`, `input`, `init`, `start` or
  `first`. Subtract 100 when it contains `mask`, `ref`, `style`, `control`, `pose`,
  `depth`, `canny`, `ipadapter`, `last` or `end`. Break ties by the fewest links between the
  loader and the output node, then by the lowest numeric node id. The rest are
  `extra_image_slots` and keep the file names saved in the workflow.
- `blocked = NeedsSeveralImages` when an extra slot feeds an input named `end_image`,
  `last_image` or `last_frame`, or a node whose `lc` contains `firstlast`. The app cannot
  fill a second frame yet.
- `core_loader` is true when `class_type` is exactly `LoadImage`.

Step 3, the markers.

- Edit marker: any node's `lc` contains `inpaint`, `kontext`, `qwenimageedit`, `imageedit`,
  `instructpix`, `referencelatent`, `setlatentnoisemask`, `differentialdiffusion`,
  `omnigen` or `fluxfill`; or any string input whose key ends in `_name` has a lower case
  value containing `kontext`, `qwen_image_edit`, `qwen-image-edit`, `inpaint`, `flux1-fill`,
  `fill-dev`, `instruct` or `omnigen`.
- Upscale marker: any node's `lc` contains `upscale`, `supir`, `seedvr` or `esrgan`. That
  covers `UpscaleModelLoader`, `ImageUpscaleWithModel`, `UltimateSDUpscale` and
  `LatentUpscale`.

Step 4, the decision. First matching row wins.

| Blocked | Output | Source slot | Marker | `actions` |
| --- | --- | --- | --- | --- |
| yes | any | any | any | none |
| no | video | none | any | `[Create]` |
| no | video | yes | any | `[Animate]` |
| no | image | none | any | `[Create]` |
| no | image | yes | edit | `[Edit]` |
| no | image | yes | upscale | `[Upscale]` |
| no | image | yes | none | `[Vary]` |

Notes on the table. A text to image graph with a hires `LatentUpscale` pass has no source
slot, so it is Create. An edit graph that ends in an upscaler is Edit, because the edit
marker is tested first. A reference-only graph (IPAdapter, Redux) with an empty latent is
Vary: it makes a new image from the source.

The automatic answer is one action. A workflow serves more than one only when you say so:
the Workflows page has a "Use for" row of five toggles per workflow. The choice is kept in
settings as `workflow_actions: BTreeMap<String, Vec<ActionKind>>`, keyed by
`"{server}|{server_file}"` or the workflow id. `actions_for(workflow, overrides)` returns the
override when there is one, filtered to what the graph can physically do: an action that
needs a source is dropped when there is no source slot, and Create is dropped when there is
one.

One fix in `controls_for`: a text node reachable from both the sampler's `positive` and
`negative` inputs is the prompt, not the negative prompt. Today the negative test runs
first, which mislabels the Flux Kontext template, where `ConditioningZeroOut` hangs off the
positive encoder. Test it with the Image edit starter below.

### What can run on this server: `missing_nodes(prompt, definitions) -> Vec<String>`

Every `class_type` in the prompt that is not a key of `definitions`. Empty definitions
(not connected yet) return an empty list. A workflow with missing nodes is never offered
in the prompt bar. The Workflows page lists it with a `Warn` badge "Missing nodes" and the
class names in its tooltip.

### Model families: `model_family(file_name) -> ModelFamily`

Lower case the file name and take the first row that matches.

| Contains | Family |
| --- | --- |
| `kontext` | `FluxKontext` |
| `qwen` and `edit` | `QwenEdit` |
| `qwen` | `QwenImage` |
| `wan` and one of `i2v`, `ti2v`, `flf2v`, `fun` | `WanImageToVideo` |
| `wan` | `WanTextToVideo` |
| `ltx` | `Ltxv` |
| `hunyuan` and `video` | `HunyuanVideo` |
| `svd` or `stable_video` | `Svd` |
| `flux` | `Flux` |
| `sd3` or `sd35` | `Sd3` |
| `esrgan`, `ultrasharp`, `swinir`, or starts with a digit and `x` (`4x-`, `2x_`) | `Upscaler` |
| `xl`, `pony`, `illustrious`, `noob` or `anima` | `Sdxl` |
| `sd15`, `v1-5` or `1.5` | `Sd15` |
| anything else | `Unknown` |

`Capabilities.family` is the family of the workflow's model control value. The model
control is the first control whose key is `ckpt_name`, `unet_name` or `model_name`, as in
`composer.rs` today.

### Compatibility filtering

Three questions, three functions. The prompt bar shows only what they return.

1. Which workflows? `compatible_workflows(workflows, action, source, definitions, overrides)`
   returns the workflows where `action` is in `actions_for`, `missing_nodes` is empty, and,
   when the action needs a source, the source is a still image. Order: the workflow last
   used for this action, then server workflows, recipes, imported, starters, each group by
   name. Clips cannot be a source in Milestone 1.
2. Which models? `compatible_models(control, family)` returns the options of the model
   control whose `model_family` equals `family`. When `family` is `Unknown` it returns every
   option. The menu ends with a "Show all files" row that lifts the filter for that menu,
   because a file name can be misleading.
3. Which controls? `action_controls(action, controls) -> ActionControls` picks controls out
   of `controls_for` by key. The first control with a listed key wins.

| Slot | Keys, in order | Used by |
| --- | --- | --- |
| `width`, `height` | `width` and `height` on the same node | Create (Aspect), Animate (Resolution) |
| `strength` | `denoise` on the sampler nearest the output, else `denoise` on any node, else `strength`, else `weight` | Vary |
| `scale` | `scale_by`, `upscale_by`, `scale` | Upscale |
| `frames` | `length`, `num_frames`, `frames`, `video_frames` | Animate |
| `fps` | `fps`, `frame_rate` | Animate |
| `steps`, `cfg`, `guidance`, `sampler_name`, `scheduler`, `shift` | by the same key | every action that has them |
| `seed` | `seed`, `noise_seed` | every action that has one |
| `upscale_model` | `model_name` on a node whose `lc` contains `upscale` | Upscale |

What the prompt bar shows for each action. A chip or row appears only when its control
exists in the workflow.

| Action | Prompt | Key chips in the control strip | Settings popover, in order | Primary action |
| --- | --- | --- | --- | --- |
| Create | "Describe what you want to see" | Aspect, Count | Steps, CFG or Guidance, Sampler, Scheduler; Seed; LoRAs; Pinned controls | Generate |
| Vary | The source's prompt, caret at the end | Strength, Count | Steps, CFG or Guidance; Seed; LoRAs; Pinned controls | Vary |
| Edit | Empty. "Describe the change" | Count | Steps, Guidance or CFG; Seed; LoRAs; Pinned controls | Edit |
| Upscale | Hidden when the workflow has no prompt node, else the source's prompt | Scale | Upscale model; Steps and Strength when the graph has a sampler; Pinned controls | Upscale |
| Animate | The source's prompt, all selected. "Describe the motion" | Length | Frame rate, Resolution, Steps, CFG, Shift; Seed; LoRAs; Pinned controls | Animate |

Every settings popover ends with the same footer: the switches "Negative prompt", "Auto
queue" and "Select new takes as they finish", then "All controls" (the Tune drawer) and
"Interrupt and generate". Width and height are hidden for Vary, Edit and Upscale, because
the size follows the source. The source slot's own `image` control never appears in the
popover or as an editable row in the Tune drawer; the source bar owns it.

Chip details:

- Aspect and Count: as today (`chip-size`, `batch-runs-cycle`; Count cycles 1, 2, 4).
- Strength (`chip-strength`): the chip reads "Strength 0.55". Its popover has three preset
  buttons, Subtle 0.35, Balanced 0.55, Strong 0.75, and a `slider` from 0.05 to 1.00 in
  steps of 0.05.
- Scale (`chip-scale`): the chip reads the control value with "×" ("1×", "0.5×"). When the
  upscale model's file name starts with a digit and `x`, multiply by that digit and show
  the result ("4×", "2×"). The popover is a `stepper` over the control's range.
- Length (`chip-length`): the chip reads seconds, `frames / fps` to one decimal ("5.0 s").
  The popover has presets 3 s and 5 s and a `stepper` in frames. A preset sets
  `frames = round(seconds * fps)`, snapped with the existing `snap_step` to the control's
  step and minimum from the node definitions (Wan lengths are 4n + 1).
- Resolution (Animate, in the popover): 480p and 720p. It writes
  `fit_dims(source_w, source_h, target, 32)` into `width` and `height`, where target is
  399,360 pixels (832 × 480) or 901,120 pixels (1280 × 704).
  `fit_dims(w, h, area, m)` is `(round(sqrt(area * w / h) / m) * m, round(sqrt(area * h / w) / m) * m)`,
  each at least `m`. It runs when a source is attached and when the preset changes.

### Carrying the source forward

The rule the user sees: pick an action on a take and that take is the input. No export, no
file name, no graph.

`bind_source(prompt, slot, value) -> Prompt` writes `value` into the source slot's input.
There are two ways to get a value. Both stay inside the allowlist: `GET /view` and
`POST /upload/image` are already allowed and no route is added.

1. By reference, with no bytes moved and nothing written to the server. ComfyUI's core
   `LoadImage` resolves annotated file names: `name.png [output]`, `sub/name.png [temp]`,
   `name.png [input]`. `source_value(asset)` builds it:
   `"{subfolder}/{filename} [{type}]"`, or `"{filename} [{type}]"` when the subfolder is
   empty. Use this when `slot.core_loader` is true, the take is on the connected server and
   its asset type is `output`, `temp` or `input`. It is instant, so the primary action is
   ready as soon as the source bar appears. Check on the server: run the Image variation
   starter once against a take in `output` and once against a take in `temp`.

2. By upload, when the loader is not the core `LoadImage`, or the server rejects the
   reference. Fetch the take's bytes with `ComfyClient::fetch_asset` and send them with
   `ComfyClient::upload_image`, which gains one parameter:

   ```rust
   pub async fn upload_image(&self, server: &str, filename: String, mime: &str,
       bytes: Vec<u8>, subfolder: Option<&str>) -> Result<Value, String>
   ```

   The only accepted subfolder is the constant `INPUT_SUBFOLDER = "comfy-studio"`; any other
   value is an error before a request is made, with a test. The file name is
   `cs-{first 12 hex digits of sha256(result id)}.{extension}`. No `overwrite` field is
   sent: ComfyUI reuses an existing file with the same name and content. The response's
   `subfolder` and `name` give the value, `"comfy-studio/cs-1a2b3c4d5e6f.png"`. Store it in
   `GenerationResult.input_ref` so the next action on that take is instant. While it runs,
   the source bar shows "Preparing source" and the primary action is disabled with that
   tooltip. A failure shows "Could not prepare the source: {error}" in the source bar with a
   "Try again" button.

   Fallback from 1 to 2: when `/prompt` rejects a run with a node error on the source slot's
   node, upload once, bind the uploaded value and submit again. Remember for the session
   that this server needs uploads.

   The upload writes one image into the server's `input/comfy-studio/` folder. That is a
   server write outside an explicit Save, so `AGENTS.md` needs one more rule line, given in
   section 8, approved by the owner before this path ships. The by-reference path needs no
   rule change.

A take in `temp` disappears when ComfyUI restarts. If a run fails because its source file
is gone, the toast says "The source image is no longer on the server." The take stays in
the project with its settings.

Demo mode uses the by-reference value and makes no request. The simulated run reads the
job's parent and action to draw its result (section 6, Demo art).

### Running an action

`build_run` in `state.rs` does, in order: take the workflow for the action, `bind_source`
when there is a source, then today's `run_prompt`, `bypass_nodes` and `apply_output_mode`.
`extra_data` gains three keys next to `studio_workflow`, `create_time` and
`preview_method`:

```json
"studio_action": "vary",
"studio_parent": "http://<your-comfyui-host>:8188|<prompt id>|7|ComfyStudio/x_0001.png",
"studio_project": "<project id>"
```

`results_from_history` reads them into `action`, `parent` and `project`. It also sets
`animated` when the output entry sits beside `"animated": [true]` or the file is a video,
and fills `frame_rate` and `frame_count` from `video_meta(prompt)`: the `fps` or
`frame_rate` control and the `frames` control from the table above. `QueuedJob` carries
`action`, `parent` and `project` too, so the live tile and demo runs know them before
history arrives.

Rerun: `rerun(result_id)` submits the take's stored prompt through the same pipeline with
`SeedMode::Random` for that one run, count 1, and the take's own `action` and `parent`.
The stored prompt already holds the bound source value. It does not touch the prompt bar.

### Starter workflows

Five built-in workflows cover the loop. They are the demo fixtures and the templates for a
live server. On a live server a starter is offered only when `missing_nodes` is empty; when
its model file is not in the server's list, the Model chip shows "Pick a model" in `warn`
and the primary action is disabled until one is chosen. Check on the server: compare each
graph with `/object_info` on the GPU host and adjust input names if the installed ComfyUI
differs.

`starter_workflows() -> Vec<Workflow>` returns them in this order, all
`WorkflowSource::Starter`, `opens_in_app_mode: true`. `anime_lora_workflow()`
(`starter-anima`) stays as it is; scenes and tests use it.

1. `starter-sdxl`, "Text to image". Today's `starter_workflow()` graph, renamed from
   "SDXL Studio". Classifies as Create.

2. `starter-vary`, "Image variation". Classifies as Vary. Pinned: `5:denoise`, `5:steps`.

```json
{
  "1": { "class_type": "CheckpointLoaderSimple", "inputs": { "ckpt_name": "sd_xl_base_1.0.safetensors" }, "_meta": { "title": "Load checkpoint" } },
  "2": { "class_type": "CLIPTextEncode", "inputs": { "text": "", "clip": ["1", 1] }, "_meta": { "title": "Positive prompt" } },
  "3": { "class_type": "CLIPTextEncode", "inputs": { "text": "blurry, watermark, oversaturated, deformed", "clip": ["1", 1] }, "_meta": { "title": "Negative prompt" } },
  "10": { "class_type": "LoadImage", "inputs": { "image": "" }, "_meta": { "title": "Source image" } },
  "11": { "class_type": "VAEEncode", "inputs": { "pixels": ["10", 0], "vae": ["1", 2] }, "_meta": { "title": "Encode source" } },
  "5": { "class_type": "KSampler", "inputs": { "model": ["1", 0], "positive": ["2", 0], "negative": ["3", 0], "latent_image": ["11", 0], "seed": 420819, "steps": 28, "cfg": 6.5, "sampler_name": "dpmpp_2m", "scheduler": "karras", "denoise": 0.55 }, "_meta": { "title": "KSampler" } },
  "6": { "class_type": "VAEDecode", "inputs": { "samples": ["5", 0], "vae": ["1", 2] }, "_meta": { "title": "VAE decode" } },
  "7": { "class_type": "SaveImage", "inputs": { "images": ["6", 0], "filename_prefix": "ComfyStudio/Vary" }, "_meta": { "title": "Save image" } }
}
```

3. `starter-edit`, "Image edit" (Flux Kontext). Classifies as Edit. Pinned: `22:guidance`,
   `5:steps`.

```json
{
  "1": { "class_type": "UNETLoader", "inputs": { "unet_name": "flux1-dev-kontext_fp8_scaled.safetensors", "weight_dtype": "default" }, "_meta": { "title": "Load edit model" } },
  "2": { "class_type": "DualCLIPLoader", "inputs": { "clip_name1": "clip_l.safetensors", "clip_name2": "t5xxl_fp8_e4m3fn_scaled.safetensors", "type": "flux" }, "_meta": { "title": "Load text encoders" } },
  "3": { "class_type": "VAELoader", "inputs": { "vae_name": "ae.safetensors" }, "_meta": { "title": "Load VAE" } },
  "10": { "class_type": "LoadImage", "inputs": { "image": "" }, "_meta": { "title": "Source image" } },
  "11": { "class_type": "FluxKontextImageScale", "inputs": { "image": ["10", 0] }, "_meta": { "title": "Fit to model size" } },
  "12": { "class_type": "VAEEncode", "inputs": { "pixels": ["11", 0], "vae": ["3", 0] }, "_meta": { "title": "Encode source" } },
  "20": { "class_type": "CLIPTextEncode", "inputs": { "text": "", "clip": ["2", 0] }, "_meta": { "title": "Edit instruction" } },
  "21": { "class_type": "ReferenceLatent", "inputs": { "conditioning": ["20", 0], "latent": ["12", 0] }, "_meta": { "title": "Reference the source" } },
  "22": { "class_type": "FluxGuidance", "inputs": { "conditioning": ["21", 0], "guidance": 2.5 }, "_meta": { "title": "Guidance" } },
  "23": { "class_type": "ConditioningZeroOut", "inputs": { "conditioning": ["20", 0] }, "_meta": { "title": "Empty negative" } },
  "5": { "class_type": "KSampler", "inputs": { "model": ["1", 0], "positive": ["22", 0], "negative": ["23", 0], "latent_image": ["12", 0], "seed": 731204, "steps": 20, "cfg": 1.0, "sampler_name": "euler", "scheduler": "simple", "denoise": 1.0 }, "_meta": { "title": "KSampler" } },
  "6": { "class_type": "VAEDecode", "inputs": { "samples": ["5", 0], "vae": ["3", 0] }, "_meta": { "title": "VAE decode" } },
  "7": { "class_type": "SaveImage", "inputs": { "images": ["6", 0], "filename_prefix": "ComfyStudio/Edit" }, "_meta": { "title": "Save image" } }
}
```

4. `starter-upscale`, "Upscale". Classifies as Upscale. No sampler, no prompt, so the
   prompt field is hidden. Pinned: `3:scale_by`. Its model is `RealESRGAN_x4plus_anime_6B.pth`,
   and any file in `upscale_models` stands in for it. Two more routes sit beside it:
   `starter-upscale-refine` ("Upscale and refine", a light Anima pass at 0.3 denoise after
   the model) and `starter-seedvr2-upscale` ("SeedVR2 upscale", which needs the SeedVR2
   custom node). Anime pictures get the plain model first and the refine next; photos get
   SeedVR2 first when it can run.

```json
{
  "10": { "class_type": "LoadImage", "inputs": { "image": "" }, "_meta": { "title": "Source image" } },
  "1": { "class_type": "UpscaleModelLoader", "inputs": { "model_name": "RealESRGAN_x4plus_anime_6B.pth" }, "_meta": { "title": "Load upscale model" } },
  "2": { "class_type": "ImageUpscaleWithModel", "inputs": { "upscale_model": ["1", 0], "image": ["10", 0] }, "_meta": { "title": "Upscale" } },
  "3": { "class_type": "ImageScaleBy", "inputs": { "image": ["2", 0], "upscale_method": "lanczos", "scale_by": 1.0 }, "_meta": { "title": "Final scale" } },
  "7": { "class_type": "SaveImage", "inputs": { "images": ["3", 0], "filename_prefix": "ComfyStudio/Upscale" }, "_meta": { "title": "Save image" } }
}
```

5. `starter-animate`, "Image to video" (Wan 2.2 TI2V 5B, core nodes). Classifies as
   Animate. Pinned: `12:length`, `30:fps`, `5:steps`.

```json
{
  "1": { "class_type": "UNETLoader", "inputs": { "unet_name": "wan2.2_ti2v_5B_fp16.safetensors", "weight_dtype": "default" }, "_meta": { "title": "Load video model" } },
  "2": { "class_type": "CLIPLoader", "inputs": { "clip_name": "umt5_xxl_fp8_e4m3fn_scaled.safetensors", "type": "wan" }, "_meta": { "title": "Load text encoder" } },
  "3": { "class_type": "VAELoader", "inputs": { "vae_name": "wan2.2_vae.safetensors" }, "_meta": { "title": "Load VAE" } },
  "4": { "class_type": "ModelSamplingSD3", "inputs": { "model": ["1", 0], "shift": 8.0 }, "_meta": { "title": "Sampling shift" } },
  "10": { "class_type": "LoadImage", "inputs": { "image": "" }, "_meta": { "title": "Start image" } },
  "20": { "class_type": "CLIPTextEncode", "inputs": { "text": "", "clip": ["2", 0] }, "_meta": { "title": "Positive prompt" } },
  "21": { "class_type": "CLIPTextEncode", "inputs": { "text": "static, blurry, low quality, watermark, text", "clip": ["2", 0] }, "_meta": { "title": "Negative prompt" } },
  "12": { "class_type": "Wan22ImageToVideoLatent", "inputs": { "vae": ["3", 0], "start_image": ["10", 0], "width": 1280, "height": 704, "length": 121, "batch_size": 1 }, "_meta": { "title": "Video latent" } },
  "5": { "class_type": "KSampler", "inputs": { "model": ["4", 0], "positive": ["20", 0], "negative": ["21", 0], "latent_image": ["12", 0], "seed": 55120, "steps": 20, "cfg": 5.0, "sampler_name": "uni_pc", "scheduler": "simple", "denoise": 1.0 }, "_meta": { "title": "KSampler" } },
  "6": { "class_type": "VAEDecode", "inputs": { "samples": ["5", 0], "vae": ["3", 0] }, "_meta": { "title": "VAE decode" } },
  "30": { "class_type": "CreateVideo", "inputs": { "images": ["6", 0], "fps": 24 }, "_meta": { "title": "Create video" } },
  "7": { "class_type": "SaveVideo", "inputs": { "video": ["30", 0], "filename_prefix": "ComfyStudio/Animate", "format": "auto", "codec": "auto" }, "_meta": { "title": "Save video" } }
}
```

`demo_definitions()` gains every class used above, with the inputs shown and their ranges:
`LoadImage`, `VAEEncode`, `UNETLoader`, `DualCLIPLoader`, `CLIPLoader`, `VAELoader`,
`FluxKontextImageScale`, `ReferenceLatent`, `FluxGuidance` (guidance 0 to 100, step 0.1),
`ConditioningZeroOut`, `UpscaleModelLoader`, `ImageUpscaleWithModel`, `ImageScaleBy`
(scale_by 0.01 to 8, step 0.01), `ModelSamplingSD3` (shift 0 to 100, step 0.01),
`Wan22ImageToVideoLatent` (width and height 32 to 4096 step 32, length 1 to 1024 step 4),
`CreateVideo` (fps 1 to 120) and `SaveVideo`. Loader combos list the file named in the
starter plus one more file of the same family and one of another family, so the family
filter has something to hide.

Tests in `capabilities.rs`: each starter classifies as listed; `starter-anima` is Create; a
graph with `LoadImageMask` is `NeedsMask`; a graph with `VHS_LoadVideo` is
`NeedsVideoInput`; a graph with `VHS_VideoCombine` and a `LoadImage` is Animate; a two
loader graph picks the loader titled "Source image" over one titled "Style reference";
`source_value` formats with and without a subfolder; `bind_source` changes only the slot;
`fit_dims(1024, 1024, 901120, 32)` is `(960, 960)` and `fit_dims(896, 1152, 901120, 32)` is
`(832, 1088)`; `model_family` covers one file per row; `missing_nodes` names an unknown
class; `actions_for` drops impossible overrides.

## 6. Project feed, result tiles and the adaptive prompt bar

Files: `studio_view.rs` (page), `stage.rs` (feed and tiles), `composer.rs` (prompt bar),
`state.rs` (actions and projects), new `projects.rs` (project files).

### Project model

ComfyUI keeps history in memory, so today the feed is empty after the server restarts. A
project is therefore stored by the app, on this machine, and server history is merged into
it.

```rust
// comfy-core/src/types.rs
pub struct Project {
    pub version: u32,            // 1
    pub id: String,              // uuid, or "default"
    pub name: String,
    pub server: String,          // profile URL the takes live on
    pub created: u64,
    pub updated: u64,
    pub takes: Vec<GenerationResult>,   // newest first
    pub compare: Vec<String>,           // result ids in the tray, at most 4
}
```

- Files: `<settings dir>/projects/<id>.json`, one per project, next to `settings.json`.
  `projects.rs` loads them at start, writes with a temporary file and a rename, at most
  once a second after a change, and never during headless scenes or in Demo
  (`persist_settings` is false). These are local files. Nothing about projects is written to
  the server.
- Every server profile has a project with id `default`, named "Main". It cannot be renamed
  away or removed.
- Lineage is two fields on each take: `parent` (the source take's id) and `action`. Children
  of a take are the takes whose `parent` is its id. No separate tree is stored.
- Favourites stay the global `favorites` set in settings, as today. A project file does not
  copy them.
- Limit: 2,000 takes per file. Past that, the oldest takes that are not favourites leave the
  file. No server file is touched.

How server history flows in, on connect and whenever history is fetched:

1. For each result from `/history`, its project is `extra_data.studio_project` when that
   names a project of this server on this machine, and `default` otherwise. So everything
   already on the server, including runs made in the ComfyUI web page, appears in Main with
   action Create and no parent.
2. A result whose id is already in a project updates that record (duration, dimensions).
   A new one is inserted by `created`.
3. Takes in a project that history no longer lists stay. Their files are still on the
   server and `GET /view` still serves them.
4. When `GET /view` returns 404 for a take, its tile shows "File missing" on a `well`
   background with one action, "Remove from project", which only edits the project file.

State: `s.results` stays the list of all takes for the connected server (the Gallery uses
it). `s.active_project: String` picks the feed. `s.feed_results()` returns the takes whose
`project` is the active one (`None` counts as `default`), newest first. Arrow-key stepping
and the detail view walk the feed's list when opened from the feed, and the Gallery's
filtered list when opened from the Gallery. Settings gain `active_project`,
`action_workflows: BTreeMap<ActionKind, String>`, `workflow_actions`, `run_on_press: bool`
(default true) and `vary_count: u32` (default 2).

### Prompt bar state

```rust
pub struct SourceTake { pub result_id: String, pub value: Option<String>, pub status: SourceStatus }
pub enum SourceStatus { Ready, Preparing, Failed(String) }

pub action: ActionKind,                      // StudioApp, default Create
pub source: Option<SourceTake>,
pub drafts: HashMap<ActionKind, String>,     // prompt text per action
```

`arm_action(action, result_id)` is the one entry point for every Vary, Edit, Upscale and
Animate press, from a tile, the detail view, the compare view or a shortcut:

1. Store the current prompt text in `drafts[self.action]`.
2. Pick the workflow: the last one used for this action if it is still in
   `compatible_workflows`, else the first compatible one. With none, stop and toast
   "No workflow on this server can {action}. Add one in Workflows." with the action
   "Workflows".
3. Set `action`, `source` and `active_workflow_id`. Resolve the source value (section 5).
4. Fill the prompt as in the action table: the source's prompt for Vary, Upscale and
   Animate (all selected for Animate), `drafts[Edit]` or empty for Edit.
5. For Animate with a width and height control, write `fit_dims` for the source. For Vary
   with a count, set the count to `vary_count`.
6. Select the source tile, scroll the composer into view and focus the prompt.
7. When `run_on_press` is on and the action is Vary or Upscale, and the press did not hold
   Alt, call `generate`. Edit waits for an instruction. Animate waits because a clip costs
   minutes of GPU time.

`detach_source()` goes back to Create: store the draft, clear `source`, restore
`drafts[Create]`, select the Create workflow. The source bar's close button, Esc and the
Create tab call it. Switching the action with a source attached is `arm_action` with the
same take and never runs on its own.

`generate` is unchanged for Create. For the other actions it runs `build_run` from
section 5 and tags the queued job with the action, parent and project. A finished run keeps
the source attached, so pressing the primary action again makes another take from the same
source.

### Feed layout

`build_feed` keeps the masonry (`masonry_grid`, `column_count`, the `image-well` and
`filmstrip` keys, `filmstrip-{prompt_id}` on each tile, the 96 take limit and the "older in
gallery" tile). The starfield is gone; the page is plain `canvas`.

- Top of the feed, scrolling with it: a 32 px row with `ui::tabs` "All" and "Favorites"
  (`feed-filter`), and on the trailing side the count in `SMALL` `faint` ("128 takes").
  The row has the feed's 24 px side padding and 12 px below it.
- Order: queued and live tiles first, then takes newest first.
- Under the composer the feed fades into `canvas` with the existing 160 px linear gradient.
  `FEED_BOTTOM_PAD` becomes 440 to clear the taller composer with a source bar.

### Take tile

```
┌──────────────────────────────┐   selected or hovered
│ [▶ 5.0 s] [● Variation]  ☆ ⧉ ⤢│   badges stay; the three round pills appear
│                              │
│                              │
│░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░│   scrim from 45% of the height
│ cinematic courtyard at dusk… │   caption, 1 line
│ Text to image · 1024 × 1024  │   meta
│ [Vary] [Edit] [Animate] [Rerun] […]│
└──────────────────────────────┘
```

Layers, bottom to top:

1. Frame: `w_full`, `aspect_ratio` clamped to 0.45 to 2.4 as today, radius 12,
   `clip_rounded(12)`, `well` fill, `hover_group()`, pointer cursor.
2. Media: the image with `SurfaceFit::Fill`, or the clip (below).
3. Always visible, pinned 8 px from the top left, 4 px apart: the clip badge when the take
   is animated, then the lineage badge when its action is not Create. The clip badge is a
   `media_badge` with a 10 pt `PLAY` and "5.0 s". The lineage badge is a `media_badge` with a
   6 px dot in the dark-theme tint of the action and the lineage label ("Variation", "Edit",
   "Upscaled", "Animated").
4. Always visible when the take is a favourite and the overlay is hidden: a 14 pt `STAR` in
   `media_favorite` on a 24 px `glass` circle, 8 px from the top right. When the take is in
   the compare tray, a 20 px square with radius 6, `accent` fill and its letter (A to D) in
   `on_accent` `NUM_SM` sits to its left.
5. The overlay, `group_opacity(0.0, 1.0)`, or `group_opacity(1.0, 1.0)` on the selected
   tile:
   - A linear gradient over the whole tile: transparent to 45% of the height, then to
     `scrim_bottom` at the bottom edge.
   - Top right, 8 px in, 4 px apart: three round `media_pill`s. Favourite (`STAR_OFF`, or
     `STAR` in `media_favorite` when on), Compare (`COMPARE`, with `accent` fill and
     `on_accent` icon when the take is in the tray), Detail (`EXPAND`).
   - Bottom, 10 px padding: the caption (13 / 18, `glass_ink`, one line, truncated), the
     meta line (`NUM_SM`, `glass_muted`: workflow, size, then clip length or render time,
     joined with " · "), then 8 px, then the action row.
   - Action row, 4 px apart: Vary, Edit, Animate, Rerun as `media_pill`s with icon and
     label, then More (`MORE`, round). When the tile is narrower than 320 px the four are
     round, icon only, with tooltips. The tile width is
     `(pane - 2 * SIDE_PAD - (columns - 1) * GAP) / columns`, computed once in `build_feed`.
6. Selected: `.outline(2.0, 2.0, p.accent_text)`.

What each control does:

| Control | Key on the selected tile | Does |
| --- | --- | --- |
| Vary | `tile-vary` | `arm_action(Vary, id)` |
| Edit | `tile-edit` | `arm_action(Edit, id)` |
| Animate | `tile-animate` | `arm_action(Animate, id)` |
| Rerun | `tile-rerun` | `rerun(id)` |
| More | `tile-more` | Menu: Upscale, Reuse prompt, Reuse seed, Reuse all settings, Open in graph, Delete (only when `can_delete_result`) |
| Favourite | `tile-favorite` | Toggles the favourite |
| Compare | `tile-compare` | Adds to or removes from the tray |
| Detail | `tile-detail` | Selects the take and opens the detail view |

The row of pills keeps `key("image-actions")`. As today, only the selected tile carries
keys, so each appears once in the tree. The old `viewer-*` keys on tiles are retired
together with any test that reads them; the 14 keys in section 8 are not among them.

Shown only where supported. `action_state(action, take) -> Shown | Hidden | Disabled(reason)`:

| Case | Vary, Edit, Upscale, Animate | Rerun |
| --- | --- | --- |
| The take is a still image and a compatible workflow exists | Shown | Shown |
| The take is a still image and no compatible workflow exists | Disabled, tooltip "No {action} workflow on this server" | Shown |
| The take is a clip | Hidden | Shown |
| The take belongs to another server profile | Hidden | Hidden |
| The take has no stored graph (rare, old history) | Shown | Hidden |
| The take's file is missing | Hidden | Hidden |

Pointer and keys: a press selects the tile; a press on the selected tile, or a double
press, opens the detail view, as today. Left and Right move the selection. The letter
shortcuts in section 4 act on the selected tile.

### Live and queued tiles

A run shows in the feed the moment it is queued, at the size it will have: the source's
aspect ratio for an action with a source, else the workflow's latent size, as today.

- Queued: `raised` fill, "Queued" in `LABEL` `muted`, and "2 of 3" in `NUM` `faint` under
  it. On hover a round `media_pill` with `CLOSE` cancels the job (`cancel_queue_job`).
- Live with no preview yet: for an action with a source, the source image drawn at 35%
  opacity over `well`, so you see what is being worked on. For Create, `raised` with the
  shimmer. Centred over it, the action's running label ("Varying") in `LABEL` `glass_ink`
  for a source action or `muted` for Create.
- Live with a preview: the preview with `SurfaceFit::Fill`.
- In both live states: top left, a `media_badge` with a pulsing 6 px dot in `#93a5ff`,
  "16 / 24" and, after 50 ms, " · 7 s". Along the bottom edge, a 3 px `media_progress` line
  on its `#00000066` track, as wide as `step / max_steps`. The old 1 px scan line is gone.
- A double press opens it full screen, as today.

This is the one place the app shows off: the image resolving under a thin white line with
the step count ticking in tabular figures.

### Clips

Clips never bypass the client. `rune::Player::url` would open its own connection, so it is
not used. The bytes come through `ComfyClient::fetch_asset` (allowlisted `GET /view`, 128
MiB cap) and are written to `<cache dir>/comfy-studio/media/<sha256 of result id>.<ext>`.
The cache is trimmed to 2 GiB, least recently used first. The tile then plays the file with
`rune::Player::file(path)` (verified: Media Foundation on Windows, AVFoundation on macOS,
muted by default, a paused player draws its poster frame and holds no decoder).

- Load order: the newest 12 clips in the feed fetch automatically, like images. Others show
  `well` with a 20 pt `FILM` icon and fetch when the tile is hovered or selected.
- Tile: `el().video(&player, SurfaceFit::Fill)`, `set_looping(true)`. At rest it shows the
  poster. On hover (`on_hover_change`) it plays from the start; when the pointer leaves it
  pauses and seeks to 0. While playing, the clip badge reads the frame, "49 / 121" in
  `NUM_SM`, from `floor(player.time() * fps) + 1`, and a 3 px `media_progress` line along
  the bottom shows `time / duration`. `Player::set_waker` keeps those two moving.
- One clip plays at a time in the feed.
- Animated images (`SaveAnimatedWEBP`, GIF) are decoded by `ImageCache::load`, which plays
  them whenever they are drawn. They get the clip badge and no hover control.
- Formats: MP4 (H.264) plays on both platforms and is what the starter saves. A file the
  platform cannot decode shows `PlayerState::Failed`; the tile then shows `FILM`, the file
  name and "This format cannot play here", and its other actions still work.
- Vary, Edit, Upscale and Animate are hidden on clips in Milestone 1. Rerun, Favourite,
  Compare, Detail and Open in graph work.

### Demo art

Demo makes every step of the loop visible with no server. `demo.rs` gains:

```rust
pub struct DemoArt { pub variant: usize, pub jitter: f32, pub frames: u32 }
pub fn procedural_frame_rgba(width: u32, height: u32, art: &DemoArt, progress: f32, phase: f32) -> Vec<u8>
```

`jitter` moves the glow centre by up to 0.12 of the width and shifts the wave by the same
amount in radians. `phase` (0 to 1) drifts the horizon and the ripples for clips.
`procedural_artwork_rgba(w, h, v, p)` stays and calls the new function with no jitter and
phase 0.

| Simulated action | Result |
| --- | --- |
| Create | A new variant, as today |
| Vary | The parent's variant with `jitter = 0.04 + 0.03 * index`, so siblings look related |
| Edit | The parent's variant with the next palette |
| Upscale | The parent's art at twice the pixel size; dimensions double |
| Animate | The parent's art as 24 frames, `phase = i / 24`, 24 fps, shown as a clip; `frame_count` 121, `frame_rate` 24 |

Demo clips do not use `Player`. The tile draws frame `floor(hover_seconds * 12) % 24` while
hovered and frame 0 at rest, from 24 images made once per take at 320 px on the long edge.
`demo_results()` gains three takes so the feed shows lineage at first launch: a Variation
of `run-04` (`run-05`), an Upscaled of `run-03` (`run-06`) and an Animated of `run-05`
(`run-07`, 1280 × 704, 121 frames, 24 fps). Demo steps per action: 24 for Create and Vary,
20 for Edit and Animate, 4 for Upscale.

### The prompt bar (`composer.rs`)

One floating card, `key("prompt-composer")`, at most 760 px wide, radius 20, `floating`,
1 px `line`, `E3`, padding 12 horizontal and 10 vertical, 8 px between rows. Rows, top to
bottom:

```
╭──────────────────────────────────────────────────────────────────────╮
│ ┌────┐ Create  [Vary]  Edit  Upscale  Animate       From take · 1024 × 1024  × │  1
│ └────┘                                                                │
│ ( cinematic_lighting 980k )( rain_reflections 410k )                  │  2
│ cinematic architectural courtyard at dusk, warm lantern light         │  3
│ ─────────────────────────────────────────────────────────────────────│
│ Avoid                                                                 │  4
│ blurry, watermark                                                     │
│ ⑂ Image variation ⌄  ▣ sd_xl_base ⌄  Strength 0.55  × 2  ⚙    ■ Stop  [ Vary ↑ ] │  5
╰──────────────────────────────────────────────────────────────────────╯
```

Row 1, the action row, `key("composer-actions")`.

- With no source it is 28 px tall: `ui::tabs` with Create, Vary, Edit, Upscale, Animate.
  Create is selected. Pressing another tab uses the selected still take as the source
  (`arm_action`, never running on its own). With no still take selected, that tab is
  disabled with the tooltip "Select an image in the feed first".
- With a source it is 48 px tall, `key("composer-source")`: the source thumbnail (40 x 40,
  radius 8, `SurfaceFit::Fill`, 1 px `line`, press opens the detail view, tooltip "Source
  take"), 10 px, the same tabs with the current action selected in its tint and the tabs
  for actions this take cannot do disabled, a spacer, the status in `SMALL` `muted`
  ("From take · 1024 × 1024", or "Preparing source", or the failure text in `danger` with a
  "Try again" `Ghost` button), then a 28 px `icon_button` with `CLOSE`,
  `key("source-detach")`, tooltip "Back to Create (Esc)".
- A 1 px `line` separates row 1 from the rest when a source is attached.

Row 2, tag suggestions, as today (`tag-sug-{i}`): pills 24 px tall, radius 12, `hover` fill,
the active one in `accent_bg` with `accent_text`.

Row 3, the prompt, `key("positive-prompt-field")`: `Type::PROMPT`, `rune::auto_grow(.., 1, 6)`,
caret in `accent_text`, placeholder in `faint` from the action table. Hidden when the
workflow has no prompt node. Tab accepts a tag, Ctrl or Cmd+Enter runs, Ctrl or Cmd+Up and
Down change the weight, Alt+Up and Down walk history, all as today.

Row 4, "Avoid", `key("negative-prompt-field")`, as today: shown when the switch is on or the
field has text, and only when the workflow has a negative prompt node.

Row 5, the control strip, 36 px tall, 2 px between chips:

| Position | Control | Key | Notes |
| --- | --- | --- | --- |
| 1 | Workflow and model | `chip-model` | One picker. The workflow by `preset_name` (a built-in one by the model it runs, "SDXL", "Anima"; anything else by its own name) in `LABEL`, then the short model file in `SMALL` `muted`, `warn` "Pick a model" when the saved file is not on the server. The popover lists the workflows that can run now (`preset-{id}`, detail "Built in" or "Yours, {family}"), then up to four built-in ones under "Needs setup", dimmed with `workflow_blocker`'s reason (`preset-blocked-{id}`). Below, "Model file" with the files the workflow can load, a filter only past eight files, and "Show every file". Footer "Edit in graph" and "All workflows". There is no separate workflow chip. |
| 2 | Quality | `chip-quality` | Two halves, "Fast" (`quality-fast`) and "Full" (`quality-full`), the chosen one raised. Tooltip gives both step counts. |
| 3 and 4 | Key chips | `chip-size`, `batch-runs-cycle`, `chip-strength`, `chip-scale`, `chip-length` | From the action table in section 5. |
| 5 | Settings | `chip-settings` | `SLIDERS` icon. A 5 px `accent_text` dot on it while any LoRA is active. One popover, sections from the action table. |
| spacer | | | |
| 6 | Stop | `stop-button` | Only while something runs or waits. `STOP` and "Stop" or "Stop (3)" in `danger`, ghost. |
| 7 | Primary action | `generate-button` | Height 36, pill, `accent` fill. The action's `cta()` in `LABEL` at weight 600 and a 16 pt `ARROW_UP`, both `on_accent`, px 14, gap 6. `label` is the same word. Tooltip "{cta} (Ctrl+Enter)". |

Disabled states of the primary action, each with its tooltip: "The server is offline",
"Pick a model", "Preparing source", "Describe the change" (Edit with an empty prompt),
"No workflow on this server can {action}".

Narrowing, by `composer_width`: below 680 the workflow chip shows its icon only; below 620
the Aspect chip drops its text, as today; below 560 the primary action is a 36 px circle
with the arrow only and the tabs in row 1 show icons only.

Popovers keep today's mechanics: `open_chip`, the `chip-popover-scrim`, `t.floating` with
radius 12 and padding 14, `popover::anchored(.., Placement::TopStart, 6.0)`. Number rows use
`ui::stepper` and `ui::slider`. Existing keys inside the settings popover stay
(`chip-steps`, `chip-cfg`, `chip-seed`, `chip-loras`, `chip-pin-*`, `settings-negative`,
`auto-queue-toggle`, `rail-follow`, `settings-all-controls`, `settings-interrupt-generate`).

### Empty project

With no takes and nothing queued, the page centres a column at most 760 px wide in
`key("image-well")`:

1. The project name in `TITLE`, `ink`.
2. 6 px, then "Describe an image to start. Every take keeps its workflow and settings, and
   stays in this project." in `BODY` `muted`, centred, at most 56 characters a line.
3. 20 px, then the prompt bar, with its action row. Vary, Edit, Upscale and Animate are
   disabled here with the tooltip "Make an image first".
4. 12 px, then a hint row in `SMALL` `faint`: the keycap for Ctrl+Enter and "to generate",
   the keycap for Ctrl+G and "for the graph".

No greeting, no art. The zero-size `key("filmstrip")` element stays for tests. The prompt
bar moves to the bottom when the first run is queued.

## 7. Compare in the project, and the detail view

The detail view now docks the Create panel beside the picture (Make and Details
in one panel, brief `create-workspace-2026-12-09` in the design folder); this
section still covers the compare tray and the shared detail behavior above it.

Files: new `compare.rs` (tray and view), `viewer.rs` (detail), `comfy-core/src/capabilities.rs`
(`take_params`, `diff_tokens`). The Gallery's `compare_pane`, `compare_open` and
`compare_pair` are removed; the Gallery uses the same tray and view.

### Compare tray

The tray is the project's `compare` list, at most four takes. It appears on the Studio and
Gallery pages when the list has one take or more.

```
            ╭──────────────────────────────────────────────╮
            │ [A▣] [B▣] [C▣]   Compare (3)   Clear          │
            ╰──────────────────────────────────────────────╯
```

- `key("compare-tray")`: height 44, pill, `floating`, 1 px `line`, `E2`, padding 6, gap 6.
  On the Studio page it is anchored above the prompt bar
  (`.anchored("prompt-composer", Side::Top, Align::Center, 10.0)`). On the Gallery it is
  pinned 20 px above the bottom centre.
- One thumbnail per take, `key("compare-thumb-{i}")`: 32 x 32, radius 8, `SurfaceFit::Fill`,
  with its letter (A to D) in a 14 px `accent` square at the top left. Press selects that
  take in the feed. On hover a `CLOSE` pill removes it.
- "Compare (3)", `key("compare-open")`: `Primary`, `Sm`. With one take it reads "Compare"
  and is disabled with the tooltip "Add one more take".
- "Clear", `key("compare-clear")`: `Ghost`, `Sm`.
- Adding a fifth take does nothing and toasts "Compare holds four takes. Remove one first."
- Letters follow the order takes were added. Removing one closes the gap.

### Compare view

A modal over the window, `key("compare-view")`, `role("dialog")`, `label("Compare takes")`,
fill `t.backdrop()`, same modal and Esc handling as the detail view. No files are exported
and the graph is not opened.

```
┌────────────────────────────────────────────────────────────────────────────────────┐
│ Compare    [Side by side│Split│Toggle]                              ⇄ Swap      ×  │
│ ┌───────────────────────────┐ ┌───────────────────────────┐  ┌──────────────────┐  │
│ │[A]                        │ │[B]                        │  │ Only differences ○│  │
│ │                           │ │                           │  │          A      B │  │
│ │                           │ │                           │  │▌Prompt   …     …  │  │
│ │                           │ │                           │  │ Workflow Same     │  │
│ └───────────────────────────┘ └───────────────────────────┘  │▌Seed   4208  9182 │  │
│  ☆  Vary  Animate  Rerun  ⑂    ☆  Vary  Animate  Rerun  ⑂    │▌Denoise 1.00 0.55 │  │
└────────────────────────────────────────────────────────────────────────────────────┘
```

Header, 52 px, padding 16: "Compare" in `HEADING`; `ui::segmented` with "Side by side",
"Split", "Toggle" (`key("compare-mode")`, width 300); a spacer; "Swap" (`SWAP`,
`key("compare-swap")`, exchanges A and B); close (`key("compare-close")`).

State: `compare_view: Option<CompareView>` with `mode`, `a` and `b` (indexes into the tray,
0 and 1 at open), `split: f32` (0.5), `show_b: bool`, `diff_only: bool`, and
`stage: [f32; 2]` written by the stage's `on_layout`.

The default mode is Split when A and B are both still images with aspect ratios within 2%
of each other, else Side by side.

Stage area: grows, padding 24, to the left of the 340 px diff column. Below 1280 px of
window width the diff becomes a 220 px sheet under the stage with its own scroll.

Side by side. A row with a 12 px gap and one pane per take in the tray (two to four). Each
pane grows equally: the media with `aspect_fit(ratio)`, radius 16, `clip_rounded(16)`,
`well` fill, `SurfaceFit::Fit`; a letter tag at the top left (20 px square, radius 6,
`accent` fill, `on_accent` `NUM_SM`); under it, 8 px down, the take's action row.

Split. One stage box, `key("compare-stage")`: `aspect_fit(ratio of A)`, radius 16,
`clip_rounded(16)`, `well` fill, with `on_layout` storing its width and height. Inside, all
absolutely positioned at (0, 0):

1. B, full size: `el().size(stage_w, stage_h).pixels_fit(b.pixels(), SurfaceFit::Fit)`.
2. A, clipped to the left part: a container
   `el().w(split * stage_w).h(stage_h).clip_rounded(0.0)` holding
   `el().size(stage_w, stage_h).pixels_fit(a.pixels(), SurfaceFit::Fit)`. The inner
   element keeps the full stage size, so A does not move as the container narrows.
   `clip_rounded(0.0)` is a plain rectangular clip (verified in `el/visuals.rs`).
3. The divider at `x = split * stage_w - 1`: 2 px wide, full height, `#ffffff` with a
   `#00000066` 1 px border, and a 28 px circle handle centred on it (`#ffffff` fill, `E1`,
   a 14 pt `SWAP` icon in `#101010`).
4. Tags: "A" 12 px from the top left, "B" 12 px from the top right.
5. A transparent layer over the whole stage, `key("compare-wipe")`, with
   `on_drag(|s, d, _| s.compare_view.split = (d.x / d.w).clamp(0.02, 0.98))`. `Drag::x` and
   `Drag::w` are in the element's own points (verified in `el/handlers.rs`), so a press
   anywhere on the stage moves the divider there and a drag follows the pointer. The cursor
   is `Cursor::ResizeColumn`.

   Left and Right move the split by 0.02 while the stage has focus.

When the two takes have different aspect ratios, each is fitted inside A's box and
letterboxed on `well`. Split is disabled when either take is a clip, with the tooltip
"Split works with still images": clipping a native video surface is not guaranteed.

Toggle. One stage showing A or B at full size, a two segment `ui::segmented` "A" and "B"
under it (`key("compare-toggle")`). Space flips while it is held and flips back on release;
1 to 4 pick a take from the tray; Left and Right step through the tray.

There is no Difference mode in Milestone 1. Rune has no blend mode for it and the app does
not keep decoded bytes to compute one on the CPU.

Clips in Side by side and Toggle share one transport under the stage: play or pause
(`PLAY`, `PAUSE`), a `ui::slider` scrub bar and "0:02 / 0:05" in `NUM`. It calls `play`,
`pause` and `seek` on every clip in view, so they stay in step. Clips loop.

Action row under each take (and under the stage for A and B in Split and Toggle, in two
groups labelled with their tags): Favourite (icon button, `STAR` in `favorite` when on),
then `Ghost` `Sm` buttons with icons for Vary, Animate, Rerun and "Open in graph". They use
`action_state`. Vary and Animate call `arm_action` and close the compare view, so you land
on the prompt bar with that take attached. Rerun and Favourite keep the view open. Keys:
`compare-fav-{letter}`, `compare-vary-{letter}`, `compare-animate-{letter}`,
`compare-rerun-{letter}`, `compare-graph-{letter}`.

### Metadata diff

`take_params(result) -> Vec<(String, String)>` in `comfy-core` is the one source of
parameter rows for the diff and the detail view. It replaces `viewer::parameter_rows`.
Rows, in order, each skipped when the graph has no such value:

| Row | From |
| --- | --- |
| Prompt | `prompt_text` |
| Avoid | `negative_prompt_text` |
| Action | `action.label()`, plus "of {parent's first 32 characters}" when it has a parent |
| Workflow | `result.workflow` |
| Model | the model control's value, shortened |
| LoRAs | each active LoRA and its strength, joined with ", " |
| Seed | read as an integer, never rounded |
| Steps, CFG, Guidance, Sampler, Scheduler | by key |
| Strength | the `strength` slot from section 5, two decimals |
| Size | "1024 × 1024" |
| Length | "5.0 s (121 frames)" for clips |
| Frame rate | "24 fps" for clips |
| Media | "Image", "Clip" or "Animated image" |
| Render time | "4.2 s" |
| File | the file name |

The diff panel, `key("compare-diff")`, is a table: a label column 84 px wide, then one
column per take with its letter tag as the header. `SMALL` for labels, `NUM_LG` for numbers
and `SMALL` for text values.

- A row whose values are all equal shows one merged value in `muted`, with its label in
  `faint`.
- A row with any difference has a 2 px `accent_text` bar at its leading edge, its label in
  `ink` and its values in `ink`.
- Prompt and Avoid rows show the full text, wrapped. `diff_tokens(a, b)` splits both on
  commas when either has three or more commas, else on spaces, trims and lower-cases for
  matching, and marks the tokens of each text that are missing from the other. Marked
  tokens are `ink` on `accent_bg` with radius 4; the rest is `muted`. With more than two
  takes, each is compared with A.
- A `ui::switch` "Only differences" (`key("compare-diff-only")`) hides equal rows.
- "Copy prompt to the prompt bar" under each prompt cell is a `Ghost` `Sm` button.

### Detail view (`viewer.rs`)

Same shell as today: a modal over the window with `key("fullscreen-viewer")`, the media on
the left with chevrons, an info column on the right, the position capsule at the bottom,
native full screen on open. Fill is `t.backdrop()`.

Media side:

- Still: `aspect_fit`, radius 16, `well`, `SurfaceFit::Fit`, `key("fullscreen-artwork")`.
- Clip: the same box with `.video(&player, SurfaceFit::Fit)`, playing on open and looping.
  The bottom capsule (`key("fullscreen-controls")`, height 36, pill, `glass`) gains, before
  the position label: play or pause, a 220 px `ui::slider` scrub bar that seeks on drag,
  "0:02 / 0:05" and "49 / 121" in `NUM`. Space toggles play.
- The position label ("3 / 128", `key("fullscreen-position")`) and "New take"
  (`key("fullscreen-new-image")`, the label changes from "New image") stay.
- Chevrons (`fullscreen-prev`, `fullscreen-next`) are 40 px `glass` circles with
  `glass_ink` icons. Close (`fullscreen-close`) is the same, top right.
- During a followed live run the media is the preview with the live pill
  (`fullscreen-live-step`: a 6 px `live` dot, a 120 x 3 `progress`, "16 / 24" in `NUM`) and
  the info column is hidden, as today. `scenes::pixel_progress_bar` is removed.

Info column, `key("fullscreen-info")`: 360 px wide (300 below 1100), 1 px `line` on its
leading edge, padding 20, top padding 64. One scroll area, then a fixed footer. Sections,
16 px apart:

1. Header: the `action_badge` when the action is not Create, the workflow name in `LABEL`,
   and the time since it was made in `SMALL` `faint` ("12 min ago").
2. Actions. A two column grid of `Secondary` `Md` buttons with icons, 8 px gaps: Vary
   (`fullscreen-vary`), Edit (`fullscreen-edit`), Animate (`fullscreen-animate`), Upscale
   (`fullscreen-upscale`). Then one row: Rerun (`fullscreen-rerun`, `Secondary`), Compare
   (`fullscreen-compare`, `Secondary`, reads "In compare" with a `CHECK` when it is in the
   tray), Favourite (`fullscreen-fav`, icon button). All use `action_state`. Vary, Edit,
   Upscale and Animate call `arm_action` and close the view.
3. Prompt: the full text, 15 / 23, `ink`, wrapped. Under it "Copy to the prompt bar"
   (`fullscreen-copy-prompt`, `Ghost` `Sm`). Then "Avoid" in `SECTION` and its text in
   `SMALL` `muted`.
4. Lineage, `key("fullscreen-lineage")`, shown when the take has a parent or children.
   "Made from" in `SECTION`, then a row for the parent: a 56 px thumbnail (radius 8), the
   take's own lineage label and the parent's prompt in one truncated line, and
   `CHEVRON_RIGHT`. Press selects the parent; the view stays open on it. When the parent is
   not in the project, the row reads "The source is no longer in this project" in `faint`.
   "Made into" in `SECTION`, then the children as 56 px thumbnails in a wrapping row, 6 px
   apart, each with a 6 px tint dot at its top left. Press selects that child.
5. Parameters: `take_params` without the Prompt and Avoid rows. Label column 84 px in
   `SMALL` `faint`, values in `NUM_LG` for numbers and `SMALL` for text. The Seed row ends
   with a 24 px icon button (`SEED`, `fullscreen-reuse-seed`, tooltip "Use this seed").
6. Workflow: "Open in graph" (`fullscreen-graph`, `Secondary`, `GRAPH` icon) and "Reuse all
   settings" (`fullscreen-reuse-all`, `Ghost`). Under them, in `SMALL` `faint`: "This take
   keeps the exact graph that made it."

Footer, only when `can_delete_result`: "Delete" (`fullscreen-delete`, `Danger`, full
width). It opens the existing confirmation (`delete-confirm`, `confirm-delete-btn`).
Deleting a take also removes it from the project file and from the compare tray.

## 8. Constraints, test keys, scenes and the implementation plan

### Rules that do not change

Everything in `AGENTS.md` holds. In particular:

- Network: every request goes through `ComfyClient` and `client::endpoint`. No route is
  added by this spec. Clips are fetched with `fetch_asset` and played from a local file;
  `Player::url` and `Player::request` are not used anywhere.
- No credentials in URLs, settings, project files or the repo.
- Workflow saves: only on an explicit Save, only to `workflows/` and `comfy-studio/` JSON,
  `overwrite=false` for new files, a backup before replacing a ComfyUI workflow, no delete
  or move.
- Write-back into an editor workflow only when `patch_editor_graph` reports `verified`.
  Binding a source changes the run copy of a prompt, never the saved workflow, and is never
  written back.
- Delete: only media this app generated, type `output` or `temp`, through the helper node,
  after the confirmation, and only when the helper is installed. Project files and the
  media cache are local and may be edited freely.
- Theme: every colour comes from `StudioTheme` and `Palette`. The fixed media overlay
  colours live there too. Light and dark both work.
- UI copy and docs: sentence case, plain language, no em dashes.
- Git: work on a branch, commit and push only when asked.

### `AGENTS.md` edits that ship with the code

These are part of the implementation, in the phase noted. The first needs the owner's
approval because it widens what the app writes to the server.

1. Rules, new line (Phase 4, with the upload fallback): "Using a take as a source may
   upload a copy of that image to `input/comfy-studio/` through `POST /upload/image`, with a
   name derived from the take's id. That is the only file the app adds outside an explicit
   Save. A core `LoadImage` reads the take in place and uploads nothing."
2. Rules, theme line: replace the sentence about pixel type and the Pixel Voyage wording
   with "Keep new UI quiet and neutral; the memorable moment is the developing preview. All
   type is Inter; numbers that change use the tabular styles. No hard frames or offset
   shadows; floating surfaces use `t.floating`."
3. Where things are: add `capabilities.rs`, `projects.rs`, `compare.rs`; remove
   `scenes.rs` and `pixel_icons.rs`; point the design spec line at
   `design/studio-redesign.md` and list `pixel-voyage-studio.md` as history.
4. Commands: add the three new scenes and `--export-brand`.
5. State and ideas: replace the Pixel Voyage sentence with the project feed, actions and
   compare.

`docs/ios-api-contract.md` gains one line: `POST /upload/image` may carry
`subfolder=comfy-studio`.

### Keys that must keep working

Used by `main.rs` tests today. Each stays on the matching element.

| Key | Element after the redesign |
| --- | --- |
| `studio-app-mode` | Root of the Studio page in Create mode |
| `generate-button` | The primary action, whatever its label |
| `workflow-tabs-bar` | The workflow list inside the switcher; absent while it is closed |
| `node-graph-page`, `graph-node-5` | The graph page and its nodes |
| `gallery-page`, `workflows-page`, `manager-page`, `server-page` | The four pages |
| `fullscreen-viewer` | The detail view |
| `filmstrip` | The masonry grid, or the zero-size stand-in on the empty page |
| `image-well` | The feed's scroll area, or the empty page's centre column |
| `prompt-composer` | The prompt bar card |
| `positive-prompt-field` | The prompt field |

Also read by tests and kept: `sidebar`, `sidebar-scrim`, `sidebar-toggle`, `sb-wf-{id}`,
`activity-capsule`, `queue-popover-content`, `fullscreen-controls`, `fullscreen-new-image`,
`fullscreen-delete`, `delete-confirm`, `confirm-delete-btn`, `filmstrip-{prompt_id}`,
`top-tab-{label}`, `toolbar-palette`, `toolbar-theme`, `toolbar-settings`,
`workspace-mode-switch`, `topbar`, `main-pane`, `status-banner`.

The default state at launch must keep these true: the action is Create, the primary action
is enabled in Demo, pressing it queues one run and enters `ActiveRunPhase::Running`, the
default workflow has a node `5`, F opens the detail view, Ctrl or Cmd+B opens the switcher,
Ctrl or Cmd+G toggles the graph, Ctrl or Cmd+2 to 5 reach the pages.

### Scenes

Existing names keep working and are re-rendered: `studio-live`, `studio-light`,
`studio-sidebar`, `studio-empty`, `studio-tune`, `studio-chip`, `studio-settings`,
`studio-fullscreen`, `node-graph`, `gallery`, `manager`, `server`.

New scenes. All use Demo fixtures, the dark theme unless noted, and a fixed clock.

| Scene | State | What to check in the PNG |
| --- | --- | --- |
| `studio-vary` | `arm_action(Vary, run-04)` without running, then a live Vary job at step 9 of 24 with no preview | Source bar with the thumbnail and the Vary tab tinted; Strength and Count chips; the button reads "Vary"; the first tile shows the parent at 35% with "Varying" and "9 / 24"; the Variation take `run-05` carries its lineage badge |
| `studio-animate` | `arm_action(Animate, run-05)`; the Animated take `run-07` selected, demo frame 9 | Source bar with the Animate tab tinted; Length chip "5.0 s"; the button reads "Animate"; the clip tile shows the clip badge, the frame readout, the lineage badge and its overlay with only Rerun and More in the action row |
| `studio-compare` | Tray holds `run-04` and `run-05`; compare view open in Split at 0.5 | A on the left and B on the right of one stage, the divider and handle, both tags, the diff with Seed and Strength marked and Workflow marked, the two action rows |
| `studio-tray` | Tray holds `run-04`, `run-05`, `run-07`; view closed | The tray above the prompt bar with three lettered thumbnails and "Compare (3)"; letter tags on the three tiles |
| `studio-detail` | Detail view on `run-05`, not following a live run | Action grid, prompt, "Made from" `run-04`, "Made into" `run-07`, the parameter table |
| `studio-actions-light` | `studio-vary` in the light theme | Every token reads on the light canvas; media pills are unchanged |
| `icon-sheet` | A page with every icon at 14, 16, 18 and 20 pt in `ink`, the mark at 22 pt, and `brand::rgba` at 16, 32, 64 and 128 px | No icon is filled in by mistake, clipped, or drawn as a blank |

Render each with
`cargo run --bin comfy-studio -- --scene <name> --snap out/<name>.png --tree out/<name>.json`
and look at every PNG before calling a phase done.

### Files

| File | Change |
| --- | --- |
| `comfy-core/src/types.rs` | `ActionKind`, the new `GenerationResult` fields, `Project` |
| `comfy-core/src/capabilities.rs` | New: `classify`, `actions_for`, `missing_nodes`, `model_family`, `compatible_workflows`, `compatible_models`, `action_controls`, `source_value`, `bind_source`, `fit_dims`, `video_meta`, `take_params`, `diff_tokens`, with tests |
| `comfy-core/src/workflows.rs` | Re-export; the four new starters and `starter_workflows`; the positive-over-negative fix in `controls_for`; `results_from_history` reads the new `extra_data` keys and the animated flag |
| `comfy-core/src/demo.rs` | New definitions, three lineage takes, `DemoArt`, `procedural_frame_rgba`, RTX 5090 stats |
| `comfy-core/src/client.rs` | `upload_image` takes the fixed subfolder, with a test |
| `comfy-core/src/lib.rs` | `pub mod capabilities;` |
| `assets/icons/*` | Regenerated by `--export-brand`; `icon.svg` replaced by hand |
| `assets/fonts/` | Remove Source Serif 4 and Departure Mono |
| `assets/icons-LICENSE.txt` | Removed |
| `src/brand.rs` | Rewritten: constants, `MARK_DARK`, `MARK_LIGHT`, `rgba` |
| `src/icons.rs` | Rewritten: the icon table |
| `src/pixel_icons.rs`, `src/scenes.rs` | Deleted |
| `src/theme.rs` | New `Palette`, `Type`, radii, elevation, helpers |
| `src/ui.rs` | The kit in section 3 |
| `src/shell_ui.rs` | Title strip, rail, project switcher, workflow switcher |
| `src/projects.rs` | New: load, save and merge project files |
| `src/state.rs` | `action`, `source`, `drafts`, `arm_action`, `detach_source`, `rerun`, `build_run`, `open_result_in_graph`, project state, compare state, clip cache, demo art |
| `src/settings.rs` | The new settings fields, all with defaults |
| `src/studio_view.rs` | No starfield; empty project page; tray mount |
| `src/stage.rs` | Tile, live tile, queued tile, clip tile, feed filter row |
| `src/composer.rs` | Action row and source bar, control strip, per-action popovers |
| `src/controls.rs` | Tune drawer on the new kit; the source slot is read-only |
| `src/compare.rs` | New: tray and compare view |
| `src/viewer.rs` | Detail view |
| `src/library_views.rs` | Gallery on the shared tile, tray and view; "Use for" toggles and capability badges on the Workflows page |
| `src/manager_views.rs`, `src/dialogs.rs`, `src/graph_view.rs` | Tokens, type and kit only |
| `src/shortcuts.rs`, `src/main.rs` | New chords and their handling; new scenes; `--export-brand`; the PNG writer fix; the app icon |

### Phases

Each phase ends with `cargo check --workspace --all-targets` clean and
`cargo test --workspace` passing, with no new warnings.

Phase 0, the engine, no visible change. `types.rs`, `capabilities.rs`, the starters, the
`controls_for` fix, history parsing, demo definitions and fixtures.
Done when: the tests listed at the end of section 5 pass; the app looks the same.

Phase 1, brand, icons, tokens, kit. `brand.rs`, `icons.rs`, `theme.rs`, `ui.rs`, fonts, the
PNG writer, `--export-brand`, then every view moved to the new tokens and kit with no
layout change. Delete `pixel_icons.rs` and `scenes.rs`.
Done when: no reference to the old palette fields, pixel type, serif type or pixel icons
remains; `icon-sheet` is clean; all twelve existing scenes render in both themes with
neutral greys and no leftover coral, navy or pixel type; the exported icon files are
committed and the Windows build shows the new icon on the executable, the taskbar and the
title bar.

Phase 2, shell and projects. Title strip, rail, project switcher, `projects.rs`, the merge
from history, settings fields, the workflow switcher changes.
Done when: creating, renaming and switching a project works in Demo and survives a restart
on a live server; history from a fresh connect lands in Main; `studio-sidebar` shows
capability badges; the `main.rs` tests pass unchanged.

Phase 3, actions on stills. `arm_action`, `detach_source`, `rerun`, `build_run`, the source
by reference, the prompt bar, the tile, live and queued tiles, shortcuts, `studio-vary`.
Done when: in Demo, Vary on a take adds a Variation whose `parent` is that take; the prompt
bar lists only compatible workflows, models and controls for each action; Rerun adds a
sibling without touching the prompt bar; on the GPU host, Vary runs against an `output`
take and a `temp` take with no file dialog and no upload.

Phase 4, clips and Animate. The media cache, clip tiles, the upload fallback with its
`AGENTS.md` line, `studio-animate`.
Done when: in Demo, Animate adds an Animated clip that plays on hover with a frame readout;
on the GPU host the Image to video starter produces an MP4 that plays in the tile and the
detail view; a loader that is not the core `LoadImage` gets its source by upload once and
from `input_ref` after that.

Phase 5, compare and detail. `compare.rs`, the tray, the three modes, the diff, the detail
view, the Gallery on the shared pieces, `studio-compare`, `studio-tray`, `studio-detail`.
Done when: the Milestone 1 test passes and the scenes match their descriptions.

Phase 6, close out. `AGENTS.md`, `docs/ios-api-contract.md`, a note at the top of
`pixel-voyage-studio.md` that this file replaces it, `studio-actions-light`, a pass over
both themes at 920 x 640 and 2560 x 1440, keyboard focus order on the Studio page, reduced
motion.

### Milestone 1 acceptance

One test in `main.rs`, `milestone_one_loop_runs_in_demo`, drives the whole loop through the
UI with the test runtime, in Demo, with no file dialog and without entering Graph mode:

1. Type a prompt, press `generate-button`, advance the clock until the run finishes. A new
   take exists with action Create.
2. Select it, press `tile-vary`. `state.action` is Vary, `state.source` is that take, a run
   is queued. Advance until it finishes. A take exists with action Vary and that parent.
3. Select the variation. Press its `tile-favorite`, then `tile-animate`. `state.action` is Animate, the source is
   the variation, nothing is queued yet. Press `generate-button`, whose label is now
   "Animate". Advance. A take exists that is animated, with action Animate and the
   variation as parent.
4. Press `tile-compare` on the variation and on the first take. `compare-tray` exists.
   Press `compare-open`. `compare-view` and `compare-diff` exist. Pick "Split" in
   `compare-mode`; `compare-wipe` exists. Drag it; `split` changes.
5. Close the view. `state.workspace_mode` was `App` throughout, and all three takes are in
   the active project.

The same five steps, by hand, on the GPU host with the starters are the live acceptance
run for the milestone.

### Decisions for the owner before implementation

1. The upload fallback adds one kind of server write (`input/comfy-studio/`). The spec
   recommends allowing it, because custom loader nodes cannot read a take in place. Without
   it, workflows with a non-core image loader are simply not offered for source actions.
2. Vary and Upscale run on press; Edit and Animate wait. `run_on_press` in settings turns
   the first behaviour off.
3. Existing server history, including runs made outside this app, appears in the Main
   project. The alternative is a separate "Server history" project.
4. The accent is cobalt (`#4762f0` dark, `#3a57e8` light) and the canvas is exact neutral
   grey. Both can change in `theme.rs` without touching anything else.

### Not in Milestone 1

Local files and drag and drop as sources, mask painting and inpaint workflows, clips as
sources (extend, restyle), first and last frame video, a Difference compare mode, removing
projects and moving takes between them, audio, and sharing project files between machines.

## 9. First screen, presets and the library pages (November 2026)

- The first screen has a band of accent dots on an 8 x 8 Bayer grid behind the question
  (`dither.rs`, key `dither-field`). The Server page reuses the band in its status banner
  (`server-hero`) while the server is reachable, and holds it still when it isn't. See
  section 11 for how the dither is drawn now.
- The top bar reads mark, "ComfyStudio", a hairline, then the project as a folder icon and
  its name.
- Workflows opens on ready-made tiles grouped as Pictures, Edit, Video and Upscale
  (`preset-tile-{id}`, one press picks it and opens Create). Built-in workflows that need a
  model or node first are one line each under "Needs setup". "Your workflows" follow, one row
  each with "Used for ..." that opens the action toggles (`wf-uses-{id}`).
- Models is a folder list with file counts (`model-folder-{folder}`), empty folders last,
  and the open folder's files with their model kind. All folders are read once on connect
  (`ModelLibraryLoaded`) and the page opens on the first folder that holds files.
- Launch arguments moved from Models to Server. Server shows why the node list is short when
  ComfyUI sent nodes it couldn't read (`server-node-list-problem`).
- Gallery empty states are a quiet stack with no card. A temporary output whose file is gone
  is dropped instead of shown as missing.
- Scenes added: `gallery-empty`, `models`, `workflows`.

## 10. The Mac window and workflow covers (November 2026)

- On macOS (or with `COMFY_MAC_PREVIEW=1` in a headless run) the shell is a Mac window: a
  216 pt sidebar runs the full height with the traffic lights at (20, 19) in its top band
  (`mac-sidebar`, rows `top-tab-{label}`), the 52 pt toolbar sits beside it, ⌃⌘S or
  `mac-sidebar-toggle` hides it. The sidebar shares the canvas colour with a hairline on its
  trailing edge; the current page takes the accent pill. Glass is opt-in with
  `COMFY_STUDIO_GLASS=1`, since the desktop showing through clashed with the app.
- Text uses the system font and SF Mono on macOS. `menus.rs` fills the menu bar: Settings…
  on ⌘, in the app menu, then File, View and Help, every item with the shortcut the window
  already answers, plus Rune's standard Edit and Window menus.
- A take's More button and a right-click on it open the system's own menu where there is
  one; elsewhere the drawn menu stays. "Use as workflow cover" makes a still the picture on
  its workflow's card.
- Workflows shows each built-in workflow as a picture-led card (`preset-tile-{id}`, the whole
  card picks it). The picture is the chosen cover, else the workflow's latest still, else a
  drawn picture from `assets/presets` (`scripts/preset-art.py`, no outside art). A right-click
  on a card switches between the latest picture and the drawn one. The workflows that need
  setup fold into one line (`presets-needs-setup`).

## 11. Polish pass: the dither, hairlines and the quick switcher (December 2026)

- The dither is one WGSL element shader (`dither.rs`). A round dot grows from nothing as the
  density under it passes its Bayer threshold, so the field swells and thins rather than
  blinks, and every look fades out before its element's edge. Text over it gets a soft
  clearing. Looks: `Band` (first screen, server banner), `Developing` (a running tile with no
  preview: fills in from the middle as the steps go by), `Loading` (a picture on its way),
  `Still` (offline wells, grey, no motion) and `Pool` (the mark of an empty page). Reduced
  motion and the still looks keep the shader clock off. The iPhone app draws the same
  density functions in `DitherField` (`Stage.swift`).
- No hairline borders on surfaces. `StudioTheme::edge` gives floating surfaces and cards a
  faint lit inner top edge in the dark theme and a tight ambient shadow in the light one. The
  composer shows an accent ring only while a prompt field has focus. Inputs keep their border.
- A prompt has a head and a subject (`comfy-core/src/prompt_head.rs`, `PromptHead` on iPhone).
  The head is the leading run of trigger, quality and rating tags. Tags split only at
  top-level commas, so a weighted group such as "(masterpiece, red hair:1.2)" is one tag and
  is head text only when every tag inside it is. A draft's head is read from the fixed
  quality and rating tags plus tags that open some workflow's own prompt; a tag the person
  wrote, such as "watercolor style", is never taken for a head. Style triggers ending in
  " style" count only when reading a workflow's own prompt. Both apps test one case table,
  `crates/comfy-core/testdata/prompt_head_cases.json`.
- Each workflow's prompt as loaded (the server copy) is kept apart from the live draft
  (`prompt_templates`). A switch builds the prompt from the target's stored head and the
  draft's subject, so clearing or replacing a prompt on one visit never costs a workflow its
  head, and "Use the workflow's prompt" brings back the loaded text. With nothing typed at
  all, the target's own prompt comes in. Queued runs keep their own prompt.
- Quick switcher: one row of quiet tabs above the prompt (`quick-workflows`, tabs
  `quick-wf-{id}`) and in the Make panel. The set is the pinned workflows in their order, then
  free slots filled by recent picks in a fixed order, five in all; pins and recent picks are
  kept in settings. Stepping never changes the set, so Mod+[ then Mod+] comes back to the
  same workflow. Long names shorten to their variant when several share a base ("JANIMA
  Anima - BunnySlop HiRes" shows "BunnySlop HiRes"), else to their base. Tabs that don't fit
  move to the overflow list (`quick-wf-more`), where workflows are pinned
  (`quick-pin-{id}`) and reordered; an active workflow outside the row is named on the
  overflow button. While the row shows, the model chip names only the model file.
- LoRAs: the LoRA chip (`chip-lora`) by the model chip shows the workflow's LoRAs at a glance
  and opens their switches and strengths. A switch applies to the next run, never touches
  queued runs, and saves nothing: it lives in the bypass list, which a server workflow's
  saved state leaves out. A LoRA with a known trigger takes it out of the prompt's head when
  it goes off and puts it back when it comes on. Triggers come from a short table in
  `prompt_head.rs` (`LORA_TRIGGERS`: a BunnySlop file brings "@sl0p"), since ComfyUI keeps no
  trigger metadata the app can read. A switch to a workflow whose LoRA is off leaves its
  trigger out of the head.
- iPhone: the workflow row shows whole tabs only (44 pt targets), keeps the active one
  visible, and its menu switches, pins and orders workflows. A switch still loading shows a
  spinner on its tab; the active tab cancels it. A LoRA chip in the composer opens a LoRA
  sheet with the same trigger rule. The prompt editor stops growing on a whole line and fades
  at its scroll edge.
- Krea 2 draws at its native 1664 x 1120 (about 1.86 MP) on a 32 px grid and upscales
  after; its size presets are 1:1, 2:3, 3:2, 16:9 and 9:16 at that area.
- The dither shader writes squares as `x * x`: WGSL leaves `pow` undefined for a negative base.
- Scenes added: `studio-empty-light`, `server-light`, `studio-switcher`,
  `studio-switcher-light`, `studio-switcher-more`, `studio-switcher-panel`, `studio-lora`,
  `studio-lora-light` and `studio-lora-off`. The compact, minimum, detail and stage-failed
  scenes carry the real long workflow names.

## 12. Create makes, Gallery keeps (December 2026)

Create had become a second Gallery: a masonry of every take under the prompt bar. Now
each page has one job. Create is where pictures are made and compared. The Gallery
holds the whole history with its filters, compare tray and bulk actions. Section 6's
feed layout no longer applies to Create. See `design/create-page.md`.

- The page is one column: the stage, the take bar, the strip, then the prompt bar. The
  prompt bar sits in the column, not over it, so nothing hides behind it. With the
  panel docked the prompt lives in the panel and the column ends at the strip.
- The stage has two views, switched in the title strip (`create-view-feed`,
  `create-view-single`) or with Mod+Shift+G. Side by side (`create-sbs`) shows the
  newest take of each workflow for this prompt in its own column, up to four, in the
  quick switcher's order so a column stays put as takes land. Pictures keep their shape
  and stand on one shelf, with the workflow and size centred under each, and the shelf
  is centred in the stage. A run on its way fills its workflow's column with the
  dither, or with its source at 35% for Vary and Edit. The active workflow gets an empty
  column with the dither pool when there is room. A press on a column's name
  (`sbs-use-{i}`) switches to that workflow and keeps the subject. One picture is the
  single stage from section 7.
- The take bar (`create-take-bar`) acts on the take on the stage or the selected column:
  Reuse (`take-reuse`), Vary, Edit, Animate, Rerun (`tile-*`), Favourite, Compare,
  Show in Gallery (`take-in-gallery`), Viewer (`tile-detail`) and More (`tile-more`).
  Labels drop to icons under 880 pt.
- The strip (`create-strip`, thumbnails `filmstrip-{prompt_id}` in `filmstrip`) holds
  runs on their way, then the takes whose subject matches the prompt being written. The
  match leaves out the prompt head and folds case and spacing, so one character prompt
  matches across workflows with different trigger and quality tags. With no match the
  strip shows the newest takes as "Recent". It holds at most 40, and "Gallery" leads to
  the rest. Pages shorter than 660 pt give the strip's height to the picture.
- A failed or stopped run is one line above the take bar with Retry and Dismiss.
- A run with no step frame to show, starting or with previews off or not sent, puts
  nothing over the picture. The stage keeps the last finished take at full strength
  (`stage-generating`) until the new one lands and replaces it; with no take yet it shows
  the developing dither with no text. Progress reads from the capsule over the stage and
  the title strip. In side by side the working column keeps its newest take, else the
  source, with only the 3 px progress line on its bottom edge; the step badge shows only
  over live frames. Previews are turned on in Settings or with `p`.
- iPhone, to mirror later: the newest take large, this prompt's takes in a short row
  under it, the workflow row above the prompt, and the full history in the Gallery.

