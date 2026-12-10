# Create workspace performance (section 10)

Client-only fixture measurements. No server timing. Machine: Apple M5 Max (arm64),
macOS, `--release`, `--locked`, 2026-12-09 ET. Baseline commit
`511e82d5b3dd2a3b52be08f56a6ff50182984984` plus the 661-take fixture and benchmarks
only. Three runs, median below. Full logs were kept with the handback.

| Bench | Baseline p50 | Baseline p95 | Notes |
| --- | --- | --- | --- |
| B1 idle frame | 15.8 us | 16.3 us | 120 frames, single host, picture cached |
| B2 live frames | 16.2 us | 17.7 us | Fresh preview frame each frame; panel rebuild counter not yet wired |
| B3 typing | 26.6 us | 34.3 us | Controls Rc identical: false (H1 confirmed) |
| B4 stepping cached | 15.8 us | 16.7 us | 200 steps, all cached |
| B5 stepping cold | 904.9 us | 934.4 us | State-level cold steps; prefetch hits 0/50 |
| B6 decode 1024 | 9.0 ms median | | 2048: 35.5 ms, 4096: 242 ms |
| B7 cache churn | 165 us total | | 48 resident, selected pinned |

B6 sets the prefetch depth: a 4096 decode is over 60 ms, so depth is 1
(brief 10.5). Frame times here are headless CPU frame costs from the Rune test
runtime; they are not GPU or real-server latency.

## After

Same fixture, operations, release profile and machine. The first-after column
is the candidate as reviewed; the remeasure column is this fix round
(whole-panel memo restored, B2 counting real builds, B5 on a real async
150 ms fetch). Command:
`cargo test -p comfy-studio-rune --release perf_tests -- --nocapture --test-threads=1`

| Bench | First after p95 | Remeasure | Gate |
| --- | --- | --- | --- |
| B1 idle frame | 20.0 us | 19.7-48.5 us across runs under load (p50 19.5-44.7 us) | 4 ms pass by ~100x; baseline+10% NOT established (see below) |
| B2 live frames | 27.5 us | 41-51 us, panel rebuilds 0/120 with 1024x1024 frames | pass (0 rebuilds, under 6 ms) |
| B3 typing | 19.7 us | controls Rc identical: true | pass |
| B4 stepping cached | 26.9 us | under target | pass |
| B5 stepping cold | 935 us (sync seam) | key-to-ready p95 17 ms, 50/50 steps never showed Loading, real async 150 ms fetch | pass (220 ms, 80%) |
| B6 decode 1024 | 9.0 ms median | 2048: 58 ms, 4096: 239 ms medians this run | depth 1 stands |
| B7 cache churn | 256 us total | ~249 us total, 48 resident, selected and neighbours pinned; byte budget enforced in-app by image size (headless `Image::size()` is None, so the test discriminates count and pins) | pass as measurable headless |
| B8 stage states | pass | pass, plus animated-no-clip never Ready (Loading/Offline/clip-Ready) | pass |
| B9 keys follow panel | pass | pass, plus caret across toggle/switch/resize and pointer focus on the memoised panel field | pass |
| B10 Auto typing | pass | pass, plus off/on clears the old finish cap | pass |

Frame costs are headless CPU costs from the Rune test runtime, not GPU or
real-server latency.

B1 relative gate, honestly: the recorded baseline above (16.3 us p95) was
measured on this Mac under quieter conditions. Remeasured at the
fixture-only commit on 2026-12-09 under current load, the same baseline
reads 19.3-34.5 us p95 across runs, and the after build reads 19.7-48.5 us;
run-to-run variance at this scale swamps a 10% gate. In one process,
open-panel vs closed-panel idle frames differ by about 2 us (about 6%). The
B1 test still asserts the historical baseline plus 10% and fails under
today's load; the 4 ms absolute gate passes by about 100x. Treat the
relative verdict as unproven until a quiet-machine remeasure, not as a pass.

The panel memo from H6 is restored whole-panel (text edits in the version).
The earlier measurement that memoised fields never take pointer focus was
the matched flight from the floating composer taking the press during its
animation; with the flight settled, clicks focus the memoised field (B9).
B2 now counts actual panel builds (0 over 120 live frames).
