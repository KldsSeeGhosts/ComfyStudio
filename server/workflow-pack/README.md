# Art workflows for Comfy Studio

Install these 14 API workflows on the ComfyUI server once. Both the desktop and iPhone clients list them. No client rebuild is necessary for the workflows. The desktop image dropdown in this branch requires a build of this branch.

## Install

1. Choose the active ComfyUI user's workflow directory. For a standard single-user install this is `ComfyUI/user/default/workflows/`. A custom user directory or a different account changes that path.
2. Put your own PNG references in `ComfyUI/input/studio-art/` as listed below, or edit the `LoadImage.inputs.image` paths in a copy of the JSON first. Paths are relative to the server's input directory. Models and art are not included.
3. Copy the [workflows](workflows/) directory's JSON files into a **new** subfolder such as `workflows/StudioArt/`. Skip or rename conflicts. Do not replace existing workflows. Reconnect or refresh Workflows on desktop. On iPhone reconnect and open the workflow menu in Create. Both clients request the recursive workflow list.
4. Try `09a-day` first. It needs no image input. On desktop choose the workflow, open the run summary beside Generate and choose **Run as saved** for a single exact replay. This runs the saved graph, ignoring draft edits and preserving its seed. Use Generate for edits, with Fixed seed, Final quality and Finish off for comparison. For an image action select a source take in the feed. The app supplies the first image from the take. In Tune, search for Pose guide to select the second server input for 04 or 08. Older clients can use the filename set in the JSON instead.

The files are raw ComfyUI API objects. Each node has a string ID, `class_type`, `inputs` and a title under `_meta`. There is no pack manifest, recipe wrapper or editor conversion. The main Prompt contains the complete positive text, so changing it does not replace an artist tag or a LoRA instruction by mistake. For Anima use artist, character trigger and series, outfit, action, place, then quality tags. Keep escaped parentheses. Name garments instead of asking for an "official outfit". Role-Ref tends to keep the sprite's hair and bust even when tags disagree. Search for Weight multiplier under advanced inputs to adjust the style LoRA. Its tag is 1.0, so the multiplier is the effective weight. On clients without the matching control, edit the server copy before import.

## Recipes and inputs

The numbers in the first column match the filenames. All Anima Turbo rows use the Turbo set below unless noted. Seed 7 for figures, seed 71 for the scene kit. Sampler settings refer to one image.

| File | Purpose and settings | Input PNG under studio-art |
| --- | --- | --- |
| 01-turbo-pinup | Full figure with room for the feet. Turbo at 1152 x 1680, LLLite line strength 0.4 for the first 40%. | standing-lines.png |
| 02-role-identity | Change the outfit or expression. Turbo at 1152 x 1680, Role-Ref strength 1, 1 MP. | identity.png |
| 03-wide-scene | Two figures at a location. Turbo at 1680 x 1152. Replace white background tags with the place. Portrait can produce bars in wide scenes. | None |
| 04-role-pose | Match the identity to a two-person pose. Turbo at 1680 x 1152, Role-Ref strength 1, 0.5625 MP. | identity.png and pair-pose.png |
| 05-animaedit | High-colour redraw of one figure. AnimaEdit at 1152 x 1680, 12 Euler steps, simple, CFG 1, CS, fidelity 1, strength 0. Breaks two-person compositions. | restyle.png |
| 06a-krea-redraw | Refine feet and linework with a full-frame redraw. Krea at 1.9 MP, 8 Euler steps, simple, CFG 1, denoise 0.35. Higher values can move the pose. | redraw.png |
| 06b-moss-redraw | Stronger full-frame redraw. Moss at 1.9 MP, 20 Euler steps, sgm_uniform, CFG 3, denoise 0.45. Skip layer 22 for the first half. | redraw.png |
| 07-anima-artists | Compare artists at 832 x 1216. Anima base, 30 er_sde steps, sgm_uniform, CFG 4. Change only the leading artist tag. | None |
| 08-preview | Check the pose before committing to a full frame. Turbo at 576 x 848, about 0.5 MP, 6 steps. Role-Ref strength 1, 0.5625 MP. | identity.png and draft-pose.png |
| 09a-day | Empty eye-level background. Turbo at 1536 x 864. | None |
| 09b-dusk | Relight the original day plate at sunset. Qwen at 1536 x 864. | day.png |
| 09c-night | Relight the original day plate at night. Qwen at 1536 x 864. Do not chain after dusk. | day.png |
| 09d-cutout | Remove the background at 1024 with BiRefNet, invert the mask once and attach it to the original pixels. Save RGBA PNG. | sprite.png |
| 09e-expression | Qwen edits a face on the original 1152 x 1680 canvas. BiRefNet clips the feathered face layer to the sprite. Move the 328 x 300 rectangle at x 450, y 230 to match the source. | sprite.png |

For 07 try `@mel \(melty pot\)`, `@sha2mo`, `@douya \(233\)` or `@mochizuki shiina`. For 09b and 09c compare the arches, pool edges and paths with day. View 09d and 09e over a contrasting colour. An RGB-only viewer can show the hidden background. Layer 09e over 09d without rescaling.

## Server requirements

Use the exact model names in the JSON. Check the adapter directory separator against your server's dropdown. All workflows use the standard SaveImage output. The generation graphs use UNETLoader, CLIPLoader, VAELoader and VAEDecode. Anima, Krea and Moss use CLIPTextEncode and KSampler. Text generation uses EmptyLatentImage. Reference graphs use LoadImage.

- Turbo, 01 through 04, 08 and 09a. `anima-turbo-v1.2b.safetensors`, `qwen_3_06b_base.safetensors`, `qwen_image_vae.safetensors`, `AnimaStyle/twistedscarlett60_anima.safetensors` via AnimaLoRARemapTagLoader. Use 10 Euler steps, sgm_uniform, CFG 1 and weight 0.85 except for the six-step draft.
- 01 also needs ModelPatchLoader, AnimaLLLiteApply and `anima-lllite-lineart-1.safetensors`. 02, 04 and 08 add AnimaRoleRefKVApply with `anima-role-ref-kv-v3.0.safetensors`, cond only, sigma auto.
- 05 uses the Turbo model, encoder and VAE without the style LoRA. SnapRef loads `snapref/AnimaEdit_v4_pre.safetensors`.
- Both 06 graphs use ImageScaleToTotalPixels with Lanczos, a 16-pixel step and VAEEncode. Krea uses ConditioningZeroOut, `Diving-Krea2-Anime_v1_int8.safetensors`, `qwen3vl_4b_fp8_scaled.safetensors` and `qwen_image_vae.safetensors`. Moss uses SkipLayerGuidanceDiTSimple, `moss_image_sft_int8_convrot.safetensors`, `qwen3.5_9b_int8_convrot.safetensors` and `flux2-vae.safetensors`.
- 07 uses `Anima-2.9B-preview-v1_int8_convrot.safetensors` and the Turbo encoder and VAE, no LoRA.
- 09b, 09c and 09e use `qwen_image_2.1_turbo_int8_convrot.safetensors`, `qwen3vl_8b_int8_convrot.safetensors` and `qwen_image_2.1_vae_bf16.safetensors`. Keep QwenImage21Cache, TextEncodeQwenImage21, RandomNoise, KSamplerSelect, CFGGuider, ManualSigmas and SamplerCustomAdvanced. The nine sigma values define eight Euler steps at CFG 1.
- 09d and 09e use `birefnet.safetensors`, LoadBackgroundRemovalModel, RemoveBackground, InvertMask and JoinImageWithAlpha. 09e adds SolidMask, FeatherMask and MaskComposite.
