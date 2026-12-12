//! Matched before and after fixtures for comparing desktop builds. Each scene sets up
//! only state, from demo data or an opt-in debug snapshot, so both builds render the
//! same takes, workflows and saved profile. The profile is the one a Windows user saved:
//! the narrow rail, dark, the comparison stage with the panel docked in both hosts and
//! All controls open.

use crate::state::{ActiveRunPhase, Page, StudioApp};
use crate::theme::AppearanceMode;
use comfy_core::types::{ActionKind, Dimensions, GenerationResult, MediaKind, WorkflowSource};
use std::{io::Read, path::Path, sync::Arc};

/// The subject every Create fixture take shares, and no demo take does.
const SUBJECT: &str = "1girl, solo, sun hat, white sundress, reading a book on the beach";
const HEAD: &str = "masterpiece, best quality";

/// The saved profile both fixtures open with.
fn saved_profile(s: &mut StudioApp) {
    s.appearance = AppearanceMode::Dark;
    s.rail_open = false;
    s.sidebar.set_open(false);
    s.single_view = false;
    s.panel_feed = true;
    s.panel_single = true;
    s.panel_details = false;
    s.panel_controls_open = true;
    s.auto_queue = false;
    s.queue.clear();
    s.run_phase = ActiveRunPhase::Idle;
    s.follow_latest = false;
}

/// The bundled picture each fixture take shows in place of procedural demo art, by take
/// id. `art_after_setup` loads them once the image cache exists.
const TAKE_ART: &[(&str, &str)] = &[
    ("demo|qa-00|9|/qa-00.png", "anime"),
    ("demo|qa-01|9|/qa-01.png", "photo-lake"),
    ("demo|qa-02|9|/qa-02.png", "anime-dusk"),
    ("qa|wf-0|9|/qa-wf-0.png", "anime"),
    ("qa|wf-1|9|/qa-wf-1.png", "anime-dusk"),
    ("qa|wf-2|9|/qa-wf-2.png", "photo-lake"),
    ("qa|wf-3|9|/qa-wf-3.png", "photo-dusk"),
    ("qa|wf-4|9|/qa-wf-4.png", "photo-city"),
];

/// Whether a headless scene is one of these fixtures.
pub fn is_fixture(scene: &str) -> bool {
    scene.starts_with("qa-")
}

/// Swaps each fixture take's demo art for its bundled picture. Scene functions run
/// before the image cache exists, so setup calls this after it.
pub fn art_after_setup(s: &mut StudioApp) {
    #[cfg(debug_assertions)]
    if std::env::var_os("COMFY_STUDIO_QA_DIR").is_some() {
        // Finish setup in demo mode first, then show the idle bar without a client.
        super::topbar_server_state(s, "qa-topbar-connected");
        if s.page == Page::Studio {
            comparison_previews(s);
        }
        return;
    }
    for (id, name) in TAKE_ART {
        if !s.results.iter().any(|r| r.id == *id) {
            continue;
        }
        if let Some(img) = s.preset_art_image(name) {
            s.demo_art.remove(*id);
            s.cache_image(id.to_string(), img);
        }
    }
}

fn read_covers(server: &str, path: &Path) -> crate::preset_art::ComparisonCovers {
    use crate::preset_art::{ComparisonCovers, MAX_MANIFEST_BYTES};

    let mut text = String::new();
    let read = std::fs::File::open(path).and_then(|file| {
        file.take(MAX_MANIFEST_BYTES as u64 + 1).read_to_string(&mut text)
    });
    if read.is_err() {
        eprintln!("Could not read the QA workflow covers.");
        text.clear();
    }
    let covers = ComparisonCovers::decode(server, &text, Default::default());
    eprintln!("Loaded {} QA workflow covers.", covers.images.len());
    covers
}

