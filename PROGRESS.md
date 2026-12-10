# Usability and visual polish pass: progress

Branch `t3/usability-visual-polish` from `origin/main` 0489a8b.

1. Done: workflow switching keeps the prompt's subject and swaps each workflow's own
   trigger and quality tags (`comfy-core/src/prompt_head.rs`). Quick switcher tabs above the
   prompt and in the Make panel, Mod+[ and Mod+] work while typing, fixed cycle order.
2. Next: dither as a GPU shader (smooth dot growth, soft falloff, light and dark), used on
   the empty screen, the generating tile, loading and offline wells, the server banner.
3. Then: hairline and polish pass on the desktop flows.
4. Then: iPhone quick switcher, dither and polish; simulator build and screenshots.

Before renders: `target/ui-review/before/` (`target/render-scenes.sh`).
