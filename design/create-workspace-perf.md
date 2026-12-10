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

Same fixture, operations, release profile and machine, three runs, median below.
Command: `cargo test -p comfy-studio-rune --release perf_tests -- --nocapture --test-threads=1`

| Bench | After p50 | After p95 | Change |
| --- | --- | --- | --- |
| B1 idle frame | 19.3 us | 20.0 us | Panel now builds in Single; still far under the 4 ms target |
| B2 live frames | 25.6 us | 27.5 us | Draft revision delta 0 across live frames (memo dropped, see code note) |
| B3 typing | 19.1 us | 19.7 us | Controls Rc identical: true (was false) |
| B4 stepping cached | 24.2 us | 26.9 us | Index lookups; still far under target |
| B5 stepping cold | 899 us | 935 us | Prefetch hits 49/50 (was 0/50) |
| B6 decode 1024 | 9.0 ms median | | 2048: 35.8 ms, 4096: 244 ms, unchanged |
| B7 cache churn | 256 us total | | 48 resident, selected and neighbours pinned |
| B8 stage states | pass | | Offline/Loading/Failed/Missing/PreviewsOff/NoPreviews/Starting/RunFailed/Empty matrix plus UI keys in Single and Viewer |
| B9 keys follow panel | pass | | Field and chip-model in composer and panel; draft survives workflow and model switches |
| B10 Auto typing | pass | | Next run 1 s after the last key, capped at finish plus 4 s |

All release perf tests pass (14). Frame costs are headless CPU costs from the Rune
test runtime, not GPU or real-server latency. The panel memo from H6 was dropped:
at the pinned Rune rev a memoised subtree does not take pointer focus, measured by
clicks on the panel prompt field never focusing it, so B2 watches frame cost and
the draft-revision counter instead of a memo hit count.
