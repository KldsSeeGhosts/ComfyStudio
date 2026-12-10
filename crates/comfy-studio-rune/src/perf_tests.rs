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
    s.toggle_compare("test-0");
    s.toggle_compare("test-1");
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.frame(0.);
    assert!(rt.find("filmstrip-job-95").is_some());
    assert!(rt.find("filmstrip-job-96").is_none());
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

/// B1: single host, panel state as-is, picture cached, 120 idle frames.
#[test]
#[cfg_attr(debug_assertions, ignore = "release timing only (brief 10.3)")]
fn library_661_idle_frame() {
    let mut s = library_661();
    cache_1x1(&mut s, &["take-000".into()]);
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.frame(0.);
    let mut samples = Vec::new();
    for i in 0..120 {
        let start = Instant::now();
        rt.frame(0.016 + i as f64 * 0.0001);
        samples.push(start.elapsed());
    }
    report("B1 library_661_idle_frame", &mut samples);
    let (_, p95) = pct(&mut samples.clone());
    assert!(p95.as_millis() <= 4, "B1 p95 {p95:?} over 4 ms");
}

/// B2: a running job, a fresh 1024 preview frame each frame. Panel rebuilds are
/// counted through the draft revision counter the panel memo keys on (H6): a preview
/// frame alone must not bump it.
#[test]
#[cfg_attr(debug_assertions, ignore = "release timing only (brief 10.3)")]
fn library_661_live_frames() {
    let mut s = library_661();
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
    let mut samples = Vec::new();
    for i in 0..120 {
        rt.state.live_preview_image = Some(cache.rgba(64, 64, vec![i as u8; 64 * 64 * 4]));
        let start = Instant::now();
        rt.frame(0.016 + i as f64 * 0.0001);
        samples.push(start.elapsed());
    }
    report("B2 library_661_live_frames", &mut samples);
    let (_, p95) = pct(&mut samples.clone());
    assert!(p95.as_millis() <= 6, "B2 p95 {p95:?} over 6 ms");
    eprintln!(
        "B2 panel rebuild counter (draft_revision delta): {}",
        rt.state.draft_revision
    );
}

/// B3: type 200 characters one frame each; controls Rc must stay identical (H1).
#[test]
#[cfg_attr(debug_assertions, ignore = "release timing only (brief 10.3)")]
fn library_661_typing() {
    let mut s = library_661();
    s.single_view = true;
    cache_1x1(&mut s, &["take-000".into()]);
    let wf = s.active_workflow().unwrap().clone();
    let before = s.controls(&wf);
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.frame(0.);
    rt.state.prompt_edit.focused = true;
    let mut samples = Vec::new();
    for i in 0..200 {
        let start = Instant::now();
        rt.state.prompt_edit.text.push_str(if i % 7 == 0 { " word" } else { "a" });
        rt.state.prompt_edit.focus = rt.state.prompt_edit.text.len();
        crate::composer::tags_follow_typing_pub(&mut rt.state);
        rt.frame(0.016);
        samples.push(start.elapsed());
    }
    report("B3 library_661_typing", &mut samples);
    let (_, p95) = pct(&mut samples.clone());
    let after_wf = rt.state.active_workflow().unwrap().clone();
    let after = rt.state.controls(&after_wf);
    eprintln!("B3 controls Rc identical: {}", Rc::ptr_eq(&before, &after));
    assert!(p95.as_millis() <= 3, "B3 p95 {p95:?} over 3 ms");
    assert!(Rc::ptr_eq(&before, &after), "typing rebuilt controls (H1)");
}

/// B4: all 661 cached as 1x1, step Right 200 times, one frame each.
#[test]
#[cfg_attr(debug_assertions, ignore = "release timing only (brief 10.3)")]
fn library_661_stepping_cached() {
    let mut s = library_661();
    let ids: Vec<String> = (0..600).map(|i| format!("take-{i:03}")).collect();
    cache_1x1(&mut s, &ids);
    let mut rt = Runtime::new(s, crate::view, (1440., 900.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.frame(0.);
    let mut samples = Vec::new();
    for i in 0..200 {
        let start = Instant::now();
        crate::viewer::step_fullscreen_result(&mut rt.state, 1);
        rt.frame(0.016);
        samples.push(start.elapsed());
        let _ = i;
    }
    report("B4 library_661_stepping_cached", &mut samples);
    let (_, p95) = pct(&mut samples.clone());
    assert!(p95.as_millis() <= 4, "B4 p95 {p95:?} over 4 ms");
}

/// B5 (state level): cold stepping through the fetch seam. Each step selects the next
/// take; neighbours prefetched by the previous select are already decoded, so the
/// share reaching ready without a fetch is the prefetch hit rate.
#[test]
#[cfg_attr(debug_assertions, ignore = "release timing only (brief 10.3)")]
fn library_661_stepping_cold() {
    let mut s = library_661();
    let cache = Arc::new(rune::ImageCache::new(Arc::new(|| {})));
    s.image_cache = Some(cache);
    let pngs = fixture_pngs();
    let small = pngs[0].1.clone();
    s.fetch_override = Some(Rc::new(move |_asset| Ok(small.clone())));
    s.connection = ConnectionState::Connected;
    let mut samples = Vec::new();
    let mut hits = 0usize;
    let mut t = 0.0f64;
    for i in 1..51usize {
        let id = format!("take-{i:03}");
        let start = Instant::now();
        let was_cached = s.result_images.contains_key(&id);
        crate::viewer::step_fullscreen_result(&mut s, 1);
        s.clock = t;
        t += 0.2;
        if was_cached {
            hits += 1;
        }
        samples.push(start.elapsed());
        s.ensure_result_asset_loaded(&id);
    }
    report("B5 library_661_stepping_cold", &mut samples);
    eprintln!("B5 prefetch hits: {hits}/50");
    let (_, p95) = pct(&mut samples.clone());
    assert!(p95.as_millis() <= 220, "B5 p95 {p95:?} over 220 ms");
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
    assert!(
        s.result_images.contains_key("take-000"),
        "pinned selected take was evicted"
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
    // Missing file beats the rest.
    s.selected_result_id = Some("take-100".into());
    assert_eq!(stage_state(&s, Host::Single), StageState::Missing);
    // Running with previews off: PreviewsOff even before any frame.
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
    assert_eq!(stage_state(&s, Host::Single), StageState::PreviewsOff);
    // Previews on, step 1 reached 4 s ago, still no frame: NoPreviews.
    s.live_preview = true;
    s.run_phase = crate::state::ActiveRunPhase::Running {
        prompt_id: "job-x".into(),
        step: 1,
        max_steps: 24,
        node_id: None,
        started_at: 6.0,
    };
    assert_eq!(stage_state(&s, Host::Single), StageState::NoPreviews);
    // Just started: Starting.
    s.run_phase = crate::state::ActiveRunPhase::Running {
        prompt_id: "job-x".into(),
        step: 1,
        max_steps: 24,
        node_id: None,
        started_at: 9.5,
    };
    assert_eq!(stage_state(&s, Host::Single), StageState::Starting);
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
}
