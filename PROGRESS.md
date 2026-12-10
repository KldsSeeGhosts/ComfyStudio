# Usability and visual polish pass: progress

Branch `t3/usability-visual-polish` from `origin/main` 0489a8b.

1. Done: workflow switching keeps the prompt's subject and swaps each workflow's own
   trigger and quality tags (`comfy-core/src/prompt_head.rs`). Quick switcher tabs above the
   prompt and in the Make panel, Mod+[ and Mod+] work while typing, fixed cycle order.
2. Done: dither as one GPU shader (`dither.rs`): round dots that grow past their Bayer
   threshold, soft edges, clearings behind text. Empty screen, generating tile (fills in
   with the steps), viewer loading and offline wells, server banner. New scenes
   `studio-empty-light`, `server-light`. Empty screen frame p50 2.27 ms before, 2.42 after
   (debug), first frame 240 ms to 60 ms.
3. Done: hairlines replaced by `StudioTheme::edge` (lit inner top edge in dark, tight
   ambient shadow in light) on floating surfaces, cards, the composer at rest, segmented
   thumbs, queued tiles, page headers and the Tune drawer. The composer shows an accent
   ring only while focused. Empty pages use a still accent dither pool as their mark.
4. Then: iPhone quick switcher, dither and polish; simulator build and screenshots.

Before renders: `target/ui-review/before/` (`target/render-scenes.sh`).
