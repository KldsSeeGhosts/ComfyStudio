use crate::{
    compare,
    state::{GalleryFilter, StudioApp},
};
use comfy_core::types::ActionKind;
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