/// Debug scenes accept a local snapshot with definitions.json, workflow-covers.json
/// and workflows/*.json. Import every graph, including ones without a picture.
#[cfg(debug_assertions)]
fn local_workflows(s: &mut StudioApp, page: Page) -> bool {
    use crate::state::{ServerWorkflowSync, import_server_workflow};
    use comfy_core::demo::DEMO_SERVER;
    use std::fs;

    let Some(dir) = std::env::var_os("COMFY_STUDIO_QA_DIR") else {
        return false;
    };
    let dir = Path::new(&dir);
    let json = |path: &Path| {
        let bytes = fs::read(path).expect("Could not read a QA snapshot file");
        serde_json::from_slice(&bytes).expect("Invalid QA snapshot JSON")
    };
    let (defs, _) = comfy_core::types::parse_node_definitions(json(&dir.join("definitions.json")));
    assert!(!defs.is_empty(), "No QA node definitions");
    let mut sync = ServerWorkflowSync::default();
    sync.covers = read_covers(DEMO_SERVER, &dir.join("workflow-covers.json"));
    for entry in fs::read_dir(dir.join("workflows")).expect("Missing QA workflows directory") {
        let path = entry.expect("Unreadable QA workflow entry").path();
        if path.extension().is_some_and(|ext| ext == "json") && path.is_file() {
            let file = path.file_name().unwrap().to_str().expect("Non-UTF-8 workflow name");
            let wf = import_server_workflow(&json(&path), file, &defs, DEMO_SERVER)
                .expect("Could not import QA workflow");
            sync.workflows.push(wf);
        }
    }
    assert!(!sync.workflows.is_empty(), "No QA workflow files");
    saved_profile(s);
    s.profile.url = DEMO_SERVER.into();
    s.definitions = defs;
    s.workflows.retain(|w| w.source == WorkflowSource::Starter);
    s.reconcile_server_workflows(sync, true);
    if let Ok(name) = std::env::var("COMFY_STUDIO_QA_WORKFLOW") {
        let id = s.workflows.iter()
            .find(|w| w.source == WorkflowSource::Server && w.name == name)
            .map(|w| w.id.clone())
            .expect("COMFY_STUDIO_QA_WORKFLOW must match a workflow name without .json");
        s.select_workflow(&id);
    }
    s.page = page;
    s.results.clear();
    s.selected_result_id = None;
    s.invalidate_takes();
    if page == Page::Studio && s.creating_image() {
        s.panel_avoid_open = true;
        s.new_prompt();
    }
    true
}

/// Use the matched pictures as preview takes for the comparison stage only.
#[cfg(debug_assertions)]
fn comparison_previews(s: &mut StudioApp) {
    let cache = s.image_cache.clone().expect("image cache after setup");
    let base = comfy_core::demo::demo_results()
        .into_iter()
        .find(|r| r.media == MediaKind::Image && !r.animated)
        .expect("still demo take");
    for w in &s.workflows {
        let Some(pixels) = s.comparison_covers.get(s.project_server(), w) else {
            continue;
        };
        let mut r = base.clone();
        r.id = format!("demo|{}", w.id);
        r.prompt_id = w.id.clone();
        r.workflow = w.name.clone();
        r.title = w.name.clone();
        r.prompt = w.prompt.clone();
        r.duration_secs = None;
        let (width, height) = pixels.size();
        r.dimensions = Some(Dimensions { width, height });
        let image = cache.rgba(width, height, pixels.rgba().to_vec());
        s.result_images.insert(r.id.clone(), image);
        if w.id == s.active_workflow_id {
            s.selected_result_id = Some(r.id.clone());
        }
        s.results.push(Arc::new(r));
    }
    s.invalidate_takes();
}

/// Commits the prompt fields into the active workflow and marks that state as saved, so
/// the fixture opens with no edits pending.
fn mark_active_saved(s: &mut StudioApp) {
    s.sync_prompt_edits_to_workflow();
    let id = s.active_workflow_id.clone();
    if let Some(w) = s.workflows.iter_mut().find(|w| w.id == id) {
        w.synced_hash = comfy_core::workflows::hash_workflow_state(w).ok();
    }
    if let Some(wf) = s.active_workflow().cloned() {
        s.capture_baseline(&wf);
    }
    s.graph_revision = s.graph_revision.wrapping_add(1);
}

