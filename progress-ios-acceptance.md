# iPhone acceptance blocker fixes progress

Baseline 511e82d. Candidate c74aefab integrated by fast-forward (ancestry preserved, no rewrite).

- [x] Integrate c74aefab
- [x] Audit compact detent, monitor strip, keyboard accessory, paging, runs selector
- [x] Fix loadWorkflow race, handleCompletion delay, asset timeout
- [x] Fix contrast, Connect, draft/focus preservation, default prompt restore
- [x] Add regression tests (keep decision, Auto eligibility, cancellation, paging, 661 workload)
- [x] Compact Edit panel layout (Studio+Viewer), stable paging, runs selector, keyboard padding
- [x] Neon evidence: shared asset path for hero, prompt-id snapshot promotion, compact run row, workflow checkmark by name
- [x] Keyboard visibility hardened to on-screen frame + DidHide (rotation could pin the strip)
- [x] Device evidence on Duo B22445B1 with /tmp/comfy-fixture (see final report)
- [x] Final Debug/Release builds + Swift tests on the exact committed tree (ios/ unchanged since)
