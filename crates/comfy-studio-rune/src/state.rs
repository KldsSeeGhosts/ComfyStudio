use crate::actions::demo_steps;
use crate::settings::{AppSettings, SavedProfile, ServerProfile};
use crate::theme::AppearanceMode;
use comfy_core::capabilities::*;
use comfy_core::client::{
    ComfyClient, HELPER_DELETE_ROUTE, ServiceOutcome, TAG_CSV_ROUTE, check_port,
    read_local_launcher_log_tail, server_service, server_url, spawn_socket_listener,
};
use comfy_core::demo::{
    DEMO_SERVER, demo_definitions, demo_results, demo_stats, demo_tags, procedural_artwork_rgba,
};
use comfy_core::server_files::{
    RECIPE_DIR, WORKFLOW_DIR, backup_path, build_recipe_file, safe_name, userdata_route,
    workflow_from_recipe,
};
use comfy_core::tags::{
    Suggestion, Tag, TagStyle, insert_tag, parse_tag_csv, search_tags, token_at, used_tags,
};
use comfy_core::types::{
    ConnectionProfile, ConnectionState, GenerationResult, NodeDefinitions, OutputMode,
    PreviewMethod, SeedMode, ServerStats, ServiceState, SocketEvent, Workflow, WorkflowSource,
};
use comfy_core::types::{MediaKind, Project, Prompt};
use comfy_core::workflows::{
    add_lora, anime_lora_workflow, apply_output_mode_owned, bypass_nodes, has_unsaved_edits,
    hash_workflow_state, import_workflow, negative_prompt_text, patch_editor_graph,
    primary_prompt_target, prompt_text, remove_lora, results_from_history, run_prompt,
    starter_workflow, with_input,
};
use rune::{Image, ImageCache, Live, TextEdit, Waker};
use rune_kit::PaneState;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Studio,
    Gallery,
    Workflows,
    Manager,
    Server,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceMode {
    App,
    Graph,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManagerSection {
    Extensions,
    Models,
    Snapshots,
    Terminal,
}

#[derive(Clone, Debug)]
pub struct ExtensionPack {
    pub id: &'static str,
    pub name: &'static str,
    pub author: &'static str,
    pub version: &'static str,
    pub summary: &'static str,
    pub installed: bool,
    pub update_available: bool,
}

#[derive(Clone, Debug)]
pub struct EnvironmentSnapshot {
    pub id: String,
    pub label: String,
    pub created: String,
    pub comfy_version: String,
    pub node_packs: usize,
    pub active: bool,
}

#[derive(Clone, Debug, Default)]
pub struct QueuedJob {
    pub prompt_id: String,
    pub workflow_name: String,
    pub summary: String,
    pub running: bool,
    pub action: ActionKind,
    pub parent: Option<String>,
    pub project: String,
    pub prompt: Prompt,
}

#[derive(Clone, Debug)]
pub enum ActiveRunPhase {
    Idle,
    Running {
        prompt_id: String,
        step: u32,
        max_steps: u32,
        node_id: Option<String>,
        started_at: f64,
    },
    Done {
        duration_secs: f64,
    },
    Failed {
        message: String,
    },
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GalleryFilter {
    All,
    Favorites,
    Temp,
    Saved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveMode {
    UpdateWorkflow,
    NewWorkflow,
    Recipe,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchMode {
    Queue,
    Latent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeTone {
    Info,
    Success,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoticeAction {
    OpenWorkflows,
    RetryConnect,
    OpenServer,
    ViewLogs,
    OpenGallery,
}

#[derive(Clone, Debug)]
pub struct NoticeToast {
    pub id: u64,
    pub tone: NoticeTone,
    pub message: String,
    pub action: Option<(String, NoticeAction)>,
    pub expires_at: Option<f64>,
}

const MAX_VISIBLE_TOASTS: usize = 4;

fn toast_ttl_secs(tone: NoticeTone, has_action: bool) -> f64 {
    match tone {
        NoticeTone::Error => {
            if has_action {
                10.0
            } else {
                8.0
            }
        }
        NoticeTone::Info | NoticeTone::Success => {
            if has_action {
                6.0
            } else {
                4.0
            }
        }
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}...", head.trim_end())
    } else {
        head
    }
}

/// Turn raw ComfyUI JSON error payloads into a short, readable message for toasts and banners.
pub(crate) fn format_error_message(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('{')
        && let Ok(val) = serde_json::from_str::<Value>(trimmed)
    {
        let err_msg = val
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let err_details = val
            .get("error")
            .and_then(|e| e.get("details"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let node_err = val
            .get("node_errors")
            .and_then(Value::as_object)
            .and_then(|map| {
                map.values().find_map(|entry| {
                    let class = entry
                        .get("class_type")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let first = entry.get("errors").and_then(Value::as_array)?.first()?;
                    let msg = first
                        .get("message")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let details = first
                        .get("details")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let body = match (msg, details) {
                        (Some(m), Some(d)) if d != m => format!("{m}: {d}"),
                        (Some(m), _) => m.to_string(),
                        (None, Some(d)) => d.to_string(),
                        (None, None) => return None,
                    };
                    Some(match class {
                        Some(c) => format!("{c}: {body}"),
                        None => body,
                    })
                })
            });

        let summary = if let Some(node_detail) = node_err {
            node_detail
        } else {
            match (err_msg, err_details) {
                (Some(m), Some(d)) if d != m => format!("{m}: {d}"),
                (Some(m), _) => m.to_string(),
                (None, Some(d)) => d.to_string(),
                (None, None) => val
                    .get("message")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| trimmed.to_string()),
            }
        };
        return truncate_chars(&summary, 220);
    }
    truncate_chars(trimmed, 240)
}

pub enum WorkerMessage {
    DemoPixels(String, Option<usize>, Image),
    SourcePrepared(String, Result<String, String>),
    SourceRejected(crate::source::Retry),
    StatsRefreshed(ServerStats),
    AssetFailed(String, String),
    ClipReady(String, Result<PathBuf, String>),
    ProjectsLoaded(Result<Vec<Project>, String>),
    Connected {
        stats: ServerStats,
        definitions: NodeDefinitions,
        results: Vec<GenerationResult>,
        helper_installed: bool,
    },
    ConnectFailed(String),
    PortStatus(bool),
    TagsLoaded(Vec<Tag>),
    WorkflowsLoaded {
        server: String,
        workflows: Vec<Workflow>,
        announce: bool,
    },
    ModelsLoaded {
        folders: Vec<String>,
        folder: String,
        files: Vec<String>,
    },
    Socket(SocketEvent),
    HistoryResults(Vec<GenerationResult>),
    PromptSubmitFailed {
        prompt_id: String,
        message: String,
    },
    AssetReady {
        result_id: String,
        image: Image,
        _permit: tokio::sync::OwnedSemaphorePermit,
    },
    ServiceStatus {
        request: u64,
        result: Result<String, String>,
    },
    LauncherFailed {
        request: u64,
        error: String,
    },
    SavedMessage(String),
    ErrorMessage(String),
    ResultDeleted {
        result_id: String,
        result: Result<(), String>,
    },
    /// Wraps a server-scoped worker message with the connection generation that spawned it.
    Scoped(u64, Box<WorkerMessage>),
    #[allow(dead_code)]
    ImageUploaded {
        node_id: String,
        key: String,
        result: Result<String, String>,
    },
}

/// Where a typed number goes: one input of one node, kept inside its bounds.
#[derive(Clone, Debug, PartialEq)]
pub struct NumberTarget {
    /// The control id, so the view knows which field is in edit mode.
    pub id: String,
    pub node_id: String,
    pub key: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub integer: bool,
}

pub struct StudioApp {
    pub sources: crate::source::Sources,
    pub action: ActionKind,
    pub source: Option<String>,
    pub drafts: HashMap<ActionKind, String>,
    pub action_workflows: BTreeMap<ActionKind, String>,
    pub workflow_actions: Overrides,
    pub run_on_press: bool,
    pub vary_count: u32,
    pub active_project: String,
    pub projects: Vec<Project>,
    pub project_writer: Option<crate::projects::Writer>,
    pub projects_loaded: bool,
    pub clip_paths: HashMap<String, PathBuf>,
    pub players: HashMap<String, rune::Player>,
    pub player_order: std::collections::VecDeque<String>,
    pub missing_files: HashSet<String>,
    pub all_model_files: bool,
    pub alt_held: bool,
    pub demo_art: HashMap<String, comfy_core::demo::DemoArt>,
    pub demo_frames: HashMap<String, (usize, Image)>,
    pub demo_pending: HashSet<(String, Option<usize>)>,
    pub playing_demo: Option<f64>,
    pub demo_group: Vec<String>,
    pub autoplay_clip: Option<String>,
    pub focus_composer: bool,
    pub clock: f64,
    pub reduced_motion: std::cell::Cell<bool>,
    pub demo_frame: usize,
    pub project_open: bool,
    pub project_rename: Option<String>,
    pub project_edit: TextEdit,
    pub compare_view: Option<crate::compare::CompareView>,
    pub feed_favorites: bool,
    pub tile_menu: Option<String>,
    pub icon_sheet: bool,
    pub route_cache: std::cell::RefCell<HashMap<String, crate::actions::CachedRoute>>,
    pub choice_cache: std::cell::RefCell<crate::actions::Choices>,
    pub page: Page,
    pub workspace_mode: WorkspaceMode,
    pub manager_section: ManagerSection,
    pub appearance: AppearanceMode,
    pub scene_theme_override: bool,

    pub sidebar: PaneState,
    pub inspector: PaneState,

    pub demo_mode: bool,
    pub profile: ConnectionProfile,
    pub connection: ConnectionState,
    pub port_open: Option<bool>,
    pub service_state: ServiceState,
    pub service_message: Option<String>,
    pub helper_installed: bool,
    pub stats: Option<ServerStats>,
    pub definitions: NodeDefinitions,

    pub workflows: Vec<Workflow>,
    pub open_tabs: Vec<String>,
    pub active_workflow_id: String,

    pub prompt_edit: TextEdit,
    pub negative_edit: TextEdit,
    /// The Avoid text the active workflow opened with. The composer's Avoid chip shows a dot
    /// while the field differs from it.
    /// Per-workflow starting Avoid text captured on first load, so the Avoid chip dot
    /// stays accurate across workflow switches.
    pub negative_baselines: HashMap<String, String>,
    pub show_negative: bool,
    pub tag_style: TagStyle,
    pub tags: Vec<Tag>,
    pub tag_index: usize,

    pub seed_mode: SeedMode,
    pub output_mode: OutputMode,
    pub preview_method: PreviewMethod,
    pub live_preview: bool,
    pub auto_queue: bool,
    pub batch_runs: u32,

    pub run_phase: ActiveRunPhase,
    pub queue: Vec<QueuedJob>,
    pub demo_next_tick: Option<f64>,

    pub results: Vec<Arc<GenerationResult>>,
    pub takes_revision: u64,
    pub take_index: crate::take_index::LazyIndex,
    pub graph_revision: u64,
    pub model_revision: u64,
    pub selected_result_id: Option<String>,
    pub favorites: HashSet<String>,

    // Full screen image viewer. While `follow_latest` is on, each new result
    // becomes the selected (and therefore displayed) image, including while the
    // viewer is open during a run.
    pub viewer_fullscreen: bool,
    pub follow_latest: bool,
    /// The detail view's info panel, persisted in settings.
    pub viewer_info_open: bool,

    // Bounded decoded image cache + live preview handle
    pub image_cache: Option<Arc<ImageCache>>,
    pub result_images: HashMap<String, Image>,
    pub image_recency: std::collections::VecDeque<String>,
    pub visible_images: HashSet<String>,
    asset_permits: Arc<tokio::sync::Semaphore>,
    pub live_preview_image: Option<Image>,

    // Interactive Node Graph state (live pan/zoom + node position overrides + selection)
    pub graph_pan: Live<[f32; 2]>,
    pub graph_zoom: Live<f32>,
    pub graph_pan_val: [f32; 2],
    pub graph_zoom_val: f32,
    pub node_offsets: HashMap<String, [f32; 2]>,
    pub drag_start_offset: Option<[f32; 2]>,
    pub selected_node_id: Option<String>,
    pub graph_search: TextEdit,
    pub editing_control_id: Option<String>,

    // Gallery & Library filters
    pub gallery_search: TextEdit,
    pub gallery_favorites_only: bool,
    pub workflow_search: TextEdit,

    // Server, Models, Manager, Snapshots, Terminal
    pub profile_name_edit: TextEdit,
    pub profile_url_edit: TextEdit,
    pub profile_ssh_edit: TextEdit,
    pub profile_service_edit: TextEdit,
    pub model_folders: Vec<String>,
    pub active_model_folder: String,
    pub model_files: Vec<String>,
    pub model_search: TextEdit,
    pub extension_packs: Vec<ExtensionPack>,
    pub snapshots: Vec<EnvironmentSnapshot>,
    pub server_logs: Vec<String>,

    // Popovers, sheets & modals
    pub open_select: Option<String>,
    pub open_chip: Option<String>,
    pub chip_search: TextEdit,
    /// The laid-out width of the prompt composer pill, for narrowing its control row.
    pub composer_width: f32,
    /// "Filter parameters" box at the top of the Controls panel.
    pub controls_filter: TextEdit,
    pub generate_menu_open: bool,
    /// The number field being typed into, and where its value goes on Enter or blur.
    pub number_edit: TextEdit,
    pub number_target: Option<NumberTarget>,
    pub chip_number_edit: TextEdit,
    pub lora_add_open: bool,
    pub tune_drawer_open: bool,
    pub hovered_tune_ctrl: Option<String>,
    pub queue_popover_open: bool,
    pub palette_open: bool,
    pub palette_search: TextEdit,
    pub settings_open: bool,
    pub save_dialog_open: bool,
    pub save_name_edit: TextEdit,
    pub status_banner: Option<String>,

    // Toasts, overlays & transient chrome
    pub toasts: Vec<NoticeToast>,
    next_toast_id: u64,
    pub gallery_filter: GalleryFilter,
    pub gallery_detail_id: Option<String>,
    pub shortcut_sheet_open: bool,
    pub delete_confirm_id: Option<String>,
    pub service_confirm_action: Option<&'static str>,
    pub rename_tab_id: Option<String>,
    pub rename_tab_input: TextEdit,
    pub save_mode: SaveMode,
    pub batch_mode: BatchMode,
    pub server_profiles: Vec<ServerProfile>,
    pub active_profile: usize,
    pub prompt_history: Vec<String>,
    pub prompt_history_index: Option<usize>,
    prompt_history_draft: Option<String>,
    pub asset_fetch_limit: usize,
    fetching_assets: HashSet<String>,
    pub reference_image_uploading: bool,
    pub local_log_lines: Vec<String>,

    // Inspector collapsible sections
    pub section_model_open: bool,
    pub section_loras_open: bool,
    pub section_size_open: bool,
    pub section_sampling_open: bool,
    pub section_pinned_open: bool,
    pub section_all_open: bool,

    // Async runtime bridge
    pub client_id: String,
    pub tokio_rt: Option<Arc<tokio::runtime::Runtime>>,
    pub client: Option<Arc<ComfyClient>>,
    pub waker: Option<Waker>,
    pub rx: Option<mpsc::Receiver<WorkerMessage>>,
    pub tx: Option<mpsc::Sender<WorkerMessage>>,
    pub socket_task: Option<tokio::task::JoinHandle<()>>,

    // Persistence & reconnect state
    pub last_saved_settings: Option<AppSettings>,
    pub preferences_dirty: bool,
    tag_suggestions: std::cell::RefCell<Option<(String, usize, std::rc::Rc<[Suggestion]>)>>,
    /// The prompt text Esc closed the tag suggestions for. Typing brings them back.
    pub tags_hidden_for: Option<String>,
    pub last_demo_mode: bool,
    pub reconnect_at: Option<f64>,
    /// While set, failed connects retry every few seconds until this time. Only Start and
    /// Restart open it, so an offline server is tried once and then left alone.
    pub retry_until: Option<f64>,
    service_request: u64,
    pub connection_gen: u64,
    pub(crate) settings_path_override: Option<PathBuf>,
    /// False for headless `--scene` renders: they use demo fixtures and never
    /// read or write the user's settings file.
    pub(crate) persist_settings: bool,
}

const DEMO_FAVORITE_ID: &str = "demo|run-04|7|/courtyard_dusk_0004.png";
const STARTUP_WINDOW: Duration = Duration::from_secs(120);

fn demo_model_folders() -> Vec<String> {
    vec![
        "checkpoints".into(),
        "loras".into(),
        "vae".into(),
        "clip".into(),
        "controlnet".into(),
    ]
}

fn demo_model_files() -> Vec<String> {
    vec![
        "sd_xl_base_1.0.safetensors".into(),
        "anima_xl_v4.safetensors".into(),
        "flux1_dev_fp8.safetensors".into(),
    ]
}

fn demo_extension_packs() -> Vec<ExtensionPack> {
    vec![
        ExtensionPack {
            id: "comfy-studio-files",
            name: "Comfy Studio File Helper",
            author: "ComfyStudio",
            version: "0.2.0",
            summary: "Safe allowlisted output/temp media deletion and status check.",
            installed: true,
            update_available: false,
        },
        ExtensionPack {
            id: "comfyui-autocomplete-plus",
            name: "Autocomplete-Plus (Danbooru CSV)",
            author: "Auxiliary",
            version: "1.4.2",
            summary: "Serves Danbooru base tag CSV for instant prompt completions.",
            installed: true,
            update_available: false,
        },
        ExtensionPack {
            id: "comfyui-manager",
            name: "ComfyUI-Manager V4",
            author: "Comfy-Org",
            version: "4.2.2",
            summary: "Registry package installer, node dependency resolver, and snapshots.",
            installed: true,
            update_available: true,
        },
        ExtensionPack {
            id: "comfyui-impact-pack",
            name: "ComfyUI Impact Pack",
            author: "ltdrdata",
            version: "8.8.1",
            summary: "Detailers, SAM segmentation, and regional conditioning nodes.",
            installed: false,
            update_available: false,
        },
    ]
}

fn demo_snapshots() -> Vec<EnvironmentSnapshot> {
    vec![
        EnvironmentSnapshot {
            id: "snap-2026-11-14".into(),
            label: "Pre-Flux upgrade baseline".into(),
            created: "2026-11-14 19:20".into(),
            comfy_version: "0.45.0".into(),
            node_packs: 14,
            active: true,
        },
        EnvironmentSnapshot {
            id: "snap-2026-10-29".into(),
            label: "Stable SDXL + Anima".into(),
            created: "2026-10-29 11:05".into(),
            comfy_version: "0.40.0".into(),
            node_packs: 12,
            active: false,
        },
    ]
}

fn demo_server_logs() -> Vec<String> {
    vec![
        "[ComfyUI 0.45.0] Total VRAM 24564 MB, total RAM 65536 MB".into(),
        "[ComfyUI] pytorch version: 2.6.0+cu126, xformers & sdpa enabled".into(),
        "[ComfyUI-Manager] V4.2.2 registry channel ready (local + tailnet)".into(),
        "[comfy-studio-files] Registered GET /comfy-studio/status, POST /comfy-studio/delete"
            .into(),
        "[Server] Starting server at http://0.0.0.0:8188 (preview-method: auto)".into(),
    ]
}

fn civil_from_days(days_since_epoch: i64) -> (i32, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year as i32, m as u32, d as u32)
}

fn format_utc_timestamps(dur: Duration) -> (String, String) {
    let secs = dur.as_secs();
    let millis = dur.subsec_millis();
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
    let (year, month, day) = civil_from_days(days);
    let iso = format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}Z");
    let compact = format!("{year:04}{month:02}{day:02}-{hour:02}{min:02}{sec:02}-{millis:03}");
    (iso, compact)
}

fn utc_timestamp_now() -> (String, String) {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format_utc_timestamps(dur)
}

impl StudioApp {
    pub fn init() -> Self {
        let headless_scene = cfg!(test) || std::env::args().any(|a| a == "--scene");
        if headless_scene {
            let mut app = Self::init_with_settings(AppSettings {
                demo_mode: true,
                ..AppSettings::default()
            });
            app.persist_settings = false;
            app.scene_theme_override = std::env::args_os().any(|a| a == "--theme");
            return app;
        }
        Self::init_with_settings(AppSettings::load())
    }

    pub(crate) fn init_with_settings(settings: AppSettings) -> Self {
        let wf1 = starter_workflow();
        let wf2 = anime_lora_workflow();
        let active_id = wf1.id.clone();
        let open_tabs = vec![wf1.id.clone(), wf2.id.clone()];
        let initial_prompt = prompt_text(&wf1.prompt);
        let initial_neg = negative_prompt_text(&wf1.prompt)
            .map(|(_, _, t)| t)
            .unwrap_or_default();

        let demo = settings.demo_mode;
        let results = if demo { demo_results() } else { Vec::new() };
        let selected_result_id = results.first().map(|r| r.id.clone());

        let profile = ConnectionProfile {
            id: "default".into(),
            name: settings.profile.name.clone(),
            url: settings.profile.url.clone(),
            ssh: settings.profile.ssh.clone(),
            service: settings.profile.service.clone(),
            launch_args: vec![
                "--preview-method".into(),
                "auto".into(),
                "--enable-manager".into(),
            ],
        };

        let mut sidebar = PaneState::new(236.0).range(180.0, 340.0);
        // The drawer starts closed on every launch. The saved field stays readable so older
        // settings files keep parsing.
        sidebar.set_open(false);
        let mut inspector = PaneState::new(308.0).range(250.0, 420.0);
        inspector.set_open(settings.inspector_open);

        let mut favorites: HashSet<String> = settings.favorites.iter().cloned().collect();
        if demo && favorites.is_empty() {
            favorites.insert(DEMO_FAVORITE_ID.to_string());
        }

        let gallery_filter = match settings.gallery_filter.trim().to_ascii_lowercase().as_str() {
            "favorites" => GalleryFilter::Favorites,
            "temp" => GalleryFilter::Temp,
            "saved" => GalleryFilter::Saved,
            _ => GalleryFilter::All,
        };
        let batch_mode = match settings.batch_mode.trim().to_ascii_lowercase().as_str() {
            "latent" => BatchMode::Latent,
            _ => BatchMode::Queue,
        };
        let tag_style = match settings.tag_style.trim().to_ascii_lowercase().as_str() {
            "underscores" | "underscore" => TagStyle::Underscores,
            _ => TagStyle::Spaces,
        };
        let server_profiles = if settings.server_profiles.is_empty() {
            vec![ServerProfile {
                name: settings.profile.name.clone(),
                url: settings.profile.url.clone(),
                ssh_host: settings.profile.ssh.clone(),
                service: settings.profile.service.clone(),
            }]
        } else {
            settings.server_profiles.clone()
        };
        let active_profile = settings
            .active_profile
            .min(server_profiles.len().saturating_sub(1));
        let batch_runs = settings.image_count.max(1);

        Self {
            page: Page::Studio,
            sources: Default::default(),
            workspace_mode: WorkspaceMode::App,
            manager_section: ManagerSection::Extensions,
            appearance: settings.appearance,
            scene_theme_override: false,

            sidebar,
            inspector,

            demo_mode: demo,
            profile_name_edit: TextEdit::new(profile.name.clone()),
            profile_url_edit: TextEdit::new(profile.url.clone()),
            profile_ssh_edit: TextEdit::new(profile.ssh.clone()),
            profile_service_edit: TextEdit::new(profile.service.clone()),
            profile,
            connection: if demo {
                ConnectionState::Connected
            } else {
                ConnectionState::Connecting
            },
            port_open: if demo { Some(true) } else { None },
            service_state: if demo {
                ServiceState::Active
            } else {
                ServiceState::Unset
            },
            service_message: None,
            helper_installed: demo,
            stats: if demo { Some(demo_stats()) } else { None },
            definitions: if demo {
                demo_definitions()
            } else {
                NodeDefinitions::new()
            },

            workflows: comfy_core::workflows::starter_workflows()
                .into_iter()
                .chain([wf2])
                .collect(),
            action: Default::default(),
            source: None,
            drafts: HashMap::new(),
            action_workflows: settings.action_workflows.clone(),
            clip_paths: Default::default(),
            players: Default::default(),
            player_order: Default::default(),
            missing_files: Default::default(),
            all_model_files: false,
            alt_held: false,
            demo_art: Default::default(),
            demo_frames: Default::default(),
            demo_pending: Default::default(),
            playing_demo: None,
            demo_frame: 0,
            demo_group: vec![],
            autoplay_clip: None,
            focus_composer: false,
            clock: 0.,
            reduced_motion: Default::default(),
            workflow_actions: settings.workflow_actions.clone(),
            run_on_press: settings.run_on_press,
            vary_count: settings.vary_count,
            active_project: settings.active_project.clone(),
            projects: vec![crate::projects::main_project(if demo {
                DEMO_SERVER
            } else {
                &settings.profile.url
            })],
            project_open: false,
            project_rename: None,
            project_edit: TextEdit::new(""),
            compare_view: None,
            feed_favorites: false,
            tile_menu: None,
            icon_sheet: false,
            route_cache: Default::default(),
            choice_cache: Default::default(),
            project_writer: None,
            projects_loaded: false,
            open_tabs,
            active_workflow_id: active_id.clone(),

            prompt_edit: TextEdit::new(initial_prompt),
            negative_baselines: HashMap::from([(active_id, initial_neg.clone())]),
            negative_edit: TextEdit::new(initial_neg),
            show_negative: settings.show_negative,
            viewer_info_open: settings.viewer_info_open,
            tag_style,
            tags: if demo { demo_tags() } else { Vec::new() },
            tag_index: 0,

            seed_mode: settings.seed_mode,
            output_mode: settings.output_mode,
            preview_method: settings.preview_method,
            live_preview: settings.live_preview,
            auto_queue: false,
            batch_runs,

            run_phase: ActiveRunPhase::Idle,
            queue: Vec::new(),
            demo_next_tick: None,

            results: results.into_iter().map(Arc::new).collect(),
            takes_revision: 0,
            take_index: Default::default(),
            graph_revision: 0,
            model_revision: 0,
            selected_result_id,
            favorites,
            viewer_fullscreen: false,
            follow_latest: true,

            image_cache: None,
            result_images: HashMap::new(),
            image_recency: Default::default(),
            visible_images: Default::default(),
            asset_permits: Arc::new(tokio::sync::Semaphore::new(4)),
            live_preview_image: None,

            graph_pan: Live::new([24.0, 24.0]),
            graph_zoom: Live::new(1.0),
            graph_pan_val: [24.0, 24.0],
            graph_zoom_val: 1.0,
            node_offsets: HashMap::new(),
            drag_start_offset: None,
            selected_node_id: Some("5".into()),
            graph_search: TextEdit::new(""),
            editing_control_id: None,

            gallery_search: TextEdit::new(""),
            gallery_favorites_only: false,
            workflow_search: TextEdit::new(""),

            model_folders: if demo {
                demo_model_folders()
            } else {
                Vec::new()
            },
            active_model_folder: if demo {
                "checkpoints".into()
            } else {
                String::new()
            },
            model_files: if demo { demo_model_files() } else { Vec::new() },
            model_search: TextEdit::new(""),
            extension_packs: if demo {
                demo_extension_packs()
            } else {
                Vec::new()
            },
            snapshots: if demo { demo_snapshots() } else { Vec::new() },
            server_logs: if demo { demo_server_logs() } else { Vec::new() },

            open_select: None,
            open_chip: None,
            chip_search: TextEdit::new(""),
            composer_width: 0.0,
            controls_filter: TextEdit::new(""),
            generate_menu_open: false,
            number_edit: TextEdit::new(""),
            number_target: None,
            chip_number_edit: TextEdit::new(""),
            lora_add_open: false,
            tune_drawer_open: false,
            hovered_tune_ctrl: None,
            queue_popover_open: false,
            palette_open: false,
            palette_search: TextEdit::new(""),
            settings_open: false,
            save_dialog_open: false,
            save_name_edit: TextEdit::new("SDXL Studio recipe"),
            status_banner: None,

            toasts: Vec::new(),
            next_toast_id: 1,
            gallery_filter,
            gallery_detail_id: None,
            shortcut_sheet_open: false,
            delete_confirm_id: None,
            service_confirm_action: None,
            rename_tab_id: None,
            rename_tab_input: TextEdit::new(""),
            save_mode: SaveMode::Recipe,
            batch_mode,
            server_profiles,
            active_profile,
            prompt_history: settings.prompt_history.clone(),
            prompt_history_index: None,
            prompt_history_draft: None,
            asset_fetch_limit: 24,
            fetching_assets: HashSet::new(),
            reference_image_uploading: false,
            local_log_lines: Vec::new(),

            section_model_open: true,
            section_loras_open: true,
            section_size_open: true,
            section_sampling_open: true,
            section_pinned_open: true,
            section_all_open: false,

            client_id: Uuid::new_v4().to_string(),
            tokio_rt: None,
            client: None,
            waker: None,
            rx: None,
            tx: None,
            socket_task: None,

            last_saved_settings: Some(settings),
            preferences_dirty: false,
            tag_suggestions: Default::default(),
            tags_hidden_for: None,
            last_demo_mode: demo,
            reconnect_at: None,
            retry_until: None,
            service_request: 0,
            connection_gen: 1,
            settings_path_override: None,
            persist_settings: true,
        }
    }

    pub fn setup_runtime(&mut self, waker: Waker) {
        let cache = ImageCache::new(waker.clone());
        self.image_cache = Some(Arc::new(cache));

        let (tx, rx) = mpsc::channel();
        if self.persist_settings
            && let Some(dir) = self.projects_dir()
        {
            self.project_writer = Some(crate::projects::writer(dir, tx.clone(), waker.clone()));
        }
        self.tx = Some(tx);
        self.rx = Some(rx);
        self.waker = Some(waker);

        if let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
        {
            self.tokio_rt = Some(Arc::new(rt));
        }
        if let Ok(client) = ComfyClient::new() {
            self.client = Some(Arc::new(client));
        }

        if self.demo_mode {
            self.load_demo_art();
        } else {
            self.connect_live_server();
        }
    }

    pub fn settings_snapshot(&self) -> AppSettings {
        AppSettings {
            active_project: self.active_project.clone(),
            action_workflows: self.action_workflows.clone(),
            workflow_actions: self.workflow_actions.clone(),
            vary_count: self.vary_count,
            run_on_press: self.run_on_press,
            profile: SavedProfile {
                name: self.profile.name.clone(),
                url: self.profile.url.clone(),
                ssh: self.profile.ssh.clone(),
                service: self.profile.service.clone(),
            },
            demo_mode: self.demo_mode,
            appearance: self.appearance,
            seed_mode: self.seed_mode,
            output_mode: self.output_mode,
            preview_method: self.preview_method,
            live_preview: self.live_preview,
            favorites: self
                .favorites
                .iter()
                .filter(|id| !id.starts_with("demo|"))
                .cloned()
                .collect::<BTreeSet<_>>(),
            sidebar_open: self.sidebar.is_open(),
            inspector_open: self.inspector.is_open(),
            tag_style: match self.tag_style {
                TagStyle::Spaces => "spaces",
                TagStyle::Underscores => "underscores",
            }
            .to_string(),
            gallery_filter: match self.gallery_filter {
                GalleryFilter::All => "all",
                GalleryFilter::Favorites => "favorites",
                GalleryFilter::Temp => "temp",
                GalleryFilter::Saved => "saved",
            }
            .to_string(),
            image_count: self.batch_runs,
            batch_mode: match self.batch_mode {
                BatchMode::Queue => "queue",
                BatchMode::Latent => "latent",
            }
            .to_string(),
            show_negative: self.show_negative,
            viewer_info_open: self.viewer_info_open,
            server_profiles: self.server_profiles.clone(),
            active_profile: self.active_profile,
            prompt_history: self.prompt_history.clone(),
        }
    }

    pub fn save_settings(&mut self) {
        self.preferences_dirty = false;
        let snap = self.settings_snapshot();
        if !self.persist_settings {
            self.last_saved_settings = Some(snap);
            return;
        }
        if let Some(ref path) = self.settings_path_override {
            let _ = snap.save_to_path(path);
        } else {
            #[cfg(not(test))]
            {
                let _ = snap.save();
            }
        }
        self.last_saved_settings = Some(snap);
    }

    pub fn enter_demo(&mut self) {
        self.tag_suggestions.get_mut().take();
        self.demo_pending.clear();
        self.stop_playback();
        self.missing_files.clear();
        self.clip_paths.clear();
        self.players.clear();
        self.player_order.clear();
        self.projects = vec![crate::projects::main_project(DEMO_SERVER)];
        self.active_project = "default".into();
        self.projects_loaded = false;
        self.action = ActionKind::Create;
        self.source = None;
        self.compare_view = None;
        self.route_cache.get_mut().clear();
        if let Some(old) = self.socket_task.take() {
            old.abort();
        }
        self.connection_gen = self.connection_gen.wrapping_add(1).max(1);
        self.sources = Default::default();
        self.demo_mode = true;
        self.last_demo_mode = true;
        self.reconnect_at = None;
        self.retry_until = None;
        self.service_request += 1;
        self.connection = ConnectionState::Connected;
        self.port_open = Some(true);
        self.service_state = ServiceState::Active;
        self.service_message = None;
        self.helper_installed = true;
        self.status_banner = None;
        self.stats = Some(demo_stats());
        self.definitions = demo_definitions();
        self.tags = demo_tags();
        self.queue.clear();
        self.run_phase = ActiveRunPhase::Idle;
        self.demo_next_tick = None;
        self.live_preview_image = None;

        self.results = demo_results().into_iter().map(Arc::new).collect();
        self.invalidate_takes();
        self.selected_result_id = self.results.first().map(|r| r.id.clone());
        self.result_images.clear();
        self.image_recency.clear();
        self.visible_images.clear();
        self.load_demo_art();
        if self.favorites.is_empty() {
            self.favorites.insert(DEMO_FAVORITE_ID.to_string());
        }

        self.model_folders = demo_model_folders();
        self.active_model_folder = "checkpoints".into();
        self.model_files = demo_model_files();
        self.extension_packs = demo_extension_packs();
        self.snapshots = demo_snapshots();
        self.server_logs = demo_server_logs();
        self.save_settings();
    }

    pub fn leave_demo(&mut self) {
        self.demo_mode = false;
        self.last_demo_mode = false;
        self.reconnect_at = None;
        self.clear_server_state();
        self.favorites.retain(|id| !id.starts_with("demo|"));

        self.connect_live_server();
    }

    /// Drop server-scoped results, queue, workflows and metadata so switching servers
    /// cannot leak stale data or route mutations to the wrong host.
    fn clear_server_state(&mut self) {
        self.demo_pending.clear();
        self.tag_suggestions.get_mut().take();
        self.invalidate_takes();
        self.missing_files.clear();
        self.demo_art.clear();
        self.demo_frames.clear();
        self.playing_demo = None;
        self.demo_frame = 0;
        self.demo_group.clear();
        self.autoplay_clip = None;
        self.focus_composer = false;
        self.clip_paths.clear();
        self.players.clear();
        self.player_order.clear();
        self.projects = vec![crate::projects::main_project(&self.profile.url)];
        self.active_project = "default".into();
        self.projects_loaded = false;
        self.source = None;
        self.action = ActionKind::Create;
        self.compare_view = None;
        self.route_cache.get_mut().clear();
        self.results.clear();
        self.selected_result_id = None;
        self.result_images.clear();
        self.image_recency.clear();
        self.visible_images.clear();
        self.asset_fetch_limit = 24;
        self.fetching_assets.clear();
        self.live_preview_image = None;
        self.queue.clear();
        self.run_phase = ActiveRunPhase::Idle;
        self.demo_next_tick = None;
        self.stats = None;
        self.definitions.clear();
        self.tags.clear();
        self.model_folders.clear();
        self.active_model_folder.clear();
        self.model_files.clear();
        self.extension_packs.clear();
        self.snapshots.clear();
        self.server_logs.clear();
        self.helper_installed = false;
        self.port_open = None;
        self.service_state = ServiceState::Unset;
        self.service_message = None;
        self.delete_confirm_id = None;
        self.service_confirm_action = None;

        self.workflows
            .retain(|w| w.server.is_none() && w.source != WorkflowSource::Server);
        if self.workflows.is_empty() {
            self.workflows.push(starter_workflow());
        }
        self.open_tabs
            .retain(|id| self.workflows.iter().any(|w| &w.id == id));
        if !self
            .workflows
            .iter()
            .any(|w| w.id == self.active_workflow_id)
        {
            if let Some(first_id) = self.workflows.first().map(|w| w.id.clone()) {
                self.select_workflow(&first_id);
            }
        }
    }

    pub fn active_workflow(&self) -> Option<&Workflow> {
        self.workflows
            .iter()
            .find(|w| w.id == self.active_workflow_id)
    }

    pub fn active_workflow_mut(&mut self) -> Option<&mut Workflow> {
        self.graph_revision += 1;
        self.route_cache.get_mut().remove(&self.active_workflow_id);
        self.workflows
            .iter_mut()
            .find(|w| w.id == self.active_workflow_id)
    }

    /// Add a freshly generated result at the front of the list. When
    /// `follow_latest` is on it becomes the selected image, so the main well
    /// and the full screen viewer both switch to it.
    pub fn push_new_result(&mut self, res: GenerationResult) {
        if self.results.iter().any(|r| r.id == res.id) {
            return;
        }
        let id = res.id.clone();
        let visible = res.project.as_deref().unwrap_or("default") == self.active_project;
        self.results.insert(0, Arc::new(res));
        self.invalidate_takes();
        if visible && (self.follow_latest || self.selected_result_id.is_none()) {
            self.selected_result_id = Some(id);
        }
    }

    /// Select a result by hand. Picking anything but the newest image stops
    /// following; picking the newest resumes it.
    pub fn select_result(&mut self, id: &str) {
        let latest = self.feed_results().next().map(|r| r.id.as_str()) == Some(id);
        self.follow_latest = latest;
        self.selected_result_id = Some(id.to_string());
        self.ensure_result_asset_loaded(id);
    }

    pub fn select_workflow(&mut self, workflow_id: &str) {
        if self.active_workflow_id != workflow_id {
            self.change_source_intent();
        }
        let Some(wf) = self.workflows.iter().find(|w| w.id == workflow_id) else {
            return;
        };
        if !self.open_tabs.iter().any(|id| id == workflow_id) {
            self.open_tabs.push(workflow_id.to_string());
        }
        self.active_workflow_id = workflow_id.to_string();
        self.prompt_edit.replace_text(&prompt_text(&wf.prompt));
        let neg = negative_prompt_text(&wf.prompt)
            .map(|(_, _, t)| t)
            .unwrap_or_default();
        self.negative_edit.replace_text(&neg);
        self.negative_baselines
            .entry(workflow_id.to_string())
            .or_insert(neg);
        self.save_name_edit
            .replace_text(&format!("{} recipe", wf.name));
        self.editing_control_id = None;
        if self.source.is_some() {
            self.prepare_source(false);
        }
    }

    pub fn close_tab(&mut self, workflow_id: &str) {
        if self.open_tabs.len() <= 1 {
            return;
        }
        if let Some(pos) = self.open_tabs.iter().position(|id| id == workflow_id) {
            self.open_tabs.remove(pos);
            if self.active_workflow_id == workflow_id {
                let next_idx = pos.min(self.open_tabs.len() - 1);
                let next_id = self.open_tabs[next_idx].clone();
                self.select_workflow(&next_id);
            }
        }
    }

    pub fn new_workflow_tab(&mut self) {
        let mut wf = starter_workflow();
        wf.id = Uuid::new_v4().to_string();
        wf.name = format!("Untitled {}", self.workflows.len() + 1);
        let id = wf.id.clone();
        self.workflows.push(wf);
        self.open_tabs.push(id.clone());
        self.select_workflow(&id);
        self.page = Page::Studio;
    }

    /// Whether the Avoid field differs from the text the workflow first opened with.
    pub fn negative_changed(&self) -> bool {
        let baseline = self
            .negative_baselines
            .get(&self.active_workflow_id)
            .map(String::as_str)
            .unwrap_or("");
        self.negative_edit.text.trim() != baseline.trim()
    }

    pub fn sync_prompt_edits_to_workflow(&mut self) {
        let pos_text = self.prompt_edit.text.clone();
        let neg_text = self.negative_edit.text.clone();
        if let Some(wf) = self.active_workflow_mut() {
            if let Some((nid, key, _)) = primary_prompt_target(&wf.prompt) {
                if let Some(n) = wf.prompt.get_mut(&nid) {
                    n.inputs.insert(key, pos_text.into());
                }
            }
            if let Some((nid, key, _)) = negative_prompt_text(&wf.prompt) {
                if let Some(n) = wf.prompt.get_mut(&nid) {
                    n.inputs.insert(key, neg_text.into());
                }
            }
        }
    }

    pub fn current_tag_suggestions(&self) -> std::rc::Rc<[Suggestion]> {
        if !self.prompt_edit.focused
            || self.tags_hidden_for.as_deref() == Some(self.prompt_edit.text.as_str())
        {
            return Default::default();
        }
        let caret = self.prompt_edit.focus.min(self.prompt_edit.text.len());
        let mut cache = self.tag_suggestions.borrow_mut();
        if let Some((text, pos, items)) = cache.as_ref()
            && *text == self.prompt_edit.text
            && *pos == caret
        {
            return items.clone();
        }
        let items: std::rc::Rc<[Suggestion]> = token_at(&self.prompt_edit.text, caret)
            .map(|t| search_tags(&self.tags, &t.query, 6, &used_tags(&self.prompt_edit.text)))
            .unwrap_or_default()
            .into();
        *cache = Some((self.prompt_edit.text.clone(), caret, items.clone()));
        items
    }

    pub fn accept_tag_suggestion(&mut self, index: usize) -> bool {
        let caret = self.prompt_edit.focus.min(self.prompt_edit.text.len());
        let Some(tok) = token_at(&self.prompt_edit.text, caret) else {
            return false;
        };
        let used = used_tags(&self.prompt_edit.text);
        let suggestions = search_tags(&self.tags, &tok.query, 6, &used);
        let Some(chosen) = suggestions.get(index) else {
            return false;
        };
        let (next_text, next_caret) = insert_tag(
            &self.prompt_edit.text,
            &tok,
            &chosen.tag.name,
            self.tag_style,
        );
        self.prompt_edit.replace_text(&next_text);
        self.prompt_edit.focus = next_caret;
        self.prompt_edit.anchor = next_caret;
        self.tag_index = 0;
        self.sync_prompt_edits_to_workflow();
        true
    }

    pub fn update_control_value(&mut self, node_id: &str, key: &str, value: Value) {
        if let Some(n) = self
            .active_workflow_mut()
            .and_then(|w| w.prompt.get_mut(node_id))
        {
            n.inputs.insert(key.into(), value);
        }
        if let Some(wf) = self.active_workflow() {
            let p = prompt_text(&wf.prompt);
            if p != self.prompt_edit.text && !self.prompt_edit.focused {
                self.prompt_edit.replace_text(&p);
            }
        }
    }

    pub fn toggle_pin(&mut self, control_id: &str) {
        if let Some(wf) = self.active_workflow_mut() {
            if let Some(pos) = wf.pinned.iter().position(|x| x == control_id) {
                wf.pinned.remove(pos);
            } else {
                wf.pinned.push(control_id.to_string());
            }
        }
    }

    pub fn toggle_node_bypass(&mut self, node_id: &str) {
        if let Some(wf) = self.active_workflow_mut() {
            if let Some(pos) = wf.bypassed.iter().position(|x| x == node_id) {
                wf.bypassed.remove(pos);
            } else {
                wf.bypassed.push(node_id.to_string());
            }
        }
    }

    pub fn add_lora_to_active(&mut self, lora_name: &str) {
        let defs = self.definitions.clone();
        if let Some(wf) = self.active_workflow_mut() {
            match add_lora(&wf.prompt, &defs, lora_name) {
                Ok((next, _)) => {
                    wf.prompt = next;
                    self.status_banner = Some(format!("Added LoRA {lora_name}"));
                }
                Err(err) => self.status_banner = Some(err),
            }
        }
    }

    pub fn remove_lora_from_active(&mut self, node_id: &str) {
        let defs = self.definitions.clone();
        if let Some(wf) = self.active_workflow_mut() {
            match remove_lora(&wf.prompt, node_id, &defs) {
                Ok(next) => {
                    wf.prompt = next;
                    wf.bypassed.retain(|x| x != node_id);
                }
                Err(err) => self.status_banner = Some(err),
            }
        }
    }

    pub fn generate(&mut self, now: f64) {
        let now = now.max(self.clock);
        if self.run_disabled().is_some() {
            return;
        }
        if self
            .source
            .as_ref()
            .and_then(|id| self.take(id))
            .is_some_and(|r| r.input_ref.is_none())
            && self
                .active_workflow()
                .and_then(|w| self.capabilities(w).source_slot)
                .is_some_and(|slot| self.needs_upload(&slot))
        {
            self.prepare_source(true);
            return;
        }
        self.sync_prompt_edits_to_workflow();
        self.record_prompt_history(&self.prompt_edit.text.clone());
        let Some(wf) = self.active_workflow().cloned() else {
            return;
        };
        let Some(wf) = self.build_run(wf) else { return };
        self.submit_run(
            wf,
            self.action,
            self.source.clone(),
            self.seed_mode,
            self.batch_runs.max(1),
            now,
        );
    }

    fn build_run(&self, mut wf: Workflow) -> Option<Workflow> {
        if self.action.needs_source() {
            let id = self.source.as_ref()?;
            let r = self.take(id)?;
            let caps = self.capabilities(&wf);
            let slot = caps.source_slot?;
            let value = if self.needs_upload(&slot) || self.missing_files.contains(id) {
                r.input_ref.clone()
            } else {
                source_value(&r.asset)
            }?;
            wf.prompt
                .get_mut(&slot.node_id)?
                .inputs
                .insert(slot.key, value.into());
        }
        Some(wf)
    }
    pub fn open_composer_in_graph(&mut self) {
        self.sync_prompt_edits_to_workflow();
        if self.source.is_some() {
            let Some(mut copy) = self
                .active_workflow()
                .cloned()
                .and_then(|w| self.build_run(w))
            else {
                return;
            };
            copy.id = Uuid::new_v4().to_string();
            copy.original = None;
            copy.server_file = None;
            copy.source = WorkflowSource::Result;
            let id = copy.id.clone();
            self.workflows.push(copy);
            self.select_workflow(&id);
        }
        self.open_chip = None;
        self.workspace_mode = WorkspaceMode::Graph;
    }

    pub fn rerun(&mut self, id: &str) {
        let Some(r) = self
            .results
            .iter()
            .find(|r| r.id == id && !r.prompt.is_empty())
            .cloned()
        else {
            return;
        };
        let wf = Workflow {
            name: r.workflow.clone(),
            prompt: r.prompt.clone(),
            ..starter_workflow()
        };
        self.submit_run(
            wf,
            r.action,
            r.parent.clone(),
            SeedMode::Random,
            1,
            self.clock,
        );
    }

    fn submit_run(
        &mut self,
        wf: Workflow,
        action: ActionKind,
        parent: Option<String>,
        seed_mode: SeedMode,
        count: u32,
        now: f64,
    ) {
        // Generating from the detail view shows the new take when it lands, even when an
        // older one was open.
        if self.viewer_fullscreen {
            self.follow_latest = true;
        }
        if self.demo_mode || self.connection == ConnectionState::Connected {
            self.status_banner = None;
        }
        for i in 0..count {
            let seeded = run_prompt(&wf.prompt, seed_mode, i as u64);
            let unbypassed = match if wf.bypassed.is_empty() {
                Ok(seeded)
            } else {
                bypass_nodes(&seeded, &wf.bypassed, &self.definitions)
            } {
                Ok(p) => p,
                Err(err) => {
                    self.status_banner = Some(err);
                    return;
                }
            };
            let final_prompt = apply_output_mode_owned(unbypassed, self.output_mode, &wf.name);
            let prompt_id = Uuid::new_v4().to_string();
            let summary = prompt_text(&final_prompt);

            if self.demo_mode {
                let start_now = self.queue.is_empty()
                    && !matches!(self.run_phase, ActiveRunPhase::Running { .. });
                self.queue.push(QueuedJob {
                    prompt_id: prompt_id.clone(),
                    workflow_name: wf.name.clone(),
                    summary,
                    running: start_now,
                    action,
                    parent: parent.clone(),
                    project: self.active_project.clone(),
                    prompt: final_prompt,
                });
                if start_now {
                    self.run_phase = ActiveRunPhase::Running {
                        prompt_id,
                        step: 1,
                        max_steps: demo_steps(action),
                        node_id: Some("5".into()),
                        started_at: now,
                    };
                    self.demo_next_tick = Some(now + 0.08);
                    self.update_demo_preview(1, 24);
                }
            } else if let (Some(rt), Some(client), Some(tx), Some(waker)) = (
                self.tokio_rt.clone(),
                self.client.clone(),
                self.tx.clone(),
                self.waker.clone(),
            ) {
                let server = self.profile.url.clone();
                let client_id = self.client_id.clone();
                let preview = if self.live_preview {
                    self.preview_method.as_str()
                } else {
                    "none"
                };
                let payload = json!({
                    "prompt": final_prompt,
                    "client_id": client_id,
                    "prompt_id": prompt_id,
                    "extra_data": {
                        "studio_workflow": wf.name,
                        "studio_action": action, "studio_parent":parent, "studio_project":self.active_project,
                        "create_time": SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
                        "preview_method": preview,
                    }
                });
                self.queue.push(QueuedJob {
                    prompt_id: prompt_id.clone(),
                    workflow_name: wf.name.clone(),
                    summary,
                    running: self.queue.is_empty(),
                    action,
                    parent: parent.clone(),
                    project: self.active_project.clone(),
                    prompt: final_prompt,
                });
                let pid_err = prompt_id.clone();
                let epoch = self.connection_gen;
                let retry = self.retry_context(parent.as_deref(), &payload);
                rt.spawn(async move {
                    if let Err(err) = client
                        .request_json(&server, "/prompt", "POST", Some(&payload))
                        .await
                    {
                        let _ = tx.send(WorkerMessage::Scoped(
                            epoch,
                            Box::new(crate::source::submission_failure(
                                err, pid_err, retry, payload,
                            )),
                        ));
                        waker();
                    }
                });
            }
        }
    }

    /// Stop any active/queued runs on the server first, then submit the current prompt
    /// sequentially so `/interrupt` cannot race ahead of or behind the replacement run.
    pub fn interrupt_and_generate(&mut self, now: f64) {
        if self.demo_mode {
            self.stop_runs();
            self.generate(now);
            return;
        }
        self.auto_queue = false;
        self.sync_prompt_edits_to_workflow();
        self.record_prompt_history(&self.prompt_edit.text.clone());
        let Some(wf) = self.active_workflow().cloned() else {
            return;
        };
        if self.run_disabled().is_some() {
            return;
        }
        let Some(wf) = self.build_run(wf) else { return };
        let seeded = run_prompt(&wf.prompt, self.seed_mode, 0);
        let unbypassed = match if wf.bypassed.is_empty() {
            Ok(seeded)
        } else {
            bypass_nodes(&seeded, &wf.bypassed, &self.definitions)
        } {
            Ok(p) => p,
            Err(err) => {
                self.status_banner = Some(err.clone());
                self.push_toast(NoticeTone::Error, err, None);
                return;
            }
        };
        let final_prompt = apply_output_mode_owned(unbypassed, self.output_mode, &wf.name);
        let prompt_id = Uuid::new_v4().to_string();
        let summary = prompt_text(&final_prompt);
        let pending: Vec<String> = self
            .queue
            .iter()
            .filter(|j| !j.running)
            .map(|j| j.prompt_id.clone())
            .collect();
        self.queue.clear();
        self.queue.push(QueuedJob {
            prompt_id: prompt_id.clone(),
            workflow_name: wf.name.clone(),
            summary,
            running: true,
            action: self.action,
            parent: self.source.clone(),
            project: self.active_project.clone(),
            prompt: final_prompt.clone(),
        });
        self.run_phase = ActiveRunPhase::Idle;
        if self.viewer_fullscreen {
            self.follow_latest = true;
        }
        if self.demo_mode || self.connection == ConnectionState::Connected {
            self.status_banner = None;
        }

        if let (Some(rt), Some(client), Some(tx), Some(waker)) = (
            self.tokio_rt.clone(),
            self.client.clone(),
            self.tx.clone(),
            self.waker.clone(),
        ) {
            let server = self.profile.url.clone();
            let client_id = self.client_id.clone();
            let preview = if self.live_preview {
                self.preview_method.as_str()
            } else {
                "none"
            };
            let payload = json!({
                "prompt": final_prompt,
                "client_id": client_id,
                "prompt_id": prompt_id,
                "extra_data": {
                    "studio_workflow": wf.name,
                    "studio_action": self.action, "studio_parent":self.source, "studio_project":self.active_project,
                    "create_time": SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
                    "preview_method": preview,
                }
            });
            let pid_err = prompt_id.clone();
            let epoch = self.connection_gen;
            let retry = self.retry_context(self.source.as_deref(), &payload);
            rt.spawn(async move {
                if !pending.is_empty() {
                    let _ = client
                        .request_json(
                            &server,
                            "/queue",
                            "POST",
                            Some(&json!({ "delete": pending })),
                        )
                        .await;
                }
                let _ = client
                    .request_json(&server, "/interrupt", "POST", Some(&json!({})))
                    .await;
                if let Err(err) = client
                    .request_json(&server, "/prompt", "POST", Some(&payload))
                    .await
                {
                    let _ = tx.send(WorkerMessage::Scoped(
                        epoch,
                        Box::new(crate::source::submission_failure(
                            err, pid_err, retry, payload,
                        )),
                    ));
                    waker();
                }
            });
        }
    }

    pub fn stop_runs(&mut self) {
        self.change_source_intent();
        self.auto_queue = false;
        if self.demo_mode {
            self.queue.clear();
            self.run_phase = ActiveRunPhase::Stopped;
            self.demo_next_tick = None;
            self.live_preview_image = None;
            return;
        }
        if let (Some(rt), Some(client), Some(tx), Some(waker)) = (
            self.tokio_rt.clone(),
            self.client.clone(),
            self.tx.clone(),
            self.waker.clone(),
        ) {
            let server = self.profile.url.clone();
            let pending: Vec<String> = self
                .queue
                .iter()
                .filter(|j| !j.running)
                .map(|j| j.prompt_id.clone())
                .collect();
            self.queue.clear();
            self.run_phase = ActiveRunPhase::Stopped;
            let epoch = self.connection_gen;
            rt.spawn(async move {
                let _ = client
                    .request_json(&server, "/interrupt", "POST", Some(&json!({})))
                    .await;
                if !pending.is_empty() {
                    let _ = client
                        .request_json(
                            &server,
                            "/queue",
                            "POST",
                            Some(&json!({ "delete": pending })),
                        )
                        .await;
                }
                let _ = tx.send(WorkerMessage::Scoped(
                    epoch,
                    Box::new(WorkerMessage::SavedMessage("Stopped active runs.".into())),
                ));
                waker();
            });
        }
    }

    fn update_demo_preview(&mut self, step: u32, max_steps: u32) {
        if !self.live_preview {
            return;
        }
        let Some(cache) = &self.image_cache else {
            return;
        };
        let progress = step as f32 / max_steps.max(1) as f32;
        let variant = self.results.len();
        let rgba = procedural_artwork_rgba(320, 320, variant, progress);
        self.live_preview_image = Some(cache.rgba(320, 320, rgba));
    }

    pub fn connect_live_server(&mut self) {
        let raw_name = self.profile_name_edit.text.trim().to_string();
        let raw_url = self.profile_url_edit.text.trim().to_string();
        let raw_ssh = self.profile_ssh_edit.text.trim().to_string();
        let raw_service = self.profile_service_edit.text.trim().to_string();

        // Validate the URL before mutating or saving either profile representation so
        // credentials, query strings, fragments, or invalid schemes are never persisted.
        let normalized_url = match server_url(&raw_url) {
            Ok(valid) => valid.as_str().trim_end_matches('/').to_string(),
            Err(err) => {
                self.connection = ConnectionState::Denied;
                self.retry_until = None;
                self.reconnect_at = None;
                self.status_banner = Some(err.clone());
                self.push_toast(NoticeTone::Error, err, None);
                return;
            }
        };

        let url_changed = self.profile.url != normalized_url;
        self.profile.name = raw_name.clone();
        self.profile.url = normalized_url.clone();
        self.profile.ssh = raw_ssh.clone();
        self.profile.service = raw_service.clone();
        if let Some(saved) = self.server_profiles.get_mut(self.active_profile) {
            saved.name = raw_name;
            saved.url = normalized_url;
            saved.ssh_host = raw_ssh;
            saved.service = raw_service;
        }
        if url_changed {
            self.clear_server_state();
        }
        self.change_source_intent();
        self.connection_gen = self.connection_gen.wrapping_add(1).max(1);
        self.sources = Default::default();
        let epoch = self.connection_gen;
        self.demo_mode = false;
        self.last_demo_mode = false;
        self.connection = ConnectionState::Connecting;
        self.reconnect_at = None;
        self.save_settings();

        if let Some(old) = self.socket_task.take() {
            old.abort();
        }

        let (Some(rt), Some(client), Some(tx), Some(waker)) = (
            self.tokio_rt.clone(),
            self.client.clone(),
            self.tx.clone(),
            self.waker.clone(),
        ) else {
            return;
        };

        let server = self.profile.url.clone();
        let client_id = self.client_id.clone();

        // Spawn WebSocket listener
        let tx_ws = tx.clone();
        let waker_ws = waker.clone();
        if let Ok(handle) = spawn_socket_listener(rt.handle(), &server, &client_id, move |ev| {
            let _ = tx_ws.send(WorkerMessage::Scoped(
                epoch,
                Box::new(WorkerMessage::Socket(ev)),
            ));
            waker_ws();
        }) {
            self.socket_task = Some(handle);
        }

        // Initial HTTP handshake & hydration
        let pending_projects = self
            .project_writer
            .as_ref()
            .filter(|_| self.persist_settings && !self.projects_loaded)
            .map(|w| w.reload(server.clone()));
        rt.spawn(async move {
            if let Some(pending) = pending_projects {
                let loaded = pending
                    .await
                    .unwrap_or_else(|_| Err("The project store stopped".into()));
                let _ = tx.send(WorkerMessage::Scoped(
                    epoch,
                    Box::new(WorkerMessage::ProjectsLoaded(loaded)),
                ));
                waker();
            }
            if let Ok(port_ok) = check_port(&server).await {
                let _ = tx.send(WorkerMessage::Scoped(
                    epoch,
                    Box::new(WorkerMessage::PortStatus(port_ok)),
                ));
            }
            let stats_res = client
                .request_json(&server, "/system_stats", "GET", None)
                .await;
            let stats: ServerStats = match stats_res {
                Ok(val) => serde_json::from_value(val).unwrap_or_default(),
                Err(err) => {
                    let _ = tx.send(WorkerMessage::Scoped(
                        epoch,
                        Box::new(WorkerMessage::ConnectFailed(err)),
                    ));
                    waker();
                    return;
                }
            };
            let defs: NodeDefinitions = client
                .request_json(&server, "/object_info", "GET", None)
                .await
                .ok()
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default();
            let history = client
                .request_json(&server, "/history?max_items=200", "GET", None)
                .await
                .unwrap_or_else(|_| json!({}));
            let results = results_from_history(&history, &server);
            let helper_installed = client
                .request_json(&server, "/comfy-studio/status", "GET", None)
                .await
                .ok()
                .and_then(|v| v.get("delete").and_then(Value::as_bool))
                .unwrap_or(false);

            let _ = tx.send(WorkerMessage::Scoped(
                epoch,
                Box::new(WorkerMessage::Connected {
                    stats,
                    definitions: defs.clone(),
                    results,
                    helper_installed,
                }),
            ));
            waker();

            // Load Danbooru tags if Autocomplete-Plus is installed
            if let Ok(Some(csv)) = client.fetch_text(&server, TAG_CSV_ROUTE).await {
                let parsed = parse_tag_csv(&csv);
                if !parsed.is_empty() {
                    let _ = tx.send(WorkerMessage::Scoped(
                        epoch,
                        Box::new(WorkerMessage::TagsLoaded(parsed)),
                    ));
                    waker();
                }
            }

            // Load server workflows & recipes using the live node definitions so editor
            // graphs map their widget values instead of landing with empty inputs.
            let loaded = fetch_server_workflows(&client, &server, &defs).await;
            let _ = tx.send(WorkerMessage::Scoped(
                epoch,
                Box::new(WorkerMessage::WorkflowsLoaded {
                    server: server.clone(),
                    workflows: loaded,
                    announce: false,
                }),
            ));
            waker();

            if let Ok(Value::Array(folders_val)) =
                client.request_json(&server, "/models", "GET", None).await
            {
                let folders: Vec<String> = folders_val
                    .iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect();
                let first = folders
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "checkpoints".into());
                let files: Vec<String> = client
                    .request_json(&server, &format!("/models/{first}"), "GET", None)
                    .await
                    .ok()
                    .and_then(|v| v.as_array().cloned())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(ToOwned::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let _ = tx.send(WorkerMessage::Scoped(
                    epoch,
                    Box::new(WorkerMessage::ModelsLoaded {
                        folders,
                        folder: first,
                        files,
                    }),
                ));
                waker();
            }
        });
    }

    /// Put a number field into edit mode with its current value selected.
    pub fn begin_number_edit(&mut self, target: NumberTarget, current: &str) {
        self.commit_number_edit();
        self.number_edit.replace_text(current);
        self.number_edit.anchor = 0;
        self.number_edit.focus = self.number_edit.text.len();
        self.number_edit.focused = true;
        self.number_target = Some(target);
    }

    /// Apply the typed value (clamped to the input's bounds) and leave edit mode. Text that
    /// isn't a number leaves the input as it was.
    pub fn commit_number_edit(&mut self) {
        let Some(target) = self.number_target.take() else {
            return;
        };
        self.number_edit.focused = false;
        let Ok(mut v) = self
            .number_edit
            .text
            .trim()
            .replace(',', ".")
            .parse::<f64>()
        else {
            return;
        };
        if let Some(lo) = target.min {
            v = v.max(lo);
        }
        if let Some(hi) = target.max {
            v = v.min(hi);
        }
        let value = if target.integer {
            json!(v.round() as i64)
        } else {
            json!((v * 1000.0).round() / 1000.0)
        };
        self.update_control_value(&target.node_id, &target.key, value);
    }

    pub fn cancel_number_edit(&mut self) {
        self.number_target = None;
        self.number_edit.focused = false;
    }

    /// Start or Restart was pressed and the app is waiting for ComfyUI to answer.
    pub fn is_starting(&self) -> bool {
        self.retry_until.is_some() && self.connection != ConnectionState::Connected
    }

    pub fn trigger_service_action(&mut self, action: &'static str) {
        if matches!(action, "stop" | "restart") && !self.queue.is_empty() {
            self.service_confirm_action = Some(action);
            return;
        }
        self.execute_service_action(action);
    }

    pub fn confirm_service_action(&mut self) {
        if let Some(action) = self.service_confirm_action.take() {
            self.execute_service_action(action);
        }
    }

    fn execute_service_action(&mut self, action: &'static str) {
        if self.demo_mode {
            self.service_state = match action {
                "stop" => ServiceState::Inactive,
                _ => ServiceState::Active,
            };
            self.server_logs
                .push(format!("[systemd --user] {action} comfyui.service (demo)"));
            return;
        }
        let (Some(rt), Some(tx), Some(waker)) =
            (self.tokio_rt.clone(), self.tx.clone(), self.waker.clone())
        else {
            return;
        };
        let ssh = self.profile_ssh_edit.text.trim().to_string();
        let unit = self.profile_service_edit.text.trim().to_string();
        self.service_request += 1;
        let request = self.service_request;
        self.service_message = None;
        self.service_state = match action {
            "start" | "restart" => ServiceState::Activating,
            "stop" => ServiceState::Deactivating,
            _ => ServiceState::Unknown,
        };
        // ComfyUI takes a while to load its nodes and models: keep trying to connect for two
        // minutes after Start or Restart, and stop trying after Stop.
        let now = self.clock;
        match action {
            "start" | "restart" => {
                self.retry_until = Some(now + STARTUP_WINDOW.as_secs_f64());
                self.reconnect_at = Some(now + 3.0);
                if self.connection != ConnectionState::Connected {
                    self.connection = ConnectionState::Disconnected;
                    self.status_banner = Some("Waiting for ComfyUI to start...".into());
                }
            }
            "stop" => {
                self.retry_until = None;
                self.reconnect_at = None;
            }
            _ => {}
        }
        rt.spawn(async move {
            let message = match server_service(&ssh, &unit, action).await {
                Ok(ServiceOutcome::Launched(launcher)) => {
                    let Some(error) = launcher.startup_error(STARTUP_WINDOW).await else {
                        return;
                    };
                    WorkerMessage::LauncherFailed { request, error }
                }
                Ok(ServiceOutcome::State(state)) => WorkerMessage::ServiceStatus {
                    request,
                    result: Ok(state),
                },
                Err(error) => WorkerMessage::ServiceStatus {
                    request,
                    result: Err(error),
                },
            };
            let _ = tx.send(message);
            waker();
        });
    }

    fn service_failed(&mut self, error: String) {
        self.retry_until = None;
        self.reconnect_at = None;
        self.service_state = ServiceState::Error;
        self.status_banner = Some(error.clone());
        self.service_message = Some(error);
    }

    pub fn push_toast(
        &mut self,
        tone: NoticeTone,
        msg: impl Into<String>,
        action: Option<(String, NoticeAction)>,
    ) {
        let raw = msg.into();
        let message = if tone == NoticeTone::Error {
            format_error_message(&raw)
        } else {
            raw
        };
        let ttl = toast_ttl_secs(tone, action.is_some());
        let expires_at = (self.clock > 0.0).then_some(self.clock + ttl);
        if let Some(existing) = self
            .toasts
            .iter_mut()
            .find(|t| t.tone == tone && t.message == message)
        {
            existing.action = action;
            existing.expires_at = expires_at;
            return;
        }
        while self.toasts.len() >= MAX_VISIBLE_TOASTS {
            self.toasts.remove(0);
        }
        let id = self.next_toast_id;
        self.next_toast_id = self.next_toast_id.wrapping_add(1).max(1);
        self.toasts.push(NoticeToast {
            id,
            tone,
            message,
            action,
            expires_at,
        });
    }

    pub fn dismiss_toast(&mut self, id: u64) {
        self.toasts.retain(|t| t.id != id);
    }

    pub fn run_toast_action(&mut self, action: NoticeAction) {
        match action {
            NoticeAction::RetryConnect => {
                if !self.demo_mode {
                    self.connect_live_server();
                }
            }
            NoticeAction::OpenServer => {
                self.page = Page::Server;
            }
            NoticeAction::ViewLogs => {
                self.page = Page::Server;
                self.refresh_local_logs();
            }
            NoticeAction::OpenGallery => {
                self.page = Page::Gallery;
            }
            NoticeAction::OpenWorkflows => self.page = Page::Workflows,
        }
    }

    /// Close whichever overlay sits on top. Returns true when one closed.
    pub fn dismiss_top_overlay(&mut self) -> bool {
        // Dialogs first, then the surfaces they may sit on, then popovers, drawers and the
        // detail view, so one Esc always closes the thing on top.
        if self.service_confirm_action.take().is_some()
            || self.delete_confirm_id.take().is_some()
            || self.rename_tab_id.take().is_some()
        {
            return true;
        }
        for open in [
            &mut self.shortcut_sheet_open,
            &mut self.save_dialog_open,
            &mut self.settings_open,
            &mut self.palette_open,
        ] {
            if std::mem::take(open) {
                return true;
            }
        }
        if self.compare_view.is_some() {
            crate::compare::close(self);
            return true;
        }
        if self.tile_menu.take().is_some() {
            return true;
        }
        if self.project_open {
            self.project_open = false;
            self.project_rename = None;
            return true;
        }
        if std::mem::take(&mut self.generate_menu_open) || self.open_chip.take().is_some() {
            return true;
        }
        if std::mem::take(&mut self.queue_popover_open) {
            return true;
        }
        if self.sidebar.is_open() {
            self.sidebar.set_open(false);
            return true;
        }
        if self.tune_drawer_open {
            self.tune_drawer_open = false;
            if self.can_open_tune_drawer() {
                return true;
            }
        }
        if self.viewer_fullscreen {
            self.close_viewer();
            return true;
        }
        self.gallery_detail_id.take().is_some()
    }

    /// Whether the Tune drawer is mounted on the current page.
    pub fn can_open_tune_drawer(&self) -> bool {
        self.page == Page::Studio && self.workspace_mode == WorkspaceMode::App
    }

    /// Close the detail view and stop any clip it was playing.
    pub fn close_viewer(&mut self) {
        self.viewer_fullscreen = false;
        self.stop_playback();
    }

    /// A text field has focus, so single-letter shortcuts and arrows belong to it.
    pub fn typing(&self) -> bool {
        [
            &self.prompt_edit,
            &self.negative_edit,
            &self.chip_search,
            &self.chip_number_edit,
            &self.controls_filter,
            &self.number_edit,
            &self.gallery_search,
            &self.graph_search,
            &self.workflow_search,
            &self.model_search,
            &self.palette_search,
            &self.save_name_edit,
            &self.rename_tab_input,
            &self.project_edit,
            &self.profile_name_edit,
            &self.profile_url_edit,
            &self.profile_ssh_edit,
            &self.profile_service_edit,
        ]
        .iter()
        .any(|e| e.focused)
    }

    /// A popover, menu or drawer is open, so single-letter shortcuts stay quiet.
    pub fn transient_open(&self) -> bool {
        self.tile_menu.is_some()
            || self.project_open
            || self.generate_menu_open
            || self.open_chip.is_some()
            || self.queue_popover_open
            || self.sidebar.is_open()
            || self.tune_drawer_open
            || self.compare_view.is_some()
    }

    /// Whether Delete is offered for a result: the helper only removes `output` and `temp`
    /// files that this app generated.
    pub fn can_delete_result(&self, res: &GenerationResult) -> bool {
        self.demo_mode
            || (self.helper_installed
                && res.by_studio
                && matches!(res.asset.kind.as_str(), "output" | "temp"))
    }

    pub fn delete_result(&mut self, result_id: &str) {
        let Some(res) = self.results.iter().find(|r| r.id == result_id).cloned() else {
            return;
        };
        self.delete_confirm_id = None;
        if self.demo_mode {
            self.remove_local_take(result_id);
            self.push_toast(NoticeTone::Success, "Deleted image.", None);
            return;
        }
        if !self.helper_installed {
            self.push_toast(
                NoticeTone::Error,
                "The Comfy Studio file helper is not installed on this server.",
                Some(("Server".into(), NoticeAction::OpenServer)),
            );
            return;
        }
        if !res.by_studio {
            self.push_toast(
                NoticeTone::Error,
                "Only images generated by Comfy Studio can be deleted.",
                None,
            );
            return;
        }
        if !res.server.is_empty() && res.server != self.profile.url {
            self.push_toast(
                NoticeTone::Error,
                "This image belongs to a different server profile.",
                None,
            );
            return;
        }
        let (Some(rt), Some(client), Some(tx), Some(waker)) = (
            self.tokio_rt.clone(),
            self.client.clone(),
            self.tx.clone(),
            self.waker.clone(),
        ) else {
            return;
        };
        let server = self.profile.url.clone();
        let body = json!({
            "filename": res.asset.filename,
            "subfolder": res.asset.subfolder,
            "type": res.asset.kind,
            "prompt_id": res.prompt_id,
        });
        let rid = result_id.to_string();
        let epoch = self.connection_gen;
        rt.spawn(async move {
            let result = client
                .request_json(&server, HELPER_DELETE_ROUTE, "POST", Some(&body))
                .await
                .map(|_| ());
            let _ = tx.send(WorkerMessage::Scoped(
                epoch,
                Box::new(WorkerMessage::ResultDeleted {
                    result_id: rid,
                    result,
                }),
            ));
            waker();
        });
    }

    pub fn reuse_result_seed(&mut self, result_id: &str) {
        let Some(res) = self.results.iter().find(|r| r.id == result_id) else {
            return;
        };
        let seed = res.prompt.values().find_map(|n| {
            n.inputs
                .get("seed")
                .or_else(|| n.inputs.get("noise_seed"))
                .cloned()
        });
        if let (Some(seed), Some(wf)) = (seed, self.active_workflow_mut()) {
            let target = wf
                .prompt
                .iter()
                .find(|(_, n)| n.inputs.contains_key("seed") || n.inputs.contains_key("noise_seed"))
                .map(|(id, _)| id.clone());
            if let Some(nid) = target {
                let key = if wf.prompt[&nid].inputs.contains_key("noise_seed") {
                    "noise_seed"
                } else {
                    "seed"
                };
                wf.prompt = with_input(&wf.prompt, &nid, key, seed);
                self.seed_mode = SeedMode::Fixed;
                self.push_toast(NoticeTone::Success, "Reused the seed.", None);
            }
        }
    }

    pub fn reuse_result_prompt(&mut self, result_id: &str) {
        let Some(res) = self.results.iter().find(|r| r.id == result_id).cloned() else {
            return;
        };
        let pos = prompt_text(&res.prompt);
        let neg = negative_prompt_text(&res.prompt)
            .map(|(_, _, t)| t)
            .unwrap_or_default();
        if pos.is_empty() && neg.is_empty() {
            self.push_toast(
                NoticeTone::Info,
                "This take has no prompt to reuse.",
                None,
            );
            return;
        }
        if !pos.is_empty() {
            self.prompt_edit.replace_text(&pos);
        }
        self.negative_edit.replace_text(&neg);
        self.sync_prompt_edits_to_workflow();
        if self.compare_view.is_some() {
            crate::compare::close(self);
        }
        if self.page != Page::Studio {
            self.page = Page::Studio;
        }
        if !self.viewer_fullscreen {
            self.focus_composer = true;
        }
        self.push_toast(NoticeTone::Success, "Reused the prompt.", None);
    }

    pub fn refresh_server_workflows(&mut self) {
        if self.demo_mode || self.connection != ConnectionState::Connected {
            return;
        }
        let (Some(rt), Some(client), Some(tx), Some(waker)) = (
            self.tokio_rt.clone(),
            self.client.clone(),
            self.tx.clone(),
            self.waker.clone(),
        ) else {
            return;
        };
        let server = self.profile.url.clone();
        let defs = self.definitions.clone();
        let epoch = self.connection_gen;
        rt.spawn(async move {
            let loaded = fetch_server_workflows(&client, &server, &defs).await;
            let _ = tx.send(WorkerMessage::Scoped(
                epoch,
                Box::new(WorkerMessage::WorkflowsLoaded {
                    server,
                    workflows: loaded,
                    announce: true,
                }),
            ));
            waker();
        });
    }

    pub(crate) fn reconcile_server_workflows(&mut self, server: &str, loaded: Vec<Workflow>) {
        self.route_cache.get_mut().clear();
        self.graph_revision += 1;

        let mut incoming_by_file: HashMap<String, Workflow> = HashMap::new();
        let mut incoming_order: Vec<String> = Vec::new();
        for wf in loaded {
            if let Some(file) = wf.server_file.clone() {
                if !incoming_by_file.contains_key(&file) {
                    incoming_order.push(file.clone());
                }
                incoming_by_file.insert(file, wf);
            }
        }

        let mut existing_server: HashMap<String, Workflow> = HashMap::new();
        let mut non_server: Vec<Workflow> = Vec::new();
        for wf in self.workflows.drain(..) {
            if wf.source == WorkflowSource::Server
                && wf.server.as_deref().is_none_or(|s| s == server)
                && let Some(file) = wf.server_file.clone()
            {
                existing_server.insert(file, wf);
            } else {
                non_server.push(wf);
            }
        }

        let mut synced_server: Vec<Workflow> = Vec::new();
        let mut active_updated = false;
        for file in incoming_order {
            let Some(mut fresh) = incoming_by_file.remove(&file) else {
                continue;
            };
            if let Some(old) = existing_server.remove(&file) {
                if has_unsaved_edits(&old) {
                    synced_server.push(old);
                    continue;
                }
                fresh.id = old.id;
                if fresh.id == self.active_workflow_id {
                    active_updated = true;
                }
            }
            synced_server.push(fresh);
        }
        // Keep any dirty server workflows even if removed remotely so local edits aren't lost.
        for (_, old) in existing_server {
            if has_unsaved_edits(&old) {
                synced_server.push(old);
            }
        }

        let first_server_id = synced_server.first().map(|w| w.id.clone());
        // Put the server's own workflows first so they lead the switcher and Workflows page.
        self.workflows = synced_server;
        self.workflows.extend(non_server);
        self.open_tabs
            .retain(|id| self.workflows.iter().any(|w| &w.id == id));

        let active_missing = !self
            .workflows
            .iter()
            .any(|w| w.id == self.active_workflow_id);
        let on_starter = self
            .active_workflow()
            .is_some_and(|w| w.source == WorkflowSource::Starter);

        if active_updated {
            let id = self.active_workflow_id.clone();
            self.select_workflow(&id);
        } else if active_missing {
            if let Some(id) = self.workflows.first().map(|w| w.id.clone()) {
                self.select_workflow(&id);
            }
        } else if on_starter && let Some(id) = first_server_id {
            self.select_workflow(&id);
        }
    }

    pub fn reuse_result_all(&mut self, result_id: &str) {
        self.reuse_result_prompt(result_id);
        self.reuse_result_seed(result_id);
    }

    #[allow(dead_code)]
    pub fn upload_reference_image(
        &mut self,
        node_id: String,
        key: String,
        path: std::path::PathBuf,
    ) {
        if self.demo_mode {
            if let Some(wf) = self.active_workflow_mut() {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("reference.png")
                    .to_string();
                wf.prompt = with_input(&wf.prompt, &node_id, &key, json!(name));
            }
            self.push_toast(NoticeTone::Success, "Reference image set (demo).", None);
            return;
        }
        let (Some(rt), Some(client), Some(tx), Some(waker)) = (
            self.tokio_rt.clone(),
            self.client.clone(),
            self.tx.clone(),
            self.waker.clone(),
        ) else {
            return;
        };
        let server = self.profile.url.clone();
        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("reference.png")
            .to_string();
        let mime = match path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "jpg" | "jpeg" => "image/jpeg",
            "webp" => "image/webp",
            "gif" => "image/gif",
            _ => "image/png",
        };
        self.reference_image_uploading = true;
        let nid = node_id.clone();
        let k = key.clone();
        rt.spawn(async move {
            let result = match std::fs::read(&path) {
                Ok(bytes) => client
                    .upload_image(&server, filename, mime, bytes, None)
                    .await
                    .and_then(|v| {
                        v.get("name")
                            .and_then(Value::as_str)
                            .map(|s| s.to_string())
                            .ok_or_else(|| "Upload response had no name.".to_string())
                    }),
                Err(e) => Err(format!("Could not read the file: {e}")),
            };
            let _ = tx.send(WorkerMessage::ImageUploaded {
                node_id: nid,
                key: k,
                result,
            });
            waker();
        });
    }

    #[allow(dead_code)]
    pub fn import_workflow_from_path(&mut self, path: std::path::PathBuf) {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("imported.json")
            .to_string();
        let raw = match std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| serde_json::from_str::<Value>(&text).map_err(|e| e.to_string()))
        {
            Ok(v) => v,
            Err(err) => {
                self.push_toast(
                    NoticeTone::Error,
                    format!("Could not import {name}: {err}"),
                    None,
                );
                return;
            }
        };
        match import_workflow(
            &raw,
            &name,
            &self.definitions,
            WorkflowSource::Imported,
            None,
        ) {
            Ok(wf) => {
                let id = wf.id.clone();
                self.workflows.push(wf);
                if !self.open_tabs.iter().any(|t| t == &id) {
                    self.open_tabs.push(id.clone());
                }
                self.select_workflow(&id);
                self.push_toast(NoticeTone::Success, format!("Imported {name}."), None);
            }
            Err(err) => {
                self.push_toast(
                    NoticeTone::Error,
                    format!("Could not import {name}: {err}"),
                    None,
                );
            }
        }
    }

    pub fn duplicate_tab(&mut self, workflow_id: &str) {
        let Some(wf) = self.workflows.iter().find(|w| w.id == workflow_id).cloned() else {
            return;
        };
        let mut copy = wf;
        copy.id = Uuid::new_v4().to_string();
        copy.name = format!("{} copy", copy.name);
        copy.source = WorkflowSource::Preset;
        copy.server_file = None;
        let id = copy.id.clone();
        self.workflows.push(copy);
        if !self.open_tabs.iter().any(|t| t == &id) {
            self.open_tabs.push(id.clone());
        }
        self.select_workflow(&id);
    }

    pub fn rename_tab(&mut self, workflow_id: &str, new_name: String) {
        let name = new_name.trim().to_string();
        if name.is_empty() {
            return;
        }
        if let Some(wf) = self.workflows.iter_mut().find(|w| w.id == workflow_id) {
            wf.name = name;
            self.graph_revision += 1;
        }
        self.rename_tab_id = None;
        if self.active_workflow_id == workflow_id {
            if let Some(wf) = self.active_workflow() {
                let label = format!("{} recipe", wf.name);
                self.save_name_edit.replace_text(&label);
            }
        }
    }

    pub fn cancel_queue_job(&mut self, prompt_id: &str) {
        self.finish_queue_job(Some(prompt_id));
        if !self.demo_mode {
            if let (Some(rt), Some(client)) = (self.tokio_rt.clone(), self.client.clone()) {
                let server = self.profile.url.clone();
                let pid = prompt_id.to_string();
                rt.spawn(async move {
                    let _ = client.delete_queue_items(&server, &[pid]).await;
                });
            }
        }
    }

    pub fn stop_current_job(&mut self) {
        self.auto_queue = false;
        if self.demo_mode {
            self.queue.retain(|j| !j.running);
            self.live_preview_image = None;
            if let Some(next) = self.queue.first_mut() {
                next.running = true;
                let prompt_id = next.prompt_id.clone();
                let max_steps = demo_steps(next.action);
                self.run_phase = ActiveRunPhase::Running {
                    prompt_id,
                    step: 0,
                    max_steps,
                    node_id: Some("1".into()),
                    started_at: self.clock,
                };
                self.demo_next_tick = Some(self.clock + 0.08);
            } else {
                self.run_phase = ActiveRunPhase::Stopped;
                self.demo_next_tick = None;
            }
            return;
        }
        if let (Some(rt), Some(client), Some(tx), Some(waker)) = (
            self.tokio_rt.clone(),
            self.client.clone(),
            self.tx.clone(),
            self.waker.clone(),
        ) {
            let server = self.profile.url.clone();
            let epoch = self.connection_gen;
            rt.spawn(async move {
                let msg = match client
                    .request_json(&server, "/interrupt", "POST", Some(&json!({})))
                    .await
                {
                    Ok(_) => WorkerMessage::SavedMessage("Stopped the current run.".into()),
                    Err(err) => {
                        WorkerMessage::ErrorMessage(format!("Could not stop the run: {err}"))
                    }
                };
                let _ = tx.send(WorkerMessage::Scoped(epoch, Box::new(msg)));
                waker();
            });
        }
    }

    pub fn clear_queued_jobs(&mut self) {
        self.auto_queue = false;
        if self.demo_mode {
            self.queue.retain(|j| j.running);
            if self.queue.is_empty() {
                self.run_phase = ActiveRunPhase::Idle;
                self.demo_next_tick = None;
                self.live_preview_image = None;
            }
            return;
        }
        if let (Some(rt), Some(client), Some(tx), Some(waker)) = (
            self.tokio_rt.clone(),
            self.client.clone(),
            self.tx.clone(),
            self.waker.clone(),
        ) {
            let server = self.profile.url.clone();
            let pending: Vec<String> = self
                .queue
                .iter()
                .filter(|j| !j.running)
                .map(|j| j.prompt_id.clone())
                .collect();
            self.queue.retain(|j| j.running);
            let epoch = self.connection_gen;
            rt.spawn(async move {
                if !pending.is_empty() {
                    let _ = client
                        .request_json(
                            &server,
                            "/queue",
                            "POST",
                            Some(&json!({ "delete": pending })),
                        )
                        .await;
                }
                let _ = tx.send(WorkerMessage::Scoped(
                    epoch,
                    Box::new(WorkerMessage::SavedMessage("Cleared queued runs.".into())),
                ));
                waker();
            });
        }
    }

    /// Mount the next page. Tiles request their assets when they become visible.
    pub fn load_more_assets(&mut self) {
        self.asset_fetch_limit = self.asset_fetch_limit.saturating_add(24);
    }

    /// Fetch one result's asset on demand instead of capping at the first 12.
    pub fn ensure_result_asset_loaded(&mut self, result_id: &str) {
        if self.result_images.contains_key(result_id) {
            self.image_recency.retain(|x| x != result_id);
            self.image_recency.push_back(result_id.into());
            return;
        }
        if self.missing_files.contains(result_id) {
            return;
        }
        if self.clip_paths.contains_key(result_id) || self.fetching_assets.contains(result_id) {
            return;
        }
        let Some(res) = self.results.iter().find(|r| r.id == result_id).cloned() else {
            return;
        };
        if self.demo_mode {
            if let Some(art) = self.demo_art.get(result_id).copied() {
                self.render_demo_poster(&res, art)
            }
            return;
        }
        self.fetch_assets_for(&[res], 1);
    }

    pub fn cache_image(&mut self, id: String, image: Image) {
        const LIMIT: usize = 48;
        // Approximate a still image's RGBA mip chain. Selected, source and tray
        // images stay resident even if one of them alone exceeds the byte target.
        const TARGET_BYTES: u64 = 192 * 1024 * 1024;
        let footprint = |img: &Image| {
            img.size()
                .map_or(0, |[w, h]| u64::from(w) * u64::from(h) * 16 / 3)
        };
        self.image_recency.retain(|x| x != &id);
        self.image_recency.push_back(id.clone());
        self.result_images.insert(id, image);
        let mut bytes: u64 = self.result_images.values().map(footprint).sum();
        while self.result_images.len() > LIMIT || bytes > TARGET_BYTES {
            let pinned = |id: &String| {
                self.selected_result_id.as_ref() == Some(id)
                    || self.source.as_ref() == Some(id)
                    || self.tray().contains(id)
            };
            let i = self
                .image_recency
                .iter()
                .position(|id| !pinned(id) && !self.visible_images.contains(id))
                .or_else(|| self.image_recency.iter().position(|id| !pinned(id)));
            let Some(id) = i.and_then(|i| self.image_recency.remove(i)) else {
                break;
            };
            if let Some(image) = self.result_images.remove(&id) {
                bytes -= footprint(&image).min(bytes);
            }
        }
    }

    pub fn switch_server_profile(&mut self, index: usize) {
        let Some(p) = self.server_profiles.get(index).cloned() else {
            return;
        };
        self.active_profile = index;
        self.profile_name_edit.replace_text(&p.name);
        self.profile_url_edit.replace_text(&p.url);
        self.profile_ssh_edit.replace_text(&p.ssh_host);
        self.profile_service_edit.replace_text(&p.service);
        if !self.demo_mode {
            self.clear_server_state();
            self.connect_live_server();
        } else {
            self.profile.name = p.name;
            self.profile.url = p.url;
            self.profile.ssh = p.ssh_host;
            self.profile.service = p.service;
            self.save_settings();
        }
    }

    pub fn add_server_profile(&mut self, profile: ServerProfile) {
        self.server_profiles.push(profile);
        self.save_settings();
    }

    pub fn remove_server_profile(&mut self, index: usize) {
        if self.server_profiles.len() <= 1 || index >= self.server_profiles.len() {
            return;
        }
        let removing_active = index == self.active_profile;
        self.server_profiles.remove(index);
        if self.active_profile >= self.server_profiles.len() {
            self.active_profile = self.server_profiles.len() - 1;
        } else if index < self.active_profile {
            self.active_profile -= 1;
        }
        if removing_active {
            let next = self.active_profile;
            self.switch_server_profile(next);
        } else {
            self.save_settings();
        }
    }

    /// Tail the local Windows launcher's `comfyui-studio.log` into `local_log_lines`.
    pub fn refresh_local_logs(&mut self) {
        match read_local_launcher_log_tail(&self.profile.service, 200) {
            Ok(lines) => self.local_log_lines = lines,
            Err(err) => self.local_log_lines = vec![err],
        }
    }

    /// Push a prompt onto the history stack (most recent last), keeping 50.
    pub fn record_prompt_history(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        self.prompt_history_draft = None;
        if self.prompt_history.last().map(|s| s.as_str()) == Some(text) {
            self.prompt_history_index = None;
            return;
        }
        self.prompt_history.push(text.to_string());
        self.preferences_dirty = true;
        if self.prompt_history.len() > 50 {
            self.prompt_history.remove(0);
        }
        self.prompt_history_index = None;
    }

    /// Step backwards (`delta` -1) or forwards (`delta` +1) through prompt history.
    pub fn step_prompt_history(&mut self, delta: i32) {
        if self.prompt_history.is_empty() {
            return;
        }
        let len = self.prompt_history.len() as i32;
        let next = match self.prompt_history_index {
            None => {
                if delta < 0 {
                    self.prompt_history_draft = Some(self.prompt_edit.text.clone());
                    len - 1
                } else {
                    return;
                }
            }
            Some(i) => {
                let n = i as i32 + delta;
                if n < 0 {
                    0
                } else if n >= len {
                    -1
                } else {
                    n
                }
            }
        };
        if next < 0 {
            self.prompt_history_index = None;
            let draft = self.prompt_history_draft.take().unwrap_or_default();
            self.prompt_edit.replace_text(&draft);
            let caret = self.prompt_edit.text.len();
            self.prompt_edit.focus = caret;
            self.prompt_edit.anchor = caret;
            return;
        }
        let idx = next as usize;
        self.prompt_history_index = Some(idx);
        let text = self.prompt_history[idx].clone();
        self.prompt_edit.replace_text(&text);
        let caret = self.prompt_edit.text.len();
        self.prompt_edit.focus = caret;
        self.prompt_edit.anchor = caret;
    }

    pub fn save_recipe_to_server_or_local(&mut self) {
        self.sync_prompt_edits_to_workflow();
        let name = self.save_name_edit.text.trim().to_string();
        if name.is_empty() {
            return;
        }
        let Some(wf) = self.active_workflow().cloned() else {
            return;
        };
        if self.demo_mode {
            let mut copy = wf;
            copy.id = Uuid::new_v4().to_string();
            copy.name = name.clone();
            copy.source = WorkflowSource::Preset;
            let id = copy.id.clone();
            self.workflows.push(copy);
            self.open_tabs.push(id.clone());
            self.select_workflow(&id);
            self.save_dialog_open = false;
            self.status_banner = Some(format!("Saved recipe \"{name}\" in workspace."));
            self.push_toast(
                NoticeTone::Success,
                format!("Saved recipe \"{name}\" in workspace."),
                None,
            );
            return;
        }

        // Modes that write a ComfyUI editor workflow need a verified round-trip patch.
        let patched_graph = match self.save_mode {
            SaveMode::NewWorkflow | SaveMode::UpdateWorkflow => {
                if !wf.bypassed.is_empty() || !wf.issues.is_empty() {
                    self.push_toast(
                        NoticeTone::Error,
                        "Workflows with bypassed nodes or conversion issues are recipe-only.",
                        None,
                    );
                    return;
                }
                if self.save_mode == SaveMode::UpdateWorkflow {
                    let valid = wf
                        .server_file
                        .as_deref()
                        .is_some_and(|f| f.starts_with(&format!("{WORKFLOW_DIR}/")));
                    if !valid {
                        self.push_toast(
                            NoticeTone::Error,
                            "This workflow did not come from a server file.",
                            None,
                        );
                        return;
                    }
                    if wf.server.as_deref() != Some(self.profile.url.as_str()) {
                        self.push_toast(
                            NoticeTone::Error,
                            "This workflow belongs to a different server profile.",
                            None,
                        );
                        return;
                    }
                }
                let Some(original) = wf.original.clone() else {
                    self.push_toast(
                        NoticeTone::Error,
                        "This workflow has no editor file to write back to. Save it as a recipe instead.",
                        None,
                    );
                    return;
                };
                let patched = patch_editor_graph(&original, &wf.prompt, &self.definitions);
                if !patched.verified {
                    self.push_toast(
                        NoticeTone::Error,
                        "This workflow cannot be written back without risking its layout or settings. Save it as a recipe instead.",
                        None,
                    );
                    return;
                }
                Some(patched.graph)
            }
            SaveMode::Recipe => None,
        };

        let (Some(rt), Some(client), Some(tx), Some(waker)) = (
            self.tokio_rt.clone(),
            self.client.clone(),
            self.tx.clone(),
            self.waker.clone(),
        ) else {
            return;
        };
        let server = self.profile.url.clone();
        let (_, compact_ts) = utc_timestamp_now();
        let (path, body, route, backup) = match self.save_mode {
            SaveMode::Recipe => {
                let path = format!("{RECIPE_DIR}/{}.json", safe_name(&name));
                let (iso_ts, _) = utc_timestamp_now();
                let recipe = build_recipe_file(&wf, &name, iso_ts);
                let body = serde_json::to_value(&recipe).unwrap_or_else(|_| json!({}));
                let route = userdata_route(&path, Some(false));
                (path, body, route, None)
            }
            SaveMode::NewWorkflow => {
                let path = format!("{WORKFLOW_DIR}/{}.json", safe_name(&name));
                let body = patched_graph.clone().unwrap_or_else(|| json!({}));
                let route = userdata_route(&path, Some(false));
                (path, body, route, None)
            }
            SaveMode::UpdateWorkflow => {
                let server_file = wf.server_file.clone().unwrap_or_default();
                let body = patched_graph.clone().unwrap_or_else(|| json!({}));
                let route = userdata_route(&server_file, Some(true));
                let backup = backup_path(&server_file, &compact_ts);
                (server_file, body, route, Some(backup))
            }
        };
        self.save_dialog_open = false;
        let epoch = self.connection_gen;
        rt.spawn(async move {
            // Back up the existing editor file before replacing it.
            if let Some(backup_path) = backup {
                let get_route = userdata_route(&path, None);
                match client.request_json(&server, &get_route, "GET", None).await {
                    Ok(existing) => {
                        let backup_route = userdata_route(&backup_path, Some(false));
                        if let Err(err) = client
                            .request_json(&server, &backup_route, "POST", Some(&existing))
                            .await
                        {
                            let _ = tx.send(WorkerMessage::Scoped(
                                epoch,
                                Box::new(WorkerMessage::ErrorMessage(format!(
                                    "Could not write backup: {err}"
                                ))),
                            ));
                            waker();
                            return;
                        }
                    }
                    Err(err) => {
                        let _ = tx.send(WorkerMessage::Scoped(
                            epoch,
                            Box::new(WorkerMessage::ErrorMessage(format!(
                                "Could not read the existing file for backup: {err}"
                            ))),
                        ));
                        waker();
                        return;
                    }
                }
            }
            match client
                .request_json(&server, &route, "POST", Some(&body))
                .await
            {
                Ok(_) => {
                    let _ = tx.send(WorkerMessage::Scoped(
                        epoch,
                        Box::new(WorkerMessage::SavedMessage(format!(
                            "Saved \"{name}\" to {path}"
                        ))),
                    ));
                }
                Err(err) => {
                    let _ = tx.send(WorkerMessage::Scoped(
                        epoch,
                        Box::new(WorkerMessage::ErrorMessage(err)),
                    ));
                }
            }
            waker();
        });
    }

    fn fetch_assets_for(&mut self, results: &[Arc<GenerationResult>], limit: usize) {
        let (Some(rt), Some(client), Some(sender), Some(waker)) = (
            self.tokio_rt.clone(),
            self.client.clone(),
            self.tx.clone(),
            self.waker.clone(),
        ) else {
            return;
        };
        let server = self.profile.url.clone();
        let epoch = self.connection_gen;
        for res in results.iter().take(limit) {
            if self.result_images.contains_key(&res.id)
                || self.clip_paths.contains_key(&res.id)
                || self.missing_files.contains(&res.id)
                || !self.fetching_assets.insert(res.id.clone())
            {
                continue;
            }
            let clip = if res.media == MediaKind::Video {
                crate::media::path(&res.id, &res.asset.filename)
            } else {
                None
            };
            let asset = res.asset.clone();
            let rid = res.id.clone();
            let tid = Uuid::new_v4().to_string();
            let c = client.clone();
            let s = server.clone();
            let snd = sender.clone();
            let wk = waker.clone();
            let permits = self.asset_permits.clone();
            let cache = self.image_cache.clone();
            rt.spawn(async move {
                let Ok(permit) = permits.acquire_owned().await else {
                    return;
                };
                if let Some(path) = clip {
                    let result = async {
                        let target = path.clone();
                        if !tokio::task::spawn_blocking(move || crate::media::hit(&target))
                            .await
                            .map_err(|e| e.to_string())?
                        {
                            let bytes = c.fetch_asset(&s, &asset, &tid).await?;
                            let target = path.clone();
                            tokio::task::spawn_blocking(move || {
                                crate::media::store(&target, &bytes)
                            })
                            .await
                            .map_err(|e| e.to_string())?
                            .map_err(|e| e.to_string())?;
                        }
                        Ok(path)
                    }
                    .await;
                    let _ = snd.send(WorkerMessage::Scoped(
                        epoch,
                        Box::new(WorkerMessage::ClipReady(rid, result)),
                    ));
                    wk();
                    return;
                }
                let result = async {
                    let cache = cache.ok_or("Image cache is unavailable.")?;
                    let bytes = c.fetch_asset(&s, &asset, &tid).await?;
                    tokio::task::spawn_blocking(move || {
                        let image = cache.load(bytes);
                        image.wait().map_err(|e| e.0.clone())?;
                        Ok::<_, String>(image)
                    })
                    .await
                    .map_err(|e| e.to_string())?
                }
                .await;
                let msg = match result {
                    Ok(image) => WorkerMessage::AssetReady {
                        result_id: rid,
                        image,
                        _permit: permit,
                    },
                    Err(e) => WorkerMessage::AssetFailed(rid, e),
                };
                let _ = snd.send(WorkerMessage::Scoped(epoch, Box::new(msg)));
                wk();
            });
        }
    }

    fn fetch_prompt_history(&self, prompt_id: Option<String>) {
        let (Some(rt), Some(client), Some(sender), Some(waker)) = (
            self.tokio_rt.clone(),
            self.client.clone(),
            self.tx.clone(),
            self.waker.clone(),
        ) else {
            return;
        };
        let server = self.profile.url.clone();
        let epoch = self.connection_gen;
        let route = match prompt_id.as_deref() {
            Some(pid)
                if !pid.is_empty()
                    && pid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') =>
            {
                format!("/history/{pid}")
            }
            _ => "/history?max_items=10".to_string(),
        };
        rt.spawn(async move {
            match client.request_json(&server, &route, "GET", None).await {
                Ok(history) => {
                    let results = results_from_history(&history, &server);
                    if !results.is_empty() {
                        let _ = sender.send(WorkerMessage::Scoped(
                            epoch,
                            Box::new(WorkerMessage::HistoryResults(results)),
                        ));
                        waker();
                    }
                }
                Err(err) => {
                    let _ = sender.send(WorkerMessage::Scoped(
                        epoch,
                        Box::new(WorkerMessage::ErrorMessage(err)),
                    ));
                    waker();
                }
            }
        });
    }

    pub(crate) fn apply_history_results(
        &mut self,
        results: Vec<GenerationResult>,
    ) -> Vec<Arc<GenerationResult>> {
        let mut added = Vec::new();
        let mut changed = false;
        let removed: HashSet<&str> = self
            .projects
            .iter()
            .flat_map(|p| p.removed.iter().map(String::as_str))
            .collect();
        let projects: HashSet<&str> = self.projects.iter().map(|p| p.id.as_str()).collect();
        let mut index: HashMap<String, usize> = self
            .results
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id.clone(), i))
            .collect();
        for mut res in results.into_iter().rev() {
            if removed.contains(res.id.as_str()) {
                continue;
            }
            if res
                .project
                .as_ref()
                .is_some_and(|id| !projects.contains(id.as_str()))
            {
                res.project = None
            }
            if let Some(i) = index.get(&res.id) {
                let old = &mut self.results[*i];
                res.input_ref = old.input_ref.clone();
                res.dimensions = res.dimensions.or(old.dimensions);
                if **old != res {
                    *old = Arc::new(res);
                    changed = true
                }
            } else {
                if res.project.as_deref().unwrap_or("default") == self.active_project
                    && (self.follow_latest || self.selected_result_id.is_none())
                {
                    self.selected_result_id = Some(res.id.clone());
                }
                index.insert(res.id.clone(), self.results.len());
                let res = Arc::new(res);
                added.push(res.clone());
                self.results.push(res);
            }
        }
        if changed || !added.is_empty() {
            // Stable order for sibling outputs that share a timestamp. This
            // replaces one front insertion per new take with a single rotation.
            let old_len = self.results.len() - added.len();
            self.results[old_len..].reverse();
            self.results.rotate_right(added.len());
            self.results.sort_by_key(|r| std::cmp::Reverse(r.created));
            self.invalidate_takes();
            self.mark_projects_changed()
        }
        let recent: Vec<_> = self.results.iter().take(12).cloned().collect();
        self.fetch_assets_for(&recent, 12);
        added
    }

    fn finish_queue_job(&mut self, prompt_id: Option<&str>) {
        if let Some(pid) = prompt_id {
            self.queue.retain(|j| j.prompt_id != pid);
        } else if let Some(pos) = self.queue.iter().position(|j| j.running) {
            self.queue.remove(pos);
        } else if !self.queue.is_empty() {
            self.queue.remove(0);
        }
        for (idx, job) in self.queue.iter_mut().enumerate() {
            job.running = idx == 0;
        }
    }

    pub fn poll(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        self.clock = now;
        let mut changed = false;
        if std::mem::take(&mut self.focus_composer) {
            tx.scroll_into_view("prompt-composer");
            tx.focus("positive-prompt-field", false);
            changed = true
        }
        if let Some(start) = self.playing_demo {
            let frame = ((now - start).max(0.) * 12.) as usize;
            changed |= self.demo_frame != frame;
            self.demo_frame = frame;
            tx.wake_after(Duration::from_millis(80));
        }
        if !self.demo_group.is_empty() {
            self.update_demo_frames();
        }

        // Drain background worker messages
        while let Some(msg) = self.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            let msg = match msg {
                WorkerMessage::Scoped(epoch, inner) => {
                    if epoch != self.connection_gen {
                        continue;
                    }
                    *inner
                }
                other => other,
            };
            if matches!(msg, WorkerMessage::Socket(SocketEvent::StatusChanged)) {
                continue;
            }
            changed = true;
            match msg {
                WorkerMessage::DemoPixels(id, frame, image) => {
                    self.demo_pending.remove(&(id.clone(), frame));
                    if self.demo_mode && self.demo_art.contains_key(&id) {
                        match frame {
                            Some(n) if self.demo_group.contains(&id) => {
                                self.demo_frames.insert(id, (n, image));
                            }
                            None => self.cache_image(id, image),
                            _ => {}
                        }
                    }
                }
                WorkerMessage::SourceRejected(retry) => self.source_rejected(retry),
                WorkerMessage::SourcePrepared(id, result) => self.source_prepared(id, result),
                WorkerMessage::Scoped(_, _) => {}
                WorkerMessage::StatsRefreshed(stats) => self.stats = Some(stats),
                WorkerMessage::AssetFailed(id, error) => {
                    self.fetching_assets.remove(&id);
                    if error.contains("404") {
                        if self.source.as_ref() == Some(&id) {
                            self.push_toast(
                                NoticeTone::Error,
                                "The source image is no longer on the server.",
                                None,
                            );
                        }
                        self.missing_files.insert(id);
                    }
                }
                WorkerMessage::ClipReady(id, result) => {
                    self.fetching_assets.remove(&id);
                    match result {
                        Ok(path) => {
                            self.clip_paths.insert(id.clone(), path);
                            let play = self.autoplay_clip.as_ref() == Some(&id);
                            if play
                                || self.players.len() < 4
                                    && (self.visible_images.contains(&id)
                                        || self.selected_result_id.as_ref() == Some(&id))
                                || self.compare_view.is_some() && self.tray().contains(&id)
                            {
                                self.activate_player(&id, play)
                            }
                        }
                        Err(e) if e.contains("404") => {
                            self.missing_files.insert(id);
                        }
                        Err(e) => self.push_toast(NoticeTone::Error, e, None),
                    }
                }
                WorkerMessage::ProjectsLoaded(Ok(projects)) => {
                    self.invalidate_takes();
                    self.results = projects
                        .iter()
                        .flat_map(|p| p.takes.iter().cloned())
                        .collect();
                    self.results.sort_by_key(|r| std::cmp::Reverse(r.created));
                    self.projects = projects;
                    self.projects_loaded = true;
                    if self.project().is_none() {
                        self.active_project = "default".into()
                    }
                }
                WorkerMessage::ProjectsLoaded(Err(e)) => {
                    self.projects_loaded = false;
                    self.push_toast(
                        NoticeTone::Error,
                        format!("Could not load projects: {e}"),
                        None,
                    );
                }
                WorkerMessage::Connected {
                    stats,
                    definitions,
                    results,
                    helper_installed,
                } => {
                    self.connection = ConnectionState::Connected;
                    self.reconnect_at = None;
                    if self.retry_until.take().is_some()
                        && self.service_state == ServiceState::Activating
                    {
                        self.service_state = ServiceState::Active;
                    }
                    self.service_message = None;
                    self.status_banner = None;
                    self.stats = Some(stats);
                    if !definitions.is_empty() {
                        self.definitions = definitions;
                        self.graph_revision += 1;
                        self.route_cache.get_mut().clear();
                    }
                    self.helper_installed = helper_installed;
                    self.result_images.clear();
                    self.image_recency.clear();
                    self.fetching_assets.clear();
                    self.apply_history_results(results);
                    let first = self.feed_results().next().map(|r| r.id.clone());
                    self.selected_result_id = first;
                    if self.source.is_some() {
                        self.prepare_source(false);
                    }
                }
                WorkerMessage::ConnectFailed(err) => {
                    if let Some(old) = self.socket_task.take() {
                        old.abort();
                    }
                    let lower = err.to_ascii_lowercase();
                    let auth_denied = lower.contains("401")
                        || lower.contains("403")
                        || lower.contains("authentication")
                        || lower.contains("authorization")
                        || lower.contains("will not retry");
                    if auth_denied {
                        self.connection = ConnectionState::Denied;
                        self.retry_until = None;
                        self.reconnect_at = None;
                        self.status_banner = Some(err.clone());
                        self.push_toast(NoticeTone::Error, err, None);
                        continue;
                    }
                    self.connection = ConnectionState::Disconnected;
                    let retrying = self.retry_until.is_some_and(|until| now < until);
                    if retrying {
                        self.status_banner = Some("Waiting for ComfyUI to start...".into());
                    } else if self.retry_until.is_none() && self.service_message.is_none() {
                        self.status_banner = Some(format!(
                            "{err} Start ComfyUI, or press Connect once it is running."
                        ));
                    }
                    if !self.demo_mode && retrying && self.reconnect_at.is_none() {
                        self.reconnect_at = Some(now + 5.0);
                        tx.wake_after(Duration::from_secs(5));
                    }
                }
                WorkerMessage::PortStatus(open) => {
                    self.port_open = Some(open);
                }
                WorkerMessage::TagsLoaded(tags) => {
                    self.tags = tags;
                    self.tag_suggestions.get_mut().take();
                }
                WorkerMessage::WorkflowsLoaded {
                    server,
                    workflows: loaded,
                    announce,
                } => {
                    if self.demo_mode || server != self.profile.url {
                        continue;
                    }
                    let count = loaded.len();
                    self.reconcile_server_workflows(&server, loaded);
                    if announce {
                        let msg = if count == 1 {
                            "Synced 1 workflow from the server.".to_string()
                        } else {
                            format!("Synced {count} workflows from the server.")
                        };
                        self.push_toast(NoticeTone::Success, msg, None);
                    }
                }
                WorkerMessage::ModelsLoaded {
                    folders,
                    folder,
                    files,
                } => {
                    self.model_folders = folders;
                    self.active_model_folder = folder;
                    self.model_files = files;
                    self.model_revision += 1;
                }
                WorkerMessage::HistoryResults(results) => {
                    self.apply_history_results(results);
                }
                WorkerMessage::PromptSubmitFailed { prompt_id, message } => {
                    self.finish_queue_job(Some(&prompt_id));
                    let formatted = format_error_message(&message);
                    self.status_banner = Some(formatted.clone());
                    self.push_toast(NoticeTone::Error, formatted, None);
                }
                WorkerMessage::AssetReady {
                    result_id, image, ..
                } => {
                    self.fetching_assets.remove(&result_id);
                    if self.take(&result_id).is_some() {
                        self.cache_image(result_id, image);
                    }
                }
                WorkerMessage::Socket(ev) => match ev {
                    SocketEvent::Connection { state, message } => {
                        if !(self.connection == ConnectionState::Disconnected
                            && state == ConnectionState::Connecting)
                        {
                            self.connection = state;
                            if state == ConnectionState::Connected {
                                self.reconnect_at = None;
                                self.status_banner = None;
                            }
                        }
                        if let Some(m) = message {
                            self.status_banner = Some(m);
                        }
                    }
                    SocketEvent::ExecutionStart { prompt_id } => {
                        for job in &mut self.queue {
                            job.running = job.prompt_id == prompt_id;
                        }
                        self.run_phase = ActiveRunPhase::Running {
                            prompt_id,
                            step: 0,
                            max_steps: 1,
                            node_id: None,
                            started_at: now,
                        };
                    }
                    SocketEvent::Executing { prompt_id, node_id } => {
                        if let ActiveRunPhase::Running {
                            node_id: cur_node, ..
                        } = &mut self.run_phase
                        {
                            *cur_node = node_id.clone();
                        } else if let Some(pid) = prompt_id {
                            for job in &mut self.queue {
                                job.running = job.prompt_id == pid;
                            }
                            self.run_phase = ActiveRunPhase::Running {
                                prompt_id: pid,
                                step: 0,
                                max_steps: 1,
                                node_id,
                                started_at: now,
                            };
                        }
                    }
                    SocketEvent::Progress {
                        value,
                        max,
                        node_id,
                    } => {
                        if let ActiveRunPhase::Running {
                            step,
                            max_steps,
                            node_id: cur_node,
                            ..
                        } = &mut self.run_phase
                        {
                            *step = value;
                            *max_steps = max.max(1);
                            if node_id.is_some() {
                                *cur_node = node_id;
                            }
                        }
                    }
                    SocketEvent::Preview { bytes, .. } => {
                        if self.live_preview {
                            if let Some(cache) = &self.image_cache {
                                self.live_preview_image = Some(cache.load(bytes));
                            }
                        }
                    }
                    SocketEvent::ExecutionSuccess { prompt_id } => {
                        self.refresh_stats();
                        let dur = if let ActiveRunPhase::Running { started_at, .. } = self.run_phase
                        {
                            (now - started_at).max(0.1)
                        } else {
                            1.0
                        };
                        let lookup_pid = prompt_id.clone().or_else(|| {
                            self.queue
                                .iter()
                                .find(|j| j.running)
                                .map(|j| j.prompt_id.clone())
                        });
                        self.run_phase = ActiveRunPhase::Done { duration_secs: dur };
                        self.live_preview_image = None;
                        self.finish_queue_job(prompt_id.as_deref());
                        self.fetch_prompt_history(lookup_pid);
                        if self.auto_queue && self.queue.is_empty() && !self.demo_mode {
                            self.generate(now);
                        }
                    }
                    SocketEvent::ExecutionError {
                        prompt_id, message, ..
                    } => {
                        self.finish_queue_job(prompt_id.as_deref());
                        self.run_phase = ActiveRunPhase::Failed {
                            message: message.clone(),
                        };
                        self.live_preview_image = None;
                        self.status_banner = Some(message);
                    }
                    SocketEvent::ExecutionInterrupted { prompt_id } => {
                        self.finish_queue_job(prompt_id.as_deref());
                        self.run_phase = ActiveRunPhase::Stopped;
                        self.live_preview_image = None;
                    }
                    SocketEvent::StatusChanged => {}
                },
                WorkerMessage::ServiceStatus { request, result }
                    if request == self.service_request =>
                {
                    match result {
                        Ok(state_str) => {
                            self.service_state = match state_str.as_str() {
                                "active" | "start" | "restart" => ServiceState::Active,
                                "inactive" | "stop" => ServiceState::Inactive,
                                "activating" => ServiceState::Activating,
                                "failed" => ServiceState::Failed,
                                _ => ServiceState::Unknown,
                            };
                            self.service_message = None;
                        }
                        Err(err) => self.service_failed(err),
                    }
                }
                WorkerMessage::LauncherFailed { request, error }
                    if request == self.service_request && self.retry_until.is_some() =>
                {
                    self.service_failed(error);
                }
                WorkerMessage::ServiceStatus { .. } | WorkerMessage::LauncherFailed { .. } => {}
                WorkerMessage::SavedMessage(msg) => {
                    self.push_toast(NoticeTone::Success, msg, None);
                }
                WorkerMessage::ErrorMessage(err) => {
                    self.push_toast(
                        NoticeTone::Error,
                        err,
                        Some(("Server".into(), NoticeAction::OpenServer)),
                    );
                }
                WorkerMessage::ResultDeleted { result_id, result } => match result {
                    Ok(()) => {
                        self.remove_local_take(&result_id);
                        self.push_toast(NoticeTone::Success, "Deleted image.", None);
                    }
                    Err(err) => {
                        self.push_toast(NoticeTone::Error, err, None);
                    }
                },
                WorkerMessage::ImageUploaded {
                    node_id,
                    key,
                    result,
                } => {
                    self.reference_image_uploading = false;
                    match result {
                        Ok(name) => {
                            if let Some(wf) = self.active_workflow_mut() {
                                wf.prompt = with_input(&wf.prompt, &node_id, &key, json!(name));
                            }
                            self.push_toast(NoticeTone::Success, "Reference image uploaded.", None);
                        }
                        Err(err) => {
                            self.push_toast(NoticeTone::Error, err, None);
                        }
                    }
                }
            }
        }

        // Step simulated demo runs deterministically on Rune's virtual/real clock
        if let Some(due) = self.demo_next_tick {
            if now >= due {
                changed = true;
                if let ActiveRunPhase::Running {
                    prompt_id,
                    step,
                    max_steps,
                    started_at,
                    ..
                } = self.run_phase.clone()
                {
                    if step < max_steps {
                        let next_step = step + 2;
                        let node = if next_step < 4 {
                            "1"
                        } else if next_step < max_steps - 2 {
                            "5"
                        } else {
                            "6"
                        };
                        self.run_phase = ActiveRunPhase::Running {
                            prompt_id,
                            step: next_step.min(max_steps),
                            max_steps,
                            node_id: Some(node.into()),
                            started_at,
                        };
                        self.update_demo_preview(next_step.min(max_steps), max_steps);
                        let next_due = now + 0.08;
                        self.demo_next_tick = Some(next_due);
                        tx.wake_after(std::time::Duration::from_millis(80));
                    } else {
                        // Finish demo run and append generated result
                        let duration = (now - started_at).max(0.8);
                        if !self.queue.is_empty() {
                            let job = self.queue.remove(0);
                            let dims = job.parent.as_ref().and_then(|id| {
                                self.results.iter().find(|r| &r.id == id)?.dimensions
                            });
                            let (frame_rate, frame_count) = video_meta(&job.prompt);
                            let animated = job.action == ActionKind::Animate;
                            let idx = self.results.len() + 1;
                            let filename =
                                format!("studio_{idx:04}.{}", if animated { "mp4" } else { "png" });
                            let rid = format!("demo|run-{idx:02}|7|/{filename}");
                            let dims = match job.action {
                                ActionKind::Upscale => {
                                    dims.map(|d| comfy_core::types::Dimensions {
                                        width: d.width.saturating_mul(2),
                                        height: d.height.saturating_mul(2),
                                    })
                                }
                                ActionKind::Animate => job.prompt.values().find_map(|n| {
                                    Some(comfy_core::types::Dimensions {
                                        width: n.inputs.get("width")?.as_u64()? as u32,
                                        height: n.inputs.get("height")?.as_u64()? as u32,
                                    })
                                }),
                                _ => dims,
                            };
                            let new_res = GenerationResult {
                                id: rid.clone(),
                                prompt_id: format!("run-{idx:02}"),
                                node_id: "7".into(),
                                asset: comfy_core::types::Asset {
                                    filename,
                                    subfolder: "ComfyStudio".into(),
                                    kind: if self.output_mode == OutputMode::Preview {
                                        "temp".into()
                                    } else {
                                        "output".into()
                                    },
                                    revision: Some(format!("run-{idx:02}")),
                                },
                                title: prompt_text(&job.prompt),
                                prompt: job.prompt,
                                workflow: job.workflow_name,
                                created: 1_763_201_000_000 + (idx as u64 * 1000),
                                duration_secs: Some(duration),
                                dimensions: dims.or(Some(comfy_core::types::Dimensions {
                                    width: 1024,
                                    height: 1024,
                                })),
                                media: if animated {
                                    MediaKind::Video
                                } else {
                                    MediaKind::Image
                                },
                                server: DEMO_SERVER.into(),
                                by_studio: true,
                                action: job.action,
                                parent: job.parent,
                                project: Some(job.project),
                                animated,
                                frame_rate,
                                frame_count,
                                input_ref: None,
                            };
                            self.render_demo_take(&new_res, idx);
                            self.push_new_result(new_res);
                        }
                        self.live_preview_image = None;

                        if let Some(next_job) = self.queue.first_mut() {
                            next_job.running = true;
                            let pid = next_job.prompt_id.clone();
                            self.run_phase = ActiveRunPhase::Running {
                                prompt_id: pid,
                                step: 1,
                                max_steps: demo_steps(next_job.action),
                                node_id: Some("5".into()),
                                started_at: now,
                            };
                            self.demo_next_tick = Some(now + 0.08);
                            tx.wake_after(std::time::Duration::from_millis(80));
                        } else if self.auto_queue {
                            self.demo_next_tick = None;
                            self.run_phase = ActiveRunPhase::Done {
                                duration_secs: duration,
                            };
                            self.generate(now);
                            if self.demo_next_tick.is_some() {
                                tx.wake_after(std::time::Duration::from_millis(80));
                            }
                        } else {
                            self.demo_next_tick = None;
                            self.run_phase = ActiveRunPhase::Done {
                                duration_secs: duration,
                            };
                        }
                    }
                }
            } else {
                let wait_ms = ((due - now).max(0.01) * 1000.0) as u64;
                tx.wake_after(std::time::Duration::from_millis(wait_ms));
            }
        }

        // If the UI flipped `demo_mode` directly, swap fixtures & connection cleanly
        if self.demo_mode != self.last_demo_mode {
            if self.demo_mode {
                self.enter_demo();
            } else {
                self.leave_demo();
            }
            changed = true;
        }

        // A number field lost focus (a click elsewhere): apply what was typed.
        if self.number_target.is_some() && !self.number_edit.focused {
            self.commit_number_edit();
            changed = true;
        }

        // Auto-dismiss expired toasts and schedule the next wakeup while any remain.
        if !self.toasts.is_empty() {
            for toast in &mut self.toasts {
                if toast.expires_at.is_none() {
                    let ttl = toast_ttl_secs(toast.tone, toast.action.is_some());
                    toast.expires_at = Some(now + ttl);
                }
            }
            let before = self.toasts.len();
            self.toasts
                .retain(|t| t.expires_at.is_none_or(|due| now < due));
            if self.toasts.len() != before {
                changed = true;
            }
            if let Some(earliest) = self
                .toasts
                .iter()
                .filter_map(|t| t.expires_at)
                .min_by(f64::total_cmp)
            {
                let wait_ms = ((earliest - now).max(0.05) * 1000.0) as u64;
                tx.wake_after(Duration::from_millis(wait_ms));
            }
        }

        // The start window ran out without a connection: say so once and stop trying.
        if self.retry_until.is_some_and(|until| now >= until)
            && self.connection == ConnectionState::Disconnected
        {
            self.retry_until = None;
            self.reconnect_at = None;
            if self.service_state == ServiceState::Activating {
                self.service_state = ServiceState::Unknown;
            }
            self.status_banner = Some(
                "ComfyUI did not come up within two minutes. Check its console, then press Connect."
                    .into(),
            );
            changed = true;
        }

        // Retry every few seconds only inside the window that Start or Restart opened.
        if !self.demo_mode
            && self.connection == ConnectionState::Disconnected
            && self.retry_until.is_some_and(|until| now < until)
        {
            match self.reconnect_at {
                None => {
                    self.reconnect_at = Some(now + 5.0);
                    tx.wake_after(Duration::from_secs(5));
                }
                Some(due) if now >= due => {
                    self.reconnect_at = None;
                    self.connect_live_server();
                    changed = true;
                }
                Some(due) => {
                    let wait_ms = ((due - now).max(0.05) * 1000.0) as u64;
                    tx.wake_after(Duration::from_millis(wait_ms));
                }
            }
        }

        // Persist settings whenever any tracked preference changed (e.g. appearance, sidebar, inspector)
        // Collection edits flag themselves at the mutation site. Compare only small
        // preferences here, since Rune can poll on every drag and playback frame.
        if self.preferences_dirty
            || self.last_saved_settings.as_ref().is_none_or(|old| {
                old.demo_mode != self.demo_mode
                    || old.appearance != self.appearance
                    || old.active_project != self.active_project
                    || old.run_on_press != self.run_on_press
                    || old.vary_count != self.vary_count
                    || old.seed_mode != self.seed_mode
                    || old.preview_method != self.preview_method
                    || old.live_preview != self.live_preview
                    || old.output_mode != self.output_mode
                    || old.show_negative != self.show_negative
                    || old.viewer_info_open != self.viewer_info_open
                    || old.sidebar_open != self.sidebar.is_open()
                    || old.inspector_open != self.inspector.is_open()
                    || old.image_count != self.batch_runs
                    || old.batch_mode
                        != match self.batch_mode {
                            BatchMode::Queue => "queue",
                            BatchMode::Latent => "latent",
                        }
                    || old.tag_style
                        != match self.tag_style {
                            TagStyle::Underscores => "underscores",
                            TagStyle::Spaces => "spaces",
                        }
                    || old.gallery_filter
                        != match self.gallery_filter {
                            GalleryFilter::All => "all",
                            GalleryFilter::Favorites => "favorites",
                            GalleryFilter::Saved => "saved",
                            GalleryFilter::Temp => "temp",
                        }
            })
        {
            self.save_settings();
        }

        changed
    }
}