/// A copy of the first still demo take, renamed and resized. `id` is the take's own id:
/// a `demo|` id reads as a demo stand-in, which a workflow card does not use as its cover.
fn fixture_take(
    s: &mut StudioApp,
    base: &GenerationResult,
    (id, pid): (&str, &str),
    workflow: &str,
    (width, height): (u32, u32),
    n: usize,
) -> GenerationResult {
    let mut r = base.clone();
    r.id = id.into();
    r.prompt_id = pid.into();
    r.workflow = workflow.into();
    r.title = format!("{HEAD}, {SUBJECT}");
    r.dimensions = Some(Dimensions { width, height });
    r.parent = None;
    r.action = ActionKind::Create;
    r.created = base.created + 60_000 * (n as u64 + 1);
    r.duration_secs = Some(3.1 + n as f64 * 1.6);
    s.render_demo_take(&r, 20 + n * 3);
    r
}

/// Takes the fixtures copy from: the demo's still pictures.
fn demo_base(s: &StudioApp) -> Option<GenerationResult> {
    s.results
        .iter()
        .find(|r| r.media == MediaKind::Image && !r.animated)
        .map(|r| (**r).clone())
}

/// Create on the comparison stage: a portrait, a landscape and a portrait from three
/// workflows, then the active One Obsession Turbo with a LoRA and no take yet, last. The
/// stage orders columns by name among server workflows, so the active one sorts last.
/// Only these three takes exist, so neither the stage nor the take bar shows another.
pub fn create_compare(s: &mut StudioApp) {
    // Enter the demo first: it would otherwise reset the takes on the first poll.
    if s.demo_mode {
        s.enter_demo();
    }
    #[cfg(debug_assertions)]
    if local_workflows(s, Page::Studio) {
        return;
    }
    super::scene_server_workflows(s);
    let Some(base) = demo_base(s) else { return };
    let takes = [
        ("qa-00", "Anima Aesthetic v1.1 - Beach", (1664, 2432)),
        ("qa-01", "JANIMA Anima - BunnySlop HiRes", (2496, 1680)),
        ("qa-02", "Krea2 Sick Ollie - Manga Sketch", (1248, 1824)),
    ];
    let made: Vec<GenerationResult> = takes
        .iter()
        .enumerate()
        .map(|(n, (pid, wf, size))| {
            let id = format!("demo|{pid}|9|/{pid}.png");
            fixture_take(s, &base, (&id, pid), wf, *size, n)
        })
        .collect();
    s.results.clear();
    // Newest first, as history lists them.
    for r in made.into_iter().rev() {
        s.results.push(Arc::new(r));
    }
    s.invalidate_takes();
    s.quick_pins = [
        "srv-anima-aesthetic",
        "srv-janima-bunny",
        "srv-krea2-ollie",
        "srv-one-obsession",
        "srv-janima-clean",
    ]
    .map(String::from)
    .to_vec();
    // One Obsession carries a LoRA so the panel shows a LoRA card.
    let defs = s.definitions.clone();
    if let Some(w) = s.workflows.iter_mut().find(|w| w.id == "srv-one-obsession")
        && let Ok((prompt, node)) =
            comfy_core::workflows::add_lora(&w.prompt, &defs, "ink_wash_lighting.safetensors")
    {
        w.prompt = prompt;
        if let Some(n) = w.prompt.get_mut(&node) {
            n.inputs.insert("strength_model".into(), serde_json::json!(0.7));
        }
    }
    s.select_workflow("srv-one-obsession");
    s.prompt_edit.replace_text(&format!("{HEAD}, {SUBJECT}"));
    s.page = Page::Studio;
    saved_profile(s);
    mark_active_saved(s);
    s.selected_result_id = Some("demo|qa-00|9|/qa-00.png".into());
}

