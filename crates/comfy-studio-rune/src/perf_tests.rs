use crate::{
    compare,
    state::{GalleryFilter, StudioApp},
};
use comfy_core::types::{ActionKind, ConnectionState, Dimensions};
use rune::{Env, Runtime};
use std::{rc::Rc, sync::Arc, time::Instant};

fn large_feed() -> StudioApp {
    let mut s = StudioApp::init();
    let mut r = s
        .results
        .iter()
        .find(|r| !r.animated)
        .unwrap()
        .as_ref()
        .clone();
    r.project = None;
    r.parent = None;
    s.results = (0..1000)
        .map(|i| {
            r.id = format!("test-{i}");
            r.prompt_id = format!("job-{i}");
            Arc::new(r.clone())
        })
        .collect();
    s.selected_result_id = Some("test-0".into());
    s.invalidate_takes();
    s
}

#[test]
fn thousand_takes_reuse_indices_controls_and_search_until_edited() {
    let mut s = large_feed();
    assert_eq!(s.feed_results().len(), 1000);
    assert_eq!(s.take("test-999").unwrap().prompt_id, "job-999");
    let all = s.gallery_indices(GalleryFilter::All);
    assert!(Rc::ptr_eq(&all, &s.gallery_indices(GalleryFilter::All)));
    s.gallery_search.replace_text("absent");
    assert!(s.gallery_indices(GalleryFilter::All).is_empty());
    s.gallery_search.replace_text("");
    s.toggle_favorite("test-999");
    assert_eq!(s.gallery_indices(GalleryFilter::Favorites).as_ref(), &[999]);
    let w = s.active_workflow().unwrap();
    let controls = s.controls(w);
    assert!(Rc::ptr_eq(&controls, &s.controls(w)));
    let layout = s.graph_layout(w);
    assert!(Rc::ptr_eq(&layout, &s.graph_layout(w)));
    let step = controls.iter().find(|c| c.key == "steps").unwrap();
    s.update_control_value(&step.node_id, &step.key, 37.into());
    let new = s.controls(s.active_workflow().unwrap());
    assert!(!Rc::ptr_eq(&controls, &new));
    assert_eq!(new.iter().find(|c| c.id == step.id).unwrap().value, 37);
    s.remove_local_take("test-10");
    assert!(s.take("test-10").is_none());
    assert_eq!(s.gallery_indices(GalleryFilter::Favorites).as_ref(), &[998]);
}

#[test]
fn image_eviction_protects_selected_source_visible_and_tray() {
    let mut s = large_feed();
    s.source = Some("test-1".into());
    s.toggle_compare("test-2");
    s.visible_images.insert("test-3".into());
    let cache = rune::ImageCache::new(Arc::new(|| {}));
    let img = cache.rgba(1, 1, vec![0; 4]);
    for i in 0..1000 {
        s.cache_image(format!("test-{i}"), img.clone());
    }
    assert_eq!(s.result_images.len(), 48);
    for i in [0, 1, 2, 3, 999] {
        assert!(s.result_images.contains_key(&format!("test-{i}")));
    }
    assert!(!s.result_images.contains_key("test-4"));
}

#[test]
fn thousand_take_feed_limits_tiles_and_split_tracks_pointer() {
    let mut s = large_feed();
    // The strip belongs to the side by side stage; one picture shows none.
    s.single_view = false;
    s.toggle_compare("test-0");
    s.toggle_compare("test-1");
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.frame(0.);
    // Create mounts a short strip, not the library; the Gallery holds the rest.
    let last = crate::create_view::STRIP_LIMIT - 1;
    assert!(rt.find(&format!("filmstrip-job-{last}")).is_some());
    assert!(rt.find(&format!("filmstrip-job-{}", last + 1)).is_none());
    compare::open(&mut rt.state);
    rt.frame(0.016);
    let (x, y) = rt.find("compare-wipe").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.016);
    let mut samples = vec![];
    for i in 0..120 {
        let start = Instant::now();
        rt.pointer_move(x + 60. * (i as f32 * 0.1).sin(), y);
        rt.frame(1. / 120.);
        samples.push(start.elapsed());
    }
    rt.pointer_up(x + 40., y);
    rt.frame(0.016);
    assert_ne!(rt.state.compare_view.as_ref().unwrap().split, 0.5);
    samples.sort_unstable();
    eprintln!(
        "1,000 takes, 120 Split moves (headless CPU only): p50 {:?}, p95 {:?}",
        samples[60], samples[114]
    );
    assert_eq!(rt.state.action, ActionKind::Create);
}

// --- Section 10 fixture and benchmarks (create-workspace brief). Client-only, no server.

/// The 661-take fixture from brief 10.2, built from the demo template with a fixed shape.
fn library_661() -> StudioApp {
    let mut s = StudioApp::init();
    let template = s
        .results
        .iter()
        .find(|r| !r.animated)
        .unwrap()
        .as_ref()
        .clone();
    let aspects = [
        (1024, 1024),
        (1024, 768),
        (768, 1024),
        (1280, 720),
        (720, 1280),
    ];
    s.results = (0..661)
        .map(|i| {
            let mut r = template.clone();
            r.id = format!("take-{i:03}");
            r.prompt_id = format!("job-{i:03}");
            r.title = format!("Take {i}");
            let (w, h) = aspects[i % aspects.len()];
            r.dimensions = Some(Dimensions {
                width: w,
                height: h,
            });
            r.project = match i {
                0..600 => None,
                600..621 => Some("other-a".into()),
                _ => Some("other-b".into()),
            };
            r.parent = (i % 55 == 0 && i > 0).then(|| format!("take-{:03}", i - 1));
            r.animated = i % 83 == 0;
            r.media = if r.animated {
                comfy_core::types::MediaKind::Video
            } else {
                comfy_core::types::MediaKind::Image
            };
            r.asset.filename = format!("take_{i:03}.png");
            Arc::new(r)
        })
        .collect();
    s.favorites = (0..40).map(|i| format!("take-{i:03}")).collect();
    s.missing_files = (0..6).map(|i| format!("take-{:03}", 100 + i)).collect();
    s.selected_result_id = Some("take-000".into());
    s.follow_latest = true;
    s.demo_mode = false;
    s.last_demo_mode = false;
    s.connection = ConnectionState::Disconnected;
    s.single_view = true;
    s.invalidate_takes();
    s
}

/// Deterministic PNGs at 1024, 2048 and 4096 square (brief 10.2, no binary fixtures).
fn fixture_pngs() -> Vec<(u32, Vec<u8>)> {
    [1024u32, 2048, 4096]
        .into_iter()
        .map(|side| {
            let mut img = image::RgbaImage::new(side, side);
            let mut state: u32 = 0x1234_5678 ^ side;
            for (x, y, px) in img.enumerate_pixels_mut() {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let n = (state >> 24) as u8;
                *px = image::Rgba([
                    ((x * 255) / side.max(1)) as u8,
                    ((y * 255) / side.max(1)) as u8,
                    n,
                    255,
                ]);
            }
            let mut png = Vec::new();
            img.write_to(
                &mut std::io::Cursor::new(&mut png),
                image::ImageFormat::Png,
            )
            .unwrap();
            (side, png)
        })
        .collect()
}

fn pct(samples: &mut [std::time::Duration]) -> (std::time::Duration, std::time::Duration) {
    samples.sort_unstable();
    let n = samples.len().max(1);
    (
        samples[(n as f32 * 0.50) as usize % n],
        samples[((n as f32 * 0.95) as usize).min(n - 1)],
    )
}

fn report(name: &str, samples: &mut [std::time::Duration]) {
    let (p50, p95) = pct(samples);
    eprintln!("{name}: p50 {p50:?} p95 {p95:?} n={}", samples.len());
}

fn cache_1x1(s: &mut StudioApp, ids: &[String]) {
    let cache = s
        .image_cache
        .clone()
        .unwrap_or_else(|| Arc::new(rune::ImageCache::new(Arc::new(|| {}))));
    s.image_cache = Some(cache.clone());
    let img = cache.rgba(1, 1, vec![0; 4]);
    for id in ids {
        s.cache_image(id.clone(), img.clone());
    }
}

/// B1: single host, picture cached, 120 idle frames in each layout. Two
/// gates, on purpose. The relative gate compares like with like: the
/// floating composer (`panel_single = false`) against a recorded baseline
/// for that same layout. The absolute gate covers the real docked panel-open
/// path at 4 ms. Both phases prove the same populated 661-take library,
/// cached selection and Ready stage before and after sampling, with the
/// same 30 discarded warmup frames, viewport, frame intervals and Release
/// profile. `design/create-workspace-perf.md` records the original split.
#[test]
#[cfg_attr(debug_assertions, ignore = "release timing only (brief 10.3)")]
fn library_661_idle_frame() {
    fn b1_runtime(panel_single: bool) -> Runtime<StudioApp> {
        let mut s = library_661();
        s.panel_single = panel_single;
        s.auto_queue = false;
        cache_1x1(&mut s, &["take-000".into()]);
        let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
        rt.poll = Some(crate::poll);
        rt.frame(0.);
        // Warm up past first layout, then prove the measured workload is
        // the real one. (The historical baseline skipped this: its fixture
        // flipped demo_mode without last_demo_mode, so frame one cleared
        // the library.)
        for _ in 0..30 {
            rt.frame(0.016);
        }
        rt
    }

    fn assert_b1_workload(rt: &Runtime<StudioApp>, panel_single: bool) {
        assert_eq!(rt.state.results.len(), 661, "B1 population");
        assert_eq!(
            rt.state.selected_result_id.as_deref(),
            Some("take-000"),
            "B1 selection"
        );
        assert!(
            rt.state.result_images.contains_key("take-000"),
            "B1 cached art"
        );
        assert_eq!(
            crate::viewer::stage_state(&rt.state, crate::viewer::Host::Single),
            crate::viewer::StageState::Ready,
            "B1 stage Ready"
        );
        assert_eq!(rt.state.panel_single, panel_single, "B1 panel mode");
        if panel_single {
            assert!(rt.find("create-panel").is_some(), "B1 docked panel present");
            assert!(
                rt.find("positive-prompt-field").is_some(),
                "B1 panel prompt present"
            );
            assert!(
                rt.find("generate-button").is_some(),
                "B1 panel footer present"
            );
        } else {
            assert!(
                rt.find("create-panel").is_none(),
                "B1 floating layout has no docked panel"
            );
            assert!(
                rt.find("prompt-composer").is_some(),
                "B1 floating composer present"
            );
            assert!(
                rt.find("positive-prompt-field").is_some(),
                "B1 composer prompt present"
            );
        }
    }

    fn measure_b1(
        rt: &mut Runtime<StudioApp>,
        label: &str,
        panel_single: bool,
    ) -> std::time::Duration {
        assert_b1_workload(rt, panel_single);
        let builds_before = crate::panel::panel_build_count();
        let mut samples = Vec::new();
        for i in 0..120 {
            let start = Instant::now();
            rt.frame(0.016 + i as f64 * 0.0001);
            samples.push(start.elapsed());
        }
        assert_b1_workload(rt, panel_single);
        report(label, &mut samples);
        eprintln!(
            "B1 {label} panel builds over 120 idle frames: {}",
            crate::panel::panel_build_count() - builds_before
        );
        pct(&mut samples.clone()).1
    }

    fn gap(budget: std::time::Duration, p95: std::time::Duration) -> String {
        match budget.checked_sub(p95) {
            Some(headroom) => format!("headroom {headroom:?}"),
            None => format!("over by {:?}", p95 - budget),
        }
    }

    // Create page rework (take bar and 40-take strip under Single); accepted 2026-12-10.
    // The prior floating idle baseline was 22.208 us p95 (Rune d2238cf paint pass).
    // The new baseline is the median p95 from five Release runs on arm64 macOS
    // (40.625, 41.083, 41.250, 41.541, 42.625 us): 41.250 us (45.375 us ceiling,
    // about 97x under the 4 ms budget). Keep the existing 10% margin.
    let baseline_p95 = std::time::Duration::from_nanos(41_250);
    let mut floating_rt = b1_runtime(false);
    let floating_p95 = measure_b1(&mut floating_rt, "B1 floating", false);
    let floating_gate = baseline_p95 * 11 / 10;
    eprintln!(
        "B1 floating p95 {floating_p95:?} against baseline {baseline_p95:?} plus 10% \
         ({floating_gate:?}): {}, ratio {:.3}",
        gap(floating_gate, floating_p95),
        floating_p95.as_nanos() as f64 / baseline_p95.as_nanos() as f64
    );
    // Docked panel-open absolute gate. No baseline commit carries this
    // workload, so its first reference is this measurement against the
    // 4 ms budget, with the panel, its prompt field and footer proven
    // mounted and the stage Ready above. The remaining panel-open delta
    // over the floating layout is the paint walk over the panel subtree's
    // retained nodes, which memo reuse does not avoid.
    let mut panel_rt = b1_runtime(true);
    let panel_p95 = measure_b1(&mut panel_rt, "B1 panel-open", true);
    let panel_budget = std::time::Duration::from_millis(4);
    eprintln!(
        "B1 panel-open p95 {panel_p95:?} against 4 ms: {}, {:.1}x under budget; \
         first panel-open reference",
        gap(panel_budget, panel_p95),
        panel_budget.as_nanos() as f64 / panel_p95.as_nanos().max(1) as f64
    );
    assert!(
        floating_p95 <= floating_gate,
        "B1 floating p95 {floating_p95:?} worse than baseline {baseline_p95:?} plus 10% ({floating_gate:?})"
    );
    assert!(
        panel_p95 <= panel_budget,
        "B1 panel-open p95 {panel_p95:?} over 4 ms"
    );
}

