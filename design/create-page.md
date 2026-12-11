# Create page: a place to make, not a second gallery (December 2026)

Branch `t3/create-page`. The spec is section 12 of `studio-redesign.md`.

## The split

- Create: the stage (one picture, or side by side by workflow for this prompt), a take
  bar for the take on it, a strip of this prompt's takes, and the prompt bar. No full
  history and no filters.
- Gallery: unchanged. Every take, filters, search, the compare tray and bulk actions.

## The comparison loop

Write a character prompt and run it on JANIMA BunnySlop. Press Mod+] (or a column's
name) to switch to Anima Aesthetic or Krea2 with the same subject, and run again. Each
run fills its workflow's column side by side. The strip shows every take of the prompt.
A press puts one on the stage and a double press opens the viewer.

## Progress

- [x] Step 1. Create drops the masonry feed: stage, take bar, strip, in-column prompt bar.
- [x] Step 2. Visual review of every Create scene, light and dark, compact and minimum.
- [x] Step 3. Comparison scenes, docs, before and after PNGs in
  `target/ui-review/create-page/`.

## Notes for the performance pass

`stage.rs` lost `build_feed` and the live, queued and settled tiles, since Create no
longer mounts them. `viewer::build_single_stage` lost its 196 pt composer clearance.
`viewer::run_aspect` is `pub(crate)`. No state fields were added.
