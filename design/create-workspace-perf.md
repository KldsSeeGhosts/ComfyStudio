# Create workspace performance (section 10)

Client-only fixture measurements. No server timing. Machine: Apple M5 Max (arm64),
macOS, `--release`, `--locked`, 2026-12-09 ET. Baseline commit
`511e82d5b3dd2a3b52be08f56a6ff50182984984` plus the 661-take fixture and benchmarks
only. Three runs, median below. Full logs were kept with the handback.

| Bench | Baseline p50 | Baseline p95 | Notes |
| --- | --- | --- | --- |
| B1 idle frame | 15.8 us | 16.3 us | 120 frames, single host, picture cached. INVALID, see below |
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
| B1 idle frame | 20.0 us | 26.96 us median p95, 7 interleaved rounds (see below) | 4 ms pass by ~150x; baseline+10% NOT met panel-open (see below) |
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

B1 relative gate, honestly. The historical baseline above is invalid. At
the fixture-only commit `88e4556`, `library_661` set `demo_mode = false`
without setting `last_demo_mode` (which `StudioApp::init` leaves true).
The first frame's demo transition therefore cleared every result and all
cached art, and the 120 sampled frames measured an empty library, not
661 takes. That is the 16.3 us p95 in the baseline table.

Corrected comparison, 2026-12-09 ET, this Mac (Apple M5 Max, arm64,
rustc 1.100.0, `--release --locked`): an isolated scratch worktree at
`88e4556` with only the fixture line `s.last_demo_mode = false;` added
(scratch evidence only, no baseline branch or app change), plus scratch
asserts that population (661), selection (`take-000`) and cached art
survive sampling. The candidate B1 asserts the same, plus stage Ready,
before and after sampling, with a 30-frame warmup discarded. Same
661-take library, cached selection, Single idle operation, 1440x900
viewport, 120-frame samples, Release binaries run interleaved
(baseline, candidate, baseline, candidate) so load drift hits both.

Final session, 7 interleaved rounds, median p95: baseline 17.75 us
(p50 14.17 us), candidate 26.96 us (p50 22.33 us). Per-round candidate
ratios: 1.68, 1.73, 1.52, 1.45, 1.63, 1.27, 1.27 (median 1.52). Earlier
sessions gave the same picture (baseline medians 15.2 us and 18.0 us in
5- and 9-round sessions; candidate about 1.4x each time). The B1 test
now uses 17.75 us as its baseline constant. The relative gate still
fails panel-open today: typical candidate p95 is 22-27 us against a
19.5 us gate. The 4 ms absolute gate passes by about 150x.

Where the delta sits, by experiment on this candidate:

- Panel closed, the candidate matches the corrected baseline: 5
  interleaved rounds, median p95 18.83 us candidate-closed vs 19.0 us
  baseline (ratio 0.99). The shared stage and composer path did not
  regress.
- Panel version cost is zero: with the version hash stubbed to a
  constant (memo still hit, panel builds still 0), panel-open p50
  stayed at 21 us.
- Panel subtree layout is the delta: with the panel body stubbed to one
  empty element, panel-open p50 fell to 9.7 us. The panel tree costs
  about 11 us of layout per frame; the baseline's floating composer
  costs about 9 us over the same floor. The baseline commit predates
  the panel, so its B1 workload never paid for a panel subtree.

Two neutral optimizations landed anyway: the memo version uses a small
FxHash-style mixer instead of SipHash, and the stage builder reuses the
caller's `shown()` instead of collecting the visible takes twice. The
relative verdict for the panel-open workload is therefore NOT met, for
a structural reason (Rune lays out the memoised subtree every frame),
not hidden. It closes when Rune caches memo layout or the baseline
workload gains a panel. B2 this run: p95 64 us, panel body rebuilds
0/120 (the open-Select menu, when one is open, rebuilds outside the
memo and is counted separately as overlay builds). B5 rechecked: key to
ready p95 17 ms, 50/50 steps never showed Loading.

The panel memo from H6 is restored whole-panel (text edits in the version).
The earlier measurement that memoised fields never take pointer focus was
the matched flight from the floating composer taking the press during its
animation; with the flight settled, clicks focus the memoised field (B9).
B2 now counts actual panel builds (0 over 120 live frames).
