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

Filled in after the implementation phases, same fixture and command:
`cargo test -p comfy-studio-rune --release perf_tests -- --nocapture --test-threads=1`
