# Security correctness and performance audit

Date: October 15, 2026. Branch: `audit/security-performance`.

This pass reviewed the Rust transport, development bridge, SSH service control, workflow conversion and saving, React state, media loading, IndexedDB cache, autocomplete and optional Python deletion helper. Three subagents implemented independently scoped fixes, followed by integration review. The table groups related causes rather than counting each regression as a separate bug.

All findings below were fixed and verified in the audit checkout. At audit completion, the changes had not been committed, pushed, installed or deployed; a macOS application bundle was built locally and the live ComfyUI server was unchanged. Shipping is a separate, user-authorized step. This is a source audit with regression coverage, not a guarantee that every bug or vulnerability has been eliminated.

## Fixed security and transport findings

| ID | Severity | Finding | Resolution |
| --- | --- | --- | --- |
| S1 | High | The development bridge treated unsupported verbs, including DELETE, as GET for endpoint validation, permitting forbidden workflow-file deletion. | Explicit GET and POST validation matches the native allowlist. |
| S2 | High | The Python delete route accepted any media file under output/temp without verifying Studio provenance or run membership. | Require a valid run ID, a Studio-marked history entry and an exact recorded file match. History lookup failures refuse deletion. |
| S3 | Medium | Duplicate userdata query parameters could pass native validation using a different value than the upstream server. | Reject duplicate and invalid query parameters in native and development transports. |
| S4 | Medium | Malformed Origin headers could escape bridge error handling, and WebSocket upgrades lacked independent loopback Host checks. | Fail closed on invalid Host or Origin, including upgrade requests. |
| S5 | Medium | SSH host-key policy depended on the user's SSH configuration. | Both transports explicitly require `StrictHostKeyChecking=yes`, preserving noninteractive authentication. |
| S6 | Medium | JSON and upload buffering lacked consistent limits, and development assets were fully buffered before forwarding. | Cap JSON requests at 8 MiB, JSON responses at 64 MiB and image files at 64 MiB. Bound multipart overhead, reject extra upload fields and stream development assets with backpressure. Client checks file size before IPC expansion. |
| S7 | Medium | A symlinked parent inside the output root was accepted; validation followed by path-based unlink allowed parent replacement races. | Refuse symlink parents and unlink through no-follow directory descriptors. Unsupported platforms disable deletion. |
| S8 | Medium | Native WebSocket handshakes could hang indefinitely. | Apply a five-second handshake deadline, matching the development bridge. |
| S9 | Medium | Development previews ignored metadata-based frames and labeled unknown legacy formats as JPEG. | Match native decoding and validate metadata length and supported MIME types. |
| S10 | Low | Native and development path, Unicode-control, history-ID and query validation differed. | Align validation, require delete run IDs, and preserve legitimate filenames containing consecutive dots. |
| S11 | Medium | The pinned rustls version was affected by four published advisories. | Upgrade rustls from 0.23.45 to 0.23.46. See [TLS advisories](#dependency-results). |

## Fixed state and service findings

| ID | Severity | Finding | Resolution |
| --- | --- | --- | --- |
| A1 | High | Updating a workflow after switching servers could overwrite the same path on the wrong server. | Enforce original-server identity in the save action and only offer Update for that server in the dialog. |
| A2 | Medium | Device-only snapshots inherited remote file associations. | Detach `serverFile` and synchronization metadata from local copies. |
| A3 | Medium | Workflow reload used a pre-request snapshot and could discard edits made during loading. | Merge against current workflow state and retain dirty entries. |
| A4 | Medium | Save marked the newest local prompt synced even when an earlier snapshot was actually written. | Track the saved snapshot's hash; concurrent edits remain dirty. |
| A5 | Medium | Batch generation continued after profile/demo changes and could alter the new session. | Invalidate old operations and reset session-specific state on connection changes. |
| A6 | Medium | Same-tick Generate actions could submit duplicate batches before React updated the busy state. | Lock submission synchronously with an operation reference. |
| A7 | Medium | Stop could miss in-flight submissions and attempted mutations using a cached queue after a failed fresh read. | Cancel the remaining batch, await its current submission and require a successful fresh queue read. |
| A8 | Medium | HTTP authentication denial did not stop independent socket reconnects; helper/tag failures could hide denials. | Abort subscriptions, disable Auto, suppress stale events and stop polling until explicit retry. |
| A9 | Medium | SSH status and startup responses for an old profile could change the current profile's UI. | Scope service actions, responses and polling to the current service target and connection epoch. |
| A10 | Medium | Failed SSH authentication caused another automatic status attempt. | Preserve the denied state and stop automatic checks after refusal. |
| A11 | Medium | Startup polling could exceed its stated deadline or report success without HTTP readiness. | Bound readiness waiting to two minutes and report a timeout explicitly. |
| A12 | Medium | Stop/restart confirmation relied on a potentially stale queue. | Await an in-flight batch and read the queue before deciding whether confirmation is required. |
| A13 | Medium | Profile changes/retries could skip node definitions because refresh captured the previous server's definitions. | Force a definitions refresh for each new connection epoch. |
| A14 | Medium | Socket cleanup raced native registration, and development subscriptions did not consistently handle abort. | Register idempotent cleanup before connection completion and disconnect again if registration finishes after abort. |
| A15 | Medium | Malformed WebSocket events could throw in application handlers. | Validate event shape consistently before dispatch in native and development clients. |
| A16 | Medium | Global generation/cancellation shortcuts could run behind service confirmation dialogs. | Ignore app shortcuts while a modal dialog is open. |

## Fixed workflow and editing findings

| ID | Severity | Finding | Resolution |
| --- | --- | --- | --- |
| W1 | Medium | An unreferenced bypassed editor node could be skipped without an issue, allowing verified write-back contrary to the recipe-only rule. | Any bypassed editor node prevents verification. |
| W2 | Medium | Recipe pin and bypass changes were absent from unsaved-edit tracking. | Hash normalized recipe state as well as its prompt. |
| W3 | Medium | Changing astral Unicode characters such as 😀 to 😁 could produce the same hash. Other 32-bit collisions also hid edits. | Use versioned SHA-256 signatures of bounded canonical JSON. Legacy signatures conservatively remain dirty. |
| W4 | Medium | Editor conversion ignored the server's explicit `input_order`. | Respect widget ordering when mapping serialized input values. |
| W5 | Medium | Bypass rewiring could leave dangling links, follow cycles or choose a wrongly typed input. | Resolve iteratively and reject ambiguous or cyclic mappings. |
| W6 | Medium | Malformed editor structures or API display metadata could crash conversion/rendering. | Validate imported structures and fail write-back verification safely. |
| W7 | Medium | Inherited dictionary keys such as `constructor` and `__proto__` were mistaken for node data. | Use own-property checks and null-prototype conversion dictionaries. |
| W8 | Medium | Deep prompt graphs and editor reroute chains could overflow the stack; graph layout repeated traversal work. | Use iterative traversal and topological layout. Regressions cover 6,000-node execution graphs and 8,000 reroutes. |
| W9 | Low | Windows-reserved names and long Unicode basenames could cause save/backup failures. | Normalize portable names and bound UTF-8 byte length without splitting characters. |
| W10 | Medium | External prompt replacement left stale autocomplete tokens that could overwrite newly loaded text. | Synchronize tokens with controlled values and reject stale suggestions. |

## Fixed media and performance findings

| ID | Severity | Finding | Resolution |
| --- | --- | --- | --- |
| P1 | Medium | Cache eviction loaded every original Blob into memory and used a non-atomic read/delete snapshot. | Maintain a small metadata store and perform eviction atomically. |
| P2 | Low | Cache reads did not update recency, evicting frequently viewed originals as if unused. | Update last-access metadata on reads. |
| P3 | Medium | An older open window could block a cache upgrade and indefinitely stall image fetching. | Reject blocked opens so originals use the network fallback, then allow later reopening. |
| P4 | Medium | An in-flight download could repopulate the cache after that file was deleted. | Invalidate pending cache writes and remove cached metadata with the file. |
| P5 | Medium | Offscreen thumbnails fetched complete originals immediately; lazy img loading did not defer Blob creation. | Defer thumbnail fetching until it approaches the viewport, with a compatibility fallback. |
| P6 | Medium | Asset loading keyed only by result ID could retain another server's image or miss asset identity changes. | Include server/file identity and clear old-server media immediately. |
| P7 | Low | History title extraction traversed the whole workflow once per output image. | Extract the title once per history entry. |
| P8 | Low | History conversion/filtering and workflow validation repeated during unrelated renders. | Memoize derived state and use a set for excluded-result lookup. |

## Second pass fixes

The second pass addressed the actionable remaining concerns and added the following protections.

| ID | Severity | Finding | Resolution |
| --- | --- | --- | --- |
| R1 | High, development only | A malicious server could return navigable HTML or SVG through an asset bridge response under the local app origin. | All bridge responses use sandbox CSP and nosniff. Regression tests assert those headers. |
| R2 | Medium | Native media reads remained unbounded, and small compressed files could describe enormous raster images. | Bound display fetches to 128 MiB, thumbnail source images to 32 million pixels and detail raster images to 64 million pixels. Unsupported formats and larger files direct users to Download original. |
| R3 | Medium | Disposed views left expensive transfers running, and naïve aborting would cancel another view's shared transfer. | Refcount consumers, cancel only after the last leaves, cap concurrent downloads/decodes, and handle native cancellation before or after registration. |
| R4 | Medium | Native downloads buffered complete files and could overwrite a destination before failure was known. | Stream into a same-directory staging file, atomically replace only after completion, and clean staging files on failure. |
| R5 | Medium | Cached native downloads expanded binary data into huge JSON number arrays. | Use bounded raw binary IPC with sanitized filename metadata and the same atomic staged saving. Remove the obsolete numeric-array save command. |
| R6 | Low, performance | Viewed gallery tiles repeatedly decoded full originals, and audio/video tiles fetched complete media. | Cache separate 384px thumbnails and render generic audio/video tiles without downloading originals. |
| R7 | Medium, performance | Every prompt edit serialized the entire workflow collection into synchronous localStorage. | Migrate to individual asynchronous IndexedDB records and only write changed records. Preserve legacy recovery data until migration commits. |
| R8 | Medium | Dirty tracking relied on a collision-prone 32-bit digest, and hostile JSON could exhaust stack or allocation budgets. | Use pinned `@noble/hashes` SHA-256, bounded iterative canonicalization, 8 MiB import checks, a 128-level depth limit and a 250,000-value limit. |
| R9 | Medium | Workflow and recipe updates could overwrite an already changed server version. Recipe replacement lacked a backup. | Track the whole loaded file revision, check before backup and immediately before write, refuse conflicts, serialize saves in this client and back up recipes too. This remains optimistic checking, not atomic CAS. |
| R10 | Medium, privacy | New installations contacted a personal server by default. | Blank first-run setup, neutral copy and no requests before saving a connection. Existing profiles are retained; malformed saved settings fail safely. |
| R11 | Medium | Failed migration or malformed local workflow data could lead to silent loss or an accidental operation on a fallback starter graph. | Preserve recovery copies, show persistent storage warnings, merge edits made during hydration and gate generation/server saves until hydration completes. |
| R12 | Maintenance | Release verification and private reporting procedures were unspecified. | Add read-only, SHA-pinned CI for UI/helper checks and macOS/Windows/Linux native builds, scheduled dependency scans and `SECURITY.md`. Remote CI and owner configuration remain pending. |
| R13 | Medium, packaging | The macOS bundle retained only a linker signature and failed resource-envelope verification. | Configure explicit ad-hoc bundle signing and add strict signature verification to the macOS CI job. This is local signing, not a Developer ID signature or notarization. |

## Verification

The original suite had 37 TypeScript tests. The first pass passed 104 TypeScript tests, 13 Rust tests and 19 Python tests. Final second-pass validation passed 161 TypeScript tests, 22 Rust tests and 19 Python tests, including new coverage for binary saving, cancellation, media budgets, thumbnail decoding, storage migration, SHA-256 revisions, hostile JSON and save conflicts.

- `npm run check` and `npm run build`.
- `npm test`, including React hook races, mounted autocomplete/media/dialog tests, IndexedDB migration/eviction tests and real local HTTP bridge tests.
- `cargo test --manifest-path src-tauri/Cargo.toml` and `cargo fmt --check`.
- Python helper tests with aiohttp installed in an isolated temporary virtual environment, including provenance and parent-replacement regressions.
- Strict standalone TypeScript checking for `vite.config.ts` and `scripts/bridge.test.ts`, since the application tsconfig excludes them.
- `npm audit` and `cargo audit` against the dependency lockfiles.
- `git diff --check`.
- `npm run tauri -- build --bundles app` followed by `codesign --verify --deep --strict`: passed with explicit ad-hoc bundle signing.

The first browser attempt timed out. The second pass used a fresh isolated browser origin to verify blank first-run setup, no initial server requests, connection to a local mock, a simulated generation, decoded original and thumbnail images, and workflow persistence across reload without a legacy localStorage copy. The mock's broken raster fixture and mismatched MIME type were corrected. Automated bridge tests use local HTTP servers, hook tests use mocked transports, and cache tests use fake IndexedDB. The macOS bundle is built locally; native window interactions and actual SSH stop/start are not covered by those tests.

## Dependency results

`npm audit` reports zero known vulnerabilities. The Rust scan reports zero vulnerability-class findings after the rustls update, with two remaining informational warnings. The auditor fetched the current RustSec advisory database successfully.

The four rustls advisories fixed by 0.23.46 concern [session debug output](https://rustsec.org/advisories/RUSTSEC-2026-0346.html), [rejected ECH data ordering](https://rustsec.org/advisories/RUSTSEC-2026-0347.html), [Brotli certificate decompression](https://rustsec.org/advisories/RUSTSEC-2026-0348.html) and [key-share prediction](https://rustsec.org/advisories/RUSTSEC-2026-0349.html). Their applicability depends on enabled features and configuration; a lockfile match is not proof that all four were exploitable through this app.

Remaining warnings:

- [glib 0.18.5 VariantStrIter unsoundness](https://rustsec.org/advisories/RUSTSEC-2024-0429.html), pulled in by Tauri's Linux GTK/WebKit stack. The fixed glib release is 0.20.0 or later, outside that stack's current dependency range. This app does not directly call VariantStrIter; a full Linux native release still needs separate validation.
- [proc-macro-error 1.0.4 is unmaintained](https://rustsec.org/advisories/RUSTSEC-2024-0370.html), a transitive build dependency. No patched version is published in that advisory.

## Remaining release risks and required actions

1. Existing servers keep the previous deletion behavior until the fixed helper is explicitly deployed and ComfyUI restarted. Each deployment needs user approval and an empty queue.
2. Building the macOS bundle does not update an installed application. Installation and deployment are separate release steps.
3. Display memory is now bounded and large downloads stream, but viewing a permitted large file still uses memory proportional to that file and its decoded pixels. This is not a guarantee against defects in browser media codecs.
4. Workflow and recipe replacement is not an atomic compare-and-swap. Double revision checks detect changes before and during backup, but another client can still change a file between the final read and overwrite. Backups and saving to a new filename remain the recovery/prevention mechanisms. Removing this race entirely requires conditional-write support from the server or cooperation from every writer.
5. ComfyUI and the helper assume trusted single-user network access. A Studio marker is provenance, not authentication. Do not expose an unauthenticated ComfyUI server publicly; multi-user isolation is not implemented.
6. Neutral setup and security procedures are implemented. The owner still needs to choose an open-source license and enable private reporting or supply a private contact. No license choice or public release was made in this task.
7. The CI matrix was added during the audit; its remote results must be checked after pushing. Native Linux/Windows builds, platform webviews, signing/notarization and live service actions still need release validation. POSIX-safe deletion deliberately reports unavailable on unsupported platforms.
8. Workflow persistence and dirty tracking are addressed with per-record IndexedDB and SHA-256 signatures. This is device-local storage, not encrypted storage or cross-device synchronization.