/// B2: a running job, a fresh distinct 1024x1024 preview frame each frame.
/// Frames arrive through `rt.update`, the same dirty path the worker drain
/// uses (`update_if` with changed=true), so every frame commits. The commit
/// counter proves all 120 reached the view, the stage reads Developing with
/// the new image each frame, and panel rebuilds stay at zero (H6).
#[test]
#[cfg_attr(debug_assertions, ignore = "release timing only (brief 10.3)")]
fn library_661_live_frames() {
    use crate::viewer::{Host, StageState, stage_state};
    let mut s = library_661();
    s.panel_single = true;
    s.auto_queue = false;
    cache_1x1(&mut s, &["take-000".into()]);
    s.live_preview = true;
    s.queue.push(crate::state::QueuedJob {
        prompt_id: "live-661".into(),
        workflow_name: "Text to image".into(),
        state: comfy_core::jobs::JobState::Running {
            step: 16,
            max: 24,
            node: Some("5".into()),
        },
        ..Default::default()
    });
    s.run_phase = crate::state::ActiveRunPhase::Running {
        prompt_id: "live-661".into(),
        step: 16,
        max_steps: 24,
        node_id: Some("5".into()),
        started_at: 0.0,
    };
    let cache = s.image_cache.clone().unwrap();
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.frame(0.);
    // Warm up past first layout and the matched flight, so first-build costs
    // are not counted as preview-frame rebuilds.
    rt.update(|s, _| {
        s.live_preview_image = Some(cache.rgba(1024, 1024, vec![3u8; 1024 * 1024 * 4]));
    });
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(
        stage_state(&rt.state, Host::Single),
        StageState::Developing,
        "B2 warmup shows the live frame"
    );
    let builds_before = crate::panel::panel_build_count();
    let commits_before = rt.stats.commits;
    let mut prev_id = rt
        .state
        .live_preview_image
        .as_ref()
        .expect("warmup frame")
        .id();
    let mut samples = Vec::new();
    for i in 0..120 {
        let start = Instant::now();
        rt.update(|s, _| {
            s.live_preview_image =
                Some(cache.rgba(1024, 1024, vec![(i % 251) as u8; 1024 * 1024 * 4]));
        });
        rt.frame(0.016 + i as f64 * 0.0001);
        samples.push(start.elapsed());
        let img = rt
            .state
            .live_preview_image
            .as_ref()
            .expect("B2 frame present");
        assert_eq!(img.wait(), Ok([1024, 1024]), "B2 frame {i} is 1024 square");
        assert_ne!(img.id(), prev_id, "B2 frame {i} is a fresh image");
        prev_id = img.id();
        assert_eq!(
            stage_state(&rt.state, Host::Single),
            StageState::Developing,
            "B2 frame {i} reached the stage"
        );
    }
    report("B2 library_661_live_frames", &mut samples);
    let (_, p95) = pct(&mut samples.clone());
    assert!(p95.as_millis() <= 6, "B2 p95 {p95:?} over 6 ms");
    let rebuilds = crate::panel::panel_build_count() - builds_before;
    eprintln!("B2 panel rebuilds over 120 live frames: {rebuilds}");
    assert_eq!(rebuilds, 0, "a preview frame rebuilt the panel (H6)");
    let commits = rt.stats.commits - commits_before;
    eprintln!("B2 view commits over 120 live frames: {commits}");
    // At least one commit per preview frame (the per-frame stage and
    // image asserts above prove each frame landed). The chevron fade
    // deadline wake can split the due frame call into a second commit
    // in the headless harness, so the count is a floor, not exact.
    assert!(commits >= 120, "every preview frame must commit (got {commits})");
}

/// B3: type 200 characters through real key events into the focused panel
/// Prompt, one frame each; controls Rc must stay identical (H1). Each key
/// asserts the text actually grew and commits count proves the frames ran.
#[test]
#[cfg_attr(debug_assertions, ignore = "release timing only (brief 10.3)")]
fn library_661_typing() {
    use rune::{Key, KeyEvent, Mods};
    let mut s = library_661();
    s.single_view = true;
    s.panel_single = true;
    cache_1x1(&mut s, &["take-000".into()]);
    let wf = s.active_workflow().unwrap().clone();
    let before = s.controls(&wf);
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.on_key = Some(crate::on_key);
    rt.frame(0.);
    for _ in 0..6 {
        rt.frame(0.05);
    }
    // Focus the panel Prompt with a real pointer press.
    let (px, py) = rt.find("positive-prompt-field").expect("panel prompt");
    rt.pointer_move(px, py);
    rt.pointer_down(px, py);
    rt.frame(0.016);
    rt.pointer_up(px, py);
    rt.frame(0.016);
    assert!(rt.state.prompt_edit.focused, "B3 prompt takes focus");
    let start_len = rt.state.prompt_edit.text.len();
    let commits_before = rt.stats.commits;
    let mut samples = Vec::new();
    for i in 0..200 {
        let ch = (b"abcdefghij"[i % 10] as char).to_string();
        let start = Instant::now();
        rt.key(KeyEvent {
            key: Key::Text(ch),
            mods: Mods::default(),
        });
        rt.frame(0.016);
        samples.push(start.elapsed());
        assert_eq!(
            rt.state.prompt_edit.text.len(),
            start_len + i + 1,
            "B3 key {i} did not land in the prompt"
        );
    }
    report("B3 library_661_typing", &mut samples);
    let (_, p95) = pct(&mut samples.clone());
    let after_wf = rt.state.active_workflow().unwrap().clone();
    let after = rt.state.controls(&after_wf);
    eprintln!("B3 controls Rc identical: {}", Rc::ptr_eq(&before, &after));
    assert!(p95.as_millis() <= 3, "B3 p95 {p95:?} over 3 ms");
    assert!(Rc::ptr_eq(&before, &after), "typing rebuilt controls (H1)");
    let commits = rt.stats.commits - commits_before;
    eprintln!("B3 view commits over 200 keys: {commits}");
    assert!(commits >= 200, "every typed key must commit (got {commits})");
}

/// B4: step Right 200 times through real key events, one frame each. The
/// 48-image memory cache cannot hold all 661 takes, so each step's target
/// is cached just before its keypress (fixture setup, untimed); the timed
/// region is the key event plus its commit. Each step asserts the
/// selection moved, the selected art is resident and the stage reads
/// Ready. The ready workload excludes the fixture's deliberately missing
/// takes: the stage reads Missing for them even when their art is cached,
/// and missing-state behavior has its own tests (`stage_states_matrix`).
#[test]
#[cfg_attr(debug_assertions, ignore = "release timing only (brief 10.3)")]
fn library_661_stepping_cached() {
    use crate::viewer::{Host, StageState, stage_state};
    use rune::{Key, KeyEvent, Mods};
    let mut s = library_661();
    s.follow_latest = false;
    cache_1x1(&mut s, &["take-000".into()]);
    let img = s
        .image_cache
        .clone()
        .unwrap()
        .rgba(1, 1, vec![0; 4]);
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.on_key = Some(crate::on_key);
    rt.frame(0.);
    for _ in 0..6 {
        rt.frame(0.05);
    }
    let order: Vec<String> = rt
        .state
        .shown_indices()
        .iter()
        .map(|&i| rt.state.results[i].id.clone())
        .collect();
    assert!(order.len() > 200, "B4 visible order: {}", order.len());
    assert_eq!(
        rt.state.selected_result_id.as_deref(),
        Some(order[0].as_str()),
        "B4 starts at the first visible take"
    );
    // The 200 timed steps land only on ready takes. Missing takes stay in
    // the visible order and are stepped onto untimed below, never counted
    // as ready steps.
    let ready_order: Vec<String> = order
        .iter()
        .filter(|id| !rt.state.missing_files.contains(id.as_str()))
        .cloned()
        .collect();
    assert!(
        ready_order.len() > 200,
        "B4 ready order: {}",
        ready_order.len()
    );
    let commits_before = rt.stats.commits;
    let mut samples = Vec::new();
    for step in 0..200 {
        let target = ready_order[step + 1].clone();
        let timg = img.clone();
        rt.update(|s, _| s.cache_image(target.clone(), timg));
        // Untimed fixture stepping: move onto any missing takes between
        // the current selection and the target, so the timed press below
        // lands the ready target.
        loop {
            let at = order
                .iter()
                .position(|id| rt.state.selected_result_id.as_deref() == Some(id.as_str()))
                .expect("B4 selection in visible order");
            if order[at + 1] == target {
                break;
            }
            rt.key(KeyEvent {
                key: Key::Right,
                mods: Mods::default(),
            });
            rt.frame(0.016);
            assert!(
                rt.state
                    .selected_result_id
                    .as_deref()
                    .is_some_and(|id| rt.state.missing_files.contains(id)),
                "B4 step {step} skipped only missing takes"
            );
        }
        let start = Instant::now();
        rt.key(KeyEvent {
            key: Key::Right,
            mods: Mods::default(),
        });
        rt.frame(0.016);
        samples.push(start.elapsed());
        assert_eq!(
            rt.state.selected_result_id.as_deref(),
            Some(target.as_str()),
            "B4 step {step} selected the expected take"
        );
        assert!(
            rt.state.result_images.contains_key(&target),
            "B4 step {step} selected art is cached"
        );
        assert_eq!(
            stage_state(&rt.state, Host::Single),
            StageState::Ready,
            "B4 step {step} stage Ready"
        );
    }
    report("B4 library_661_stepping_cached", &mut samples);
    let (_, p95) = pct(&mut samples.clone());
    assert!(p95.as_millis() <= 4, "B4 p95 {p95:?} over 4 ms");
    let commits = rt.stats.commits - commits_before;
    eprintln!("B4 view commits over 200 steps: {commits}");
    assert!(commits >= 200, "every step key must commit (got {commits})");
}

/// B5 body: cold stepping with a real asynchronous fetch of `delay_ms`.
/// Each step presses Right and frames forward in 1/60 virtual steps (real
/// time paces along, so the fetch task can land), recording the actual
/// stage state per frame: key to `stage-ready`, and whether Loading ever
/// showed. Neighbours prefetched by the previous select should mostly land
/// before the next step. Returns the key-to-ready samples and how many of
/// the 50 steps never showed Loading.
fn cold_steps(delay_ms: u64) -> (Vec<std::time::Duration>, usize) {
    use crate::viewer::{Host, StageState, stage_state};
    use rune::{Key, KeyEvent, Mods};
    use std::time::Duration as StdDuration;
    let mut s = library_661();
    s.single_view = true;
    s.follow_latest = false;
    let cache = Arc::new(rune::ImageCache::new(Arc::new(|| {})));
    s.image_cache = Some(cache);
    let pngs = fixture_pngs();
    let small = pngs[0].1.clone();
    s.fetch_override = Some(Rc::new(move |_asset| Ok(small.clone())));
    s.fetch_delay = StdDuration::from_millis(delay_ms);
    s.connection = ConnectionState::Connected;
    let (tx, rx) = std::sync::mpsc::channel();
    s.tx = Some(tx);
    s.rx = Some(rx);
    s.waker = Some(Arc::new(|| {}));
    s.tokio_rt = Some(Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("test runtime"),
    ));
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.on_key = Some(crate::on_key);
    rt.poll = Some(crate::poll);
    rt.frame(0.);

    // Settle on take-000 first (its fetch and its neighbours' prefetches start).
    rt.update(|s, _| s.select_result("take-000"));
    // With a real delay the fetch must still be in flight here, proving the
    // 150 ms case is asynchronous. At 0 ms it may already have landed.
    assert!(
        delay_ms == 0 || rt.state.fetching_assets.contains("take-000"),
        "the delayed fetch is genuinely in flight, not synchronous"
    );
    let mut settled = false;
    for _ in 0..600 {
        rt.frame(1.0 / 60.0);
        std::thread::sleep(StdDuration::from_millis(2));
        if stage_state(&rt.state, Host::Single) == StageState::Ready {
            settled = true;
            break;
        }
    }
    assert!(settled, "take-000 never reached ready");

    let mut samples: Vec<std::time::Duration> = Vec::new();
    let mut never_loading = 0usize;
    for i in 1..=50usize {
        let id = format!("take-{i:03}");
        rt.key(KeyEvent {
            key: Key::Right,
            mods: Mods::default(),
        });
        let mut saw_loading = false;
        let mut ready_ms: Option<f64> = None;
        for k in 1..=30u32 {
            rt.frame(1.0 / 60.0);
            if k == 1 {
                assert_eq!(
                    rt.state.selected_result_id.as_deref(),
                    Some(id.as_str()),
                    "step {i} selected the expected take"
                );
            }
            // Pace real time with virtual time so the 150 ms task can land
            // inside its 220 ms window.
            std::thread::sleep(StdDuration::from_millis(17));
            match stage_state(&rt.state, Host::Single) {
                StageState::Loading => saw_loading = true,
                StageState::Ready => {
                    ready_ms = Some(f64::from(k) * 1000.0 / 60.0);
                    break;
                }
                other => panic!("step {i} showed unexpected stage {other:?}"),
            }
        }
        let ready_ms = ready_ms.unwrap_or_else(|| panic!("step {i} never reached ready"));
        if !saw_loading {
            never_loading += 1;
        }
        samples.push(StdDuration::from_millis(ready_ms.round() as u64));
        // Steps land 200 ms apart: frame out the rest of this step's window.
        let used = (ready_ms / 1000.0 * 60.0).round() as u32;
        let rest = 12u32.saturating_sub(used);
        for _ in 0..rest {
            rt.frame(1.0 / 60.0);
            std::thread::sleep(StdDuration::from_millis(17));
        }
    }
    (samples, never_loading)
}

fn assert_cold_gates(name: &str, samples: &mut [std::time::Duration], never_loading: usize) {
    report(name, samples);
    eprintln!("{name} steps that never showed Loading: {never_loading}/50");
    let (_, p95) = pct(&mut samples.to_vec());
    assert!(p95.as_millis() <= 220, "{name} key-to-ready p95 {p95:?} over 220 ms");
    assert!(
        never_loading * 100 / 50 >= 80,
        "{name} only {never_loading}/50 steps avoided Loading (brief wants 80%)"
    );
}

/// B5: cold stepping with a real asynchronous 150 ms fetch.
#[test]
#[cfg_attr(debug_assertions, ignore = "release timing only (brief 10.3)")]
fn library_661_stepping_cold() {
    let (mut samples, never_loading) = cold_steps(150);
    assert_cold_gates("B5 library_661_stepping_cold", &mut samples, never_loading);
}

/// B5 at a 0 ms fetch delay (brief 10.3): prefetch alone should keep every
/// step off the Loading frame.
#[test]
#[cfg_attr(debug_assertions, ignore = "release timing only (brief 10.3)")]
fn library_661_stepping_cold_zero_delay() {
    let (mut samples, never_loading) = cold_steps(0);
    assert_cold_gates(
        "B5 library_661_stepping_cold_zero_delay",
        &mut samples,
        never_loading,
    );
}

/// B6: still decode cost per size. Report only (sets prefetch depth).
#[test]
#[cfg_attr(debug_assertions, ignore = "release timing only (brief 10.3)")]
fn still_decode_sizes() {
    let cache = rune::ImageCache::new(Arc::new(|| {}));
    for (side, png) in fixture_pngs() {
        let mut samples = Vec::new();
        for _ in 0..20 {
            let start = Instant::now();
            let _ = crate::media::load_still(&cache, png.clone());
            samples.push(start.elapsed());
        }
        samples.sort_unstable();
        eprintln!("B6 still_decode {side}x{side}: median {:?}", samples[10]);
    }
}