/// The Workflows page with six of the person's own workflows beside the built-in ones:
/// two saved server files (one with a LoRA), a server file with unsaved edits, an
/// imported one with a long name, a recipe, and an imported one waiting on a node with
/// no take yet. The five with takes show bundled pictures as covers.
pub fn workflows_library(s: &mut StudioApp) {
    if s.demo_mode {
        s.enter_demo();
    }
    #[cfg(debug_assertions)]
    if local_workflows(s, Page::Workflows) {
        return;
    }
    let Some(base) = demo_base(s) else { return };
    let anima = comfy_core::workflows::anime_lora_workflow();
    let saved = |mut w: comfy_core::types::Workflow, name: &str| {
        w.source = WorkflowSource::Server;
        w.server_file = Some(format!("workflows/{name}.json"));
        w.synced_hash = comfy_core::workflows::hash_workflow_state(&w).ok();
        w
    };

    // Only the headless QA scene accepts a local manifest. Give each decoded
    // picture a synthetic server workflow so any private set can be checked.
    if let Some(path) = std::env::var_os("COMFY_STUDIO_QA_WORKFLOW_COVERS") {
        let server = s.project_server().to_owned();
        s.comparison_covers = read_covers(&server, Path::new(&path));
        s.workflows.retain(|w| w.source == WorkflowSource::Starter);
        for (i, path) in s.comparison_covers.images.keys().enumerate() {
            let Some(name) = path.strip_prefix("workflows/").and_then(|p| p.strip_suffix(".json")) else {
                continue;
            };
            let mut w = saved(anima.clone(), name);
            w.id = format!("qa-cover-{i}");
            w.name = name.into();
            w.server = Some(server.clone());
            s.workflows.push(w);
        }
        s.graph_revision = s.graph_revision.wrapping_add(1);
        saved_profile(s);
        s.page = Page::Workflows;
        return;
    }

    let mut own = Vec::new();
    let mut eros = anima.clone();
    eros.id = "qa-wf-eros".into();
    eros.name = "10Eros Max Beta 7 - Two Pass".into();
    own.push(saved(eros, "10Eros Max Beta 7 - Two Pass"));

    let mut bunny = anima.clone();
    bunny.id = "qa-wf-bunny".into();
    bunny.name = "JANIMA Anima - BunnySlop HiRes".into();
    if let Some(n) = bunny.prompt.get_mut("8") {
        n.inputs.insert("lora_name".into(), serde_json::json!("BunnySlop_anima_v1.safetensors"));
        n.inputs.insert("strength_model".into(), serde_json::json!(0.8));
    }
    own.push(saved(bunny, "JANIMA Anima - BunnySlop HiRes"));

    let mut turbo = anima.clone();
    turbo.id = "qa-wf-turbo".into();
    turbo.name = "One Obsession Anima v5 Turbo - Beach".into();
    let mut turbo = saved(turbo, "One Obsession Anima v5 Turbo - Beach");
    // Edited since the last save: steps moved off the saved value.
    if let Some(n) = turbo.prompt.values_mut().find(|n| n.inputs.contains_key("steps")) {
        n.inputs.insert("steps".into(), serde_json::json!(12));
    }
    own.push(turbo);

    let local = |mut w: comfy_core::types::Workflow, id: &str, name: &str, source| {
        w.id = id.into();
        w.name = name.into();
        w.source = source;
        w.server_file = None;
        w.synced_hash = None;
        w
    };
    own.push(local(
        anima.clone(),
        "qa-wf-krea",
        "Krea 2 split passes with hires fix and a face detailer for long portrait sessions",
        WorkflowSource::Imported,
    ));

    own.push(local(anima.clone(), "qa-wf-recipe", "Soft window light portrait", WorkflowSource::Preset));

    let mut inks = local(anima.clone(), "qa-wf-inks", "Comic panel inks", WorkflowSource::Imported);
    if let Some(node) = inks.prompt.get_mut("6") {
        node.class_type = "ComicInkDecode".into();
    }
    own.push(inks);

    // Only the built-in workflows and these six; the bundled Anima starter would make a
    // seventh of the person's own.
    s.workflows.retain(|w| w.source == WorkflowSource::Starter);
    let names: Vec<String> = own.iter().map(|w| w.name.clone()).collect();
    s.workflows.extend(own);
    s.graph_revision = s.graph_revision.wrapping_add(1);
    s.quick_pins = vec!["qa-wf-eros".into(), "qa-wf-bunny".into()];
    s.select_workflow("qa-wf-eros");

    // One cover take for each of the first five; Comic panel inks has none yet.
    let made: Vec<GenerationResult> = names
        .iter()
        .take(5)
        .enumerate()
        .map(|(n, name)| {
            let size = if n % 2 == 0 { (1248, 1824) } else { (1824, 1248) };
            let pid = format!("qa-wf-{n}");
            fixture_take(s, &base, (&format!("qa|wf-{n}|9|/{pid}.png"), &pid), name, size, n)
        })
        .collect();
    s.results.clear();
    for r in made.into_iter().rev() {
        s.results.push(Arc::new(r));
    }
    s.invalidate_takes();
    saved_profile(s);
    s.page = Page::Workflows;
}
