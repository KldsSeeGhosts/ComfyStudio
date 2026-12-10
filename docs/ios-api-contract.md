# ComfyUI client contract for the native iOS app

Extracted from `src/client.ts`, `src/workflows.ts`, `src/serverFiles.ts`, `src/types.ts`, `src/useStudio.ts`, `src/savedState.ts`. The Swift app must behave exactly like this on the wire.

## Server URL handling (`normalizeServer`)

Trim, parse as URL, require http/https, reject credentials in URL, reject query/hash, strip one trailing slash.

## HTTP surface

All JSON goes through one request path. Server-reported failures parse the body as JSON and surface `{ message?, code?, status }`.

| Purpose | Method + path | Notes |
|---|---|---|
| Node definitions | `GET /object_info` | Big; drives controls and validation |
| Queue | `GET /queue` | `{ queue_running: QueueItem[], queue_pending: QueueItem[] }` |
| History | `GET /history` or `/history?max_items=200` | `Record<promptId, HistoryItem>` |
| One run | `GET /history/{prompt_id}` | Used to resolve a finished run |
| Submit | `POST /prompt` | Body `{ prompt, client_id, prompt_id, extra_data }`; see below |
| Interrupt | `POST /interrupt` | Body `{ prompt_id }` |
| Delete queued | `POST /queue` | Body `{ delete: [prompt_id] }` |
| Upload image | `POST /upload/image` (multipart, field `image`, plus `type=input`) | Max 64 MiB; returns `{ name, subfolder }` |
| Fetch asset | `GET /view?filename=&subfolder=&type=` | Stream, cap 128 MiB |
| List user files | `GET /userdata?dir={dir}&recurse=true` | 404 means empty; keep `.json` only |
| Read user file | `GET /userdata/{path}` | |
| Write user file | `POST /userdata/{path}?overwrite={bool}` | 409 = exists (`FileExistsError`) |
| Helper status | `GET /comfy-studio/status` | `delete === true` means installed; 404 = absent |
| Helper delete | `POST /comfy-studio/delete` | `{ filename, subfolder, type, prompt_id }`; 404+code `missing` = already gone |
| Tag CSV | `GET /autocomplete-plus/csv/danbooru/tags/base` | UTF-8 CSV or JSON with CSV in `message`. 404 means unavailable. |
| Stats | `GET /system_stats` | Connection test |

`POST /upload/image` may carry `subfolder=comfy-studio`.

Queue item shape: `[number, prompt_id, Prompt, extra_data, messages?]`.

## Submit payload

```json
{
  "prompt": { "<nodeId>": { "class_type": "...", "inputs": {...}, "_meta": {"title": "..."} } },
  "client_id": "<uuid>",
  "prompt_id": "<uuid>",
  "extra_data": {
    "studio_workflow": "<workflow name>",
    "create_time": <ms epoch>,
    "preview_method": "auto" | "latent2rgb" | "taesd" | "none"
  }
}
```

`preview_method` is the live-preview setting; `none` when live preview is off. `studio_workflow` marks runs whose files the app may delete.

## WebSocket

`ws(s)://{server}/ws?clientId={clientId}`. Text frames are `{type, data}` events. Binary frames are previews: 4-byte big-endian event tag (1 = preview with format byte: 1 jpeg, 2 png, else webp payload; 4 = metadata JSON length + JSON + payload), then base64 into a data URL. Handled events:

- `connection` reports `{state: connected|reconnecting|denied}`. A denial stops reconnection.
- `execution_start` carries `{prompt_id}`. Reset progress and mark the run as active.
- `executing` carries `{node, prompt_id}`. A null node means the node finished.
- `progress` reports sampling progress as `{value, max, node}`.
- `preview` carries `{url}`. The native layer converts the latest binary frame to a data URL.
- `execution_success` / `execution_error` `{node_type, node_id, exception_message}` / `execution_interrupted`.
- `status` and `executed` trigger a refresh at most once per second.

Reconnect with backoff 1s doubling to 15s; reset on successful connect.

## Run assembly (from `useStudio.generate` + `workflows.ts`)

1. `runPrompt(prompt, seedMode, iteration)`: for every input matching `^(seed|noise_seed)$` with a number value: random → `64-bit from two Uint32` (range [0, 2^64)), increment → `value + iteration`. Fixed: untouched.
2. `bypassNodes(prompt, bypassed, definitions)`: drop bypassed node ids; consumers of a bypassed output read the bypassed node's own matching input (declared type match when known, else the nth linked input). Cycle or ambiguity = error.
3. `applyOutputMode(prompt, mode, workflowName)`: `save` rewrites `PreviewImage` → `SaveImage` with `filename_prefix = "ComfyStudio/<safe workflow name>"`; `preview` rewrites `SaveImage` → `PreviewImage`, deleting `filename_prefix`; `workflow` leaves it. Only the submitted prompt is changed, never the stored workflow.
4. Submit with the payload above; push `prompt_id` onto the session list.