/// B7: insert 661 distinct 512x512 images through cache_image.
#[test]
#[cfg_attr(debug_assertions, ignore = "release timing only (brief 10.3)")]
fn library_661_cache_churn() {
    let mut s = library_661();
    let cache = Arc::new(rune::ImageCache::new(Arc::new(|| {})));
    s.image_cache = Some(cache.clone());
    let img = cache.rgba(512, 512, vec![7u8; 512 * 512 * 4]);
    let start = Instant::now();
    for i in 0..661 {
        s.cache_image(format!("take-{i:03}"), img.clone());
    }
    let total = start.elapsed();
    eprintln!(
        "B7 library_661_cache_churn: total {total:?} resident {} images",
        s.result_images.len()
    );
    assert!(s.result_images.len() <= 48, "cache kept {}", s.result_images.len());
    let resident: u64 = s
        .result_images
        .values()
        .map(|img| img.size().map_or(0, |[w, h]| u64::from(w) * u64::from(h) * 16 / 3))
        .sum();
    eprintln!("B7 resident bytes: {resident}");
    assert!(resident <= 192 * 1024 * 1024, "resident {resident} over 192 MB");
    assert!(
        s.result_images.contains_key("take-000"),
        "pinned selected take was evicted"
    );
    assert!(
        s.result_images.contains_key("take-001"),
        "pinned neighbour of the selected take was evicted"
    );
    assert!(total.as_millis() < 200, "B7 total {total:?} over 200 ms");
}

/// B8: the stage_state matrix (brief 10.3). Offline never reads as loading.
#[test]
fn stage_states_matrix() {
    use crate::viewer::{Host, StageState, stage_state};
    let mut s = library_661();
    s.selected_result_id = Some("take-200".into());
    s.follow_latest = false;
    // Disconnected, nothing cached: Offline, never Loading.
    assert_eq!(stage_state(&s, Host::Single), StageState::Offline);
    assert_eq!(stage_state(&s, Host::Viewer), StageState::Offline);
    assert_ne!(stage_state(&s, Host::Single), StageState::Loading);
    // Connected and fetching: Loading.
    s.connection = ConnectionState::Connected;
    assert_eq!(stage_state(&s, Host::Single), StageState::Loading);
    // Five failed tries: Failed.
    s.asset_retry.insert("take-200".into(), (5, s.clock + 30.0));
    assert_eq!(stage_state(&s, Host::Single), StageState::Failed);
    s.asset_retry.clear();
    // Cached: Ready.
    cache_1x1(&mut s, &["take-200".into()]);
    assert_eq!(stage_state(&s, Host::Single), StageState::Ready);
    s.result_images.clear();
    // Offline with the disk lookup in flight: still Offline, never Loading.
    s.fetching_assets.insert("take-200".into());
    s.connection = ConnectionState::Disconnected;
    assert_eq!(
        stage_state(&s, Host::Single),
        StageState::Offline,
        "an offline disk lookup must not flash Loading"
    );
    s.fetching_assets.clear();
    s.connection = ConnectionState::Connected;
    // An animated take with no clip file and no poster is never Ready:
    // connected it is Loading, fetching it is Loading, offline it is Offline.
    s.selected_result_id = Some("take-000".into());
    assert!(s.take("take-000").unwrap().animated, "fixture take-000 is a clip");
    assert_eq!(stage_state(&s, Host::Single), StageState::Loading);
    s.fetching_assets.insert("take-000".into());
    assert_eq!(stage_state(&s, Host::Single), StageState::Loading);
    s.fetching_assets.clear();
    s.clip_paths
        .insert("take-000".into(), std::path::PathBuf::from("take-000.mp4"));
    assert_eq!(stage_state(&s, Host::Single), StageState::Ready);
    s.clip_paths.clear();
    s.connection = comfy_core::types::ConnectionState::Disconnected;
    assert_eq!(stage_state(&s, Host::Single), StageState::Offline);
    s.connection = ConnectionState::Connected;
    // Missing file beats the rest.
    s.selected_result_id = Some("take-100".into());
    assert_eq!(stage_state(&s, Host::Single), StageState::Missing);
    // A followed run with no step frame is Generating, previews on or off, and the
    // last finished take stays the picture with nothing over it.
    s.selected_result_id = Some("take-200".into());
    s.follow_latest = true;
    s.clock = 10.0;
    s.live_preview = false;
    s.live_preview_image = None;
    s.run_phase = crate::state::ActiveRunPhase::Running {
        prompt_id: "job-x".into(),
        step: 9,
        max_steps: 24,
        node_id: None,
        started_at: 9.0,
    };
    assert_eq!(stage_state(&s, Host::Single), StageState::Generating);
    s.live_preview = true;
    s.run_phase = crate::state::ActiveRunPhase::Running {
        prompt_id: "job-x".into(),
        step: 1,
        max_steps: 24,
        node_id: None,
        started_at: 6.0,
    };
    assert_eq!(stage_state(&s, Host::Single), StageState::Generating);
    assert_eq!(stage_state(&s, Host::Viewer), StageState::Generating);
    // A failed run while following: RunFailed.
    s.run_phase = crate::state::ActiveRunPhase::Failed {
        message: "KSampler: out of memory".into(),
    };
    assert_eq!(stage_state(&s, Host::Single), StageState::RunFailed);
    // No takes at all: Empty.
    s.run_phase = crate::state::ActiveRunPhase::Idle;
    s.results.clear();
    s.invalidate_takes();
    assert_eq!(stage_state(&s, Host::Single), StageState::Empty);
}

/// B8 at the UI level: the offline well carries its key in both hosts.
#[test]
fn stage_offline_key_in_single_and_viewer() {
    let mut s = library_661();
    s.selected_result_id = Some("take-200".into());
    s.follow_latest = false;
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.frame(0.016);
    assert!(rt.find("stage-offline").is_some(), "single host offline well");
    rt.update(|s, _| s.viewer_fullscreen = true);
    rt.frame(0.032);
    assert!(rt.find("stage-offline").is_some(), "viewer host offline well");
    assert!(rt.find("stage-loading").is_none());
}

/// A followed run with no step frame keeps the last finished take on the stage at full
/// strength, with no plate, step text or previews button over it.
#[test]
fn generating_without_previews_keeps_the_picture_clear() {
    use crate::viewer::{Host, StageState, stage_state};
    let mut s = library_661();
    s.connection = ConnectionState::Connected;
    s.single_view = true;
    s.follow_latest = true;
    s.selected_result_id = Some("take-200".into());
    cache_1x1(&mut s, &["take-200".into()]);
    s.live_preview = false;
    s.live_preview_image = None;
    s.run_phase = crate::state::ActiveRunPhase::Running {
        prompt_id: "job-x".into(),
        step: 9,
        max_steps: 24,
        node_id: None,
        started_at: 1.0,
    };
    assert_eq!(stage_state(&s, Host::Single), StageState::Generating);
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.frame(0.016);
    assert!(rt.find("stage-generating").is_some(), "generating stage");
    assert!(rt.find("single-pic-take-200").is_some(), "the last take stays up");
    assert!(rt.find("stage-previews-turn-on").is_none(), "no previews button");
}

/// Offline selection, on a real tokio runtime: the disk lookup runs async,
/// a miss stays Offline throughout (no Loading flash, no failure retry, no
/// network), and a hit becomes Ready. The synchronous fallback (no runtime)
/// reads the disk only and evicts a copy that no longer decodes.
#[test]
fn offline_disk_lookup_miss_and_hit_stay_offline_until_ready() {
    use crate::viewer::{Host, StageState, stage_state};
    use std::time::Duration as StdDuration;

    fn probe_app(id: &str, tag: &str) -> StudioApp {
        let mut s = library_661();
        let i = s.result_index(id).expect("fixture take");
        let mut r = (*s.results[i]).clone();
        r.asset.filename = format!("offline-probe-{tag}-{}.png", std::process::id());
        s.results[i] = Arc::new(r);
        s.follow_latest = false;
        s.invalidate_takes();
        s
    }

    // --- Tokio path: miss, then hit, in one runtime. ---
    let mut s = probe_app("take-200", "miss");
    let cache = Arc::new(rune::ImageCache::new(Arc::new(|| {})));
    s.image_cache = Some(cache);
    let (tx, rx) = std::sync::mpsc::channel();
    s.tx = Some(tx);
    s.rx = Some(rx);
    s.waker = Some(Arc::new(|| {}));
    s.tokio_rt = Some(Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("test runtime"),
    ));
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.frame(0.);

    rt.update(|s, _| s.select_result("take-200"));
    assert!(
        rt.state.fetching_assets.contains("take-200"),
        "the offline disk lookup is genuinely in flight"
    );
    assert_eq!(
        stage_state(&rt.state, Host::Single),
        StageState::Offline,
        "offline during the lookup, not Loading"
    );
    for _ in 0..300 {
        rt.frame(1.0 / 60.0);
        std::thread::sleep(StdDuration::from_millis(2));
        assert_eq!(
            stage_state(&rt.state, Host::Single),
            StageState::Offline,
            "offline miss stays Offline after the lookup"
        );
        if !rt.state.fetching_assets.contains("take-200") {
            break;
        }
    }
    assert!(
        !rt.state.fetching_assets.contains("take-200"),
        "the lookup landed"
    );
    assert!(!rt.state.result_images.contains_key("take-200"));
    assert!(
        !rt.state.asset_retry.contains_key("take-200"),
        "an offline miss is not a failed fetch"
    );

    // Hit: seed the disk cache for take-201, then select it on the same runtime.
    let i = rt.state.result_index("take-201").unwrap();
    let mut r = (*rt.state.results[i]).clone();
    r.asset.filename = format!("offline-probe-hit-{}.png", std::process::id());
    let asset = r.asset.clone();
    rt.state.results[i] = Arc::new(r);
    rt.state.invalidate_takes();
    let key = crate::media::still_key(&rt.state.profile.url, &asset);
    crate::media::store_still_disk(&key, &fixture_pngs()[0].1).expect("seed the disk cache");
    rt.update(|s, _| s.select_result("take-201"));
    let mut ready = false;
    for _ in 0..300 {
        rt.frame(1.0 / 60.0);
        std::thread::sleep(StdDuration::from_millis(2));
        match stage_state(&rt.state, Host::Single) {
            StageState::Ready => {
                ready = true;
                break;
            }
            StageState::Offline => {}
            other => panic!("offline hit showed {other:?}, want Offline until Ready"),
        }
    }
    let cached = rt.state.result_images.contains_key("take-201");
    crate::media::evict_still_disk(&key);
    assert!(ready, "a disk hit becomes Ready offline");
    assert!(cached, "the hit decoded into the memory cache");

    // --- Fallback path: no runtime, corrupt copy evicted, still no network. ---
    let mut s = probe_app("take-202", "corrupt");
    s.image_cache = Some(Arc::new(rune::ImageCache::new(Arc::new(|| {}))));
    let asset = s.take("take-202").unwrap().asset.clone();
    let key = crate::media::still_key(&s.profile.url, &asset);
    crate::media::store_still_disk(&key, b"not a picture").expect("seed a corrupt copy");
    s.select_result("take-202");
    let evicted = crate::media::still_path(&key).is_none_or(|p| !p.exists());
    if !evicted {
        crate::media::evict_still_disk(&key);
    }
    assert!(evicted, "a corrupt cached copy is evicted offline");
    assert_eq!(stage_state(&s, Host::Single), StageState::Offline);
    assert!(!s.asset_retry.contains_key("take-202"));
    assert!(!s.fetching_assets.contains("take-202"));
}

