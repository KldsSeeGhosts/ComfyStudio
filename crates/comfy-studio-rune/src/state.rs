use crate::settings::{AppSettings, SavedProfile};
use crate::theme::AppearanceMode;
use comfy_core::client::{ComfyClient, TAG_CSV_ROUTE, check_port, server_service, spawn_socket_listener};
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
use comfy_core::workflows::{
    add_lora, anime_lora_workflow, apply_output_mode, bypass_nodes, graph_layout,
    import_workflow, negative_prompt_text, primary_prompt_target, prompt_text, remove_lora,
    results_from_history, run_prompt, starter_workflow, with_input,
};
use rune::{Image, ImageCache, Live, TextEdit, Waker};
use rune_kit::PaneState;
use rune_kit::shell::TabDragState;
use serde_json::{Value, json};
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

#[derive(Clone, Debug)]
pub struct QueuedJob {
    pub prompt_id: String,
    pub workflow_name: String,
    pub summary: String,
    pub running: bool,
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

pub enum WorkerMessage {
    Connected {
        stats: ServerStats,
        definitions: NodeDefinitions,
        results: Vec<GenerationResult>,
        helper_installed: bool,
    },
    ConnectFailed(String),
    PortStatus(bool),
    TagsLoaded(Vec<Tag>),
    WorkflowsLoaded(Vec<Workflow>),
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
    AssetBytes {
        result_id: String,
        bytes: Vec<u8>,
    },
    ServiceStatus(Result<String, String>),
    SavedMessage(String),
    ErrorMessage(String),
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
    pub page: Page,
    pub workspace_mode: WorkspaceMode,
    pub manager_section: ManagerSection,
    pub appearance: AppearanceMode,

    pub sidebar: PaneState,
    pub inspector: PaneState,
    pub tab_drag: TabDragState,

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

    pub results: Vec<GenerationResult>,
    pub selected_result_id: Option<String>,
    pub favorites: HashSet<String>,

    // Full screen image viewer. While `follow_latest` is on, each new result
    // becomes the selected (and therefore displayed) image, including while the
    // viewer is open during a run.
    pub viewer_fullscreen: bool,
    pub follow_latest: bool,

    // Bounded decoded image cache + live preview handle
    pub image_cache: Option<ImageCache>,
    pub result_images: HashMap<String, Image>,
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
    /// "Filter parameters" box at the top of the Controls panel.
    pub controls_filter: TextEdit,
    pub generate_menu_open: bool,
    /// The number field being typed into, and where its value goes on Enter or blur.
    pub number_edit: TextEdit,
    pub number_target: Option<NumberTarget>,
    pub chip_number_edit: TextEdit,
    pub lora_add_open: bool,
    pub tune_drawer_open: bool,
    pub stage_hovered: bool,
    pub hovered_tune_ctrl: Option<String>,
    pub queue_popover_open: bool,
    pub palette_open: bool,
    pub palette_search: TextEdit,
    pub settings_open: bool,
    pub save_dialog_open: bool,
    pub save_name_edit: TextEdit,
    pub status_banner: Option<String>,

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
    pub last_demo_mode: bool,
    pub reconnect_at: Option<f64>,
    /// While set, failed connects retry every few seconds until this time. Only Start and
    /// Restart open it, so an offline server is tried once and then left alone.
    pub retry_until: Option<f64>,
    pub(crate) settings_path_override: Option<PathBuf>,
    /// False for headless `--scene` renders: they use demo fixtures and never
    /// read or write the user's settings file.
    pub(crate) persist_settings: bool,
}

const DEMO_FAVORITE_ID: &str = "demo|run-04|7|/courtyard_dusk_0004.png";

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
        "[ComfyUI] pytorch version: 2.6.0+cu126 \u{2014} xformers & sdpa enabled".into(),
        "[ComfyUI-Manager] V4.2.2 registry channel ready (local + tailnet)".into(),
        "[comfy-studio-files] Registered GET /comfy-studio/status, POST /comfy-studio/delete".into(),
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
        sidebar.set_open(settings.sidebar_open);
        let mut inspector = PaneState::new(308.0).range(250.0, 420.0);
        inspector.set_open(settings.inspector_open);