async fn fetch_server_workflows(
    client: &ComfyClient,
    server: &str,
    defs: &NodeDefinitions,
) -> Vec<Workflow> {
    let mut loaded = Vec::new();
    for dir in [WORKFLOW_DIR, RECIPE_DIR] {
        let route = format!(
            "/userdata?dir={}&recurse=true",
            comfy_core::server_files::percent_encode_component(dir)
        );
        let Ok(Value::Array(files)) = client.request_json(server, &route, "GET", None).await else {
            continue;
        };
        let prefix = format!("{dir}/");
        for entry in &files {
            let Some(raw_name) = entry
                .as_str()
                .or_else(|| entry.get("path").and_then(Value::as_str))
            else {
                continue;
            };
            let normalized = raw_name.replace('\\', "/");
            let rel = normalized.trim_start_matches('/');
            let rel = rel.strip_prefix(&prefix).unwrap_or(rel);
            if rel.is_empty() || !rel.to_ascii_lowercase().ends_with(".json") {
                continue;
            }
            let full = format!("{dir}/{rel}");
            let get_route = userdata_route(&full, None);
            let Ok(raw) = client.request_json(server, &get_route, "GET", None).await else {
                continue;
            };
            if dir == RECIPE_DIR {
                if let Some(mut wf) = workflow_from_recipe(&raw, &full, server) {
                    if wf.synced_hash.is_none() {
                        wf.synced_hash = hash_workflow_state(&wf).ok();
                    }
                    loaded.push(wf);
                }
            } else if let Ok(mut wf) = import_workflow(
                &raw,
                rel,
                defs,
                WorkflowSource::Server,
                Some(server.to_string()),
            ) {
                wf.server_file = Some(full);
                wf.synced_hash = hash_workflow_state(&wf).ok();
                loaded.push(wf);
            }
        }
    }
    loaded.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    });
    loaded
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::AppSettings;

    #[test]
    fn launcher_failure_stops_retries_and_survives_a_late_connection_error() {
        let mut app = StudioApp::init_with_settings(AppSettings::default());
        app.connection = ConnectionState::Disconnected;
        app.service_request = 2;
        app.service_state = ServiceState::Activating;
        app.retry_until = Some(120.0);
        app.reconnect_at = Some(3.0);
        let (sender, receiver) = mpsc::channel();
        app.rx = Some(receiver);
        let mut rt =
            rune::Runtime::new(app, crate::view, (1440.0, 900.0), rune::Env::new(true, 2.0));
        rt.poll = Some(crate::poll);

        sender
            .send(WorkerMessage::LauncherFailed {
                request: 1,
                error: "Old launcher failed.".into(),
            })
            .unwrap();
        rt.frame(0.0);
        assert!(rt.state.is_starting());

        let error =
            r"The ComfyUI launcher exited with exit code: 1. See D:\AI Stack\comfyui-studio.log.";
        sender
            .send(WorkerMessage::LauncherFailed {
                request: 2,
                error: error.into(),
            })
            .unwrap();
        sender
            .send(WorkerMessage::ConnectFailed("Connection refused.".into()))
            .unwrap();
        rt.frame(0.1);

        assert!(!rt.state.is_starting());
        assert!(rt.state.reconnect_at.is_none());
        assert_eq!(rt.state.service_state, ServiceState::Error);
        assert_eq!(rt.state.status_banner.as_deref(), Some(error));
    }

    #[test]
    fn live_init_starts_empty_and_connecting_and_demo_swaps_fixtures() {
        let mut app = StudioApp::init_with_settings(AppSettings::default());
        assert!(!app.demo_mode);
        assert_eq!(app.connection, ConnectionState::Connecting);
        assert!(app.results.is_empty());
        assert!(app.queue.is_empty());
        assert!(app.stats.is_none());
        assert!(app.extension_packs.is_empty());
        assert!(app.snapshots.is_empty());
        assert!(app.server_logs.is_empty());
        assert!(app.model_files.is_empty());

        app.enter_demo();
        assert!(app.demo_mode);
        assert_eq!(app.connection, ConnectionState::Connected);
        assert!(!app.results.is_empty());
        assert!(app.stats.is_some());
        assert!(!app.extension_packs.is_empty());

        app.leave_demo();
        assert!(!app.demo_mode);
        assert_eq!(app.connection, ConnectionState::Connecting);
        assert!(app.results.is_empty());
        assert!(app.stats.is_none());
        assert!(app.extension_packs.is_empty());
    }

    #[test]
    fn typed_numbers_apply_clamped_and_bad_text_changes_nothing() {
        let mut app = StudioApp::init();
        let wf = app.active_workflow().cloned().unwrap();
        let (nid, _) = wf
            .prompt
            .iter()
            .find(|(_, n)| n.inputs.contains_key("cfg"))
            .map(|(id, n)| (id.clone(), n.clone()))
            .unwrap();
        let target = |id: &str| NumberTarget {
            id: id.into(),
            node_id: nid.clone(),
            key: "cfg".into(),
            min: Some(0.0),
            max: Some(30.0),
            integer: false,
        };
        let cfg = |app: &StudioApp| {
            app.active_workflow().unwrap().prompt[&nid].inputs["cfg"]
                .as_f64()
                .unwrap()
        };

        app.begin_number_edit(target("a"), "6.5");
        app.number_edit.replace_text("7.25");
        app.commit_number_edit();
        assert_eq!(cfg(&app), 7.25);
        assert!(app.number_target.is_none());

        app.begin_number_edit(target("a"), "7.25");
        app.number_edit.replace_text("99");
        app.commit_number_edit();
        assert_eq!(cfg(&app), 30.0, "clamped to the input's maximum");

        app.begin_number_edit(target("a"), "30");
        app.number_edit.replace_text("abc");
        app.commit_number_edit();
        assert_eq!(cfg(&app), 30.0, "text that isn't a number leaves the value");
    }

    #[test]
    fn history_to_push_new_result_updates_results_and_selection() {
        let mut app = StudioApp::init_with_settings(AppSettings::default());
        let server = "http://127.0.0.1:8188";
        let history = json!({
            "prompt-123": {
                "prompt": [
                    0,
                    "prompt-123",
                    {
                        "6": { "class_type": "CLIPTextEncode", "inputs": { "text": "observatory at dusk" } },
                        "9": { "class_type": "SaveImage", "inputs": { "filename_prefix": "ComfyUI", "images": ["8", 0] } }
                    },
                    {
                        "studio_workflow": "Starter",
                        "create_time": 1_763_205_000_000u64
                    }
                ],
                "outputs": {
                    "9": {
                        "images": [
                            { "filename": "ComfyUI_00001_.png", "subfolder": "", "type": "output" }
                        ]
                    }
                },
                "status": {
                    "messages": [
                        ["execution_start", { "timestamp": 1_763_205_000_000u64 }],
                        ["execution_success", { "timestamp": 1_763_205_002_500u64 }]
                    ]
                }
            }
        });

        let parsed = results_from_history(&history, server);
        assert_eq!(parsed.len(), 1);
        let added = app.apply_history_results(parsed.clone());
        assert_eq!(added.len(), 1);
        assert_eq!(app.results.len(), 1);
        assert_eq!(
            app.selected_result_id.as_deref(),
            Some(app.results[0].id.as_str())
        );
        assert_eq!(app.results[0].prompt_id, "prompt-123");
        assert_eq!(app.results[0].asset.filename, "ComfyUI_00001_.png");
        assert_eq!(app.results[0].duration_secs, Some(2.5));

        // Duplicate history entries are ignored
        let dup = app.apply_history_results(parsed);
        assert!(dup.is_empty());
        assert_eq!(app.results.len(), 1);

        // When follow_latest is false, a new result inserts at front without changing selection
        let first_id = app.results[0].id.clone();
        app.follow_latest = false;
        let history2 = json!({
            "prompt-456": {
                "prompt": [0, "prompt-456", {}, { "create_time": 1_763_205_010_000u64 }],
                "outputs": {
                    "9": { "images": [{ "filename": "ComfyUI_00002_.png", "subfolder": "", "type": "output" }] }
                }
            }
        });
        let parsed2 = results_from_history(&history2, server);
        app.apply_history_results(parsed2);
        assert_eq!(app.results.len(), 2);
        assert_eq!(app.results[0].prompt_id, "prompt-456");
        assert_eq!(app.selected_result_id.as_deref(), Some(first_id.as_str()));
    }

    #[test]
    fn finish_queue_job_drops_by_prompt_id_and_advances_running() {
        let mut app = StudioApp::init_with_settings(AppSettings::default());
        app.queue = vec![
            QueuedJob {
                prompt_id: "p1".into(),
                workflow_name: "WF".into(),
                summary: "one".into(),
                running: true,
                ..Default::default()
            },
            QueuedJob {
                prompt_id: "p2".into(),
                workflow_name: "WF".into(),
                summary: "two".into(),
                running: false,
                ..Default::default()
            },
            QueuedJob {
                prompt_id: "p3".into(),
                workflow_name: "WF".into(),
                summary: "three".into(),
                running: false,
                ..Default::default()
            },
        ];

        // Drop middle job by prompt_id (e.g. out-of-order completion/error)
        app.finish_queue_job(Some("p2"));
        assert_eq!(app.queue.len(), 2);
        assert_eq!(app.queue[0].prompt_id, "p1");
        assert!(app.queue[0].running);
        assert_eq!(app.queue[1].prompt_id, "p3");
        assert!(!app.queue[1].running);

        // Drop first job and verify next becomes running
        app.finish_queue_job(Some("p1"));
        assert_eq!(app.queue.len(), 1);
        assert_eq!(app.queue[0].prompt_id, "p3");
        assert!(app.queue[0].running);
    }

    #[test]
    fn utc_timestamp_formatting_is_iso_and_compact() {
        let (iso, compact) = format_utc_timestamps(Duration::from_millis(1_763_244_000_123));
        assert_eq!(iso, "2025-11-15T22:00:00Z");
        assert_eq!(compact, "20251115-220000-123");
    }

    #[test]
    fn dismiss_top_overlay_closes_highest_first() {
        let mut app = StudioApp::init();

        // Nothing open returns false.
        assert!(!app.dismiss_top_overlay());

        // Confirmation dialogs and modals sit above the fullscreen viewer.
        app.tune_drawer_open = true;
        app.queue_popover_open = true;
        app.generate_menu_open = true;
        app.gallery_detail_id = Some("r1".into());
        app.results = comfy_core::demo::demo_results()
            .into_iter()
            .map(Arc::new)
            .collect();
        app.projects = vec![crate::projects::main_project(comfy_core::demo::DEMO_SERVER)];
        app.projects[0].compare = app.results.iter().take(2).map(|r| r.id.clone()).collect();
        crate::compare::open(&mut app);
        app.viewer_fullscreen = true;
        app.palette_open = true;
        app.settings_open = true;
        app.save_dialog_open = true;
        app.shortcut_sheet_open = true;
        app.rename_tab_id = Some("wf1".into());
        app.delete_confirm_id = Some("r2".into());
        app.service_confirm_action = Some("stop");
        app.sidebar.set_open(true);
        app.tile_menu = Some("r1".into());
        app.project_open = true;
        app.open_chip = Some("size".into());

        assert!(app.dismiss_top_overlay());
        assert!(app.service_confirm_action.is_none() && app.delete_confirm_id.is_some());
        assert!(app.dismiss_top_overlay());
        assert!(app.delete_confirm_id.is_none() && app.rename_tab_id.is_some());
        assert!(app.dismiss_top_overlay());
        assert!(app.rename_tab_id.is_none() && app.shortcut_sheet_open);
        assert!(app.dismiss_top_overlay());
        assert!(!app.shortcut_sheet_open && app.save_dialog_open);
        assert!(app.dismiss_top_overlay());
        assert!(!app.save_dialog_open && app.settings_open);
        assert!(app.dismiss_top_overlay());
        assert!(!app.settings_open && app.palette_open);
        assert!(app.dismiss_top_overlay());
        assert!(!app.palette_open && app.compare_view.is_some());
        assert!(app.dismiss_top_overlay());
        assert!(app.compare_view.is_none() && app.tile_menu.is_some());
        assert!(app.dismiss_top_overlay());
        assert!(app.tile_menu.is_none() && app.project_open);
        assert!(app.dismiss_top_overlay());
        assert!(!app.project_open && app.generate_menu_open);
        assert!(app.dismiss_top_overlay());
        assert!(!app.generate_menu_open && app.open_chip.is_some());
        assert!(app.dismiss_top_overlay());
        assert!(app.open_chip.is_none() && app.queue_popover_open);
        assert!(app.dismiss_top_overlay());
        assert!(!app.queue_popover_open && app.sidebar.is_open());
        assert!(app.dismiss_top_overlay());
        assert!(!app.sidebar.is_open() && app.tune_drawer_open);
        assert!(app.dismiss_top_overlay());
        assert!(!app.tune_drawer_open && app.viewer_fullscreen);
        assert!(app.dismiss_top_overlay());
        assert!(!app.viewer_fullscreen && app.gallery_detail_id.is_some());
        assert!(app.dismiss_top_overlay());
        assert!(app.gallery_detail_id.is_none());
        assert!(!app.dismiss_top_overlay());
    }

    #[test]
    fn sidebar_starts_closed_even_when_an_old_setting_says_open() {
        let saved = AppSettings {
            sidebar_open: true,
            ..AppSettings::default()
        };
        let app = StudioApp::init_with_settings(saved);
        assert!(!app.sidebar.is_open());
    }

    #[test]
    fn duplicate_and_rename_tab() {
        let mut app = StudioApp::init();
        let original_id = app.active_workflow_id.clone();
        let original_name = app.active_workflow().unwrap().name.clone();
        let count = app.workflows.len();

        app.duplicate_tab(&original_id);
        assert_eq!(app.workflows.len(), count + 1);
        let dup_id = app.active_workflow_id.clone();
        assert_ne!(dup_id, original_id);
        assert_eq!(
            app.active_workflow().unwrap().name,
            format!("{original_name} copy")
        );
        assert!(app.open_tabs.contains(&dup_id));

        app.rename_tab(&dup_id, "  Renamed workflow  ".to_string());
        assert_eq!(app.active_workflow().unwrap().name, "Renamed workflow");

        // Empty names are ignored.
        app.rename_tab(&dup_id, "   ".to_string());
        assert_eq!(app.active_workflow().unwrap().name, "Renamed workflow");
    }

    #[test]
    fn prompt_history_records_and_steps() {
        let mut app = StudioApp::init();
        app.record_prompt_history("a castle at dawn");
        app.record_prompt_history("a quiet harbor");
        app.record_prompt_history("a castle at dawn");
        assert_eq!(app.prompt_history.len(), 3);
        app.prompt_edit.replace_text("unfinished draft");

        // Back once selects the most recent entry.
        app.step_prompt_history(-1);
        assert_eq!(app.prompt_edit.text, "a castle at dawn");
        assert_eq!(app.prompt_history_index, Some(2));
        app.step_prompt_history(-1);
        assert_eq!(app.prompt_edit.text, "a quiet harbor");
        assert_eq!(app.prompt_history_index, Some(1));

        // Forward past the newest restores the unsent draft.
        app.step_prompt_history(1);
        assert_eq!(app.prompt_edit.text, "a castle at dawn");
        app.step_prompt_history(1);
        assert_eq!(app.prompt_history_index, None);
        assert_eq!(app.prompt_edit.text, "unfinished draft");

        // Blank input records nothing.
        app.record_prompt_history("   ");
        assert_eq!(app.prompt_history.len(), 3);
    }

    #[test]
    fn delete_result_in_demo_removes_and_reselects() {
        let mut app = StudioApp::init();
        assert!(app.demo_mode);
        let first = app.results.first().cloned().unwrap();
        app.selected_result_id = Some(first.id.clone());
        app.favorites.insert(first.id.clone());

        app.delete_result(&first.id);
        assert!(!app.results.iter().any(|r| r.id == first.id));
        assert!(!app.favorites.contains(&first.id));
        assert_ne!(app.selected_result_id.as_deref(), Some(first.id.as_str()));
        assert!(
            app.toasts
                .iter()
                .any(|t| t.tone == NoticeTone::Success && t.message == "Deleted image.")
        );

        // Unknown ids are ignored.
        let count = app.results.len();
        app.delete_result("demo|missing");
        assert_eq!(app.results.len(), count);
    }

    /// Definitions for the starter SDXL graph, with `input_order` so widget keys
    /// line up with `widgets_values` the way the server's object_info does.
    fn sdxl_defs() -> NodeDefinitions {
        use comfy_core::types::{NodeDefinition, NodeInputOrder, NodeInputsSpec};
        use std::collections::BTreeMap;
        let spec = |required: &[(&str, Value)], order: &[&str]| NodeDefinition {
            input: NodeInputsSpec {
                required: required
                    .iter()
                    .cloned()
                    .map(|(k, v)| (k.to_string(), v))
                    .collect(),
                optional: BTreeMap::new(),
            },
            input_order: Some(NodeInputOrder {
                required: order.iter().map(|s| s.to_string()).collect(),
                optional: Vec::new(),
            }),
            ..Default::default()
        };
        let mut defs = NodeDefinitions::new();
        defs.insert(
            "CheckpointLoaderSimple".into(),
            NodeDefinition {
                output: Some(vec!["MODEL".into(), "CLIP".into(), "VAE".into()]),
                ..spec(
                    &[(
                        "ckpt_name",
                        json!([["sd_xl_base_1.0.safetensors", "other.safetensors"]]),
                    )],
                    &["ckpt_name"],
                )
            },
        );
        defs.insert(
            "CLIPTextEncode".into(),
            spec(
                &[
                    ("text", json!(["STRING", { "multiline": true }])),
                    ("clip", json!(["CLIP"])),
                ],
                &["clip", "text"],
            ),
        );
        defs.insert(
            "EmptyLatentImage".into(),
            NodeDefinition {
                output: Some(vec!["LATENT".into()]),
                ..spec(
                    &[
                        ("width", json!(["INT", { "default": 512 }])),
                        ("height", json!(["INT", { "default": 512 }])),
                        ("batch_size", json!(["INT", { "default": 1 }])),
                    ],
                    &["width", "height", "batch_size"],
                )
            },
        );
        defs.insert(
            "KSampler".into(),
            NodeDefinition {
                output: Some(vec!["LATENT".into()]),
                ..spec(
                    &[
                        ("model", json!(["MODEL"])),
                        ("positive", json!(["CONDITIONING"])),
                        ("negative", json!(["CONDITIONING"])),
                        ("latent_image", json!(["LATENT"])),
                        ("seed", json!(["INT", { "default": 0 }])),
                        ("steps", json!(["INT", { "default": 20 }])),
                        ("cfg", json!(["FLOAT", { "default": 8.0 }])),
                        ("sampler_name", json!([["euler", "dpmpp_2m"]])),
                        ("scheduler", json!([["normal", "karras"]])),
                        ("denoise", json!(["FLOAT", { "default": 1.0 }])),
                    ],
                    &[
                        "model",
                        "positive",
                        "negative",
                        "latent_image",
                        "seed",
                        "steps",
                        "cfg",
                        "sampler_name",
                        "scheduler",
                        "denoise",
                    ],
                )
            },
        );
        defs.insert(
            "VAEDecode".into(),
            spec(
                &[("samples", json!(["LATENT"])), ("vae", json!(["VAE"]))],
                &["samples", "vae"],
            ),
        );
        defs.insert(
            "SaveImage".into(),
            spec(
                &[
                    ("images", json!(["IMAGE"])),
                    ("filename_prefix", json!(["STRING"])),
                ],
                &["images", "filename_prefix"],
            ),
        );
        defs
    }

    /// A minimal editor graph matching the starter SDXL prompt.
    fn sdxl_editor_graph() -> Value {
        json!({
            "last_node_id": 7,
            "last_link_id": 6,
            "nodes": [
                { "id": 1, "type": "CheckpointLoaderSimple", "title": "Load Checkpoint",
                  "pos": [40, 40], "size": [315, 98], "order": 0, "mode": 0,
                  "outputs": [
                      { "name": "MODEL", "type": "MODEL", "links": [1], "slot_index": 0 },
                      { "name": "CLIP", "type": "CLIP", "links": [2, 3], "slot_index": 1 },
                      { "name": "VAE", "type": "VAE", "links": [4], "slot_index": 2 }
                  ],
                  "widgets_values": ["sd_xl_base_1.0.safetensors"] },
                { "id": 2, "type": "CLIPTextEncode", "title": "Positive Prompt",
                  "pos": [400, 40], "size": [315, 120], "order": 1, "mode": 0,
                  "inputs": [{ "name": "clip", "type": "CLIP", "link": 2 }],
                  "outputs": [{ "name": "CONDITIONING", "type": "CONDITIONING", "links": [5], "slot_index": 0 }],
                  "widgets_values": ["cinematic architectural courtyard at dusk, warm lantern light, rain reflections on slate stone, 35mm film"] },
                { "id": 3, "type": "CLIPTextEncode", "title": "Negative Prompt",
                  "pos": [400, 200], "size": [315, 120], "order": 2, "mode": 0,
                  "inputs": [{ "name": "clip", "type": "CLIP", "link": 3 }],
                  "outputs": [{ "name": "CONDITIONING", "type": "CONDITIONING", "links": [6], "slot_index": 0 }],
                  "widgets_values": ["blurry, watermark, oversaturated, deformed"] },
                { "id": 4, "type": "EmptyLatentImage", "title": "Empty Latent",
                  "pos": [40, 300], "size": [315, 110], "order": 3, "mode": 0,
                  "outputs": [{ "name": "LATENT", "type": "LATENT", "links": [7], "slot_index": 0 }],
                  "widgets_values": [1024, 1024, 1] },
                { "id": 5, "type": "KSampler", "title": "KSampler",
                  "pos": [760, 40], "size": [315, 262], "order": 4, "mode": 0,
                  "inputs": [
                      { "name": "model", "type": "MODEL", "link": 1 },
                      { "name": "positive", "type": "CONDITIONING", "link": 5 },
                      { "name": "negative", "type": "CONDITIONING", "link": 6 },
                      { "name": "latent_image", "type": "LATENT", "link": 7 }
                  ],
                  "outputs": [{ "name": "LATENT", "type": "LATENT", "links": [8], "slot_index": 0 }],
                  "widgets_values": [420819, "randomize", 28, 6.5, "dpmpp_2m", "karras", 1.0] },
                { "id": 6, "type": "VAEDecode", "title": "VAE Decode",
                  "pos": [1100, 40], "size": [315, 82], "order": 5, "mode": 0,
                  "inputs": [
                      { "name": "samples", "type": "LATENT", "link": 8 },
                      { "name": "vae", "type": "VAE", "link": 4 }
                  ],
                  "outputs": [{ "name": "IMAGE", "type": "IMAGE", "links": [9], "slot_index": 0 }] },
                { "id": 7, "type": "SaveImage", "title": "Save Image",
                  "pos": [1450, 40], "size": [315, 98], "order": 6, "mode": 0,
                  "inputs": [{ "name": "images", "type": "IMAGE", "link": 9 }],
                  "widgets_values": ["ComfyStudio"] }
            ],
            "links": [
                [1, 1, 0, 5, 0, "MODEL"],
                [2, 1, 1, 2, 0, "CLIP"],
                [3, 1, 1, 3, 0, "CLIP"],
                [4, 1, 2, 6, 1, "VAE"],
                [5, 2, 0, 5, 1, "CONDITIONING"],
                [6, 3, 0, 5, 2, "CONDITIONING"],
                [7, 4, 0, 5, 3, "LATENT"],
                [8, 5, 0, 6, 0, "LATENT"],
                [9, 6, 0, 7, 0, "IMAGE"]
            ]
        })
    }

    #[test]
    fn generate_records_prompt_history() {
        let mut app = StudioApp::init();
        assert!(app.demo_mode);
        let before = app.prompt_history.len();
        let text = app.prompt_edit.text.clone();
        app.generate(0.0);
        assert_eq!(
            app.prompt_history.last().map(|s| s.as_str()),
            Some(text.as_str())
        );
        assert!(app.prompt_history.len() > before);
    }

    #[test]
    fn save_mode_update_requires_editor_graph_and_verified_patch() {
        let mut app = StudioApp::init();
        app.demo_mode = false;
        app.definitions = sdxl_defs();
        app.save_mode = SaveMode::UpdateWorkflow;
        app.save_name_edit.replace_text("SDXL Studio");

        // A recipe-only workflow (no editor `original`) cannot update in place,
        // even when it points at a real server file.
        let server_url = app.profile.url.clone();
        let wf = app.active_workflow_mut().unwrap();
        wf.server = Some(server_url);
        wf.server_file = Some("workflows/SDXL Studio.json".into());
        app.save_recipe_to_server_or_local();
        assert!(
            app.toasts
                .iter()
                .any(|t| t.tone == NoticeTone::Error && t.message.contains("no editor file"))
        );

        // A workflow whose server file is outside `workflows/` is rejected before patching.
        app.toasts.clear();
        let wf = app.active_workflow_mut().unwrap();
        wf.original = Some(sdxl_editor_graph());
        wf.server_file = Some("comfy-studio/recipes/SDXL Studio.json".into());
        app.save_recipe_to_server_or_local();
        assert!(app.toasts.iter().any(|t| t.tone == NoticeTone::Error
            && t.message.contains("did not come from a server file")));
    }

    #[test]
    fn save_mode_new_workflow_rejects_unverifiable_patch() {
        let mut app = StudioApp::init();
        app.demo_mode = false;
        app.definitions = sdxl_defs();
        app.save_mode = SaveMode::NewWorkflow;
        app.save_name_edit.replace_text("SDXL Studio");

        // An editor graph that does not round-trip fails verification.
        let wf = app.active_workflow_mut().unwrap();
        wf.original = Some(json!({ "nodes": "not an array" }));
        app.save_recipe_to_server_or_local();
        assert!(
            app.toasts.iter().any(
                |t| t.tone == NoticeTone::Error && t.message.contains("cannot be written back")
            )
        );
    }

    #[test]
    fn connect_rejects_url_with_credentials_without_mutating_profile() {
        let mut app = StudioApp::init();
        app.demo_mode = false;
        app.profile.url = "http://127.0.0.1:8188".into();
        app.server_profiles[0].url = "http://127.0.0.1:8188".into();
        app.profile_url_edit
            .replace_text("http://user:secret@127.0.0.1:8188");
        app.connect_live_server();
        assert_eq!(app.connection, ConnectionState::Denied);
        assert_eq!(app.profile.url, "http://127.0.0.1:8188");
        assert_eq!(app.server_profiles[0].url, "http://127.0.0.1:8188");
    }

    #[test]
    fn auth_failure_stops_retries_and_marks_denied() {
        let mut app = StudioApp::init();
        let (tx, rx) = mpsc::channel();
        app.demo_mode = false;
        app.last_demo_mode = false;
        app.rx = Some(rx);
        app.retry_until = Some(100.0);
        let _ = tx.send(WorkerMessage::ConnectFailed(
            "Server returned HTTP 401; will not retry.".into(),
        ));
        let mut rune_tx = rune::Tx::default();
        app.poll(10.0, &mut rune_tx);
        assert_eq!(app.connection, ConnectionState::Denied);
        assert!(app.retry_until.is_none());
        assert!(app.reconnect_at.is_none());
    }

    #[test]
    fn profile_switch_clears_server_state_and_drops_stale_messages() {
        let mut app = StudioApp::init();
        let (tx, rx) = mpsc::channel();
        app.demo_mode = false;
        app.rx = Some(rx);
        let old_gen = app.connection_gen;
        app.server_profiles = vec![
            ServerProfile {
                name: "Server A".into(),
                url: "http://100.0.0.1:8188".into(),
                ssh_host: String::new(),
                service: String::new(),
            },
            ServerProfile {
                name: "Server B".into(),
                url: "http://100.0.0.2:8188".into(),
                ssh_host: String::new(),
                service: String::new(),
            },
        ];
        app.switch_server_profile(1);
        assert!(app.results.is_empty());
        assert!(
            app.workflows
                .iter()
                .all(|w| w.source != WorkflowSource::Server)
        );
        assert_ne!(app.connection_gen, old_gen);

        // A stale response stamped with the old generation is ignored.
        let _ = tx.send(WorkerMessage::Scoped(
            old_gen,
            Box::new(WorkerMessage::HistoryResults(demo_results())),
        ));
        let mut rune_tx = rune::Tx::default();
        app.poll(1.0, &mut rune_tx);
        assert!(app.results.is_empty());
    }

    #[test]
    fn service_stop_and_restart_require_confirmation_when_queued() {
        let mut app = StudioApp::init();
        app.queue.push(QueuedJob {
            prompt_id: "p1".into(),
            workflow_name: "SDXL Studio".into(),
            summary: "test".into(),
            running: true,
            ..Default::default()
        });
        app.service_state = ServiceState::Active;
        app.trigger_service_action("stop");
        assert_eq!(app.service_confirm_action, Some("stop"));
        assert_eq!(app.service_state, ServiceState::Active);

        app.confirm_service_action();
        assert!(app.service_confirm_action.is_none());
        assert_eq!(app.service_state, ServiceState::Inactive);
    }

    #[test]
    fn save_rejects_bypassed_nodes_and_cross_server_update() {
        let mut app = StudioApp::init();
        app.demo_mode = false;
        app.definitions = sdxl_defs();
        app.profile.url = "http://server-b:8188".into();
        app.save_mode = SaveMode::UpdateWorkflow;
        app.save_name_edit.replace_text("SDXL Studio");

        let wf = app.active_workflow_mut().unwrap();
        wf.original = Some(sdxl_editor_graph());
        wf.server_file = Some("workflows/SDXL Studio.json".into());
        wf.server = Some("http://server-a:8188".into());
        app.save_recipe_to_server_or_local();
        assert!(
            app.toasts
                .iter()
                .any(|t| t.tone == NoticeTone::Error && t.message.contains("different server"))
        );

        // Bypassed nodes force recipe-only even on the same server.
        app.toasts.clear();
        let wf = app.active_workflow_mut().unwrap();
        wf.server = Some("http://server-b:8188".into());
        wf.bypassed.push("8".into());
        app.save_recipe_to_server_or_local();
        assert!(
            app.toasts
                .iter()
                .any(|t| t.tone == NoticeTone::Error && t.message.contains("recipe-only"))
        );
    }

    #[test]
    fn clear_queued_jobs_keeps_running_job_intact() {
        let mut app = StudioApp::init();
        app.queue = vec![
            QueuedJob {
                prompt_id: "running-1".into(),
                workflow_name: "SDXL Studio".into(),
                summary: "live".into(),
                running: true,
                ..Default::default()
            },
            QueuedJob {
                prompt_id: "pending-2".into(),
                workflow_name: "SDXL Studio".into(),
                summary: "queued".into(),
                running: false,
                ..Default::default()
            },
        ];
        app.clear_queued_jobs();
        assert_eq!(app.queue.len(), 1);
        assert_eq!(app.queue[0].prompt_id, "running-1");
    }

    #[test]
    fn toasts_auto_dismiss_dedupe_and_cap() {
        let mut app = StudioApp::init();
        let mut tx = rune::Tx::default();
        app.poll(10.0, &mut tx);

        app.push_toast(NoticeTone::Success, "Copied prompt.", None);
        app.push_toast(NoticeTone::Error, "Server failed.", None);
        // Duplicate refreshes expiry without stacking a second card.
        app.push_toast(NoticeTone::Error, "Server failed.", None);
        assert_eq!(app.toasts.len(), 2);

        // Info/Success expires at 4 s, Error stays until 8 s.
        assert!(app.poll(14.1, &mut tx));
        assert_eq!(app.toasts.len(), 1);
        assert_eq!(app.toasts[0].tone, NoticeTone::Error);

        assert!(app.poll(18.1, &mut tx));
        assert!(app.toasts.is_empty());

        // Capped at MAX_VISIBLE_TOASTS.
        for i in 0..6 {
            app.push_toast(NoticeTone::Info, format!("Notice {i}"), None);
        }
        assert_eq!(app.toasts.len(), MAX_VISIBLE_TOASTS);
        assert_eq!(app.toasts[0].message, "Notice 2");
    }

    #[test]
    fn format_error_message_reads_comfyui_json() {
        let node_json = r#"{"error":{"details":"","extra_info":{},"message":"Prompt outputs failed validation"},"node_errors":{"4":{"class_type":"CheckpointLoaderSimple","errors":[{"details":"ckpt_name: 'missing.safetensors' not in list","message":"Value not in list"}]}},"status":400}"#;
        assert_eq!(
            format_error_message(node_json),
            "CheckpointLoaderSimple: Value not in list: ckpt_name: 'missing.safetensors' not in list"
        );

        let detail_json = r#"{"error":{"details":"Exception when validating node: 'foo'","extra_info":{},"message":"Prompt outputs failed validation"},"status":400}"#;
        assert_eq!(
            format_error_message(detail_json),
            "Prompt outputs failed validation: Exception when validating node: 'foo'"
        );

        assert_eq!(format_error_message("Plain error."), "Plain error.");
    }

    #[test]
    fn reconcile_server_workflows_updates_prunes_and_leads_list() {
        let mut app = StudioApp::init();
        app.demo_mode = false;
        let server = "http://127.0.0.1:8188";
        app.profile.url = server.into();
        // Start with a starter workflow active.
        assert_eq!(
            app.active_workflow().unwrap().source,
            WorkflowSource::Starter
        );

        let mut wf_a = starter_workflow();
        wf_a.id = "srv-a".into();
        wf_a.name = "Alpha".into();
        wf_a.source = WorkflowSource::Server;
        wf_a.server = Some(server.into());
        wf_a.server_file = Some("workflows/Alpha.json".into());
        wf_a.synced_hash = hash_workflow_state(&wf_a).ok();

        let mut wf_b = starter_workflow();
        wf_b.id = "srv-b".into();
        wf_b.name = "Beta".into();
        wf_b.source = WorkflowSource::Server;
        wf_b.server = Some(server.into());
        wf_b.server_file = Some("workflows/Beta.json".into());
        wf_b.synced_hash = hash_workflow_state(&wf_b).ok();

        app.reconcile_server_workflows(server, vec![wf_a.clone(), wf_b]);
        // Server workflows lead the list and auto-select over the clean starter.
        assert_eq!(app.workflows[0].name, "Alpha");
        assert_eq!(app.active_workflow_id, "srv-a");
        assert!(!app.unsaved(&app.workflows[0]));

        // Re-sync with Beta removed and Alpha updated: keeps Alpha's id, prunes Beta.
        let mut wf_a2 = wf_a;
        wf_a2.id = "new-uuid".into();
        wf_a2.prompt = with_input(&wf_a2.prompt, "2", "text", json!("updated prompt"));
        wf_a2.synced_hash = hash_workflow_state(&wf_a2).ok();
        app.reconcile_server_workflows(server, vec![wf_a2]);
        assert_eq!(app.active_workflow_id, "srv-a");
        assert_eq!(app.prompt_edit.text, "updated prompt");
        assert!(!app.workflows.iter().any(|w| w.name == "Beta"));
    }

    #[test]
    fn reuse_result_prompt_switches_to_studio_and_preserves_prompt_when_empty() {
        let mut app = StudioApp::init();
        app.page = Page::Gallery;
        app.prompt_edit.replace_text("existing prompt");

        // Reusing a take with a real prompt updates prompt_edit and returns to Studio.
        let take_id = app.results[0].id.clone();
        let expected = prompt_text(&app.results[0].prompt);
        assert!(!expected.is_empty());
        app.reuse_result_prompt(&take_id);
        assert_eq!(app.prompt_edit.text, expected);
        assert_eq!(app.page, Page::Studio);
        assert!(app.focus_composer);

        // Reusing a take with an empty prompt leaves prompt_edit intact.
        let mut empty_take = (*app.results[0]).clone();
        empty_take.id = "empty-take".into();
        empty_take.prompt.clear();
        app.results.push(Arc::new(empty_take));
        app.reuse_result_prompt("empty-take");
        assert_eq!(app.prompt_edit.text, expected);
    }
}