/// The panel memo must not eat the All-controls Select menu: the field rides
/// in the memoised body, the menu is rebuilt outside it every frame. Idle
/// frames and live preview frames keep the menu up with zero body rebuilds,
/// real Prompt editing interleaved with preview frames keeps its text, and
/// clicking an option still works after memo hits.
#[test]
fn panel_select_menu_survives_idle_and_preview_frames() {
    use rune::{Key, KeyEvent, Mods};
    let mut s = library_661();
    s.panel_single = true;
    s.panel_controls_open = true;
    s.section_sampling_open = true;
    cache_1x1(&mut s, &["take-000".into()]);
    let sampler_id = {
        let wf = s.active_workflow().unwrap().clone();
        s.controls(&wf)
            .iter()
            .find(|c| c.key == "sampler_name")
            .map(|c| c.id.clone())
            .expect("starter has a sampler select")
    };
    let content_key = format!("tune-sel-{sampler_id}-content");
    s.open_select = Some(format!("tune-sel-{sampler_id}"));
    let cache = s.image_cache.clone().unwrap();
    // A tall viewport so the All-controls field and its menu are on screen
    // for the pointer click below (at 900 tall they sit under the fold).
    let mut rt = Runtime::new(s, crate::view, (1440., 2200.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.on_key = Some(crate::on_key);
    rt.frame(0.);
    // Warm up past first layout and the matched flight.
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        rt.find(&content_key).is_some(),
        "the sampler menu is up after warmup"
    );

    // Idle frames: memo hits, body not rebuilt, menu rebuilt outside it.
    // The clock tick marks each frame dirty so the view really rebuilds;
    // the clock itself is not in the panel version.
    let builds = crate::panel::panel_build_count();
    let overlays = crate::panel::panel_overlay_build_count();
    let commits = rt.stats.commits;
    for _ in 0..30 {
        rt.update(|s, _| s.clock += 1.0 / 60.0);
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(
        rt.stats.commits - commits,
        30,
        "each idle update commits once, so the menu really re-rendered"
    );
    assert!(
        rt.find(&content_key).is_some(),
        "the sampler menu survives idle memo hits"
    );
    assert_eq!(
        crate::panel::panel_build_count() - builds,
        0,
        "idle frames rebuilt the panel body"
    );
    assert_eq!(
        crate::panel::panel_overlay_build_count() - overlays,
        30,
        "the menu overlay rebuilds per frame while open"
    );

    // Live preview frames: a fresh distinct 1024x1024 frame each time via
    // the dirty update path, so each one really commits.
    let builds = crate::panel::panel_build_count();
    let commits = rt.stats.commits;
    for i in 0..30 {
        rt.update(|s, _| {
            s.live_preview_image =
                Some(cache.rgba(1024, 1024, vec![(i % 251) as u8; 1024 * 1024 * 4]));
        });
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(
        rt.stats.commits - commits,
        30,
        "each preview frame commits once, so the menu really re-rendered"
    );
    assert!(
        rt.find(&content_key).is_some(),
        "the sampler menu survives live preview frames"
    );
    assert_eq!(
        crate::panel::panel_build_count() - builds,
        0,
        "preview frames rebuilt the panel body (B2)"
    );

    // Clicking a menu option still chooses and closes after the memo hits.
    let (ox, oy) = rt.find("option1").expect("a second sampler option");
    rt.pointer_move(ox, oy);
    rt.pointer_down(ox, oy);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(ox, oy);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.open_select, None, "choosing closes the menu");

    // Editing while preview frames land: pointer-focus the panel Prompt,
    // then interleave fresh dirty preview frames with real key events.
    // Each preview frame must commit exactly once with a fresh 1024 image,
    // each key must land in the editor text, and the typed text must
    // survive every commit, including the next preview frame after the
    // last key. Runs after the menu click below closes the Select, so
    // the pointer press reaches the Prompt field.
    let (px, py) = rt.find("positive-prompt-field").expect("panel prompt");
    rt.pointer_move(px, py);
    rt.pointer_down(px, py);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(px, py);
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state.prompt_edit.focused,
        "prompt takes focus during preview frames"
    );
    let start_text = rt.state.prompt_edit.text.clone();
    // The pointer press placed the caret mid-text (B3 only counts length
    // for this reason); keys insert there, so expectations insert too.
    let caret = rt.state.prompt_edit.focus;
    assert_eq!(
        rt.state.prompt_edit.anchor, caret,
        "pointer press places the caret without a selection"
    );
    let typed = "nextpreview";
    let mut prev_id = rt.state.live_preview_image.as_ref().map(|img| img.id());
    for (i, ch) in typed.chars().enumerate() {
        let commits = rt.stats.commits;
        rt.update(|s, _| {
            s.live_preview_image = Some(
                cache.rgba(1024, 1024, vec![(100 + i) as u8; 1024 * 1024 * 4]),
            );
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.stats.commits - commits,
            1,
            "preview frame {i} commits exactly once"
        );
        let img = rt
            .state
            .live_preview_image
            .as_ref()
            .expect("preview frame present");
        assert_eq!(img.wait(), Ok([1024, 1024]), "preview frame {i} is 1024 square");
        if let Some(prev) = prev_id {
            assert_ne!(img.id(), prev, "preview frame {i} is a fresh image");
        }
        prev_id = Some(img.id());
        rt.key(KeyEvent {
            key: Key::Text(ch.to_string()),
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.prompt_edit.text,
            format!(
                "{}{}{}",
                &start_text[..caret],
                &typed[..=i],
                &start_text[caret..]
            ),
            "key {i} lands at the caret during preview frames"
        );
        assert_eq!(
            rt.state.prompt_edit.focus,
            caret + i + 1,
            "caret advances after key {i}"
        );
        assert!(rt.state.prompt_edit.focused, "prompt keeps focus after key {i}");
    }
    // The next preview frame after editing: fresh image, one commit, and
    // the editor text still intact.
    let commits = rt.stats.commits;
    rt.update(|s, _| {
        s.live_preview_image = Some(cache.rgba(1024, 1024, vec![200u8; 1024 * 1024 * 4]));
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.stats.commits - commits,
        1,
        "the next preview frame after editing commits exactly once"
    );
    let img = rt
        .state
        .live_preview_image
        .as_ref()
        .expect("next preview frame present");
    assert_eq!(img.wait(), Ok([1024, 1024]), "next preview frame is 1024 square");
    if let Some(prev) = prev_id {
        assert_ne!(img.id(), prev, "next preview frame is a fresh image");
    }
    assert_eq!(
        rt.state.prompt_edit.text,
        format!("{}{}{}", &start_text[..caret], typed, &start_text[caret..]),
        "editor text survives the next preview frame"
    );

    // Reopen, then flip the theme: the body must rebuild in the new theme
    // and the menu must still be there.
    rt.update(|s, _| {
        s.open_select = Some(format!("tune-sel-{sampler_id}"));
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find(&content_key).is_some(), "menu reopened");
    let builds = crate::panel::panel_build_count();
    rt.update(|s, _| s.appearance = crate::theme::AppearanceMode::Light);
    rt.frame(1.0 / 60.0);
    assert!(
        crate::panel::panel_build_count() > builds,
        "a theme flip rebuilds the memoised body"
    );
    assert!(
        rt.find(&content_key).is_some(),
        "the menu survives the theme flip"
    );

    // Details tab: menu gone (its field is not drawn), panel still keyed.
    rt.update(|s, _| s.panel_details = true);
    rt.frame(1.0 / 60.0);
    assert!(rt.find("create-panel").is_some(), "Details body mounted");
    assert!(rt.find(&content_key).is_none(), "no menu over Details");
    rt.update(|s, _| s.panel_details = false);
    rt.frame(1.0 / 60.0);
    assert!(rt.find(&content_key).is_some(), "menu back on Make");

    // Filter: a matching query keeps the row (and menu); a non-matching one
    // hides the field, so no menu is anchored to nothing.
    rt.update(|s, _| s.controls_filter.replace_text("sampler"));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find(&content_key).is_some(),
        "the menu survives a filter that keeps its row"
    );
    rt.update(|s, _| s.controls_filter.replace_text("no-such-input-xyz"));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find(&content_key).is_none(),
        "no menu for a filtered-out field"
    );
    rt.update(|s, _| s.controls_filter.replace_text(""));
    rt.frame(1.0 / 60.0);
    assert!(rt.find(&content_key).is_some(), "menu back with the row");
}

/// The panel memo must cover everything the footer and the Details body
/// read. Each case below flips one background input through a real commit
/// (`rt.update` plus a frame) and checks the panel body rebuilt and the
/// rendered footer or Details content followed. A clock-only update must
/// not rebuild: the counters stay honest in both directions.
#[test]
fn panel_memo_covers_footer_and_details_inputs() {
    use comfy_core::types::ActionKind;
    let mut s = library_661();
    s.panel_single = true;
    cache_1x1(&mut s, &["take-000".into()]);
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.frame(0.);
    // Connected, model present: the footer Generate button is live.
    rt.update(|s, _| {
        s.connection = ConnectionState::Connected;
        s.helper_installed = false;
        // Make take-000 deletable once the helper reports installed.
        let i = s.result_index("take-000").unwrap();
        let mut r = (*s.results[i]).clone();
        r.by_studio = true;
        r.asset.kind = "output".into();
        s.results[i] = Arc::new(r);
        s.invalidate_takes();
    });
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }

    fn footer(rt: &Runtime<StudioApp>) -> (Option<String>, Vec<String>) {
        let els = rt.elements();
        let at = els
            .iter()
            .position(|e| e.key.as_deref() == Some("generate-button"))
            .expect("footer button mounted");
        let texts = els
            .iter()
            .enumerate()
            .filter(|(i, e)| *i != at && e.parent == Some(at))
            .filter_map(|(_, e)| e.text.clone())
            .collect();
        (els[at].help.clone(), texts)
    }
    fn flip(rt: &mut Runtime<StudioApp>, what: impl FnOnce(&mut StudioApp)) {
        let builds = crate::panel::panel_build_count();
        rt.update(|s, _| what(s));
        rt.frame(1.0 / 60.0);
        assert!(
            crate::panel::panel_build_count() > builds,
            "a background input changed without rebuilding the panel body"
        );
    }

    let (help, texts) = footer(&rt);
    assert!(texts.iter().any(|t| t == "Generate"), "live Generate: {texts:?}");
    assert!(help.is_some(), "Generate help present");

    // A clock-only change is not a panel input: no rebuild.
    let builds = crate::panel::panel_build_count();
    rt.update(|s, _| s.clock += 1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        crate::panel::panel_build_count() - builds,
        0,
        "a clock tick rebuilt the panel body"
    );

    // Offline: the footer action becomes the connect verb.
    flip(&mut rt, |s| s.connection = ConnectionState::Disconnected);
    let (_, texts) = footer(&rt);
    assert!(texts.iter().any(|t| t == "Connect"), "offline Connect: {texts:?}");

    // Service control set up and the port closed: the verb becomes Start.
    flip(&mut rt, |s| {
        s.profile_ssh_edit.replace_text("gpu-host");
        s.profile_service_edit.replace_text("comfyui.service");
        s.port_open = Some(false);
    });
    let (_, texts) = footer(&rt);
    assert!(
        texts.iter().any(|t| t == "Start ComfyUI"),
        "service Start verb: {texts:?}"
    );

    // A start in flight (the retry window) drops the verb back to Connect.
    flip(&mut rt, |s| s.retry_until = Some(s.clock + 60.0));
    let (_, texts) = footer(&rt);
    assert!(texts.iter().any(|t| t == "Connect"), "starting Connect: {texts:?}");

    // Demo mode makes the server unnecessary again: Generate returns.
    flip(&mut rt, |s| {
        s.retry_until = None;
        s.demo_mode = true;
        s.last_demo_mode = true;
    });
    let (_, texts) = footer(&rt);
    assert!(texts.iter().any(|t| t == "Generate"), "demo Generate: {texts:?}");

    // Source blocker: a Vary source missing on the server disables Generate
    // with that reason as its help. Clearing the missing flag re-enables it.
    flip(&mut rt, |s| {
        s.demo_mode = false;
        s.last_demo_mode = false;
        s.connection = ConnectionState::Connected;
        s.switch_workflow_keeping_prompt("starter-vary");
        s.action = ActionKind::Vary;
        s.source = Some("take-100".into());
    });
    let (help, _) = footer(&rt);
    assert_eq!(
        help.as_deref(),
        rt.state.run_disabled(),
        "footer help carries the source blocker"
    );
    assert!(help.is_some(), "missing source disables Generate");
    flip(&mut rt, |s| {
        s.missing_files.remove("take-100");
    });
    let (help2, texts) = footer(&rt);
    assert_ne!(help, help2, "clearing the blocker reaches the footer");
    assert!(texts.iter().any(|t| t == "Vary"), "re-enabled Vary: {texts:?}");
    assert_eq!(rt.state.run_disabled(), None, "blocker cleared in state");
    assert!(
        help2.as_deref().is_some_and(|h| h.starts_with("Vary")),
        "enabled help names the action: {help2:?}"
    );

    // Details: Delete appears only when the helper is installed for a
    // studio-made output take.
    flip(&mut rt, |s| {
        s.action = ActionKind::Create;
        s.source = None;
        s.panel_details = true;
        s.selected_result_id = Some("take-000".into());
    });
    assert!(rt.find("create-panel").is_some(), "Details body mounted");
    assert!(
        rt.find("fullscreen-delete").is_none(),
        "no Delete without the helper"
    );
    flip(&mut rt, |s| s.helper_installed = true);
    assert!(
        rt.find("fullscreen-delete").is_some(),
        "Delete appears with the helper installed"
    );
    flip(&mut rt, |s| s.helper_installed = false);
    assert!(
        rt.find("fullscreen-delete").is_none(),
        "Delete leaves without the helper"
    );
}

/// Details version coverage for compare availability and missing files:
/// crossing to two tray takes rebuilds even when the current take's tray
/// membership stays fixed, a current-take missing flip rebuilds, and tray
/// growth past two or another take's missing flip stay memo hits. The
/// selected take and active workflow never move in this test.
#[test]
fn panel_details_version_covers_compare_and_missing() {
    let mut s = library_661();
    s.panel_single = true;
    s.panel_details = true;
    s.follow_latest = false;
    cache_1x1(&mut s, &["take-000".into()]);
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.frame(0.);
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
    let workflow = rt.state.active_workflow_id.clone();
    assert!(rt.find("create-panel").is_some(), "Details body mounted");
    assert!(
        rt.find("fullscreen-open-compare").is_none(),
        "no open-compare with an empty tray"
    );
    assert!(rt.find("fullscreen-compare").is_some(), "compare toggle mounted");

    fn flip(rt: &mut Runtime<StudioApp>, what: impl FnOnce(&mut StudioApp)) {
        let builds = crate::panel::panel_build_count();
        rt.update(|s, _| what(s));
        rt.frame(1.0 / 60.0);
        assert!(
            crate::panel::panel_build_count() > builds,
            "a Details input changed without rebuilding the panel body"
        );
    }
    fn stable(rt: &mut Runtime<StudioApp>, what: impl FnOnce(&mut StudioApp), why: &str) {
        let builds = crate::panel::panel_build_count();
        rt.update(|s, _| what(s));
        rt.frame(1.0 / 60.0);
        assert_eq!(crate::panel::panel_build_count() - builds, 0, "{why}");
    }
    fn in_tray(rt: &Runtime<StudioApp>, id: &str) -> bool {
        rt.state.tray().iter().any(|t| t == id)
    }

    // The current take is the only tray take: membership true, open
    // comparison not yet available.
    flip(&mut rt, |s| s.toggle_compare("take-000"));
    assert_eq!(rt.state.tray().len(), 1);
    assert!(in_tray(&rt, "take-000"), "current take is the one tray take");
    assert!(
        rt.find("fullscreen-open-compare").is_none(),
        "one tray take: no open-compare yet"
    );
    // Crossing to two: membership of the current take stays true, and
    // open-comparison availability flips on.
    flip(&mut rt, |s| s.toggle_compare("take-001"));
    assert_eq!(rt.state.tray().len(), 2);
    assert!(in_tray(&rt, "take-000"), "current take membership stays fixed");
    assert!(
        rt.find("fullscreen-open-compare").is_some(),
        "crossing to two tray takes reaches Details"
    );
    // Past two in both directions availability stays on: memo hits.
    stable(
        &mut rt,
        |s| s.toggle_compare("take-002"),
        "a third tray take rebuilt the panel body",
    );
    assert!(rt.find("fullscreen-open-compare").is_some(), "open-compare stays at three");
    stable(
        &mut rt,
        |s| s.toggle_compare("take-002"),
        "dropping back to two tray takes rebuilt the panel body",
    );
    assert!(rt.find("fullscreen-open-compare").is_some(), "open-compare stays at two");
    // Back below two: availability flips off and the button leaves.
    flip(&mut rt, |s| s.toggle_compare("take-001"));
    assert_eq!(rt.state.tray().len(), 1);
    assert!(in_tray(&rt, "take-000"), "current take membership still fixed");
    assert!(
        rt.find("fullscreen-open-compare").is_none(),
        "dropping below two tray takes removes open-compare"
    );

    // Missing-file state for the current take rides in the version;
    // another take's missing flips do not rebuild Details.
    flip(&mut rt, |s| {
        s.missing_files.insert("take-000".into());
    });
    flip(&mut rt, |s| {
        s.missing_files.remove("take-000");
    });
    stable(
        &mut rt,
        |s| {
            s.missing_files.insert("take-003".into());
        },
        "another take going missing rebuilt the Details body",
    );
    stable(
        &mut rt,
        |s| {
            s.missing_files.remove("take-003");
        },
        "another take clearing missing rebuilt the Details body",
    );

    assert_eq!(
        rt.state.selected_result_id.as_deref(),
        Some("take-000"),
        "selection never moved"
    );
    assert_eq!(rt.state.active_workflow_id, workflow, "model state never moved");
}

/// Selection must reach the exported accessibility tree: Make/Details,
/// Aspect, Quality, Images and the current workflow/model picker options
/// expose a checked state (role button discards it), with full labels,
/// and pointer picks keep working through the new roles.
#[test]
fn panel_selection_exports_checked_state() {
    use comfy_core::models::Quality;
    type A11yNode = (String, String, String, Vec<String>);
    fn walk(v: &serde_json::Value, out: &mut Vec<A11yNode>) {
        match v {
            serde_json::Value::Object(map) => {
                let key: String = map.get("key").and_then(|x| x.as_str()).unwrap_or("").into();
                let name: String = map.get("name").and_then(|x| x.as_str()).unwrap_or("").into();
                let role: String = map.get("role").and_then(|x| x.as_str()).unwrap_or("").into();
                let states: Vec<String> = map
                    .get("states")
                    .and_then(|x| x.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                if !key.is_empty() || !states.is_empty() {
                    // Clone the strings out before recursing into children.
                    let entry = (
                        key.clone(),
                        name.clone(),
                        role.clone(),
                        states.clone(),
                    );
                    let _ = (&key, &name, &role, &states);
                    out.push(entry);
                }
                for child in map.values() {
                    walk(child, out);
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    walk(item, out);
                }
            }
            _ => {}
        }
    }
    fn exported_nodes(rt: &Runtime<StudioApp>) -> Vec<A11yNode> {
        let mut out = Vec::new();
        walk(&rt.accessibility_json(), &mut out);
        out
    }
    fn by_key<'a>(nodes: &'a [A11yNode], key: &str) -> &'a A11yNode {
        nodes
            .iter()
            .find(|(k, _, _, _)| k == key)
            .unwrap_or_else(|| panic!("a11y node {key} missing from {:?}", nodes.iter().map(|n| &n.0).collect::<Vec<_>>()))
    }
    fn by_name<'a>(nodes: &'a [A11yNode], name: &str) -> Vec<&'a A11yNode> {
        nodes.iter().filter(|(_, n, _, _)| n == name).collect()
    }
    fn states_of(node: &A11yNode) -> &[String] {
        &node.3
    }
    fn click(rt: &mut Runtime<StudioApp>, x: f32, y: f32) {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(0.016);
        rt.pointer_up(x, y);
        rt.frame(0.016);
    }
    fn center_of(rt: &Runtime<StudioApp>, pred: impl Fn(&rune::ElementInfo) -> bool) -> (f32, f32) {
        let els = rt.elements();
        let e = els.iter().find(|e| pred(e)).expect("element to click");
        (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
    }

    let mut s = library_661();
    s.panel_single = true;
    cache_1x1(&mut s, &["take-000".into()]);
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.frame(0.);
    for _ in 0..6 {
        rt.frame(0.05);
    }

    // Make/Details segmented: radio segments, Make checked, full names.
    let exported = exported_nodes(&rt);
    let make = by_key(&exported, "segment-Make");
    assert!(make.2.contains("radio"), "Make role: {}", make.2);
    assert_eq!(make.1, "Make");
    assert!(states_of(make).iter().any(|x| x == "checked"), "Make checked");
    let details = by_key(&exported, "segment-Details");
    assert!(
        states_of(details).iter().any(|x| x == "unchecked"),
        "Details unchecked"
    );

    // Aspect presets: the 1024 square is the active radio.
    let aspect = by_name(&exported, "Aspect 1:1");
    assert_eq!(aspect.len(), 1, "one Aspect 1:1 node");
    assert!(aspect[0].2.contains("radio"), "Aspect role: {}", aspect[0].2);
    assert!(
        states_of(aspect[0]).iter().any(|x| x == "checked"),
        "Aspect 1:1 checked"
    );

    // Quality: exactly one of Fast/Full checked; clicking the other moves it.
    let quality = |rt: &Runtime<StudioApp>| -> (bool, bool) {
        let exported = exported_nodes(rt);
        let checked = |name: &str| {
            by_name(&exported, name)
                .iter()
                .any(|n| n.2.contains("radio") && states_of(n).iter().any(|x| x == "checked"))
        };
        (checked("Fast"), checked("Full"))
    };
    let (fast_on, full_on) = quality(&rt);
    assert_ne!(fast_on, full_on, "exactly one quality checked");
    let other_label = if fast_on { "Full" } else { "Fast" };
    let (qx, qy) = center_of(&rt, |e| {
        e.label.as_deref() == Some(other_label) && e.role == "radio"
    });
    click(&mut rt, qx, qy);
    let want = if other_label == "Fast" {
        Quality::Draft
    } else {
        Quality::Final
    };
    assert_eq!(rt.state.quality, want, "quality click still picks");
    let (fast_on, full_on) = quality(&rt);
    assert_eq!((fast_on, full_on), (other_label == "Fast", other_label == "Full"));

    // Images: the checked radio name is the batch count; clicking 2 moves it.
    let images = |rt: &Runtime<StudioApp>| -> String {
        let exported = exported_nodes(rt);
        ["1", "2", "4"]
            .iter()
            .find(|name| {
                by_name(&exported, name).iter().any(|n| {
                    n.2.contains("radio") && states_of(n).iter().any(|x| x == "checked")
                })
            })
            .expect("one images radio checked")
            .to_string()
    };
    assert_eq!(images(&rt), rt.state.batch_runs.to_string());
    let (ix, iy) = center_of(&rt, |e| e.label.as_deref() == Some("2") && e.role == "radio");
    click(&mut rt, ix, iy);
    assert_eq!(rt.state.batch_runs, 2, "images click still picks");
    assert_eq!(images(&rt), "2");

    // Make/Details pointer picks still switch tabs.
    let (dx, dy) = rt.find("segment-Details").expect("Details segment");
    click(&mut rt, dx, dy);
    assert!(rt.state.panel_details, "Details click still picks");
    let (mx, my) = rt.find("segment-Make").expect("Make segment");
    click(&mut rt, mx, my);
    assert!(!rt.state.panel_details, "Make click still picks");

    // Workflow picker options: current workflow checked, full names kept.
    let active_before = rt.state.active_workflow_id.clone();
    rt.update(|s, _| {
        s.open_chip = Some("workflow".into());
        s.chip_anchor = Some("panel-workflow".into());
    });
    for _ in 0..6 {
        rt.frame(0.016);
    }
    let exported = exported_nodes(&rt);
    let cur_key = format!("preset-{active_before}");
    let cur = by_key(&exported, &cur_key);
    assert!(
        states_of(cur).iter().any(|x| x == "checked"),
        "current workflow option checked (role {})",
        cur.2
    );
    let other = exported
        .iter()
        .find(|(k, _, _, states)| {
            k.starts_with("preset-") && k != &cur_key && states.iter().any(|x| x == "unchecked")
        })
        .expect("an unchecked workflow option");
    let other_key = other.0.clone();
    assert!(!other.1.is_empty(), "workflow option keeps its full name");
    let (wx, wy) = rt.find(&other_key).expect("other workflow row");
    click(&mut rt, wx, wy);
    assert_ne!(rt.state.active_workflow_id, active_before, "workflow pick still works");
    assert_eq!(rt.state.open_chip, None, "workflow picker closes on pick");

    // Model picker options: current file checked under its full name.
    let (model_node, model_key, current_model) = {
        let wf = rt.state.active_workflow().unwrap().clone();
        let c = rt
            .state
            .controls(&wf)
            .iter()
            .find(|c| matches!(c.key.as_str(), "ckpt_name" | "unet_name" | "model_name"))
            .expect("model control")
            .clone();
        (
            c.node_id.clone(),
            c.key.clone(),
            c.value.as_str().unwrap_or("").to_string(),
        )
    };
    rt.update(|s, _| {
        s.open_chip = Some("model-only".into());
        s.chip_anchor = Some("chip-model".into());
    });
    for _ in 0..6 {
        rt.frame(0.016);
    }
    let exported = exported_nodes(&rt);
    let current = by_name(&exported, &current_model);
    assert_eq!(current.len(), 1, "one a11y node for the current model file");
    assert!(
        states_of(current[0]).iter().any(|x| x == "checked"),
        "current model option checked (role {})",
        current[0].2
    );
    let other_name = exported
        .iter()
        .find(|(_, n, _, states)| {
            n.ends_with(".safetensors")
                && n != &current_model
                && states.iter().any(|x| x == "unchecked")
        })
        .map(|n| n.1.clone())
        .expect("an unchecked model option");
    let (ox, oy) = center_of(&rt, |e| e.label.as_deref() == Some(other_name.as_str()));
    click(&mut rt, ox, oy);
    let wf = rt.state.active_workflow().unwrap().clone();
    let picked = rt
        .state
        .controls(&wf)
        .iter()
        .find(|c| c.node_id == model_node && c.key == model_key)
        .and_then(|c| c.value.as_str().map(str::to_string));
    assert_eq!(picked.as_deref(), Some(other_name.as_str()), "model pick still works");
    assert_eq!(rt.state.open_chip, None, "model picker closes on pick");
}