        let mut favorites: HashSet<String> = settings.favorites.iter().cloned().collect();
        if demo && favorites.is_empty() {
            favorites.insert(DEMO_FAVORITE_ID.to_string());
        }

        Self {
            page: Page::Studio,
            workspace_mode: WorkspaceMode::App,
            manager_section: ManagerSection::Extensions,
            appearance: settings.appearance,

            sidebar,
            inspector,
            tab_drag: TabDragState::default(),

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

            workflows: vec![wf1, wf2],
            open_tabs,
            active_workflow_id: active_id,

            prompt_edit: TextEdit::new(initial_prompt),
            negative_edit: TextEdit::new(initial_neg),
            show_negative: false,
            tag_style: TagStyle::Spaces,
            tags: if demo { demo_tags() } else { Vec::new() },
            tag_index: 0,

            seed_mode: settings.seed_mode,
            output_mode: settings.output_mode,
            preview_method: settings.preview_method,
            live_preview: settings.live_preview,
            auto_queue: false,
            batch_runs: 1,

            run_phase: ActiveRunPhase::Idle,
            queue: Vec::new(),
            demo_next_tick: None,

            results,
            selected_result_id,
            favorites,
            viewer_fullscreen: false,
            follow_latest: true,

            image_cache: None,
            result_images: HashMap::new(),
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
            model_files: if demo {
                demo_model_files()
            } else {
                Vec::new()
            },
            model_search: TextEdit::new(""),
            extension_packs: if demo {
                demo_extension_packs()
            } else {
                Vec::new()
            },
            snapshots: if demo {
                demo_snapshots()
            } else {
                Vec::new()
            },
            server_logs: if demo {
                demo_server_logs()
            } else {
                Vec::new()
            },

            open_select: None,
            open_chip: None,
            chip_search: TextEdit::new(""),
            controls_filter: TextEdit::new(""),
            generate_menu_open: false,
            number_edit: TextEdit::new(""),
            number_target: None,
            chip_number_edit: TextEdit::new(""),
            lora_add_open: false,
            tune_drawer_open: false,
            stage_hovered: false,
            hovered_tune_ctrl: None,
            queue_popover_open: false,
            palette_open: false,
            palette_search: TextEdit::new(""),
            settings_open: false,
            save_dialog_open: false,
            save_name_edit: TextEdit::new("SDXL Studio recipe"),
            status_banner: None,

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
            last_demo_mode: demo,
            reconnect_at: None,
            retry_until: None,
            settings_path_override: None,
            persist_settings: true,
        }
    }

    pub fn setup_runtime(&mut self, waker: Waker) {
        let cache = ImageCache::new(waker.clone());
        if self.demo_mode {
            for (idx, res) in self.results.iter().enumerate() {
                let rgba = procedural_artwork_rgba(320, 320, idx, 1.0);
                let img = cache.rgba(320, 320, rgba);
                self.result_images.insert(res.id.clone(), img);
            }
        }
        self.image_cache = Some(cache);

        let (tx, rx) = mpsc::channel();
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

        if !self.demo_mode {
            self.connect_live_server();
        }
    }

    pub fn settings_snapshot(&self) -> AppSettings {
        AppSettings {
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
        }
    }

    pub fn save_settings(&mut self) {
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
        if let Some(old) = self.socket_task.take() {
            old.abort();
        }
        self.demo_mode = true;
        self.last_demo_mode = true;
        self.reconnect_at = None;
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

        self.results = demo_results();
        self.selected_result_id = self.results.first().map(|r| r.id.clone());
        self.result_images.clear();
        if let Some(cache) = &self.image_cache {
            for (idx, res) in self.results.iter().enumerate() {
                let rgba = procedural_artwork_rgba(320, 320, idx, 1.0);
                self.result_images
                    .insert(res.id.clone(), cache.rgba(320, 320, rgba));
            }
        }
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

        self.results.clear();
        self.selected_result_id = None;
        self.result_images.clear();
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
        self.favorites.retain(|id| !id.starts_with("demo|"));

        self.connect_live_server();
    }

    pub fn active_workflow(&self) -> Option<&Workflow> {
        self.workflows
            .iter()
            .find(|w| w.id == self.active_workflow_id)
    }

    pub fn active_workflow_mut(&mut self) -> Option<&mut Workflow> {
        let id = self.active_workflow_id.clone();
        self.workflows.iter_mut().find(|w| w.id == id)
    }

    /// Add a freshly generated result at the front of the list. When
    /// `follow_latest` is on it becomes the selected image, so the main well
    /// and the full screen viewer both switch to it.
    pub fn push_new_result(&mut self, res: GenerationResult) {
        if self.results.iter().any(|r| r.id == res.id) {
            return;
        }
        let id = res.id.clone();
        self.results.insert(0, res);
        if self.follow_latest || self.selected_result_id.is_none() {
            self.selected_result_id = Some(id);
        }
    }

    /// Select a result by hand. Picking anything but the newest image stops
    /// following; picking the newest resumes it.
    pub fn select_result(&mut self, id: &str) {
        self.follow_latest = self.results.first().map(|r| r.id.as_str()) == Some(id);
        self.selected_result_id = Some(id.to_string());
    }

    pub fn select_workflow(&mut self, workflow_id: &str) {
        let Some(wf) = self.workflows.iter().find(|w| w.id == workflow_id).cloned() else {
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
        self.save_name_edit
            .replace_text(&format!("{} recipe", wf.name));
        self.editing_control_id = None;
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

    pub fn sync_prompt_edits_to_workflow(&mut self) {
        let pos_text = self.prompt_edit.text.clone();
        let neg_text = self.negative_edit.text.clone();
        if let Some(wf) = self.active_workflow_mut() {
            if let Some((nid, key, _)) = primary_prompt_target(&wf.prompt) {
                wf.prompt = with_input(&wf.prompt, &nid, &key, json!(pos_text));
            }
            if let Some((nid, key, _)) = negative_prompt_text(&wf.prompt) {
                wf.prompt = with_input(&wf.prompt, &nid, &key, json!(neg_text));
            }
        }
    }

    pub fn current_tag_suggestions(&self) -> Vec<Suggestion> {
        if !self.prompt_edit.focused {
            return Vec::new();
        }
        let caret = self.prompt_edit.focus.min(self.prompt_edit.text.len());
        let Some(tok) = token_at(&self.prompt_edit.text, caret) else {
            return Vec::new();
        };
        let used = used_tags(&self.prompt_edit.text);
        search_tags(&self.tags, &tok.query, 6, &used)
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
        let (next_text, next_caret) =
            insert_tag(&self.prompt_edit.text, &tok, &chosen.tag.name, self.tag_style);
        self.prompt_edit.replace_text(&next_text);
        self.prompt_edit.focus = next_caret;
        self.prompt_edit.anchor = next_caret;
        self.tag_index = 0;
        self.sync_prompt_edits_to_workflow();
        true
    }

    pub fn update_control_value(&mut self, node_id: &str, key: &str, value: Value) {
        if let Some(wf) = self.active_workflow_mut() {
            wf.prompt = with_input(&wf.prompt, node_id, key, value);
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
        self.sync_prompt_edits_to_workflow();
        let Some(wf) = self.active_workflow().cloned() else {
            return;
        };
        let defs = self.definitions.clone();
        let count = self.batch_runs.max(1);

        for i in 0..count {
            let seeded = run_prompt(&wf.prompt, self.seed_mode, i as u64);
            let unbypassed = match bypass_nodes(&seeded, &wf.bypassed, &defs) {
                Ok(p) => p,
                Err(err) => {
                    self.status_banner = Some(err);
                    return;
                }
            };
            let final_prompt = apply_output_mode(&unbypassed, self.output_mode, &wf.name);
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
                });
                if start_now {
                    self.run_phase = ActiveRunPhase::Running {
                        prompt_id,
                        step: 1,
                        max_steps: 24,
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
                        "create_time": (now * 1000.0) as u64,
                        "preview_method": preview,
                    }
                });
                self.queue.push(QueuedJob {
                    prompt_id: prompt_id.clone(),
                    workflow_name: wf.name.clone(),
                    summary,
                    running: self.queue.is_empty(),
                });
                let pid_err = prompt_id.clone();
                rt.spawn(async move {
                    if let Err(err) = client
                        .request_json(&server, "/prompt", "POST", Some(&payload))
                        .await
                    {
                        let _ = tx.send(WorkerMessage::PromptSubmitFailed {
                            prompt_id: pid_err,
                            message: err,
                        });
                        waker();
                    }
                });
            }
        }
    }

    pub fn stop_runs(&mut self) {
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
            rt.spawn(async move {
                let _ = client
                    .request_json(&server, "/interrupt", "POST", Some(&json!({})))
                    .await;
                if !pending.is_empty() {
                    let _ = client
                        .request_json(&server, "/queue", "POST", Some(&json!({ "delete": pending })))
                        .await;
                }
                let _ = tx.send(WorkerMessage::SavedMessage("Stopped active runs.".into()));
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
        self.profile.name = self.profile_name_edit.text.trim().to_string();
        self.profile.url = self.profile_url_edit.text.trim().to_string();
        self.profile.ssh = self.profile_ssh_edit.text.trim().to_string();
        self.profile.service = self.profile_service_edit.text.trim().to_string();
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
            let _ = tx_ws.send(WorkerMessage::Socket(ev));
            waker_ws();
        }) {
            self.socket_task = Some(handle);
        }

        // Initial HTTP handshake & hydration
        rt.spawn(async move {
            if let Ok(port_ok) = check_port(&server).await {
                let _ = tx.send(WorkerMessage::PortStatus(port_ok));
            }
            let stats_res = client.request_json(&server, "/system_stats", "GET", None).await;
            let stats: ServerStats = match stats_res {
                Ok(val) => serde_json::from_value(val).unwrap_or_default(),
                Err(err) => {
                    let _ = tx.send(WorkerMessage::ConnectFailed(err));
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

            let _ = tx.send(WorkerMessage::Connected {
                stats,
                definitions: defs,
                results,
                helper_installed,
            });
            waker();

            // Load Danbooru tags if Autocomplete-Plus is installed
            if let Ok(Some(csv)) = client.fetch_text(&server, TAG_CSV_ROUTE).await {
                let parsed = parse_tag_csv(&csv);
                if !parsed.is_empty() {
                    let _ = tx.send(WorkerMessage::TagsLoaded(parsed));
                    waker();
                }
            }

            // Load server workflows & recipes
            let mut loaded = Vec::new();
            for dir in [WORKFLOW_DIR, RECIPE_DIR] {
                let route = format!("/userdata?dir={}&recurse=true", comfy_core::server_files::percent_encode_component(dir));
                if let Ok(Value::Array(files)) = client.request_json(&server, &route, "GET", None).await {
                    for f in files.iter().filter_map(Value::as_str) {
                        if !f.ends_with(".json") {
                            continue;
                        }
                        let full = format!("{dir}/{f}");
                        let get_route = userdata_route(&full, None);
                        if let Ok(raw) = client.request_json(&server, &get_route, "GET", None).await {
                            if dir == RECIPE_DIR {
                                if let Some(wf) = workflow_from_recipe(&raw, &full, &server) {
                                    loaded.push(wf);
                                }
                            } else if let Ok(mut wf) = import_workflow(
                                &raw,
                                f,
                                &NodeDefinitions::new(),
                                WorkflowSource::Server,
                                Some(server.clone()),
                            ) {
                                wf.server_file = Some(full);
                                loaded.push(wf);
                            }
                        }
                    }
                }
            }
            if !loaded.is_empty() {
                let _ = tx.send(WorkerMessage::WorkflowsLoaded(loaded));
                waker();
            }

            if let Ok(Value::Array(folders_val)) = client.request_json(&server, "/models", "GET", None).await {
                let folders: Vec<String> = folders_val
                    .iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect();
                let first = folders.first().cloned().unwrap_or_else(|| "checkpoints".into());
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
                let _ = tx.send(WorkerMessage::ModelsLoaded {
                    folders,
                    folder: first,
                    files,
                });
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
        let Ok(mut v) = self.number_edit.text.trim().replace(',', ".").parse::<f64>() else {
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
        self.service_state = match action {
            "start" | "restart" => ServiceState::Activating,
            "stop" => ServiceState::Deactivating,
            _ => ServiceState::Unknown,
        };
        // ComfyUI takes a while to load its nodes and models: keep trying to connect for two
        // minutes after Start or Restart, and stop trying after Stop.
        let now = rune::scene_clock().now;
        match action {
            "start" | "restart" => {
                self.retry_until = Some(now + 120.0);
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
            let res = server_service(&ssh, &unit, action).await;
            let _ = tx.send(WorkerMessage::ServiceStatus(res));
            waker();
        });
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
        let path = format!("{RECIPE_DIR}/{}.json", safe_name(&name));
        let (iso_ts, compact_ts) = utc_timestamp_now();
        let recipe = build_recipe_file(&wf, &name, iso_ts);
        let body = serde_json::to_value(&recipe).unwrap_or_else(|_| json!({}));
        let route = userdata_route(&path, Some(false));
        let backup = backup_path(&path, &compact_ts);
        let _ = backup;
        self.save_dialog_open = false;
        rt.spawn(async move {
            match client.request_json(&server, &route, "POST", Some(&body)).await {
                Ok(_) => {
                    let _ = tx.send(WorkerMessage::SavedMessage(format!(
                        "Saved recipe \"{name}\" to {path}"
                    )));
                }
                Err(err) => {
                    let _ = tx.send(WorkerMessage::ErrorMessage(err));
                }
            }
            waker();
        });
    }

    pub(crate) fn fetch_assets_for(&self, results: &[GenerationResult], limit: usize) {
        let (Some(rt), Some(client), Some(sender), Some(waker)) = (
            self.tokio_rt.clone(),
            self.client.clone(),
            self.tx.clone(),
            self.waker.clone(),
        ) else {
            return;
        };
        let server = self.profile.url.clone();
        for res in results.iter().take(limit) {
            let asset = res.asset.clone();
            let rid = res.id.clone();
            let tid = Uuid::new_v4().to_string();
            let c = client.clone();
            let s = server.clone();
            let snd = sender.clone();
            let wk = waker.clone();
            rt.spawn(async move {
                if let Ok(bytes) = c.fetch_asset(&s, &asset, &tid).await {
                    let _ = snd.send(WorkerMessage::AssetBytes {
                        result_id: rid,
                        bytes,
                    });
                    wk();
                }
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
        let route = match prompt_id.as_deref() {
            Some(pid)
                if !pid.is_empty() && pid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') =>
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
                        let _ = sender.send(WorkerMessage::HistoryResults(results));
                        waker();
                    }
                }
                Err(err) => {
                    let _ = sender.send(WorkerMessage::ErrorMessage(err));
                    waker();
                }
            }
        });
    }

    pub(crate) fn apply_history_results(&mut self, results: Vec<GenerationResult>) -> Vec<GenerationResult> {
        let mut added = Vec::new();
        for res in results.into_iter().rev() {
            if !self.results.iter().any(|r| r.id == res.id) {
                added.push(res.clone());
                self.push_new_result(res);
            }
        }
        if !added.is_empty() {
            self.fetch_assets_for(&added, added.len());
        }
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
        let mut changed = false;

        // Drain background worker messages
        while let Some(msg) = self.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            changed = true;
            match msg {
                WorkerMessage::Connected {
                    stats,
                    definitions,
                    results,
                    helper_installed,
                } => {
                    self.connection = ConnectionState::Connected;
                    self.reconnect_at = None;
                    self.retry_until = None;
                    self.status_banner = None;
                    self.stats = Some(stats);
                    if !definitions.is_empty() {
                        self.definitions = definitions;
                    }
                    self.helper_installed = helper_installed;
                    if !results.is_empty() {
                        self.selected_result_id = results.first().map(|r| r.id.clone());
                        self.fetch_assets_for(&results, 12);
                        self.results = results;
                    }
                }
                WorkerMessage::ConnectFailed(err) => {
                    if let Some(old) = self.socket_task.take() {
                        old.abort();
                    }
                    self.connection = ConnectionState::Disconnected;
                    let retrying = self.retry_until.is_some_and(|until| now < until);
                    if retrying {
                        self.status_banner = Some("Waiting for ComfyUI to start...".into());
                    } else {
                        self.retry_until = None;
                        self.status_banner =
                            Some(format!("{err} Start ComfyUI, or press Connect once it is running."));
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
                }
                WorkerMessage::WorkflowsLoaded(mut loaded) => {
                    for wf in loaded.drain(..) {
                        if !self.workflows.iter().any(|w| w.server_file == wf.server_file) {
                            self.workflows.push(wf);
                        }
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
                }
                WorkerMessage::HistoryResults(results) => {
                    self.apply_history_results(results);
                }
                WorkerMessage::PromptSubmitFailed { prompt_id, message } => {
                    self.finish_queue_job(Some(&prompt_id));
                    self.status_banner = Some(message);
                }
                WorkerMessage::AssetBytes { result_id, bytes } => {
                    if let Some(cache) = &self.image_cache {
                        let img = cache.load(bytes);
                        self.result_images.insert(result_id, img);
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
                WorkerMessage::ServiceStatus(res) => match res {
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
                    Err(err) => {
                        self.service_state = ServiceState::Error;
                        self.service_message = Some(err);
                    }
                },
                WorkerMessage::SavedMessage(msg) => {
                    self.status_banner = Some(msg);
                }
                WorkerMessage::ErrorMessage(err) => {
                    self.status_banner = Some(err);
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
                            self.queue.remove(0);
                        }
                        if let Some(wf) = self.active_workflow().cloned() {
                            let idx = self.results.len() + 1;
                            let rid = format!("demo|run-{idx:02}|7|/studio_{idx:04}.png");
                            if let Some(cache) = &self.image_cache {
                                let rgba = procedural_artwork_rgba(320, 320, idx, 1.0);
                                self.result_images
                                    .insert(rid.clone(), cache.rgba(320, 320, rgba));
                            }
                            let new_res = GenerationResult {
                                id: rid.clone(),
                                prompt_id: format!("run-{idx:02}"),
                                node_id: "7".into(),
                                asset: comfy_core::types::Asset {
                                    filename: format!("studio_{idx:04}.png"),
                                    subfolder: "ComfyStudio".into(),
                                    kind: if self.output_mode == OutputMode::Preview {
                                        "temp".into()
                                    } else {
                                        "output".into()
                                    },
                                    revision: Some(format!("run-{idx:02}")),
                                },
                                prompt: wf.prompt.clone(),
                                title: prompt_text(&wf.prompt),
                                workflow: wf.name,
                                created: 1_763_201_000_000 + (idx as u64 * 1000),
                                duration_secs: Some(duration),
                                dimensions: Some(comfy_core::types::Dimensions {
                                    width: 1024,
                                    height: 1024,
                                }),
                                media: comfy_core::types::MediaKind::Image,
                                server: DEMO_SERVER.into(),
                                by_studio: true,
                            };
                            let _ = rid;
                            self.push_new_result(new_res);
                        }
                        self.live_preview_image = None;

                        if let Some(next_job) = self.queue.first_mut() {
                            next_job.running = true;
                            let pid = next_job.prompt_id.clone();
                            self.run_phase = ActiveRunPhase::Running {
                                prompt_id: pid,
                                step: 1,
                                max_steps: 24,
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

        // The start window ran out without a connection: say so once and stop trying.
        if self.retry_until.is_some_and(|until| now >= until)
            && self.connection == ConnectionState::Disconnected
        {
            self.retry_until = None;
            self.reconnect_at = None;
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
        let snap = self.settings_snapshot();
        if self.last_saved_settings.as_ref() != Some(&snap) {
            self.save_settings();
        }

        let _ = graph_layout;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::AppSettings;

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
            app.active_workflow().unwrap().prompt[&nid].inputs["cfg"].as_f64().unwrap()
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
        assert_eq!(app.selected_result_id.as_deref(), Some(app.results[0].id.as_str()));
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
            },
            QueuedJob {
                prompt_id: "p2".into(),
                workflow_name: "WF".into(),
                summary: "two".into(),
                running: false,
            },
            QueuedJob {
                prompt_id: "p3".into(),
                workflow_name: "WF".into(),
                summary: "three".into(),
                running: false,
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
}
