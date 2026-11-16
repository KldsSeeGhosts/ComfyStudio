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
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, mpsc};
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
    AssetBytes {
        result_id: String,
        bytes: Vec<u8>,
    },
    ServiceStatus(Result<String, String>),
    SavedMessage(String),
    ErrorMessage(String),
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
}

impl StudioApp {
    pub fn init() -> Self {
        let wf1 = starter_workflow();
        let wf2 = anime_lora_workflow();
        let active_id = wf1.id.clone();
        let open_tabs = vec![wf1.id.clone(), wf2.id.clone()];
        let initial_prompt = prompt_text(&wf1.prompt);
        let initial_neg = negative_prompt_text(&wf1.prompt)
            .map(|(_, _, t)| t)
            .unwrap_or_default();
        let results = demo_results();
        let selected_result_id = results.first().map(|r| r.id.clone());
        let profile = ConnectionProfile {
            id: "default".into(),
            name: "ComfyUI server".into(),
            url: "http://127.0.0.1:8188".into(),
            ssh: String::new(),
            service: "comfyui.service".into(),
            launch_args: vec![
                "--preview-method".into(),
                "auto".into(),
                "--enable-manager".into(),
            ],
        };

        Self {
            page: Page::Studio,
            workspace_mode: WorkspaceMode::App,
            manager_section: ManagerSection::Extensions,
            appearance: AppearanceMode::Dark,

            sidebar: PaneState::new(236.0).range(180.0, 340.0),
            inspector: PaneState::new(308.0).range(250.0, 420.0),
            tab_drag: TabDragState::default(),

            demo_mode: true,
            profile_name_edit: TextEdit::new(profile.name.clone()),
            profile_url_edit: TextEdit::new(profile.url.clone()),
            profile_ssh_edit: TextEdit::new(profile.ssh.clone()),
            profile_service_edit: TextEdit::new(profile.service.clone()),
            profile,
            connection: ConnectionState::Connected,
            port_open: Some(true),
            service_state: ServiceState::Active,
            service_message: None,
            helper_installed: true,
            stats: Some(demo_stats()),
            definitions: demo_definitions(),

            workflows: vec![wf1, wf2],
            open_tabs,
            active_workflow_id: active_id,

            prompt_edit: TextEdit::new(initial_prompt),
            negative_edit: TextEdit::new(initial_neg),
            show_negative: false,
            tag_style: TagStyle::Spaces,
            tags: demo_tags(),
            tag_index: 0,

            seed_mode: SeedMode::Random,
            output_mode: OutputMode::Workflow,
            preview_method: PreviewMethod::Auto,
            live_preview: true,
            auto_queue: false,
            batch_runs: 1,

            run_phase: ActiveRunPhase::Idle,
            queue: Vec::new(),
            demo_next_tick: None,

            results,
            selected_result_id,
            favorites: HashSet::from(["demo|run-04|7|/courtyard_dusk_0004.png".to_string()]),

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

            model_folders: vec![
                "checkpoints".into(),
                "loras".into(),
                "vae".into(),
                "clip".into(),
                "controlnet".into(),
            ],
            active_model_folder: "checkpoints".into(),
            model_files: vec![
                "sd_xl_base_1.0.safetensors".into(),
                "anima_xl_v4.safetensors".into(),
                "flux1_dev_fp8.safetensors".into(),
            ],
            model_search: TextEdit::new(""),
            extension_packs: vec![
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
            ],
            snapshots: vec![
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
            ],
            server_logs: vec![
                "[ComfyUI 0.45.0] Total VRAM 24564 MB, total RAM 65536 MB".into(),
                "[ComfyUI] pytorch version: 2.6.0+cu126 — xformers & sdpa enabled".into(),
                "[ComfyUI-Manager] V4.2.2 registry channel ready (local + tailnet)".into(),
                "[comfy-studio-files] Registered GET /comfy-studio/status, POST /comfy-studio/delete".into(),
                "[Server] Starting server at http://0.0.0.0:8188 (preview-method: auto)".into(),
            ],

            open_select: None,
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
        }
    }

    pub fn setup_runtime(&mut self, waker: Waker) {
        let cache = ImageCache::new(waker.clone());
        for (idx, res) in self.results.iter().enumerate() {
            let rgba = procedural_artwork_rgba(320, 320, idx, 1.0);
            let img = cache.rgba(320, 320, rgba);
            self.result_images.insert(res.id.clone(), img);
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
                rt.spawn(async move {
                    if let Err(err) = client
                        .request_json(&server, "/prompt", "POST", Some(&payload))
                        .await
                    {
                        let _ = tx.send(WorkerMessage::ErrorMessage(err));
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
        self.connection = ConnectionState::Connecting;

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
        let recipe = build_recipe_file(&wf, &name, "2026-11-15T22:00:00Z".into());
        let body = serde_json::to_value(&recipe).unwrap_or_else(|_| json!({}));
        let route = userdata_route(&path, Some(false));
        let backup = backup_path(&path, "20261115-220000-000");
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
                    self.stats = Some(stats);
                    if !definitions.is_empty() {
                        self.definitions = definitions;
                    }
                    self.helper_installed = helper_installed;
                    if !results.is_empty() {
                        self.selected_result_id = results.first().map(|r| r.id.clone());
                        // Kick off asset fetches for the most recent results
                        if let (Some(rt), Some(client), Some(sender), Some(waker)) = (
                            self.tokio_rt.clone(),
                            self.client.clone(),
                            self.tx.clone(),
                            self.waker.clone(),
                        ) {
                            let server = self.profile.url.clone();
                            for res in results.iter().take(12) {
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
                        self.results = results;
                    }
                }
                WorkerMessage::ConnectFailed(err) => {
                    self.connection = ConnectionState::Disconnected;
                    self.status_banner = Some(err);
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
                WorkerMessage::AssetBytes { result_id, bytes } => {
                    if let Some(cache) = &self.image_cache {
                        let img = cache.load(bytes);
                        self.result_images.insert(result_id, img);
                    }
                }
                WorkerMessage::Socket(ev) => match ev {
                    SocketEvent::Connection { state, message } => {
                        self.connection = state;
                        if let Some(m) = message {
                            self.status_banner = Some(m);
                        }
                    }
                    SocketEvent::ExecutionStart { prompt_id } => {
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
                    SocketEvent::ExecutionSuccess { .. } => {
                        let dur = if let ActiveRunPhase::Running { started_at, .. } = self.run_phase
                        {
                            (now - started_at).max(0.1)
                        } else {
                            1.0
                        };
                        self.run_phase = ActiveRunPhase::Done { duration_secs: dur };
                        self.live_preview_image = None;
                        if !self.queue.is_empty() {
                            self.queue.remove(0);
                        }
                    }
                    SocketEvent::ExecutionError { message, .. } => {
                        self.run_phase = ActiveRunPhase::Failed {
                            message: message.clone(),
                        };
                        self.live_preview_image = None;
                        self.status_banner = Some(message);
                    }
                    SocketEvent::ExecutionInterrupted { .. } => {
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
                            self.results.insert(0, new_res);
                            self.selected_result_id = Some(rid);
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

        let _ = graph_layout;
        changed
    }
}