/// Brief 3.4: the single-view chevrons fade out after 2 s without pointer
/// movement over the stage, return on movement or keyboard focus, and hide
/// and show at once under reduced motion. Disabled chevrons at the ends of
/// history and inspection keep their existing behaviour.
#[test]
fn single_chevrons_fade_after_two_idle_seconds() {
    use rune::{Key, KeyEvent, Mods};
    fn opacity_of(rt: &Runtime<StudioApp>, label: &str) -> f32 {
        rt.elements()
            .iter()
            .find(|e| e.label.as_deref() == Some(label))
            .unwrap_or_else(|| panic!("chevron {label} mounted"))
            .opacity
    }
    fn advance(rt: &mut Runtime<StudioApp>, secs: f64) {
        let steps = (secs / 0.1).round() as usize;
        for _ in 0..steps {
            rt.frame(0.1);
        }
    }
    fn stage_center(rt: &Runtime<StudioApp>) -> (f32, f32) {
        let els = rt.elements();
        let e = els
            .iter()
            .find(|e| e.key.as_deref() == Some("single-stage"))
            .expect("stage mounted");
        (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
    }

    let mut s = library_661();
    s.follow_latest = false;
    s.selected_result_id = Some("take-010".into());
    let mut rt = Runtime::new(s, crate::view, (920., 640.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.on_key = Some(crate::on_key);
    rt.frame(0.);
    for _ in 0..4 {
        rt.frame(0.05);
    }
    assert_eq!(opacity_of(&rt, "Older picture"), 1.0, "shown at rest");

    // Pointer movement over the stage starts the 2 s clock.
    let (cx, cy) = stage_center(&rt);
    rt.pointer_move(cx, cy);
    rt.frame(0.016);
    advance(&mut rt, 1.5);
    assert_eq!(
        opacity_of(&rt, "Older picture"),
        1.0,
        "still shown at 1.5 s idle"
    );
    advance(&mut rt, 1.1);
    let faded = opacity_of(&rt, "Older picture");
    assert!(faded < 1.0, "fading or faded at 2.6 s idle, got {faded}");
    advance(&mut rt, 0.5);
    assert_eq!(opacity_of(&rt, "Older picture"), 0.0, "fully faded by 3.1 s");

    // Movement over the stage brings them back.
    rt.pointer_move(cx + 5.0, cy);
    rt.frame(0.016);
    let mut restored = false;
    for _ in 0..10 {
        rt.frame(0.05);
        if opacity_of(&rt, "Older picture") == 1.0 {
            restored = true;
            break;
        }
    }
    assert!(restored, "movement restores the chevrons");

    // Keyboard focus: Tab lands on a chevron (panel closed, so the prompt
    // fields do not trap the walk), holds the pair past the idle threshold,
    // and blurring to the prompt lets them fade again. Clicking back into
    // the stage capsule restores them.
    let mut s = library_661();
    s.follow_latest = false;
    s.panel_single = false;
    s.selected_result_id = Some("take-010".into());
    let mut rt = Runtime::new(s, crate::view, (920., 640.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.on_key = Some(crate::on_key);
    rt.frame(0.);
    for _ in 0..4 {
        rt.frame(0.05);
    }
    let mut focused = false;
    for _ in 0..12 {
        rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        });
        rt.frame(0.016);
        if rt.state.chev_next_focused || rt.state.chev_prev_focused {
            focused = true;
            break;
        }
    }
    assert!(focused, "Tab reaches a chevron");
    advance(&mut rt, 3.0);
    assert_eq!(
        opacity_of(&rt, "Older picture"),
        1.0,
        "focused chevrons stay past the idle threshold"
    );
    let (px, py) = rt.find("positive-prompt-field").expect("composer prompt");
    rt.pointer_move(px, py);
    rt.pointer_down(px, py);
    rt.frame(0.016);
    rt.pointer_up(px, py);
    rt.frame(0.016);
    assert!(
        !rt.state.chev_next_focused && !rt.state.chev_prev_focused,
        "focus left the chevrons"
    );
    advance(&mut rt, 2.6);
    assert_eq!(
        opacity_of(&rt, "Older picture"),
        0.0,
        "chevrons fade again after blur"
    );
    let (lx, ly) = rt.find("single-latest").expect("capsule Latest");
    rt.pointer_move(lx, ly);
    rt.pointer_down(lx, ly);
    rt.frame(0.016);
    rt.pointer_up(lx, ly);
    let mut restored = false;
    for _ in 0..10 {
        rt.frame(0.05);
        if opacity_of(&rt, "Older picture") == 1.0 {
            restored = true;
            break;
        }
    }
    assert!(restored, "returning focus to the stage restores the chevrons");

    // End of history: the next chevron at the last take stays gone.
    let last = {
        let order = &rt.state.shown_indices();
        rt.state.results[*order.last().unwrap()].id.clone()
    };
    rt.update(|s, _| {
        s.chev_prev_focused = false;
        s.chev_next_focused = false;
        s.selected_result_id = Some(last.clone());
    });
    // Let the newly disabled chevron finish fading out.
    for _ in 0..10 {
        rt.frame(0.05);
    }
    let els = rt.elements();
    let wrap = els
        .iter()
        .position(|e| e.key.as_deref() == Some("single-next"))
        .expect("next wrapper mounted");
    let child = els
        .iter()
        .find(|e| e.parent == Some(wrap))
        .expect("next chevron mounted");
    assert_eq!(child.opacity, 0.0, "disabled chevron at the end stays hidden");
    assert!(!child.focusable, "disabled chevron takes no focus");

    // Inspection: no chevrons at all.
    rt.update(|s, _| s.inspect = true);
    rt.frame(0.05);
    assert!(rt.find("single-next").is_none(), "no chevrons in inspection");

    // Reduced motion: hide and show land at once, no fade in between.
    let mut s = library_661();
    s.follow_latest = false;
    s.selected_result_id = Some("take-010".into());
    let mut rt = Runtime::new(s, crate::view, (920., 640.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.set_system_reduced_motion(true);
    rt.frame(0.);
    for _ in 0..4 {
        rt.frame(0.05);
    }
    let (cx, cy) = stage_center(&rt);
    rt.pointer_move(cx, cy);
    rt.frame(0.016);
    advance(&mut rt, 1.9);
    assert_eq!(opacity_of(&rt, "Older picture"), 1.0, "reduced: shown at 1.9 s");
    advance(&mut rt, 0.2);
    assert_eq!(
        opacity_of(&rt, "Older picture"),
        0.0,
        "reduced: hidden at once past 2 s, no fade sample"
    );
    rt.pointer_move(cx + 5.0, cy);
    rt.frame(0.016);
    assert_eq!(
        opacity_of(&rt, "Older picture"),
        1.0,
        "reduced: shown at once on movement"
    );
}

/// Brief 3.4 in a resting window: the fade deadline is armed as a wake
/// from poll, not left for forced frames to discover. Pointer moves
/// while the pair is shown re-stamp the deadline without a view commit,
/// the chevron wake does not re-arm after the deadline flips visibility,
/// and arrow stepping still works once the pair has hidden.
#[test]
fn single_chevron_deadline_arms_a_wake() {
    use rune::{Key, KeyEvent, Mods};
    fn stage_center(rt: &Runtime<StudioApp>) -> (f32, f32) {
        let els = rt.elements();
        let e = els
            .iter()
            .find(|e| e.key.as_deref() == Some("single-stage"))
            .expect("stage mounted");
        (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
    }

    let mut s = library_661();
    s.follow_latest = false;
    s.selected_result_id = Some("take-010".into());
    let mut rt = Runtime::new(s, crate::view, (920., 640.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.on_key = Some(crate::on_key);
    rt.frame(0.);
    for _ in 0..4 {
        rt.frame(0.05);
    }
    // Let the pair hide first, so no stale deadline from the initial
    // stamp is still pending when the measured stamp lands.
    for _ in 0..22 {
        rt.frame(0.1);
    }
    assert!(!rt.state.chev_visible, "chevrons hidden after the first deadline");

    // Movement brings the pair back and stamps a fresh deadline; the
    // next poll arms a wake for exactly that deadline. The extra frame
    // lets that poll run (the move frame polls before its handler).
    let (cx, cy) = stage_center(&rt);
    rt.pointer_move(cx, cy);
    rt.frame(0.016);
    rt.frame(0.016);
    assert!(rt.state.chev_visible, "movement shows the chevrons again");
    let due = rt.state.stage_pointer_at + 2.0;
    let armed = rt.wake_deadline().expect("chevron deadline wake armed");
    assert!(
        (armed - due).abs() < 0.06,
        "wake armed for the fade deadline: armed {armed}, due {due}"
    );

    // Moves while already visible only re-stamp: no view commit.
    let commits = rt.stats.commits;
    let stamp = rt.state.stage_pointer_at;
    rt.pointer_move(cx + 5.0, cy);
    rt.frame(0.016);
    rt.pointer_move(cx + 10.0, cy);
    rt.frame(0.016);
    assert_eq!(
        rt.stats.commits, commits,
        "pointer moves while visible commit nothing"
    );
    assert!(
        rt.state.stage_pointer_at > stamp,
        "pointer moves still re-stamp the deadline"
    );
    assert!(rt.state.chev_visible, "chevrons still shown");

    // Past the re-stamped deadline visibility flips, and no chevron
    // wake re-arms behind it (any later deadline belongs to other poll
    // timers, well past the fade due time).
    let due = rt.state.stage_pointer_at + 2.0;
    for _ in 0..30 {
        rt.frame(0.1);
    }
    assert!(!rt.state.chev_visible, "chevrons hidden past the deadline");
    assert!(!rt.state.chevrons_visible(), "computed visibility also hidden");
    if let Some(next) = rt.wake_deadline() {
        assert!(
            next > due + 0.5,
            "no chevron wake re-arms after the deadline: next {next}, due {due}"
        );
    }

    // Arrow navigation still steps once the pair has hidden.
    let before = rt.state.selected_result_id.clone();
    rt.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    rt.frame(0.016);
    assert_ne!(
        rt.state.selected_result_id, before,
        "Right still steps with chevrons hidden"
    );
}

/// Long Workflow and Model names stay inside their rows at the 300 px and
/// 320 px panel widths: the value truncates, the family and chevron fit,
/// the accessible name keeps the full text, and the picture keeps its
/// 370 px floor at the minimum window. Both themes.
#[test]
fn panel_rows_bound_long_names_at_compact_widths() {
    let long_workflow = "A very long workflow name for truncation behaviour";
    let long_model = "a-really-long-model-file-name-for-truncation-test.safetensors";
    for (vw, vh) in [(920.0, 640.0), (1080.0, 720.0)] {
        for light in [false, true] {
            let mut s = library_661();
            s.panel_single = true;
            cache_1x1(&mut s, &["take-000".into()]);
            if light {
                s.appearance = crate::theme::AppearanceMode::Light;
            }
            let active_id = s.active_workflow_id.clone();
            for w in &mut s.workflows {
                if w.id == active_id {
                    w.name = long_workflow.into();
                    w.source = comfy_core::types::WorkflowSource::Server;
                }
            }
            let (model_node, model_key) = {
                let wf = s.active_workflow().unwrap().clone();
                let c = s
                    .controls(&wf)
                    .iter()
                    .find(|c| matches!(c.key.as_str(), "ckpt_name" | "unet_name" | "model_name"))
                    .expect("starter has a model control")
                    .clone();
                (c.node_id, c.key)
            };
            s.update_control_value(&model_node, &model_key, long_model.into());
            let shown_model = crate::controls::shorten_model_name(long_model);
            let mut rt = Runtime::new(s, crate::view, (vw, vh), Env::new(true, 1.));
            rt.poll = Some(crate::poll);
            for i in 0..6 {
                rt.frame(0.016 + i as f64 * 0.016);
            }
            let els = rt.elements();
            let by_key = |key: &str| -> ([f32; 4], Option<String>) {
                let e = els
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key))
                    .unwrap_or_else(|| panic!("{key} at {vw}x{vh} light={light}"));
                (e.rect, e.label.clone())
            };
            for (key, label_name, display_value, label_value, must_cut) in [
                (
                    "panel-workflow",
                    "Workflow",
                    long_workflow,
                    long_workflow,
                    true,
                ),
                (
                    "chip-model",
                    "Model",
                    shown_model.as_str(),
                    long_model,
                    false,
                ),
            ] {
                let (btn_rect, btn_label) = by_key(key);
                let right = btn_rect[0] + btn_rect[2];
                assert!(
                    btn_rect[0] >= 0.0 && right <= vw,
                    "{key} button right edge {right} past the {vw} window (light={light})"
                );
                assert_eq!(
                    btn_label.as_deref(),
                    Some(format!("{label_name}: {label_value}").as_str()),
                    "{key} keeps its full accessible name"
                );
                let value_el = els
                    .iter()
                    .find(|e| e.text.as_deref() == Some(display_value))
                    .unwrap_or_else(|| panic!("{key} value text at {vw} light={light}"));
                if must_cut {
                    assert!(
                        value_el.text_cut,
                        "{key} long value truncates (light={light})"
                    );
                }
                assert!(
                    value_el.rect[0] + value_el.rect[2] <= right - 20.0,
                    "{key} value ends at {} but button right is {right} (light={light})",
                    value_el.rect[0] + value_el.rect[2]
                );
            }
            let (panel_rect, _) = by_key("create-panel");
            assert!(
                (panel_rect[2] - 300.0).abs() < 1.0 || (panel_rect[2] - 320.0).abs() < 1.0,
                "panel width {} at {vw}",
                panel_rect[2]
            );
            if vw <= 920.0 {
                let (art_rect, _) = by_key("single-artwork");
                assert!(
                    art_rect[2] >= 370.0,
                    "picture width {} under the 370 px floor at 920x640",
                    art_rect[2]
                );
            }
        }
    }
}

/// The run row labels a job still waiting in our queue Queued (no pulse, no
/// step count, no "Developing"), and a started job Running with its steps.
#[test]
fn run_row_labels_queued_only_jobs_accurately() {
    for running in [false, true] {
        let mut s = library_661();
        s.panel_single = true;
        cache_1x1(&mut s, &["take-000".into()]);
        s.queue.push(crate::state::QueuedJob {
            prompt_id: "queue-probe".into(),
            workflow_name: "Text to image".into(),
            state: if running {
                comfy_core::jobs::JobState::Running {
                    step: 16,
                    max: 24,
                    node: Some("5".into()),
                }
            } else {
                comfy_core::jobs::JobState::Queued
            },
            ..Default::default()
        });
        if running {
            s.run_phase = crate::state::ActiveRunPhase::Running {
                prompt_id: "queue-probe".into(),
                step: 16,
                max_steps: 24,
                node_id: Some("5".into()),
                started_at: 0.0,
            };
        }
        let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
        rt.poll = Some(crate::poll);
        for i in 0..4 {
            rt.frame(0.016 + i as f64 * 0.016);
        }
        let texts: Vec<String> = rt
            .elements()
            .iter()
            .filter_map(|e| e.text.clone())
            .collect();
        let has = |want: &str| texts.iter().any(|t| t == want);
        if running {
            assert!(has("Running"), "started job reads Running: {texts:?}");
            assert!(has("16 / 24"), "started job shows its step: {texts:?}");
            assert!(!has("Queued"), "started job is not Queued");
        } else {
            assert!(has("Queued"), "waiting job reads Queued: {texts:?}");
            assert!(!has("Running"), "waiting job is not Running: {texts:?}");
            assert!(!has("Developing"), "waiting job is not Developing");
        }
    }
}

/// B9: test keys follow the prompt between composer and panel (brief 10.3).
#[test]
fn keys_follow_the_panel() {
    let mut s = library_661();
    s.single_view = false;
    s.panel_feed = false;
    cache_1x1(&mut s, &["take-000".into()]);
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.frame(0.016);
    assert!(rt.find("positive-prompt-field").is_some(), "composer field");
    assert!(rt.find("chip-model").is_some(), "composer model chip");
    assert!(rt.find("create-panel").is_none());

    rt.update(|s, _| s.panel_feed = true);
    rt.frame(0.032);
    assert!(rt.find("create-panel").is_some(), "panel mounted");
    assert!(rt.find("positive-prompt-field").is_some(), "panel prompt field");
    assert!(rt.find("chip-model").is_some(), "panel model row");
    assert!(rt.find("generate-button").is_some(), "panel footer");

    // The panel field still takes pointer focus. Let the matched flight from
    // the floating composer settle first, or the flying card takes the press.
    for _ in 0..12 {
        rt.frame(0.05);
    }
    let (px, py) = rt.find("positive-prompt-field").unwrap();
    rt.update(|s, _| s.prompt_edit.focused = false);
    rt.frame(0.05);
    let (px, py) = rt.find("positive-prompt-field").unwrap();
    rt.pointer_move(px, py);
    rt.pointer_down(px, py);
    rt.frame(0.05);
    rt.pointer_up(px, py);
    rt.frame(0.05);
    assert!(rt.state.prompt_edit.focused, "panel field takes pointer focus");

    // Type in the panel, close the panel: the text is where the composer finds it.
    let rev = rt.state.draft_revision;
    rt.update(|s, _| {
        s.prompt_edit.text = "words typed in the panel".into();
        s.prompt_edit.focus = s.prompt_edit.text.len();
        crate::composer::tags_follow_typing_pub(s);
    });
    assert!(rt.state.draft_revision > rev);
    rt.update(|s, _| s.panel_feed = false);
    rt.frame(0.048);
    assert_eq!(rt.state.prompt_edit.text, "words typed in the panel");
    assert!(rt.find("positive-prompt-field").is_some(), "composer again");

    // Caret and text survive panel toggles, a workflow switch and a resize.
    rt.update(|s, _| {
        s.prompt_edit.focus = 10;
        s.prompt_edit.anchor = 10;
    });
    rt.update(|s, _| s.panel_feed = true);
    rt.frame(0.056);
    assert_eq!((rt.state.prompt_edit.focus, rt.state.prompt_edit.anchor), (10, 10));
    rt.set_viewport((920.0, 640.0), 1.0);
    rt.frame(0.064);
    assert_eq!(
        (rt.state.prompt_edit.focus, rt.state.prompt_edit.anchor),
        (10, 10),
        "caret survives resize"
    );
    rt.set_viewport((1440.0, 900.0), 1.0);
    rt.update(|s, _| s.switch_workflow_keeping_prompt("starter-anima"));
    assert_eq!(rt.state.prompt_edit.text, "words typed in the panel");
    assert_eq!(
        (rt.state.prompt_edit.focus, rt.state.prompt_edit.anchor),
        (10, 10),
        "caret survives workflow switch"
    );

    // Switching workflow and model keeps the draft text (brief 4.4 and 5).
    let mut s2 = StudioApp::init();
    s2.prompt_edit.replace_text("keep this draft");
    s2.switch_workflow_keeping_prompt("starter-anima");
    assert_eq!(s2.prompt_edit.text, "keep this draft");
    assert!(
        s2.toasts.iter().any(|t| t.message == "Kept your prompt"),
        "kept-prompt toast offers the workflow prompt"
    );
    let model_before = s2
        .active_workflow()
        .and_then(|w| {
            s2.controls(w)
                .iter()
                .find(|c| matches!(c.key.as_str(), "ckpt_name" | "unet_name" | "model_name"))
                .and_then(|c| c.value.as_str().map(str::to_string))
        })
        .unwrap_or_default();
    s2.cycle_model_quick(1);
    let model_after = s2
        .active_workflow()
        .and_then(|w| {
            s2.controls(w)
                .iter()
                .find(|c| matches!(c.key.as_str(), "ckpt_name" | "unet_name" | "model_name"))
                .and_then(|c| c.value.as_str().map(str::to_string))
        })
        .unwrap_or_default();
    assert_ne!(model_before, model_after, "quick switch changed the model");
    assert_eq!(s2.prompt_edit.text, "keep this draft", "draft survives model switch");
}

/// B10: Auto waits 1 s after the last edit, at most 4 s after the finish (brief 4.3).
#[test]
fn auto_typing_pause_and_cap() {
    let mut s = StudioApp::init();
    s.auto_queue = true;
    s.auto_finished_at = 100.0;
    s.last_draft_edit_at = 99.5;
    s.clock = 100.0;
    s.queue.clear();
    assert_eq!(s.auto_due(), Some(100.5));

    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.frame(100.4);
    assert!(rt.state.queue.is_empty(), "still typing: no run at 100.4");
    rt.frame(100.51);
    assert_eq!(rt.state.queue.len(), 1, "run starts 1 s after the last key");

    // Typing never stops: the 4 s cap after the finish wins.
    rt.update(|s, _| {
        s.queue.clear();
        s.auto_queue = true;
        s.auto_finished_at = 100.0;
        s.last_draft_edit_at = 103.9;
        s.clock = 103.9;
    });
    assert_eq!(rt.state.auto_due(), Some(104.0));
    rt.frame(104.0);
    assert_eq!(rt.state.queue.len(), 1, "cap starts the run despite typing");
    assert!(rt.state.auto_queue, "Auto stays on after a normal start");

    // Turning Auto off and on clears the old finish, so its 4 s cap cannot
    // skip the typing pause of the new on-period.
    rt.update(|s, _| {
        s.queue.clear();
        s.auto_queue = true;
        s.auto_finished_at = 200.0;
        s.last_draft_edit_at = 209.9;
        s.clock = 210.0;
    });
    assert_eq!(rt.state.auto_due(), Some(204.0), "the stale cap would fire at once");
    rt.update(|s, _| s.set_generate_forever(false, 210.0));
    assert_eq!(rt.state.auto_finished_at, -1.0, "turning off clears the finish");
    rt.update(|s, _| {
        s.queue.push(crate::state::QueuedJob {
            prompt_id: "hold".into(),
            ..Default::default()
        });
        s.set_generate_forever(true, 210.0);
    });
    assert!(rt.state.auto_queue, "Auto back on");
    assert_eq!(rt.state.auto_finished_at, -1.0, "turning on clears the old finish");
    rt.update(|s, _| s.queue.clear());
    assert_eq!(rt.state.auto_due(), Some(210.0), "no stale cap after re-enabling");
}


/// The docked Workflow and Model pickers share one popover size (340
/// total, brief section 5); the floating composer's combined picker keeps
/// its own width. The model section's top hairline appears only when
/// something sits above it.
#[test]
fn docked_pickers_match_workflow_popover_size() {
    fn measure(vw: f32, open: &str, anchor: &str, running: bool) -> ([f32; 4], usize) {
        let mut s = library_661();
        s.panel_single = true;
        cache_1x1(&mut s, &["take-000".into()]);
        if running {
            let wf = s.active_workflow().unwrap().clone();
            s.queue.push(crate::state::QueuedJob {
                prompt_id: "picker-probe".into(),
                workflow_name: wf.name.clone(),
                prompt: wf.prompt.clone(),
                state: comfy_core::jobs::JobState::Running {
                    step: 1,
                    max: 4,
                    node: None,
                },
                ..Default::default()
            });
        }
        s.open_chip = Some(open.into());
        s.chip_anchor = Some(anchor.into());
        let mut rt = Runtime::new(s, crate::view, (vw, 900.), Env::new(true, 1.));
        rt.poll = Some(crate::poll);
        rt.frame(0.);
        for _ in 0..6 {
            rt.frame(0.016);
        }
        let els = rt.elements();
        let card = els
            .iter()
            .find(|e| e.key.as_deref() == Some("chip-popover"))
            .unwrap_or_else(|| panic!("{open} popover mounted at {vw}"));
        let rect = card.rect;
        // The model section is the one tall, full-body-width bordered
        // element inside the card (rows are short). Count those.
        let separators = els
            .iter()
            .filter(|e| e.border_color.is_some() && e.rect != rect)
            .filter(|e| e.rect[2] >= 300.0 && e.rect[3] > 80.0)
            .filter(|e| {
                e.rect[0] >= rect[0] && e.rect[1] >= rect[1]
                    && e.rect[0] + e.rect[2] <= rect[0] + rect[2]
            })
            .count();
        (rect, separators)
    }

    for vw in [1440.0, 920.0] {
        let (workflow, _) = measure(vw, "workflow", "panel-workflow", false);
        let (model, model_seps) = measure(vw, "model-only", "chip-model", false);
        assert_eq!(workflow[2], 340.0, "workflow popover width at {vw}");
        assert_eq!(model[2], workflow[2], "docked model picker matches workflow at {vw}");
        assert_eq!(model_seps, 0, "no orphan hairline in model-only picker at {vw}");
        let (running_rect, running_seps) = measure(vw, "model-only", "chip-model", true);
        assert_eq!(running_rect[2], 340.0, "running model picker width at {vw}");
        assert!(
            running_seps >= 1,
            "hairline separates the run header from model files at {vw}"
        );
    }

    // The composer's model chip opens the same model-only picker: the workflow is
    // chosen in its own chooser, so there is no combined list any more.
    let (combined, combined_seps) = measure(1440.0, "model", "chip-model", false);
    assert_eq!(combined[2], 340.0, "model chip opens the model-only picker");
    assert_eq!(combined_seps, 0, "no orphan hairline in the model picker");
}

/// Brief 5 and 8.2 keyboard switching in both docked pickers: opening
/// focuses the selected option, Up and Down traverse eligible options
/// only (blocked starters never take focus), Enter selects, and Esc
/// closes back to the opener. The prompt draft survives every step.
#[test]
fn docked_pickers_keyboard_switching() {
    use rune::{Key, KeyEvent, Mods};
    fn focused_key(rt: &Runtime<StudioApp>) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
    }
    fn click_key(rt: &mut Runtime<StudioApp>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} mounted"));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(0.016);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        for _ in 0..2 {
            rt.frame(0.016);
        }
    }
    fn press(rt: &mut Runtime<StudioApp>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(0.016);
    }

    let mut s = library_661();
    s.panel_single = true;
    cache_1x1(&mut s, &["take-000".into()]);
    s.prompt_edit.replace_text("keep this draft");
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.on_key = Some(crate::on_key);
    rt.frame(0.);
    for _ in 0..6 {
        rt.frame(0.016);
    }
    let prompt = rt.state.prompt_edit.text.clone();
    assert_eq!(prompt, "keep this draft");

    // Workflow picker: eligible choices in shown order.
    let active_before = rt.state.active_workflow_id.clone();
    let choices: Vec<String> = rt
        .state
        .choices(rt.state.action, rt.state.source.as_deref())
        .iter()
        .map(|w| w.id.clone())
        .collect();
    assert!(choices.len() >= 2, "fixture workflow choices: {choices:?}");
    let cur = choices
        .iter()
        .position(|id| id == &active_before)
        .expect("active workflow is a choice");
    let next_workflow = choices[(cur + 1) % choices.len()].clone();

    click_key(&mut rt, "panel-workflow");
    assert_eq!(rt.state.open_chip.as_deref(), Some("workflow"), "picker opened");
    assert_eq!(
        focused_key(&rt).as_deref(),
        Some(format!("preset-{active_before}").as_str()),
        "opening focuses the selected workflow"
    );
    press(&mut rt, Key::Down);
    assert_eq!(
        focused_key(&rt).as_deref(),
        Some(format!("preset-{next_workflow}").as_str()),
        "Down traverses to the next workflow"
    );
    assert_eq!(
        rt.state.active_workflow_id, active_before,
        "moving focus does not choose"
    );
    assert_eq!(rt.state.prompt_edit.text, prompt, "draft preserved while traversing");
    press(&mut rt, Key::Enter);
    assert_eq!(
        rt.state.active_workflow_id, next_workflow,
        "Enter selects the focused workflow"
    );
    assert_eq!(rt.state.open_chip, None, "Enter closes the picker");
    assert_eq!(rt.state.prompt_edit.text, prompt, "draft preserved by the switch");
    assert_eq!(
        focused_key(&rt).as_deref(),
        Some("panel-workflow"),
        "picking returns focus to the workflow row"
    );

    // Reopen: a full Down cycle visits eligible options only, never the
    // blocked starters, and wraps back to the selected row. Esc closes
    // without choosing and returns focus to the opener.
    click_key(&mut rt, "panel-workflow");
    assert_eq!(rt.state.open_chip.as_deref(), Some("workflow"));
    let start_key = format!("preset-{}", rt.state.active_workflow_id);
    assert_eq!(focused_key(&rt).as_deref(), Some(start_key.as_str()));
    let preset_keys: Vec<String> = rt
        .elements()
        .iter()
        .filter_map(|e| e.key.clone())
        .filter(|k| k.starts_with("preset-"))
        .collect();
    let blocked: Vec<String> = preset_keys
        .iter()
        .filter(|k| k.starts_with("preset-blocked-"))
        .cloned()
        .collect();
    assert!(
        !blocked.is_empty(),
        "fixture shows blocked starters to skip: {preset_keys:?}"
    );
    for step in 0..choices.len() {
        press(&mut rt, Key::Down);
        let focused = focused_key(&rt).expect("an option holds focus");
        assert!(
            focused.starts_with("preset-") && !blocked.contains(&focused),
            "Down {step} lands only on eligible options, got {focused}"
        );
    }
    assert_eq!(
        focused_key(&rt).as_deref(),
        Some(start_key.as_str()),
        "a full Down cycle wraps back to the selected workflow"
    );
    let active_now = rt.state.active_workflow_id.clone();
    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.open_chip, None, "Esc closes the picker");
    assert_eq!(
        rt.state.active_workflow_id, active_now,
        "Esc does not choose"
    );
    assert_eq!(rt.state.prompt_edit.text, prompt, "draft preserved by Esc");
    assert_eq!(
        focused_key(&rt).as_deref(),
        Some("panel-workflow"),
        "Esc returns focus to the workflow row"
    );

    // Model picker: same keyboard path over the model files.
    let wf = rt.state.active_workflow().expect("active workflow").clone();
    let mc = rt
        .state
        .controls(&wf)
        .iter()
        .find(|c| matches!(c.key.as_str(), "ckpt_name" | "unet_name" | "model_name"))
        .expect("model control")
        .clone();
    let family = rt.state.capabilities(&wf).family;
    let names = rt.state.model_choices(&wf, &mc, family);
    let current_model = mc.value.as_str().unwrap_or("").to_string();
    let at = names
        .iter()
        .position(|n| n == &current_model)
        .expect("current model is a choice");
    assert!(names.len() >= 2, "fixture model choices: {names:?}");
    let next_model = names[(at + 1) % names.len()].clone();

    click_key(&mut rt, "chip-model");
    assert_eq!(rt.state.open_chip.as_deref(), Some("model-only"), "model picker opened");
    assert_eq!(
        focused_key(&rt).as_deref(),
        Some(format!("model-file-{current_model}").as_str()),
        "opening focuses the current model file"
    );
    press(&mut rt, Key::Down);
    assert_eq!(
        focused_key(&rt).as_deref(),
        Some(format!("model-file-{next_model}").as_str()),
        "Down traverses to the next model file"
    );
    let still = rt
        .state
        .controls(&wf)
        .iter()
        .find(|c| c.node_id == mc.node_id && c.key == mc.key)
        .and_then(|c| c.value.as_str().map(str::to_string));
    assert_eq!(still.as_deref(), Some(current_model.as_str()), "moving does not choose a model");
    press(&mut rt, Key::Up);
    assert_eq!(
        focused_key(&rt).as_deref(),
        Some(format!("model-file-{current_model}").as_str()),
        "Up traverses back to the current model file"
    );
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    let picked = rt
        .state
        .controls(&wf)
        .iter()
        .find(|c| c.node_id == mc.node_id && c.key == mc.key)
        .and_then(|c| c.value.as_str().map(str::to_string));
    assert_eq!(
        picked.as_deref(),
        Some(next_model.as_str()),
        "Enter selects the focused model file"
    );
    assert_eq!(rt.state.open_chip, None, "Enter closes the model picker");
    assert_eq!(rt.state.prompt_edit.text, prompt, "draft preserved by the model switch");
    assert_eq!(
        focused_key(&rt).as_deref(),
        Some("chip-model"),
        "picking returns focus to the model row"
    );
}

#[test]
fn pause_animations_when_unfocused_hidden_or_covered() {
    let settle = |rt: &mut Runtime<StudioApp>| {
        for _ in 0..40 {
            rt.frame(0.05);
        }
    };

    // Empty Studio: dither::field drifts while focused and pauses when unfocused or covered.
    let mut s = StudioApp::init();
    s.persist_settings = false;
    s.results.clear();
    s.invalidate_takes();
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    settle(&mut rt);
    assert!(rt.animating(), "focused empty studio animates dither field");
    rt.update(|s, tx| crate::on_focus(s, false, tx));
    settle(&mut rt);
    assert!(!rt.animating(), "unfocused empty studio must rest");
    rt.update(|s, tx| crate::on_focus(s, true, tx));
    rt.frame(0.016);
    assert!(rt.animating(), "refocusing resumes dither field");
    rt.update(|s, _| s.settings_open = true);
    settle(&mut rt);
    assert!(!rt.animating(), "modal dialog pauses background dither field");

    // Live run in Feed: pauses when unfocused, hidden, or covered by fullscreen viewer on a still.
    let mut s = library_661();
    s.single_view = false;
    s.queue.push(crate::state::QueuedJob {
        prompt_id: "live-krea2".into(),
        workflow_name: "Krea2".into(),
        state: comfy_core::jobs::JobState::Running {
            step: 4,
            max: 24,
            node: Some("5".into()),
        },
        ..Default::default()
    });
    s.run_phase = crate::state::ActiveRunPhase::Running {
        prompt_id: "live-krea2".into(),
        step: 4,
        max_steps: 24,
        node_id: Some("5".into()),
        started_at: 0.0,
    };
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    settle(&mut rt);
    assert!(rt.animating(), "focused live run keeps ambient animations active");
    rt.update(|s, tx| crate::on_focus(s, false, tx));
    settle(&mut rt);
    assert!(!rt.animating(), "unfocused live run pauses ambient GPU animations");
    rt.update(|s, tx| crate::on_focus(s, true, tx));
    rt.frame(0.016);
    assert!(rt.animating(), "refocusing resumes live run animations");
    rt.update(|s, tx| crate::on_visibility(s, false, tx));
    settle(&mut rt);
    assert!(!rt.animating(), "hidden window pauses ambient GPU animations");
    rt.update(|s, tx| {
        crate::on_visibility(s, true, tx);
        s.follow_latest = false;
        s.selected_result_id = Some("take-001".into());
        cache_1x1(s, &["take-001".into()]);
        s.viewer_fullscreen = true;
        s.panel_viewer = false;
    });
    settle(&mut rt);
    assert!(
        !rt.animating(),
        "fullscreen viewer on a finished still pauses covered feed animations"
    );
}

#[test]
fn rest_and_memory_warning_trim_offscreen_images() {
    let mut s = library_661();
    let cache = Arc::new(rune::ImageCache::new(Arc::new(|| {})));
    s.image_cache = Some(cache.clone());
    let img = cache.rgba(512, 512, vec![7u8; 512 * 512 * 4]);
    let _ = img.wait();
    for i in 0..48 {
        s.cache_image(format!("take-{i:03}"), img.clone());
    }
    s.selected_result_id = Some("take-000".into());
    s.visible_images.insert("take-005".into());
    assert_eq!(s.result_images.len(), 48);

    // Rest trim sheds off-screen cache entries down to the resting cap while preserving pinned/visible.
    let dropped = s.trim_offscreen_media(false);
    assert!(dropped > 0);
    assert!(s.result_images.len() <= 16);
    assert!(s.result_images.contains_key("take-000"));
    assert!(s.result_images.contains_key("take-001"));
    assert!(s.result_images.contains_key("take-005"));

    // Memory warning drops remaining non-pinned off-screen entries, keeping visible while shown.
    s.trim_offscreen_media(true);
    assert!(s.result_images.contains_key("take-000"));
    assert!(s.result_images.contains_key("take-001"));
    assert!(s.result_images.contains_key("take-005"));
    assert!(s.result_images.len() <= 4);

    // When hidden under memory pressure, even previously visible tiles can be dropped.
    s.window_visible = false;
    s.trim_offscreen_media(true);
    assert!(s.result_images.contains_key("take-000"));
    assert!(!s.result_images.contains_key("take-005"));
}

#[test]
fn preview_burst_coalesces_and_ignored_socket_events_skip_commits() {
    use crate::state::WorkerMessage;
    use comfy_core::types::SocketEvent;

    let mut s = library_661();
    let cache = Arc::new(rune::ImageCache::new(Arc::new(|| {})));
    s.image_cache = Some(cache.clone());
    let (tx, rx) = std::sync::mpsc::channel();
    s.tx = Some(tx.clone());
    s.rx = Some(rx);
    s.queue.push(crate::state::QueuedJob {
        prompt_id: "live-01".into(),
        workflow_name: "Krea2".into(),
        state: comfy_core::jobs::JobState::Running {
            step: 1,
            max: 24,
            node: Some("5".into()),
        },
        ..Default::default()
    });
    s.run_phase = crate::state::ActiveRunPhase::Running {
        prompt_id: "live-01".into(),
        step: 1,
        max_steps: 24,
        node_id: Some("5".into()),
        started_at: 0.0,
    };

    let make_jpg = |tag: u8| {
        let mut img = image::RgbaImage::new(64, 64);
        for px in img.pixels_mut() {
            *px = image::Rgba([tag, 40, 80, 255]);
        }
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .to_rgb8()
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Jpeg)
            .unwrap();
        out
    };
    let frames: Vec<Vec<u8>> = (0u8..10).map(make_jpg).collect();
    let expected_last = cache.load(frames[9].clone()).id();

    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    for _ in 0..40 {
        rt.frame(0.05);
    }

    // 10 queued preview frames coalesce to the last frame in a single commit.
    let before_burst = rune::commit_generation();
    for jpg in &frames {
        let _ = tx.send(WorkerMessage::Socket(SocketEvent::Preview {
            mime: "image/jpeg".into(),
            bytes: jpg.clone(),
        }));
    }
    rt.frame(0.016);
    assert_eq!(rune::commit_generation() - before_burst, 1);
    assert_eq!(
        rt.state.live_preview_image.as_ref().map(|i| i.id()),
        Some(expected_last),
        "burst keeps only the newest preview frame"
    );

    // 20 foreign Progress events must trigger zero commits.
    let before_foreign = rune::commit_generation();
    for step in 1..=20 {
        let _ = tx.send(WorkerMessage::Socket(SocketEvent::Progress {
            value: step,
            max: 20,
            prompt_id: Some("other-client-prompt".into()),
            node_id: Some("5".into()),
        }));
        rt.frame(0.016);
    }
    assert_eq!(rune::commit_generation() - before_foreign, 0);

    // Previews while live_preview is off or the window is hidden trigger zero commits.
    rt.update(|s, _| s.live_preview = false);
    rt.frame(0.016);
    let before_off = rune::commit_generation();
    for jpg in &frames {
        let _ = tx.send(WorkerMessage::Socket(SocketEvent::Preview {
            mime: "image/jpeg".into(),
            bytes: jpg.clone(),
        }));
        rt.frame(0.016);
    }
    assert_eq!(rune::commit_generation() - before_off, 0);

    rt.update(|s, tx| {
        s.live_preview = true;
        crate::on_visibility(s, false, tx);
    });
    rt.frame(0.016);
    let before_hidden = rune::commit_generation();
    for jpg in &frames {
        let _ = tx.send(WorkerMessage::Socket(SocketEvent::Preview {
            mime: "image/jpeg".into(),
            bytes: jpg.clone(),
        }));
        rt.frame(0.016);
    }
    assert_eq!(rune::commit_generation() - before_hidden, 0);

    // A preview arriving before ExecutionSuccess in the same batch must not resurrect after finish.
    rt.update(|s, tx| crate::on_visibility(s, true, tx));
    rt.frame(0.016);
    let _ = tx.send(WorkerMessage::Socket(SocketEvent::Preview {
        mime: "image/jpeg".into(),
        bytes: frames[5].clone(),
    }));
    let _ = tx.send(WorkerMessage::Socket(SocketEvent::ExecutionSuccess {
        prompt_id: Some("live-01".into()),
    }));
    rt.frame(0.016);
    assert!(
        rt.state.live_preview_image.is_none(),
        "stale preview before completion must be discarded"
    );
}

#[test]
fn preset_art_loads_lazily_on_workflows_page() {
    let mut s = StudioApp::init();
    s.persist_settings = false;
    s.demo_mode = false;
    s.setup_runtime(std::sync::Arc::new(|| {}));
    assert!(
        s.preset_art.borrow().is_empty(),
        "startup must not eagerly decode all bundled preset cover JPEGs"
    );
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.frame(0.);
    assert!(
        rt.state.preset_art.borrow().is_empty(),
        "Studio create page does not decode workflow preset art"
    );
    rt.update(|s, _| s.page = crate::state::Page::Workflows);
    rt.frame(0.016);
    assert!(
        !rt.state.preset_art.borrow().is_empty(),
        "opening Workflows lazily decodes visible preset art"
    );
}

#[test]
fn connect_failed_401_and_disconnected_workflow_sync_commit_ui() {
    use crate::state::{ServerWorkflowSync, WorkerMessage};
    use comfy_core::types::ConnectionState;

    let mut s = StudioApp::init();
    s.persist_settings = false;
    s.demo_mode = false;
    s.connection = ConnectionState::Connecting;
    let (tx, rx) = std::sync::mpsc::channel();
    s.tx = Some(tx.clone());
    s.rx = Some(rx);

    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    for _ in 0..10 {
        rt.frame(0.05);
    }

    let before_denied = rune::commit_generation();
    let _ = tx.send(WorkerMessage::ConnectFailed("HTTP 401 Unauthorized".into()));
    rt.frame(0.016);
    assert_eq!(rt.state.connection, ConnectionState::Denied);
    assert!(
        rune::commit_generation() > before_denied,
        "401 auth denial must mark the poll as changed so the UI leaves Connecting"
    );
    assert!(
        !rt.state.toasts.is_empty(),
        "401 auth denial must surface its error toast"
    );

    // Sibling branch: clearing workflow_sync_active while not connected must also commit.
    rt.update(|s, _| s.workflow_sync_active = true);
    rt.frame(0.016);
    let before_sync = rune::commit_generation();
    let _ = tx.send(WorkerMessage::WorkflowsLoaded {
        sync: ServerWorkflowSync::default(),
        announce: false,
    });
    rt.frame(0.016);
    assert!(!rt.state.workflow_sync_active);
    assert!(
        rune::commit_generation() > before_sync,
        "finishing workflow sync while disconnected must commit the cleared sync indicator"
    );
}

#[test]
fn visible_workflow_take_cover_is_pinned_across_rest_trim() {
    let mut s = library_661();
    let cache = Arc::new(rune::ImageCache::new(Arc::new(|| {})));
    s.image_cache = Some(cache.clone());
    let img = cache.rgba(256, 256, vec![9u8; 256 * 256 * 4]);
    let _ = img.wait();

    // Pick a starter workflow shown at the top of the Workflows page and assign a real
    // (non-demo) take as its cover.
    let starter = s
        .workflows
        .iter()
        .find(|w| w.source == comfy_core::types::WorkflowSource::Starter)
        .expect("starter workflow")
        .id
        .clone();
    let cover_id = "take-005".to_string();
    s.workflow_covers.insert(starter, cover_id.clone());

    // Cache enough takes so rest trimming evicts unpinned images, with the cover oldest.
    s.cache_image(cover_id.clone(), img.clone());
    for i in 10..42 {
        s.cache_image(format!("take-{i:03}"), img.clone());
    }
    s.selected_result_id = Some("take-010".into());
    s.page = crate::state::Page::Workflows;
    // The built-in grid is one compact row; the open setup list makes the page long
    // enough to scroll that row out of view.
    s.workflows_setup_open = true;

    let mut rt = Runtime::new(s, crate::view, (1280., 640.), Env::new(true, 1.));
    rt.frame(0.0);
    rt.frame(0.016);

    assert!(
        rt.state.visible_images.contains(&cover_id),
        "visible take-backed workflow cover must be tracked in visible_images"
    );
    let dropped = rt.state.trim_offscreen_media(false);
    assert!(dropped > 0);
    assert!(
        rt.state.result_images.contains_key(&cover_id),
        "rest trimming must not evict a visible workflow cover"
    );

    // Scrolling the workflow card out of the viewport unpins its cover.
    let (x, y) = rt.find("workflows-scroll").expect("workflows scroll viewport");
    rt.pointer_move(x, y);
    for _ in 0..8 {
        rt.wheel(x, y, -600.0);
        for _ in 0..10 {
            rt.frame(0.05);
        }
        if !rt.state.visible_images.contains(&cover_id) {
            break;
        }
    }
    assert!(
        !rt.state.visible_images.contains(&cover_id),
        "scrolling a workflow cover off-screen must remove it from visible_images"
    );
}

#[test]
fn shared_workflow_cover_stays_pinned_while_second_card_visible() {
    let mut s = library_661();
    let cover_id = "take-005".to_string();
    let mut starters: Vec<String> = s
        .workflows
        .iter()
        .filter(|w| w.source == comfy_core::types::WorkflowSource::Starter && s.workflow_blocker(w).is_none())
        .map(|w| w.id.clone())
        .collect();
    assert!(starters.len() >= 2, "need at least two visible starter workflows");
    let first = starters.remove(0);
    let last = starters.pop().unwrap();
    s.workflow_covers.insert(first.clone(), cover_id.clone());
    s.workflow_covers.insert(last.clone(), cover_id.clone());
    s.page = crate::state::Page::Workflows;

    let mut rt = Runtime::new(s, crate::view, (1280., 640.), Env::new(true, 1.));
    rt.frame(0.0);
    rt.frame(0.016);
    assert!(rt.state.visible_images.contains(&cover_id));

    // Simulate both cards visible at once, then the first leaving view while the second stays.
    let first_holder = format!("preset-cover-{first}");
    let last_holder = format!("preset-cover-{last}");
    rt.state.set_image_visible(&cover_id, &first_holder, true);
    rt.state.set_image_visible(&cover_id, &last_holder, true);
    rt.state.set_image_visible(&cover_id, &first_holder, false);
    assert!(
        rt.state.visible_images.contains(&cover_id),
        "shared cover must remain pinned while another workflow card still displays it"
    );

    // Once the last visible card leaves view, the cover is unpinned.
    rt.state.set_image_visible(&cover_id, &last_holder, false);
    assert!(
        !rt.state.visible_images.contains(&cover_id),
        "shared cover must unpin once no card displays it"
    );
}

#[test]
fn create_stage_pins_visible_takes_per_holder_across_rest_trim() {
    let mut s = library_661();
    let cache = Arc::new(rune::ImageCache::new(Arc::new(|| {})));
    s.image_cache = Some(cache.clone());
    let img = cache.rgba(256, 256, vec![11u8; 256 * 256 * 4]);
    let _ = img.wait();

    // Put a second workflow's take in the side-by-side stage that is not selected or a neighbour.
    let sbs_id = "take-005".to_string();
    Arc::make_mut(&mut s.results[5]).workflow = "Anima".into();
    s.invalidate_takes();
    // Make sbs_id the oldest cached image so rest trimming would evict it if unpinned.
    s.cache_image(sbs_id.clone(), img.clone());
    for i in 10..42 {
        s.cache_image(format!("take-{i:03}"), img.clone());
    }
    s.selected_result_id = Some("take-000".into());
    s.single_view = false;

    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.frame(0.0);
    rt.frame(0.016);
    assert!(
        rt.state.visible_images.contains(&sbs_id),
        "take shown on side-by-side stage and strip must be pinned"
    );
    assert!(
        rt.state
            .visible_image_holders
            .get(&sbs_id)
            .is_some_and(|h| h.len() >= 2),
        "shared stage + strip take must track separate visibility holders"
    );

    // Leaving view in the strip must not unpin the take while the side-by-side column displays it.
    rt.state.set_image_visible(&sbs_id, "create-strip", false);
    assert!(
        rt.state.visible_images.contains(&sbs_id),
        "strip thumbnail leaving view must not unpin a take still visible on the side-by-side stage"
    );
    let dropped = rt.state.trim_offscreen_media(false);
    assert!(dropped > 0);
    assert!(
        rt.state.result_images.contains_key(&sbs_id),
        "rest trimming must not evict a visible side-by-side stage take"
    );

    // Replacing that column's take releases the previous take from the slot holder.
    let sbs_holder = rt
        .state
        .visible_image_holders
        .get(&sbs_id)
        .and_then(|h| h.iter().next().cloned())
        .expect("side-by-side holder");
    rt.state
        .set_slot_image_visible("take-006", &sbs_holder, true);
    assert!(
        !rt.state.visible_images.contains(&sbs_id),
        "replacing a side-by-side column take must unpin the old take"
    );
    assert!(rt.state.visible_images.contains("take-006"));
}