## Controls model (`controlsFor`)

Non-link inputs of every node become controls. Classification:
- Link values (`[nodeId, slot]` with known nodeId) are never controls.
- `choices` (array type in definitions) → `select`.
- `image` on LoadImage → `Reference images` group, kind `image`.
- `text|prompt|positive|negative` string inputs → `Prompt` group; label `Negative prompt` when the node feeds a sampler's negative input (walk links upstream from sampler nodes' `negative` input to find text source nodes; same for positive).
- `width|height|batch_size|length|frames|frame_rate` → `Image` group.
- Regex `seed|steps|cfg|sampler|scheduler|denoise|strength|ckpt_name|unet_name|clip_name|vae_name|lora_name|model_name|guidance` → `Sampling` group.
- Everything else → `Other`; kind from JS typeof (number/boolean/string → number/boolean/text, else json).
- Sort: negative prompt control last within Prompt group is handled by sorting `Negative prompt` to the end.
- `humanize`: FIELD_LABELS map first (ckpt_name→Model, unet_name→Model, sampler_name→Sampler, scheduler→Scheduler, cfg→CFG scale, denoise→Denoise, lora_name→LoRA, clip_name→Text encoder, vae_name→VAE, noise_seed→Seed, batch_size→Batch size, strength_model→LoRA strength), else underscores→spaces + acronym uppercase + first letter capital.
- `min/max/step` from definitions `options` when numbers.

## History → results (`resultsFromHistory`)

For each history entry: `prompt = entry.prompt[2]`, `extra = entry.prompt[3]`; duration from `execution_start`→`execution_success|execution_error` message timestamps; every output file becomes a Result with `id = server|promptId|nodeId|subfolder/filename`, `workflow = extra.studio_workflow ?? "Server history"`, `created = extra.create_time ?? start`, `byStudio = typeof extra.studio_workflow === 'string'`, media by extension (mp4/webm/mov/mkv video, wav/mp3/flac/ogg audio, else image). Sort by created desc.

## Files and recipes (`serverFiles.ts`)

- Dirs: `workflows` (ComfyUI's), `comfy-studio/recipes`, `comfy-studio/backups`.
- `safeName`: NFC, keep `\p{L}\p{N} ._()-`, collapse spaces, strip leading dots/spaces, Windows reserved names prefixed `_`, cap 80 chars / 200 bytes, strip trailing dots/spaces, fallback `Untitled`.
- Write: `POST /userdata/{path}?overwrite=` with the JSON body; 409 → FileExists.
- Replacing a ComfyUI workflow copies the old file to `comfy-studio/backups/{safeName}-{stamp}.json` first (stamp `YYYYMMDD-HHmmss-SSS`).
- Recipe file: `{format: "comfy-studio-recipe", version: 1, name, saved: ISO, prompt, pinned, bypassed?, basedOn?}`.
- Desktop saves new files with `overwrite=false`. The iOS app has no workflow or recipe save action.

## Hashing (`savedState.ts`)

`sha256:v1:` + hex sha256 of canonical JSON (recursively sorted keys, compact separators). Used for `syncedHash` (workflow prompt, or `{prompt, pinned, bypassed}` for recipes) and `serverRevision` (raw file bytes as JSON). Swift: `CryptoKit.SHA256` + a canonical serializer; must byte-match the desktop app.

## Validation limits

JSON max 8 MiB, depth 128, values 250k. Uploads max 64 MiB, assets max 128 MiB and tag CSV max 8 MiB. Server errors HTTP 401 and 403 indicate an authentication denial.

## Windows host control

An optional, separately enrolled HTTPS origin accepts an `Authorization: Bearer <device credential>` header. The iPhone sends it only through `WindowsHostClient`, which uses the system trust store and refuses all redirects. The configured ComfyUI API address is independent of this enrollment. Each action has an empty body.

| Action | Method + path |
|---|---|
| Check status | `GET /v1/status` |
| Start server | `POST /v1/start` |
| Stop server | `POST /v1/stop` |

Success is HTTP 200 with `{"state":"active" | "inactive" | "activating"}`. Errors carry `{"error":"message"}`. HTTP 401 means the broker denied the credential, 409 means the controller refused the action or another action is in progress, 502 means the controller could not be reached or returned an invalid protocol response, 503 means the credential file is unavailable, and 504 means the controller timed out. Check status after a timeout before retrying a mutation.

The iPhone waits up to 25 seconds for status or stop and 135 seconds for start. The broker bounds Windows SSH connection setup to 8 seconds and controller calls to 20 seconds for status or stop and 125 seconds for start. The Windows controller checks listener ownership and the live queue before stopping. See the [deployment and enrollment procedure](windows-comfyui-lifecycle.md).

## What iOS v1 skips

Direct SSH service control, editor-graph write-back and demo mode are desktop-only. iOS reads API-format workflows and converts supported editor graphs for running. It can reload the API prompt and exact unsigned seed from server history into an editable draft.
