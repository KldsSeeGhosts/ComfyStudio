use crate::actions::demo_steps;
use crate::preset_art::ComparisonCovers;
use crate::settings::{AppSettings, SavedProfile, ServerProfile};
use crate::theme::AppearanceMode;
use comfy_core::capabilities::*;
use comfy_core::client::{
    ComfyClient, HELPER_DELETE_ROUTE, ServiceOutcome, TAG_CSV_ROUTE, check_port,
    is_managed_windows_service, read_local_launcher_log_tail, server_service, server_url,
    spawn_socket_listener,
};
use comfy_core::demo::{
    DEMO_SERVER, demo_definitions, demo_results, demo_stats, demo_tags, procedural_artwork_rgba,
};
use comfy_core::jobs::{JobBook, JobFailure, JobState, Routed, ServerQueue, friendly_submit_error};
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
    add_lora, anime_lora_workflow, temporary_prompt, bypass_nodes, has_unsaved_edits,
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

#[derive(Clone, Debug)]
pub struct QueuedJob {
    pub prompt_id: String,
    pub workflow_name: String,
    pub summary: String,
    /// The job's own state. Active jobs live in `StudioApp::queue`; failed and
    /// stopped ones move to `StudioApp::settled` and stay on the feed until dismissed.
    pub state: JobState,
    pub action: ActionKind,
    pub parent: Option<String>,
    pub project: String,
    pub prompt: Prompt,
    /// The draft choices this run was submitted with, so the run row can name
    /// what changed for the next run (brief 4.2). A submitted job is a snapshot.
    pub quality: comfy_core::models::Quality,
    pub batch_runs: u32,
    pub finish: comfy_core::finish::Finish,
    pub source: Option<String>,
}

impl Default for QueuedJob {
    fn default() -> Self {
        Self {
            prompt_id: String::new(),
            workflow_name: String::new(),
            summary: String::new(),
            state: JobState::Queued,
            action: ActionKind::Create,
            parent: None,
            project: String::new(),
            prompt: Prompt::default(),
            quality: comfy_core::models::Quality::Final,
            batch_runs: 1,
            finish: comfy_core::finish::Finish::Off,
            source: None,
        }
    }
}

impl QueuedJob {
    pub fn running(&self) -> bool {
        self.state.is_running()
    }
    pub fn failure(&self) -> Option<&JobFailure> {
        match &self.state {
            JobState::Failed(f) => Some(f),
            _ => None,
        }
    }
}

/// The friendly name of a node in a prompt: its title, else its class's display name.
/// The first seed in a prompt, as ComfyUI samplers name it.
pub fn take_seed(prompt: &Prompt) -> Option<Value> {
    prompt.values().find_map(|n| {
        n.inputs
            .get("seed")
            .or_else(|| n.inputs.get("noise_seed"))
            .filter(|v| v.is_number())
            .cloned()
    })
}

pub fn node_label(prompt: &Prompt, definitions: &NodeDefinitions, id: &str) -> Option<String> {
    let node = prompt.get(id)?;
    node._meta
        .as_ref()
        .and_then(|m| m.title.clone())
        .filter(|t| !t.trim().is_empty())
        .or_else(|| {
            definitions
                .get(&node.class_type)
                .and_then(|d| d.display_name.clone())
                .filter(|t| !t.trim().is_empty())
        })
        .or_else(|| Some(node.class_type.clone()))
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
    UseWorkflowPrompt,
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
/// How many workflows the quick switcher by the prompt shows.
pub const QUICK_WORKFLOWS: usize = 5;
/// How many recently picked workflows the quick switcher remembers.
pub const QUICK_RECENT: usize = 24;

/// A workflow's own prompt and Avoid as loaded, before any edit (see `prompt_templates`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PromptTemplate {
    pub positive: String,
    pub negative: String,
    pub has_negative: bool,
    /// The positive prompt's head, read with `prompt_head::template_head`.
    pub head: String,
}

impl PromptTemplate {
    pub fn of(prompt: &Prompt) -> Self {
        let positive = prompt_text(prompt);
        let neg = negative_prompt_text(prompt);
        Self {
            head: comfy_core::prompt_head::template_head(&positive).to_string(),
            positive,
            has_negative: neg.is_some(),
            negative: neg.map(|(_, _, t)| t).unwrap_or_default(),
        }
    }
}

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
fn format_error_message(raw: &str) -> String {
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

#[derive(Default)]
struct QueueWatch {
    next_check: Option<f64>,
    snapshot_pending: bool,
    // A submission can still be in flight when a queue snapshot is taken.
    confirmed: HashSet<String>,
    missing: HashSet<String>,
    fetching: HashSet<String>,
    /// Consecutive `/queue` HTTP failures, driving exponential backoff (4, 8, 15 s).
    failures: u32,
    /// Last clock time a live WebSocket job event moved one of our runs.
    last_ws_event: Option<f64>,
}

fn history_terminal(id: &str, entry: &Value) -> Option<SocketEvent> {
    let status = &entry["status"];
    let prompt_id = Some(id.to_owned());
    if let Some(messages) = status["messages"].as_array() {
        for message in messages.iter().rev() {
            match message[0].as_str() {
                Some("execution_interrupted") => {
                    return Some(SocketEvent::ExecutionInterrupted { prompt_id });
                }
                Some("execution_error") => {
                    let data = &message[1];
                    return Some(SocketEvent::ExecutionError {
                        prompt_id,
                        node_id: data["node_id"].as_str().map(str::to_owned),
                        node_type: data["node_type"].as_str().map(str::to_owned),
                        exception_type: data["exception_type"].as_str().map(str::to_owned),
                        message: data["exception_message"]
                            .as_str()
                            .unwrap_or_default()
                            .to_owned(),
                    });
                }
                _ => {}
            }
        }
    }
    if status["status_str"] == "error" {
        return Some(SocketEvent::ExecutionError {
            prompt_id,
            node_id: None,
            node_type: None,
            exception_type: None,
            message: "ComfyUI reported a failed run.".into(),
        });
    }
    if status["completed"] == false || !entry["outputs"].is_object() {
        return None;
    }
    Some(SocketEvent::ExecutionSuccess { prompt_id })
}

pub enum WorkerMessage {
    Update(crate::updates::UpdateEvent),
    /// An image dropped, pasted or picked, uploaded and ready to add as a take.
    ImageImported(
        Box<Result<crate::imports::Imported, String>>,
        Option<ActionKind>,
    ),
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
        node_list_problem: Option<String>,
        results: Vec<GenerationResult>,
        helper_installed: bool,
    },
    ConnectFailed(String),
    PortStatus(bool),
    TagsLoaded(Vec<Tag>),
    WorkflowsLoaded {
        sync: ServerWorkflowSync,
        announce: bool,
    },
    ModelsLoaded {
        folders: Vec<String>,
        folder: String,
        files: Vec<String>,
    },
    /// Every folder's files, for the Models page.
    ModelLibraryLoaded(BTreeMap<String, Vec<String>>),
    Socket(SocketEvent),
    PromptAccepted {
        requested: String,
        assigned: String,
    },
    HistoryResults(String, SocketEvent, Vec<GenerationResult>),
    /// `/history/<id>` stayed empty after every retry.
    HistoryMissing {
        id: String,
        confirmed: bool,
    },
    HistoryFailed(String, String),
    QueueSnapshot(Vec<String>, Result<ServerQueue, String>),
    PromptSubmitFailed {
        prompt_id: String,
        message: String,
    },
    AssetReady {
        result_id: String,
        image: Image,
        /// The picture's own size, when it's shown from a smaller copy.
        full: Option<[u32; 2]>,
        _permit: Option<tokio::sync::OwnedSemaphorePermit>,
    },
    /// An offline stills-cache load found nothing usable. Clears the in-flight
    /// mark without counting a failed fetch against the take.
    StillMissed(String),
    ServiceStatus {
        request: u64,
        result: Result<String, String>,
    },
    LauncherFailed {
        request: u64,
        error: String,
    },
    SavedMessage(String),
    /// An update save landed on the server: its message plus the graph now saved,
    /// so the workflow's saved copy (and editor original) can follow it.
    WorkflowSaved {
        workflow_id: String,
        message: String,
        baseline: SavedBaseline,
        patched_original: Value,
    },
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

/// The fields that take Danbooru tag suggestions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagField {
    Field(usize),
    Prompt,
    Avoid,
}

/// The pristine saved copy of one workflow's graph, kept apart from the mutable draft
/// in `StudioApp::workflows`. Keyed by server and file (or workflow id for local ones)
/// in `StudioApp::saved_baselines`. Ordinary Generate runs the draft; Run as saved
/// and Reset to saved run from this copy alone.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedBaseline {
    pub prompt: Prompt,
    pub original: Option<Value>,
    pub bypassed: Vec<String>,
    pub pinned: Vec<String>,
    pub issues: Vec<String>,
    pub synced_hash: Option<String>,
    pub server_revision: Option<String>,
}

impl SavedBaseline {
    pub fn of(wf: &Workflow) -> Self {
        Self {
            prompt: wf.prompt.clone(),
            original: wf.original.clone(),
            bypassed: wf.bypassed.clone(),
            pinned: wf.pinned.clone(),
            issues: wf.issues.clone(),
            synced_hash: wf.synced_hash.clone(),
            server_revision: wf.server_revision.clone(),
        }
    }
}

/// Unsaved edits kept aside when leaving a saved server workflow, keyed by
/// server and file in `StudioApp::stashed_drafts`. Switching back loads the
/// destination as saved; the stash returns only through
/// `restore_stashed_draft`. `quality` and `finish` are the draft-specific
/// choices the leaving draft had made on purpose (`None` when it made none,
/// so a restored draft runs Full and Off unless it chose otherwise).
#[derive(Clone, Debug, PartialEq)]
pub struct StashedDraft {
    pub prompt: Prompt,
    pub bypassed: Vec<String>,
    pub pinned: Vec<String>,
    pub quality: Option<comfy_core::models::Quality>,
    pub finish: Option<comfy_core::finish::Finish>,
}

/// The active draft as it was loaded on arrival, for the stash guard: leaving
/// a workflow whose draft still matches its arrival snapshot made no new
/// edits, so an earlier stash for it must survive untouched.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DraftSnapshot {
    key: String,
    prompt: Prompt,
    bypassed: Vec<String>,
    pinned: Vec<String>,
    quality: Option<comfy_core::models::Quality>,
    finish: Option<comfy_core::finish::Finish>,
}

/// What the next ordinary Generate would actually submit, versus the saved copy.
/// Computed on demand and memoised on the draft and graph revisions, so idle
/// frames never rescan or clone the graph. Two kinds of difference stay apart:
///
/// - Draft changes against the saved graph: prompt, controls, bypassed nodes,
///   LoRA strengths, a seed value edited while seeds are Fixed, and this
///   draft's deliberate Fast quality or Finish choices. Reset to saved undoes
///   exactly these.
/// - Runtime preferences the visible controls own: the seed mode and the
///   output mode. They shape the next run but are never draft edits, so they
///   never clear `pristine` on their own; the details show them separately.
///
/// `changed_fields` names the first kind. LoRA strengths otherwise ride in
/// `DraftField::Loras`; the active ones are also listed for the details.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectiveRunSummary {
    /// Quality the next run uses: Full unless this draft chose Fast on purpose.
    /// A quality restored from settings alone never applies on its own.
    pub quality: comfy_core::models::Quality,
    /// Finish the next run uses, under the same rule: Off unless this draft
    /// chose one on purpose.
    pub finish: comfy_core::finish::Finish,
    /// Whether any finish could be offered for this workflow right now.
    pub finish_available: bool,
    /// Seed mode the next run uses. A preference, not a draft edit: Random
    /// hands out a new seed each run and counts nothing here.
    pub seed_mode: SeedMode,
    /// The first seed value in the draft graph, when the workflow has one.
    /// Shown in the details while seeds are Fixed; Reset restores it.
    pub fixed_seed: Option<i64>,
    /// Runs one Generate queues, as the submit path counts them (`batch_runs`, at
    /// least 1). A Fixed seed with more than one run counts up inside the batch.
    pub run_count: u32,
    /// Whether Generate forever is on. It counts a Fixed seed up after every run.
    pub auto_queue: bool,
    /// Output choice the next run uses. A preference, not a draft edit.
    pub output_mode: OutputMode,
    /// LoRAs switched on for the next run, with their strengths.
    pub active_loras: Vec<(String, f64)>,
    /// Fields whose effective value differs from the saved copy.
    pub changed_fields: Vec<comfy_core::capabilities::DraftField>,
    /// True when the next run matches the saved copy: no draft change above,
    /// deliberate Fast or Finish included, and no seed value edited while
    /// seeds are Fixed. False with no saved copy to compare against.
    pub pristine: bool,
    /// True when Run as saved can replay the saved graph exactly.
    pub saved_available: bool,
    /// Why not, in one sentence, when `saved_available` is false.
    pub saved_unavailable_reason: Option<String>,
    /// Why the next run cannot start as drafted (for example an unsupported
    /// bypass), when that is known without submitting.
    pub blocked_reason: Option<String>,
}

/// The panel settings the viewer swaps when it follows a take. `quality` and
/// `finish` hold only choices made on purpose for the panel's workflow
/// (`None` when it made none), never values merely restored from settings.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelDraft {
    action: ActionKind,
    source: Option<String>,
    workflow: Option<Workflow>,
    prompt: String,
    negative: String,
    quality: Option<comfy_core::models::Quality>,
    finish: Option<comfy_core::finish::Finish>,
    batch_runs: u32,
}

/// What the viewer loaded into the panel. `before` is the draft from before the viewer
/// opened; it is dropped once the user generates, edits or reuses, so their panel stays.
#[derive(Clone, Debug)]
pub struct ViewerPanel {
    pub take: String,
    loaded: PanelDraft,
    before: Option<PanelDraft>,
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
    /// Text waiting to go on the system clipboard. Poll hands it to Rune's
    /// clipboard writer; tests read it here instead of the system clipboard.
    pub pending_copy: Option<String>,
    /// A chip popover just opened: poll moves keyboard focus into it
    /// (the selected or first eligible option), once, then clears this.
    pub chip_focus: bool,
    /// The pointer is over the left rail, so it shows its labels.
    pub rail_open: bool,
    pub clock: f64,
    pub reduced_motion: std::cell::Cell<bool>,
    pub window_focused: bool,
    pub window_visible: bool,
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
    /// On a Mac, whether the window's sidebar is folded away (View > Hide sidebar, ⌃⌘S).
    pub mac_sidebar_hidden: bool,
    /// The picture on each workflow's card (see `AppSettings::workflow_covers`).
    pub workflow_covers: std::collections::BTreeMap<String, String>,
    pub comparison_covers: ComparisonCovers,
    /// How each workflow's Create runs end (see `AppSettings::finishes`).
    pub finishes: std::collections::BTreeMap<String, comfy_core::finish::Finish>,
    /// The drawn cover pictures, decoded lazily when Workflows renders a card.
    pub preset_art: std::cell::RefCell<HashMap<&'static str, Image>>,
    /// Whether Workflows lists the built-in workflows that need setup.
    pub workflows_setup_open: bool,
    /// The built-in group the Workflows page shows, by index; `None` shows them all.
    pub workflows_group: Option<usize>,
    /// Workflows page only. Other pickers carry edited subjects automatically.
    pub workflows_keep_subject: bool,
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
    pub workflow_sync_active: bool,
    pub show_all_workflows: bool,
    workflow_sync_baseline: Option<(String, u64)>,
    pub open_tabs: Vec<String>,
    pub active_workflow_id: String,

    pub sheet: crate::illustration::Sheet,
    pub prompt_edit: TextEdit,
    pub negative_edit: TextEdit,
    /// The Style part of a two-part prompt ("Style prompt" node), per workflow.
    pub style_edit: TextEdit,
    /// The person's own part of a two-part prompt ("Your prompt" node). It follows
    /// them across two-part workflows and restarts; `None` until they type one.
    pub your_prompt: Option<String>,
    /// The draft revision "Your prompt" was last checked at, so idle polls skip it.
    your_prompt_rev: u64,
    negative_baselines: HashMap<String, String>,
    pub show_negative: bool,
    /// Create shows one picture at a time instead of the feed.
    pub single_view: bool,
    pub tag_style: TagStyle,
    pub tags: Vec<Tag>,
    pub tag_index: usize,
    /// Esc put the tag suggestions away until the prompt changes.
    pub tags_dismissed: bool,

    pub seed_mode: SeedMode,
    pub output_mode: OutputMode,
    pub preview_method: PreviewMethod,
    pub live_preview: bool,
    pub auto_queue: bool,
    pub batch_runs: u32,
    pub quality: comfy_core::models::Quality,

    pub run_phase: ActiveRunPhase,
    pub queue: Vec<QueuedJob>,
    queue_watch: QueueWatch,
    /// Failed and stopped jobs, newest first, shown as tiles until dismissed.
    pub settled: Vec<QueuedJob>,
    /// Images being read or uploaded right now.
    pub imports_pending: usize,
    /// A file drag is over the Studio, so the drop zones show.
    pub drop_hover: bool,
    /// The drop zone under a file drag, when it's over one.
    pub drop_zone: Option<ActionKind>,
    pub demo_next_tick: Option<f64>,

    pub results: Vec<Arc<GenerationResult>>,
    /// Bumped by prompt, Avoid and control edits only (brief H1). Typing must not bump
    /// `graph_revision` or drop the route cache; the panel memo keys on this.
    pub draft_revision: u64,
    /// Memoised draft diff (brief 4.2), keyed by run and draft revision.
    pub draft_diff_cache: std::cell::RefCell<Option<(String, Vec<comfy_core::capabilities::DraftField>)>>,
    /// Clock time of the last Prompt or Avoid edit, for the Auto typing pause (4.3).
    pub last_draft_edit_at: f64,
    /// When the last run finished, for the 4 s cap on the Auto typing pause (4.3).
    pub auto_finished_at: f64,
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
    /// The take the viewer loaded into the panel and the draft it replaced.
    pub viewer_panel: Option<ViewerPanel>,
    /// Unobstructed inspection (brief 3.5): picture only, toggled by H, not persisted.
    pub inspect: bool,
    /// Temporary dock for picture-only mode. Never changes the regular layout.
    pub inspect_panel: bool,
    pub inspect_toast_shown: bool,
    /// Create panel visibility per host and tab (brief 3.3). Persisted in settings.
    pub panel_single: bool,
    pub panel_feed: bool,
    pub panel_viewer: bool,
    /// Panel is on Details (true) or Make (false).
    pub panel_details: bool,
    pub panel_controls_open: bool,
    /// Pristine saved graphs, keyed by `baseline_key` (server and file, or
    /// workflow id). Drafts in `workflows` never write here; only a successful
    /// load, sync or save replaces a baseline.
    pub saved_baselines: HashMap<String, SavedBaseline>,
    /// Memoised `effective_run_summary`, keyed by revisions and choices.
    pub effective_summary_cache: std::cell::RefCell<Option<(String, EffectiveRunSummary)>>,
    /// Quality chosen on purpose per draft, keyed by `baseline_key`. Only a
    /// choice recorded here changes a run; the persisted `quality` restored
    /// from settings never applies on its own. An entry is removed by Reset
    /// to saved and by loading a saved server workflow on switching back.
    pub draft_quality: HashMap<String, comfy_core::models::Quality>,
    /// Whether the active draft has an explicit quality choice. Mirrors
    /// `draft_quality` for the active workflow; runs read the map.
    pub quality_explicit: bool,
    /// Workflows whose finish chip was chosen this session (cycled, or
    /// restored from a take on purpose). Loaded finishes alone do not count.
    pub finish_explicit: HashSet<String>,
    /// Unsaved drafts kept aside when leaving a saved server workflow, keyed
    /// by server and file (`baseline_key`). Restored only on purpose through
    /// `restore_stashed_draft`.
    pub stashed_drafts: HashMap<String, StashedDraft>,
    /// The active draft as loaded on arrival, guarding the stash against an
    /// untouched revisit overwriting an earlier stash.
    pub active_draft_snapshot: Option<DraftSnapshot>,
    /// Memoised `has_stashed_draft`, keyed by revisions and field texts.
    pub has_stash_cache: std::cell::RefCell<Option<(String, bool)>>,
    /// A workflow's own prompt a kept-prompt switch set aside, for its toast (4.4).
    pub workflow_prompt_restore: Option<(String, String, String)>,
    /// Each workflow's own prompt and Avoid as loaded (the server copy for server
    /// workflows), by id. Never written by typing: switches build the prompt from the
    /// target's stored head, and "Use the workflow's prompt" restores from here.
    pub prompt_templates: HashMap<String, PromptTemplate>,
    /// The quick switcher's pinned workflows, in their order (persisted).
    pub quick_pins: Vec<String>,
    /// Workflows picked lately, most recent first (persisted, at most `QUICK_RECENT`).
    pub quick_recent: Vec<String>,
    pub follow_latest: bool,
    pub viewer_info_open: bool,

    // Bounded decoded image cache + live preview handle
    pub image_cache: Option<Arc<ImageCache>>,
    pub result_images: HashMap<String, Image>,
    pub image_recency: std::collections::VecDeque<String>,
    pub visible_images: HashSet<String>,
    /// Per-take visibility holders (e.g. stage tile, workflow card) so sharing a take
    /// across cards keeps it pinned in `visible_images` until every holder leaves view.
    pub visible_image_holders: HashMap<String, HashSet<String>>,
    /// Images whose download failed for a reason other than "not found": how many
    /// tries so far and when the next one may start. A visible tile retries on its own.
    pub asset_retry: HashMap<String, (u8, f64)>,
    asset_permits: Arc<tokio::sync::Semaphore>,
    pub live_preview_image: Option<Image>,

    /// Clock time of the last pointer movement over the single stage. The
    /// chevrons fade when it is over 2 s old (brief 3.4).
    pub stage_pointer_at: f64,
    /// A chevron holds keyboard focus, so the pair stays shown.
    pub chev_prev_focused: bool,
    pub chev_next_focused: bool,
    /// Last rendered chevron visibility, so poll commits once on the
    /// idle-threshold crossing instead of every frame.
    pub chev_visible: bool,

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
    /// Every model folder's files, read once on connect, so the Models page can show
    /// counts and switch folders without a round trip.
    pub model_library: BTreeMap<String, Vec<String>>,
    /// Why the server's node list came back short, when it did.
    pub node_list_problem: Option<String>,
    pub model_search: TextEdit,
    pub extension_packs: Vec<ExtensionPack>,
    pub snapshots: Vec<EnvironmentSnapshot>,
    pub server_logs: Vec<String>,

    // Popovers, sheets & modals
    pub open_select: Option<String>,
    pub open_chip: Option<String>,
    /// Anchor key for the open chip popover when it is not `chip-{open_chip}`
    /// (the panel opens the same popovers from its own rows).
    pub chip_anchor: Option<String>,
    /// A keyed element the next poll scrolls into view, once. A docked row that opens
    /// a popover uses it so the row stays on screen beside its popover.
    pub reveal_key: Option<String>,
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
    /// The docked Create panel's Avoid field is expanded. Session only: the
    /// collapsed row already previews the saved text.
    pub panel_avoid_open: bool,
    /// The Make panel's Style fold is open.
    pub panel_style_open: bool,
    pub tune_drawer_open: bool,
    pub hovered_tune_ctrl: Option<String>,
    pub queue_popover_open: bool,
    pub palette_open: bool,
    pub palette_search: TextEdit,
    pub settings_open: bool,
    pub update_status: crate::updates::UpdateStatus,
    /// When background update checks run. Armed by the real app only.
    pub update_schedule: crate::updates::AutoCheck,
    pub auto_update_checks: bool,
    /// Unix seconds of the last check that reached the release feed.
    pub update_last_checked: Option<i64>,
    /// The ready build whose corner prompt the user put off with Later.
    pub update_prompt_dismissed: Option<u32>,
    /// The "move to Applications" explanation showed this session.
    pub update_explained: bool,
    /// The first check of the session removed what an earlier update left.
    pub update_cleaned_up: bool,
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
    /// The workflow whose "used for" choices are open on the Workflows page.
    pub workflow_uses_open: Option<String>,
    pub rename_tab_input: TextEdit,
    pub save_mode: SaveMode,
    pub batch_mode: BatchMode,
    pub server_profiles: Vec<ServerProfile>,
    pub active_profile: usize,
    pub prompt_history: Vec<String>,
    pub prompt_history_index: Option<usize>,
    prompt_history_draft: Option<String>,
    pub asset_fetch_limit: usize,
    pub(crate) fetching_assets: HashSet<String>,
    /// Test seam (brief section 10.3): replaces the network fetch for stills, so cold
    /// stepping measures decode plus prefetch with no server and no loopback mock.
    #[cfg(test)]
    pub fetch_override: Option<std::rc::Rc<dyn Fn(&comfy_core::types::Asset) -> Result<Vec<u8>, String>>>,
    /// Test seam: delivery delay for `fetch_override`, so a cold fetch stays in
    /// flight (Loading) for a real interval instead of landing instantly.
    #[cfg(test)]
    pub fetch_delay: Duration,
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
    pub last_demo_mode: bool,
    pub reconnect_at: Option<f64>,
    /// While set, failed connects retry every few seconds until this time. Only Start and
    /// Restart open it, so an offline server is tried once and then left alone.
    pub retry_until: Option<f64>,
    service_request: u64,
    windows_service_action: Option<&'static str>,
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

fn demo_model_library() -> BTreeMap<String, Vec<String>> {
    let files = |list: &[&str]| list.iter().map(|f| f.to_string()).collect::<Vec<_>>();
    BTreeMap::from([
        ("checkpoints".into(), demo_model_files()),
        (
            "loras".into(),
            files(&[
                "ink_wash_lighting.safetensors",
                "kodak_vision3_grain.safetensors",
                "anime/architectural_detail_v2.safetensors",
            ]),
        ),
        ("vae".into(), files(&["sdxl_vae_fp16fix.safetensors"])),
        ("clip".into(), Vec::new()),
        ("controlnet".into(), Vec::new()),
    ])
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

/// Whether a take stamped `created_ms` (Unix milliseconds) was made in the last minute.
fn just_made(created_ms: u64) -> bool {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    created_ms <= now + 5_000 && now.saturating_sub(created_ms) < 60_000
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
                illustration_fields: false,
                ..AppSettings::default()
            });
            app.persist_settings = false;
            app.scene_theme_override = std::env::args_os().any(|a| a == "--theme");
            return app;
        }
        let settings = AppSettings::load();
        let library = settings.illustration_library.clone();
        let mut app = Self::init_with_settings(settings);
        if library.is_some() && let Err(error) = app.sheet.load(library) {
            app.push_toast(NoticeTone::Error, format!("Could not load the library. {error}"), None);
        }
        app
    }

    pub(crate) fn init_with_settings(settings: AppSettings) -> Self {
        let wf1 = starter_workflow();
        let demo = settings.demo_mode;
        // The Anima workflow names files only the demo has, so a live server never
        // sees it as an open tab that fails on first run.
        let wf2 = demo.then(anime_lora_workflow);
        let active_id = wf1.id.clone();
        let open_tabs: Vec<String> = std::iter::once(wf1.id.clone())
            .chain(wf2.iter().map(|w| w.id.clone()))
            .collect();
        let initial_prompt = prompt_text(&wf1.prompt);
        let initial_neg = negative_prompt_text(&wf1.prompt)
            .map(|(_, _, t)| t)
            .unwrap_or_default();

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

        let mut app = Self {
            page: Page::Studio,
            sources: Default::default(),
            workspace_mode: WorkspaceMode::App,
            manager_section: ManagerSection::Extensions,
            appearance: settings.appearance,
            scene_theme_override: false,

            sidebar,
            mac_sidebar_hidden: false,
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

            workflow_sync_active: false,
            show_all_workflows: false,
            workflow_sync_baseline: None,
            workflows: comfy_core::workflows::starter_workflows()
                .into_iter()
                .chain(wf2)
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
            pending_copy: None,
            chip_focus: false,
            rail_open: false,
            clock: 0.,
            reduced_motion: Default::default(),
            window_focused: true,
            window_visible: true,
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

            sheet: crate::illustration::Sheet::new(
                settings.illustration_fields, &initial_prompt, settings.illustration_layouts.clone(),
            ),
            prompt_edit: TextEdit::new(initial_prompt),
            negative_baselines: HashMap::from([(active_id, initial_neg.clone())]),
            negative_edit: TextEdit::new(initial_neg),
            style_edit: TextEdit::new(String::new()),
            your_prompt: settings.your_prompt.clone(),
            your_prompt_rev: 0,
            show_negative: settings.show_negative,
            single_view: settings.single_view,
            tag_style,
            tags: if demo { demo_tags() } else { Vec::new() },
            tag_index: 0,
            tags_dismissed: false,

            seed_mode: settings.seed_mode,
            output_mode: OutputMode::Preview,
            preview_method: settings.preview_method,
            live_preview: settings.live_preview,
            auto_queue: false,
            batch_runs,
            quality: settings.quality,
            workflow_covers: settings.workflow_covers.clone(),
            comparison_covers: ComparisonCovers::default(),
            finishes: settings.finishes.clone(),
            preset_art: std::cell::RefCell::new(HashMap::new()),
            workflows_setup_open: false,
            workflows_group: None,
            workflows_keep_subject: true,

            run_phase: ActiveRunPhase::Idle,
            queue: Vec::new(),
            queue_watch: QueueWatch::default(),
            settled: Vec::new(),
            imports_pending: 0,
            drop_hover: false,
            drop_zone: None,
            demo_next_tick: None,

            results: results.into_iter().map(Arc::new).collect(),
            draft_revision: 0,
            draft_diff_cache: Default::default(),
            last_draft_edit_at: -1.0,
            auto_finished_at: -1.0,
            takes_revision: 0,
            take_index: Default::default(),
            graph_revision: 0,
            model_revision: 0,
            selected_result_id,
            favorites,
            viewer_fullscreen: false,
            viewer_panel: None,
            inspect: false,
            inspect_panel: false,
            inspect_toast_shown: false,
            panel_single: settings.panel_single,
            panel_feed: settings.panel_feed,
            panel_viewer: settings.panel_viewer,
            panel_details: false,
            panel_controls_open: settings.panel_controls_open,
            saved_baselines: HashMap::new(),
            effective_summary_cache: Default::default(),
            draft_quality: HashMap::new(),
            quality_explicit: false,
            finish_explicit: HashSet::new(),
            stashed_drafts: HashMap::new(),
            active_draft_snapshot: None,
            has_stash_cache: Default::default(),
            workflow_prompt_restore: None,
            prompt_templates: HashMap::new(),
            quick_pins: settings.quick_pins.clone(),
            quick_recent: settings.quick_recent.clone(),
            follow_latest: true,
            viewer_info_open: settings.viewer_info_open,

            image_cache: None,
            result_images: HashMap::new(),
            image_recency: Default::default(),
            visible_images: Default::default(),
            visible_image_holders: Default::default(),
            asset_retry: HashMap::new(),
            asset_permits: Arc::new(tokio::sync::Semaphore::new(4)),
            live_preview_image: None,
            stage_pointer_at: 0.0,
            chev_prev_focused: false,
            chev_next_focused: false,
            chev_visible: true,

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
            model_library: if demo { demo_model_library() } else { BTreeMap::new() },
            node_list_problem: None,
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
            chip_anchor: None,
            reveal_key: None,
            chip_search: TextEdit::new(""),
            composer_width: 0.0,
            controls_filter: TextEdit::new(""),
            generate_menu_open: false,
            number_edit: TextEdit::new(""),
            number_target: None,
            chip_number_edit: TextEdit::new(""),
            lora_add_open: false,
            panel_avoid_open: false,
            panel_style_open: false,
            tune_drawer_open: false,
            hovered_tune_ctrl: None,
            queue_popover_open: false,
            palette_open: false,
            palette_search: TextEdit::new(""),
            settings_open: false,
            update_status: Default::default(),
            update_schedule: Default::default(),
            auto_update_checks: false,
            update_last_checked: settings.update_last_checked,
            update_prompt_dismissed: None,
            update_explained: false,
            update_cleaned_up: false,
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
            workflow_uses_open: None,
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
            #[cfg(test)]
            fetch_override: None,
            #[cfg(test)]
            fetch_delay: Duration::ZERO,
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
            last_demo_mode: demo,
            reconnect_at: None,
            retry_until: None,
            service_request: 0,
            windows_service_action: None,
            connection_gen: 1,
            settings_path_override: None,
            persist_settings: true,
        };
        // Every loaded workflow starts with its saved copy beside its draft.
        let loaded: Vec<Workflow> = app.workflows.clone();
        for wf in &loaded {
            app.capture_baseline(wf);
        }
        app.snapshot_active_draft();
        app
    }

    /// The key a workflow's saved copy lives under: its server and file when it
    /// has ones, else its id. Scoping by server keeps one profile's saved
    /// graphs from answering for another's.
    pub fn baseline_key(wf: &Workflow) -> String {
        match (&wf.server, &wf.server_file) {
            (Some(server), Some(file)) => format!("{server}|{file}"),
            _ => wf.id.clone(),
        }
    }

    /// Store `wf` as the pristine saved copy for its key. Only successful
    /// loads, syncs and saves call this; drafts never do.
    pub fn capture_baseline(&mut self, wf: &Workflow) {
        let key = Self::baseline_key(wf);
        self.saved_baselines.insert(key, SavedBaseline::of(wf));
    }

    /// The saved copy for `wf`, when one was captured.
    pub fn baseline_for(&self, wf: &Workflow) -> Option<&SavedBaseline> {
        self.saved_baselines.get(&Self::baseline_key(wf))
    }

    /// Whether `wf` is a saved server workflow: loaded from a server file on
    /// a named server, with a captured saved copy. Switching back to one
    /// loads it as saved (see `load_saved_into`); local tabs, presets,
    /// starters and history copies keep their drafts across switches as they
    /// stand. The bundled Anima starter also reports a server source but has
    /// no server, so it stays on the keep-draft side.
    pub fn is_saved_server_workflow(&self, wf: &Workflow) -> bool {
        wf.source == WorkflowSource::Server
            && wf.server.is_some()
            && wf.server_file.is_some()
            && self.baseline_for(wf).is_some()
    }

    /// The quality this draft chose on purpose, when it chose one.
    pub fn explicit_quality_for(&self, wf: &Workflow) -> Option<comfy_core::models::Quality> {
        self.draft_quality.get(&Self::baseline_key(wf)).copied()
    }

    /// The finish this draft chose on purpose, when it chose one. An explicit
    /// Off counts as a choice beside none at all only for stash bookkeeping;
    /// either way the next run finishes Off.
    pub fn explicit_finish_for(&self, wf: &Workflow) -> Option<comfy_core::finish::Finish> {
        self.finish_explicit.contains(&wf.id).then(|| self.finish_for(wf))
    }

    fn draft_options_of(&self, wf: &Workflow) -> (Option<comfy_core::models::Quality>, Option<comfy_core::finish::Finish>) {
        (self.explicit_quality_for(wf), self.explicit_finish_for(wf))
    }

    /// Record a deliberate quality choice for the active draft. The persisted
    /// `quality` mirror follows, so settings keep naming the last choice;
    /// runs read only the per-draft map.
    pub(crate) fn choose_quality_for_active(&mut self, quality: comfy_core::models::Quality) {
        if let Some(wf) = self.active_workflow().cloned() {
            self.draft_quality.insert(Self::baseline_key(&wf), quality);
        }
        self.quality = quality;
        self.sync_quality_explicit_flag();
    }

    /// Record a deliberate finish choice for a workflow, or clear it when the
    /// choice is none.
    fn choose_finish(&mut self, wf: &Workflow, finish: Option<comfy_core::finish::Finish>) {
        match finish {
            Some(f) => {
                self.finish_explicit.insert(wf.id.clone());
                if f == comfy_core::finish::Finish::Off {
                    self.finishes.remove(&wf.id);
                } else {
                    self.finishes.insert(wf.id.clone(), f);
                }
            }
            None => {
                self.finish_explicit.remove(&wf.id);
                self.finishes.remove(&wf.id);
            }
        }
    }

    /// Drop a workflow's deliberate Fast and Finish choices, explicit flags
    /// included. The visible seed and output preferences are separate and
    /// stay as they are.
    fn clear_draft_options(&mut self, wf: &Workflow) {
        self.draft_quality.remove(&Self::baseline_key(wf));
        self.choose_finish(wf, None);
        self.preferences_dirty = true;
    }

    fn sync_quality_explicit_flag(&mut self) {
        self.quality_explicit = self
            .active_workflow()
            .is_some_and(|wf| self.explicit_quality_for(wf).is_some());
    }

    /// Remember the active draft exactly as loaded, for the stash guard.
    pub(crate) fn snapshot_active_draft(&mut self) {
        let Some(wf) = self.active_workflow().cloned() else {
            self.active_draft_snapshot = None;
            return;
        };
        let (quality, finish) = self.draft_options_of(&wf);
        self.active_draft_snapshot = Some(DraftSnapshot {
            key: Self::baseline_key(&wf),
            prompt: self.effective_prompt_of(&wf),
            bypassed: wf.bypassed.clone(),
            pinned: wf.pinned.clone(),
            quality,
            finish,
        });
    }

    fn sorted(values: &[String]) -> Vec<String> {
        let mut out = values.to_vec();
        out.sort();
        out
    }

    fn draft_matches_snapshot(&self, wf: &Workflow) -> bool {
        let Some(snap) = &self.active_draft_snapshot else {
            return false;
        };
        if snap.key != Self::baseline_key(wf) {
            return false;
        }
        let (quality, finish) = self.draft_options_of(wf);
        snap.prompt == self.effective_prompt_of(wf)
            && Self::sorted(&snap.bypassed) == Self::sorted(&wf.bypassed)
            && snap.pinned == wf.pinned
            && snap.quality == quality
            && snap.finish == finish
    }

    /// Keep the active workflow's unsaved edits aside before leaving it, when
    /// it is a saved server workflow. An untouched revisit (the draft still
    /// matches its arrival snapshot) and a draft back at its saved copy leave
    /// any earlier stash alone, so earlier edits are never destroyed by
    /// simply passing through.
    pub(crate) fn stash_outgoing_draft(&mut self) {
        let Some(wf) = self.active_workflow().cloned() else {
            return;
        };
        if !self.is_saved_server_workflow(&wf) {
            return;
        }
        if self.draft_matches_snapshot(&wf) {
            return;
        }
        let (quality, finish) = self.draft_options_of(&wf);
        if quality.is_none()
            && finish.is_none()
            && self.draft_is_pristine_for(&wf)
        {
            return;
        }
        let stash = StashedDraft {
            prompt: self.effective_prompt_of(&wf),
            bypassed: wf.bypassed.clone(),
            pinned: wf.pinned.clone(),
            quality,
            finish,
        };
        self.stashed_drafts.insert(Self::baseline_key(&wf), stash);
    }

    /// Replace a workflow's draft with its latest saved copy and clear its
    /// deliberate Fast and Finish choices, which wait in its stash when it has
    /// one. Returns false when the workflow has no saved copy to load.
    fn load_saved_into(&mut self, workflow_id: &str) -> bool {
        let Some(wf) = self.workflows.iter().find(|w| w.id == workflow_id).cloned() else {
            return false;
        };
        if !self.is_saved_server_workflow(&wf) {
            return false;
        }
        let Some(base) = self.baseline_for(&wf).cloned() else {
            return false;
        };
        if let Some(slot) = self.workflows.iter_mut().find(|w| w.id == workflow_id) {
            slot.prompt = base.prompt.clone();
            slot.original = base.original.clone();
            slot.bypassed = base.bypassed.clone();
            slot.pinned = base.pinned.clone();
            slot.issues = base.issues.clone();
            slot.synced_hash = base.synced_hash.clone();
            slot.server_revision = base.server_revision.clone();
        }
        self.clear_draft_options(&wf);
        let neg = negative_prompt_text(&base.prompt)
            .map(|(_, _, t)| t)
            .unwrap_or_default();
        self.negative_baselines.insert(workflow_id.to_string(), neg);
        self.graph_revision = self.graph_revision.wrapping_add(1);
        self.draft_revision = self.draft_revision.wrapping_add(1);
        self.route_cache.get_mut().remove(workflow_id);
        *self.effective_summary_cache.borrow_mut() = None;
        true
    }

    /// Whether the active workflow has a stashed draft worth restoring: one
    /// kept from an earlier visit that differs from the draft now loaded
    /// (seeds aside, as with the pristine check). Memoised on the revisions
    /// and field texts, so idle frames only clone the answer.
    pub fn has_stashed_draft(&self) -> bool {
        let Some(wf) = self.active_workflow() else {
            return false;
        };
        let key = Self::baseline_key(wf);
        let Some(stash) = self.stashed_drafts.get(&key) else {
            return false;
        };
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.prompt_edit.text.hash(&mut hasher);
        self.negative_edit.text.hash(&mut hasher);
        let memo = format!(
            "{}|{}|{}|{:x}|{:?}|{:?}",
            key,
            self.graph_revision,
            self.draft_revision,
            hasher.finish(),
            self.explicit_quality_for(wf),
            self.explicit_finish_for(wf),
        );
        if let Some((k, value)) = self.has_stash_cache.borrow().as_ref()
            && *k == memo
        {
            return *value;
        }
        let (quality, finish) = self.draft_options_of(wf);
        let mut stash_bypassed = stash.bypassed.clone();
        let mut bypassed = wf.bypassed.clone();
        stash_bypassed.sort();
        bypassed.sort();
        let value = Self::masked_seeds(&self.effective_prompt_of(wf))
            != Self::masked_seeds(&stash.prompt)
            || bypassed != stash_bypassed
            || stash.pinned != wf.pinned
            || stash.quality != quality
            || stash.finish != finish;
        *self.has_stash_cache.borrow_mut() = Some((memo, value));
        value
    }

    /// Put the draft kept from an earlier visit to the active workflow back,
    /// edits and deliberate Fast and Finish choices included, in place of the
    /// loaded saved graph. Switching back alone never does this. Returns
    /// false when nothing worth restoring is stashed; a stash equal to the
    /// loaded draft is consumed either way.
    pub fn restore_stashed_draft(&mut self) -> bool {
        let Some(wf) = self.active_workflow().cloned() else {
            return false;
        };
        let key = Self::baseline_key(&wf);
        let Some(stash) = self.stashed_drafts.remove(&key) else {
            return false;
        };
        let id = wf.id.clone();
        let (quality, finish) = self.draft_options_of(&wf);
        let mut stash_bypassed = stash.bypassed.clone();
        let mut bypassed = wf.bypassed.clone();
        stash_bypassed.sort();
        bypassed.sort();
        let differs = Self::masked_seeds(&self.effective_prompt_of(&wf))
            != Self::masked_seeds(&stash.prompt)
            || bypassed != stash_bypassed
            || stash.pinned != wf.pinned
            || stash.quality != quality
            || stash.finish != finish;
        if !differs {
            return false;
        }
        if let Some(slot) = self.workflows.iter_mut().find(|w| w.id == id) {
            slot.prompt = stash.prompt.clone();
            slot.bypassed = stash.bypassed.clone();
            slot.pinned = stash.pinned.clone();
        }
        match stash.quality {
            Some(q) => {
                self.draft_quality.insert(key, q);
                self.quality = q;
            }
            None => {
                self.draft_quality.remove(&key);
                self.quality = comfy_core::models::Quality::Final;
            }
        }
        self.choose_finish(&wf, stash.finish);
        self.graph_revision = self.graph_revision.wrapping_add(1);
        self.draft_revision = self.draft_revision.wrapping_add(1);
        self.route_cache.get_mut().remove(&id);
        *self.effective_summary_cache.borrow_mut() = None;
        *self.draft_diff_cache.borrow_mut() = None;
        self.prompt_edit.replace_text(&prompt_text(&stash.prompt));
        let neg = negative_prompt_text(&stash.prompt)
            .map(|(_, _, t)| t)
            .unwrap_or_default();
        self.negative_edit.replace_text(&neg);
        self.preferences_dirty = true;
        self.sync_quality_explicit_flag();
        self.snapshot_active_draft();
        true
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
            quality: self.quality,
            workflow_covers: self.workflow_covers.clone(),
            finishes: self.finishes.clone(),
            batch_mode: match self.batch_mode {
                BatchMode::Queue => "queue",
                BatchMode::Latent => "latent",
            }
            .to_string(),
            show_negative: self.show_negative,
            viewer_info_open: self.viewer_info_open,
            single_view: self.single_view,
            server_profiles: self.server_profiles.clone(),
            active_profile: self.active_profile,
            prompt_history: self.prompt_history.clone(),
            your_prompt: self.your_prompt.clone(),
            update_last_checked: self.update_last_checked,
            illustration_fields: self.sheet.enabled,
            illustration_library: self.sheet.path.clone(),
            illustration_layouts: self.sheet.layouts.clone(),
            panel_single: self.panel_single,
            panel_feed: self.panel_feed,
            panel_viewer: self.panel_viewer,
            panel_controls_open: self.panel_controls_open,
            quick_pins: self.quick_pins.clone(),
            quick_recent: self.quick_recent.clone(),
        }
    }

    pub fn save_settings(&mut self) {
        let _ = self.try_save_settings();
    }

    pub(crate) fn try_save_settings(&mut self) -> Result<(), String> {
        self.preferences_dirty = false;
        let snap = self.settings_snapshot();
        let result = if !self.persist_settings {
            Ok(())
        } else if let Some(ref path) = self.settings_path_override {
            snap.save_to_path(path)
        } else {
            #[cfg(not(test))]
            {
                snap.save()
            }
            #[cfg(test)]
            Ok(())
        };
        self.last_saved_settings = Some(snap);
        result
    }

    pub fn enter_demo(&mut self) {
        self.comparison_covers = ComparisonCovers::default();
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
        self.queue_watch = QueueWatch::default();
        self.sources = Default::default();
        self.demo_mode = true;
        self.last_demo_mode = true;
        self.reconnect_at = None;
        self.retry_until = None;
        self.service_request += 1;
        self.windows_service_action = None;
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
        self.visible_image_holders.clear();
        self.load_demo_art();
        if self.favorites.is_empty() {
            self.favorites.insert(DEMO_FAVORITE_ID.to_string());
        }

        self.model_folders = demo_model_folders();
        self.active_model_folder = "checkpoints".into();
        self.model_files = demo_model_files();
        self.model_library = demo_model_library();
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
        self.show_all_workflows = false;
        self.client_id = Uuid::new_v4().to_string();
        self.queue_watch = QueueWatch::default();
        self.comparison_covers = ComparisonCovers::default();
        self.reset_service_control();
        self.demo_pending.clear();
        self.workflow_sync_active = false;
        self.workflow_sync_baseline = None;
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
        self.visible_image_holders.clear();
        self.asset_fetch_limit = 24;
        self.fetching_assets.clear();
        self.asset_retry.clear();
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
        self.model_library.clear();
        self.extension_packs.clear();
        self.snapshots.clear();
        self.server_logs.clear();
        self.helper_installed = false;
        self.port_open = None;
        self.delete_confirm_id = None;

        self.workflows
            .retain(|w| w.server.is_none() && w.source != WorkflowSource::Server);
        if self.workflows.is_empty() {
            self.workflows.push(starter_workflow());
        }
        self.open_tabs
            .retain(|id| self.workflows.iter().any(|w| &w.id == id));
        self.negative_baselines
            .retain(|id, _| self.workflows.iter().any(|w| &w.id == id));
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

    /// The model family the active workflow runs, for family specific sizes.
    pub fn active_family(&self) -> comfy_core::capabilities::ModelFamily {
        self.active_workflow()
            .map(|w| self.capabilities(w).family)
            .unwrap_or(comfy_core::capabilities::ModelFamily::Unknown)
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
        crate::viewer::prefetch_neighbours(self);
    }

    /// Keep a workflow's current prompt as its template unless one is stored already.
    pub fn remember_template(&mut self, id: &str) {
        if self.prompt_templates.contains_key(id) {
            return;
        }
        if let Some(wf) = self.workflows.iter().find(|w| w.id == id) {
            self.prompt_templates.insert(id.to_string(), PromptTemplate::of(&wf.prompt));
        }
    }

    /// A workflow's stored template (its current prompt when none is stored yet).
    pub fn prompt_template(&self, id: &str) -> Option<PromptTemplate> {
        self.prompt_templates.get(id).cloned().or_else(|| {
            self.workflows.iter().find(|w| w.id == id).map(|w| PromptTemplate::of(&w.prompt))
        })
    }

    /// The LoRA nodes of a workflow: node id, file name, strength and whether it is on.
    pub fn workflow_loras(&self, wf: &Workflow) -> Vec<(String, String, f64, bool)> {
        let mut out: Vec<_> = wf
            .prompt
            .iter()
            .filter(|(_, n)| comfy_core::workflows::is_lora_class(&n.class_type, &self.definitions))
            .map(|(id, n)| {
                let name = n.inputs.get("lora_name").and_then(Value::as_str).unwrap_or("LoRA").to_string();
                let strength = n.inputs.get("strength_model").and_then(Value::as_f64).unwrap_or(1.0);
                (id.clone(), name, strength, !wf.bypassed.contains(id))
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// A workflow's head for a switch: its stored head without the triggers of LoRAs that
    /// are off in it, and with those of LoRAs that are on.
    pub fn effective_head(&self, id: &str) -> String {
        let Some(tpl) = self.prompt_template(id) else {
            return String::new();
        };
        let Some(wf) = self.workflows.iter().find(|w| w.id == id) else {
            return tpl.head;
        };
        let known = self.known_heads();
        let mut head = tpl.head;
        for (_, name, _, on) in self.workflow_loras(wf) {
            if let Some(trigger) = comfy_core::prompt_head::lora_trigger(&name) {
                head = if on {
                    comfy_core::prompt_head::add_head_tag(&head, trigger, &known)
                } else {
                    comfy_core::prompt_head::remove_head_tag(&head, trigger, &known)
                };
            }
        }
        head
    }

    /// Turn a LoRA in the active workflow on or off for the next run. Queued runs keep
    /// their own prompt. The workflow file is not touched: the switch lives in the
    /// workflow's bypass list, which a server workflow's saved state does not include, and
    /// nothing is saved. A LoRA with a known trigger takes it out of the prompt's head
    /// when it goes off and puts it back when it comes on.
    pub fn toggle_lora(&mut self, node_id: &str) {
        let Some(wf) = self.active_workflow() else { return };
        let loras = self.workflow_loras(wf);
        let Some((_, name, _, was_on)) = loras.iter().find(|l| l.0 == node_id).cloned() else {
            return;
        };
        self.toggle_node_bypass(node_id);
        let Some(trigger) = comfy_core::prompt_head::lora_trigger(&name) else {
            return;
        };
        // Another LoRA that is still on with the same trigger keeps it.
        let shared = loras.iter().any(|(id, n, _, on)| {
            id != node_id && *on && comfy_core::prompt_head::lora_trigger(n) == Some(trigger)
        });
        if was_on && shared {
            return;
        }
        let known = self.known_heads();
        // A two-part prompt keeps style LoRA triggers in its Style part; the
        // person's own part never holds them.
        if self.active_split().is_some() {
            let style = self.style_edit.text.clone();
            let next = if was_on {
                comfy_core::prompt_head::remove_head_tag(&style, trigger, &known)
            } else {
                comfy_core::prompt_head::add_head_tag(&style, trigger, &known)
            };
            if next != style {
                self.style_edit.replace_text(&next);
                self.sync_prompt_edits_to_workflow();
            }
            return;
        }
        let text = self.prompt_edit.text.clone();
        let next = if was_on {
            comfy_core::prompt_head::remove_head_tag(&text, trigger, &known)
        } else {
            comfy_core::prompt_head::add_head_tag(&text, trigger, &known)
        };
        if next != text {
            // The caret keeps its distance from the end, where the subject is.
            let from_end = |c: usize| text.len() - c.min(text.len());
            let place = |c: usize| {
                let pos = next.len().saturating_sub(from_end(c));
                (0..=pos).rev().find(|&i| next.is_char_boundary(i)).unwrap_or(0)
            };
            let (f, a) = (place(self.prompt_edit.focus), place(self.prompt_edit.anchor));
            self.prompt_edit.replace_text(&next);
            self.prompt_edit.focus = f;
            self.prompt_edit.anchor = a;
            self.sync_prompt_edits_to_workflow();
        }
    }

    /// Every workflow's own head, for reading which part of a draft is head text.
    pub fn known_heads(&self) -> comfy_core::prompt_head::KnownHeads {
        let heads: Vec<String> = self
            .workflows
            .iter()
            .filter_map(|w| self.prompt_template(&w.id).map(|t| t.head))
            .collect();
        comfy_core::prompt_head::KnownHeads::new(heads.iter().map(String::as_str))
    }

    /// Put one workflow's stored prompt and Avoid into the fields. Callers that
    /// replace the active workflow object itself (a server refresh) use this
    /// directly; ordinary selection goes through `select_workflow`.
    pub(crate) fn load_workflow_fields(&mut self, wf: &Workflow) {
        self.prompt_edit.replace_text(&prompt_text(&wf.prompt));
        let neg = negative_prompt_text(&wf.prompt)
            .map(|(_, _, t)| t)
            .unwrap_or_default();
        self.negative_edit.replace_text(&neg);
        self.negative_baselines
            .entry(wf.id.clone())
            .or_insert(neg);
        let style = comfy_core::workflows::split_prompt(&wf.prompt)
            .map(|s| s.style)
            .unwrap_or_default();
        self.style_edit.replace_text(&style);
        self.save_name_edit
            .replace_text(&format!("{} recipe", wf.name));
        self.editing_control_id = None;
        if self.source.is_some() {
            self.prepare_source(false);
        }
    }

    /// Reload the fields from the active workflow's graph as it now stands.
    /// For a refresh that swapped the workflow object under the same id.
    pub(crate) fn reload_active_workflow_fields(&mut self) {
        if let Some(wf) = self.active_workflow().cloned() {
            self.load_workflow_fields(&wf);
        }
        self.snapshot_active_draft();
    }

    /// Select a workflow. Leaving a saved server workflow keeps its unsaved
    /// edits in its stash, and arriving at one loads its latest saved copy;
    /// other drafts (local tabs, presets, history copies) are kept as they
    /// stand. Selecting the open workflow again keeps its edits.
    pub fn select_workflow(&mut self, workflow_id: &str) {
        self.select_workflow_mode(workflow_id, true);
    }

    /// Select a workflow exactly as its draft now stands, with no stash on
    /// the way out and no saved reload on arrival. For callers that just put
    /// the destination draft in place themselves (history reuse, viewer
    /// restore), where a saved reload would discard what they applied.
    pub(crate) fn select_workflow_as_is(&mut self, workflow_id: &str) {
        self.select_workflow_mode(workflow_id, false);
    }

    fn select_workflow_mode(&mut self, workflow_id: &str, saved_mode: bool) {
        if self.active_workflow_id == workflow_id {
            // Selecting the open workflow again keeps what was typed: commit the
            // field texts into its graph and leave the fields (and caret) alone.
            self.sync_prompt_edits_to_workflow();
            return;
        }
        if saved_mode {
            self.stash_outgoing_draft();
        }
        self.change_source_intent();
        self.remember_template(workflow_id);
        if saved_mode {
            self.load_saved_into(workflow_id);
            self.apply_split_on_arrival(workflow_id);
        }
        let Some(wf) = self.workflows.iter().find(|w| w.id == workflow_id).cloned() else {
            return;
        };
        if !self.open_tabs.iter().any(|id| id == workflow_id) {
            self.open_tabs.push(workflow_id.to_string());
        }
        self.active_workflow_id = workflow_id.to_string();
        self.load_workflow_fields(&wf);
        self.sync_quality_explicit_flag();
        self.snapshot_active_draft();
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
        self.capture_baseline(&wf);
        self.workflows.push(wf);
        self.open_tabs.push(id.clone());
        self.select_workflow(&id);
        self.page = Page::Studio;
    }

    /// The active workflow's two-part prompt, when it has the "Style prompt" and
    /// "Your prompt" pair.
    pub fn active_split(&self) -> Option<comfy_core::workflows::SplitPrompt> {
        self.active_workflow()
            .and_then(|w| comfy_core::workflows::split_prompt(&w.prompt))
    }

    /// A workflow's saved Style text: from its saved copy when it has one, else
    /// from the graph as it first loaded.
    pub fn saved_style(&self, wf: &Workflow) -> Option<String> {
        self.baseline_for(wf)
            .and_then(|b| comfy_core::workflows::split_prompt(&b.prompt))
            .or_else(|| comfy_core::workflows::split_prompt(&wf.prompt))
            .map(|s| s.style)
    }

    /// True when the Style field differs from the workflow's saved Style.
    pub fn style_changed(&self) -> bool {
        let Some(wf) = self.active_workflow() else {
            return false;
        };
        self.saved_style(wf)
            .is_some_and(|saved| saved.trim() != self.style_edit.text.trim())
    }

    /// Put the workflow's saved Style back in the field.
    pub fn reset_style(&mut self) {
        let Some(saved) = self.active_workflow().and_then(|w| self.saved_style(w)) else {
            return;
        };
        self.style_edit.replace_text(&saved);
        self.sync_prompt_edits_to_workflow();
    }

    /// Arriving at a two-part workflow by an ordinary switch: its Style goes back to
    /// the saved text, and the person's own prompt (kept across workflows and
    /// restarts) fills "Your prompt". The first visit, before anything was typed,
    /// keeps the workflow's own default.
    fn apply_split_on_arrival(&mut self, workflow_id: &str) {
        let Some(wf) = self.workflows.iter().find(|w| w.id == workflow_id) else {
            return;
        };
        if comfy_core::workflows::split_prompt(&wf.prompt).is_none() {
            return;
        }
        let style = self.saved_style(wf);
        let yours = self.your_prompt.clone();
        if let Some(slot) = self.workflows.iter_mut().find(|w| w.id == workflow_id) {
            comfy_core::workflows::fill_split_prompt(
                &mut slot.prompt,
                style.as_deref(),
                yours.as_deref(),
            );
        }
        self.draft_revision = self.draft_revision.wrapping_add(1);
    }

    /// Keep "Your prompt" for every two-part workflow and the next launch. Called
    /// when the field commits and, while typing, after a short pause.
    fn remember_your_prompt(&mut self, text: &str) {
        if self.your_prompt.as_deref() != Some(text) {
            self.your_prompt = Some(text.to_string());
            self.preferences_dirty = true;
        }
    }

    pub fn negative_changed(&self) -> bool {
        let baseline = self
            .negative_baselines
            .get(&self.active_workflow_id)
            .map_or("", String::as_str);
        self.negative_edit.text.trim() != baseline.trim()
    }

    /// Write the prompt and Avoid texts into the active workflow's nodes. Deliberately
    /// does not bump `graph_revision` or drop the route cache (brief H1): prompt text
    /// changes neither the graph layout nor the control set, and dropping the cache on
    /// every keystroke rebuilt controls and capabilities per character. Callers run this
    /// at submit, save, graph open and workflow switch; typing only bumps
    /// `draft_revision` (see `tags_follow_typing`).
    pub fn sync_prompt_edits_to_workflow(&mut self) {
        let pos_text = self.prompt_edit.text.clone();
        let neg_text = self.negative_edit.text.clone();
        let id = self.active_workflow_id.clone();
        // The first write keeps the loaded text as the workflow's template.
        self.remember_template(&id);
        let Some(wf) = self.workflows.iter_mut().find(|w| w.id == id) else {
            return;
        };
        let mut changed = false;
        let split = comfy_core::workflows::split_prompt(&wf.prompt);
        if let Some(split) = &split
            && split.style != self.style_edit.text
        {
            let style = self.style_edit.text.clone();
            comfy_core::workflows::fill_split_prompt(&mut wf.prompt, Some(&style), None);
            changed = true;
        }
        if let Some((nid, key, _)) = primary_prompt_target(&wf.prompt) {
            if let Some(n) = wf.prompt.get_mut(&nid) {
                let next: Value = pos_text.clone().into();
                if n.inputs.get(&key) != Some(&next) {
                    n.inputs.insert(key, next);
                    changed = true;
                }
            }
        }
        if let Some((nid, key, _)) = negative_prompt_text(&wf.prompt) {
            if let Some(n) = wf.prompt.get_mut(&nid) {
                let next: Value = neg_text.clone().into();
                if n.inputs.get(&key) != Some(&next) {
                    n.inputs.insert(key, next);
                    changed = true;
                }
            }
        }
        if changed {
            self.draft_revision = self.draft_revision.wrapping_add(1);
        }
        // An untouched default is not the person's prompt yet: the next two-part
        // workflow should show its own default until something is typed.
        if split.is_some()
            && (self.your_prompt.is_some()
                || self.prompt_template(&id).is_none_or(|t| t.positive != pos_text))
        {
            self.remember_your_prompt(&pos_text);
        }
    }

    /// Enter the graph editor: commit the token-free draft into the graph first,
    /// so the graph shows what the prompt fields hold, with no per-keystroke sync.
    pub fn enter_graph_mode(&mut self) {
        if self.workspace_mode == WorkspaceMode::Graph {
            return;
        }
        self.sync_prompt_edits_to_workflow();
        self.workspace_mode = WorkspaceMode::Graph;
    }

    /// Return from the graph editor to the prompt. The fields cannot take typing
    /// while the graph is up, so prompt text changed in the graph wins on return.
    pub fn leave_graph_mode(&mut self) {
        if self.workspace_mode == WorkspaceMode::Graph
            && let Some(wf) = self.active_workflow().cloned()
        {
            let pos = prompt_text(&wf.prompt);
            let neg = negative_prompt_text(&wf.prompt)
                .map(|(_, _, t)| t)
                .unwrap_or_default();
            if pos != self.prompt_edit.text {
                self.prompt_edit.replace_text(&pos);
            }
            if neg != self.negative_edit.text {
                self.negative_edit.replace_text(&neg);
            }
        }
        self.workspace_mode = WorkspaceMode::App;
    }

    /// Choose how hard runs work. This is a deliberate choice for the active
    /// draft only, unlike a quality restored from settings at launch, which
    /// never applies on its own. The choice follows the draft into its stash
    /// and never leaks to another workflow.
    pub fn set_quality(&mut self, quality: comfy_core::models::Quality) {
        self.choose_quality_for_active(quality);
        self.draft_revision = self.draft_revision.wrapping_add(1);
        self.preferences_dirty = true;
    }

    /// The compact opt-in preset choices the active draft offers right now.
    /// Discovery only reads the draft graph, so nothing applies on its own;
    /// views call this when they show the choices.
    pub fn preset_choices(&self) -> Vec<comfy_core::presets::PresetChoice> {
        let Some(wf) = self.active_workflow() else {
            return Vec::new();
        };
        comfy_core::presets::preset_choices(&self.effective_prompt_of(wf), &wf.bypassed)
    }

    /// Why a preset choice cannot apply right now. Generate forever picks up the
    /// draft for each new run, so a preset would change its runs midway; the
    /// iPhone app blocks the same way while Auto runs. Turning it off stays open.
    pub fn preset_change_blocker(&self) -> Option<&'static str> {
        self.auto_queue
            .then_some("Turn off Generate forever first, so a preset does not change its runs.")
    }

    /// Apply one preset choice to the active draft by id. The graph is
    /// revalidated as it stands now: a stale, disabled, ambiguous or
    /// off-pattern path changes nothing and says so. A fit writes only the
    /// field the choice names into the draft graph and bumps the revisions
    /// and change tracking with it, so Reset to saved, a stashed draft and
    /// the run summary all see the edit; the saved copy never moves.
    pub fn apply_preset_choice(&mut self, choice_id: &str) -> bool {
        if let Some(reason) = self.preset_change_blocker() {
            self.status_banner = Some(reason.into());
            return false;
        }
        let Some(wf) = self.active_workflow().cloned() else {
            return false;
        };
        let current = self.effective_prompt_of(&wf);
        let Some(next) = comfy_core::presets::apply_preset(&current, &wf.bypassed, choice_id)
        else {
            self.status_banner =
                Some("That choice no longer fits this workflow. Nothing was changed.".into());
            return false;
        };
        if next == current {
            return true;
        }
        if let Some(slot) = self.workflows.iter_mut().find(|w| w.id == wf.id) {
            slot.prompt = next;
        }
        self.graph_revision = self.graph_revision.wrapping_add(1);
        self.draft_revision = self.draft_revision.wrapping_add(1);
        self.route_cache.get_mut().remove(&wf.id);
        *self.effective_summary_cache.borrow_mut() = None;
        *self.draft_diff_cache.borrow_mut() = None;
        *self.has_stash_cache.borrow_mut() = None;
        self.preferences_dirty = true;
        true
    }

    /// The prompt with numeric seed values masked, so an untouched draft compares
    /// equal to its saved copy even after the seed controls moved or a locked-seed
    /// run counted the draft seeds up.
    fn masked_seeds(prompt: &Prompt) -> Prompt {
        let mut out = prompt.clone();
        for node in out.values_mut() {
            for key in ["seed", "noise_seed"] {
                if let Some(v) = node.inputs.get_mut(key)
                    && v.is_number()
                {
                    *v = json!(0);
                }
            }
        }
        out
    }

    /// The workflow's prompt with the token-free field texts applied, when it is the
    /// active workflow. Other workflows already hold their texts in the graph.
    fn effective_prompt_of(&self, wf: &Workflow) -> Prompt {
        let mut prompt = wf.prompt.clone();
        if wf.id == self.active_workflow_id {
            if let Some((nid, key, _)) = primary_prompt_target(&prompt)
                && let Some(n) = prompt.get_mut(&nid)
            {
                n.inputs.insert(key, self.prompt_edit.text.clone().into());
            }
            if let Some((nid, key, _)) = negative_prompt_text(&prompt)
                && let Some(n) = prompt.get_mut(&nid)
            {
                n.inputs.insert(key, self.negative_edit.text.clone().into());
            }
        }
        prompt
    }

    /// Whether a workflow's draft still equals its saved copy, seeds aside:
    /// prompt (field texts included for the active one) and disabled nodes.
    pub fn draft_is_pristine_for(&self, wf: &Workflow) -> bool {
        let Some(base) = self.baseline_for(wf) else {
            return false;
        };
        let mut bypassed = wf.bypassed.clone();
        let mut saved_bypassed = base.bypassed.clone();
        bypassed.sort();
        saved_bypassed.sort();
        bypassed == saved_bypassed
            && Self::masked_seeds(&self.effective_prompt_of(wf)) == Self::masked_seeds(&base.prompt)
    }

    /// Quality the next run of a workflow uses: Full unless that draft chose
    /// Fast on purpose. A Draft restored from settings never applies on its
    /// own, so typing, a LoRA change or a carried subject can never make
    /// legacy settings reappear mid-draft.
    fn next_run_quality(&self, wf: &Workflow) -> comfy_core::models::Quality {
        self.explicit_quality_for(wf)
            .unwrap_or(comfy_core::models::Quality::Final)
    }

    /// Finish the next run of a workflow uses, under the same rule as
    /// `next_run_quality`: Off unless that draft chose a finish on purpose.
    fn next_run_finish(&self, wf: &Workflow) -> comfy_core::finish::Finish {
        self.explicit_finish_for(wf)
            .unwrap_or(comfy_core::finish::Finish::Off)
    }

    /// Why the saved copy cannot be replayed exactly, when it cannot. Conversion
    /// trouble (issues, nodes the editor conversion dropped or could not map)
    /// blocks the run instead of queueing a partial graph.
    pub fn saved_exact_blocker(&self, wf: &Workflow) -> Option<String> {
        let Some(base) = self.baseline_for(wf) else {
            return Some(
                "There is no saved copy of this workflow yet. Run as saved and Reset to saved need one."
                    .into(),
            );
        };
        if base.prompt.is_empty() {
            return Some("The saved copy of this workflow is empty.".into());
        }
        if let Some(issue) = base.issues.first() {
            return Some(format!(
                "The saved graph cannot be replayed exactly. {issue} Export API format instead."
            ));
        }
        if let Some(original) = &base.original {
            let patched = patch_editor_graph(original, &base.prompt, &self.definitions);
            if !patched.verified {
                return Some(
                    "The saved editor graph cannot be converted exactly, so it will not be replayed as saved. Export API format instead."
                        .into(),
                );
            }
        }
        if !base.bypassed.is_empty()
            && let Err(err) = bypass_nodes(&base.prompt, &base.bypassed, &self.definitions)
        {
            return Some(err);
        }
        None
    }

    /// Restore the active workflow's draft from its latest saved copy: the
    /// whole graph including every saved seed value, disabled nodes, pins and
    /// field texts. Deliberate Fast and Finish choices are cleared with their
    /// explicit flags, and any stashed draft for this workflow is dropped, so
    /// Reset leaves the draft pristine as saved. The visible seed and output
    /// preferences are separate and stay as they are. Returns false when no
    /// copy exists.
    pub fn reset_to_saved(&mut self) -> bool {
        let Some(wf) = self.active_workflow().cloned() else {
            return false;
        };
        let Some(base) = self.baseline_for(&wf).cloned() else {
            self.status_banner = Some(
                "There is no saved copy of this workflow yet.".into(),
            );
            return false;
        };
        let id = wf.id.clone();
        if let Some(slot) = self.workflows.iter_mut().find(|w| w.id == id) {
            slot.prompt = base.prompt.clone();
            slot.original = base.original.clone();
            slot.bypassed = base.bypassed.clone();
            slot.pinned = base.pinned.clone();
            slot.issues = base.issues.clone();
            slot.synced_hash = base.synced_hash.clone();
            slot.server_revision = base.server_revision.clone();
        }
        self.clear_draft_options(&wf);
        self.stashed_drafts.remove(&Self::baseline_key(&wf));
        self.quality = comfy_core::models::Quality::Final;
        self.graph_revision = self.graph_revision.wrapping_add(1);
        self.draft_revision = self.draft_revision.wrapping_add(1);
        self.route_cache.get_mut().remove(&id);
        *self.effective_summary_cache.borrow_mut() = None;
        *self.draft_diff_cache.borrow_mut() = None;
        *self.has_stash_cache.borrow_mut() = None;
        self.prompt_edit
            .replace_text(&prompt_text(&base.prompt));
        let neg = negative_prompt_text(&base.prompt)
            .map(|(_, _, t)| t)
            .unwrap_or_default();
        self.negative_edit.replace_text(&neg);
        self.negative_baselines.insert(id, neg);
        self.sync_quality_explicit_flag();
        self.snapshot_active_draft();
        true
    }

    /// Replay saved settings once, with temporary output. Leave the draft untouched.
    pub fn run_as_saved(&mut self, now: f64) -> Result<(), String> {
        let Some(wf) = self.active_workflow().cloned() else {
            return Err("No workflow is open.".into());
        };
        if let Some(reason) = self.saved_exact_blocker(&wf) {
            self.status_banner = Some(reason.clone());
            return Err(reason);
        }
        if !self.demo_mode && self.connection != ConnectionState::Connected {
            let reason = "The server is offline, so the saved graph cannot run yet.".to_string();
            self.status_banner = Some(reason.clone());
            return Err(reason);
        }
        let base = self.baseline_for(&wf).cloned().expect("blocker checked");
        let missing = comfy_core::capabilities::missing_nodes(&base.prompt, &self.definitions);
        if let Some(node) = missing.first() {
            let reason =
                format!("The saved graph needs the {node} node on the server. Nothing was queued.");
            self.status_banner = Some(reason.clone());
            return Err(reason);
        }
        // Run as saved is a one-shot exact replay. Auto must not follow it with
        // an unintended generic draft run, so it turns off here.
        self.auto_queue = false;
        self.auto_finished_at = -1.0;
        let mut exact = wf;
        exact.prompt = base.prompt;
        exact.bypassed = base.bypassed;
        self.submit_job(
            exact,
            ActionKind::Create,
            None,
            SeedMode::Fixed,
            1,
            now,
            comfy_core::models::Quality::Final,
            comfy_core::finish::Finish::Off,
            None,
        );
        Ok(())
    }

    /// What the next ordinary Generate would submit, against the saved copy.
    /// Memoised on the revisions and choices, so calling it every frame only
    /// clones the answer until something changes.
    pub fn effective_run_summary(&self) -> EffectiveRunSummary {
        let active_id = self.active_workflow_id.clone();
        let chosen_finish = self
            .finishes
            .get(&active_id)
            .copied()
            .unwrap_or_default();
        let finish_was_explicit = self.finish_explicit.contains(&active_id);
        let (quality_choice, finish_choice) = self
            .active_workflow()
            .map(|w| self.draft_options_of(w))
            .unwrap_or((None, None));
        let key = format!(
            "{}|{}|{}|{:?}|{}|{:?}|{}|{}|{}|{:?}|{:?}|{}|{}|{}",
            self.graph_revision,
            self.draft_revision,
            active_id,
            self.quality,
            self.quality_explicit,
            chosen_finish,
            finish_was_explicit,
            self.seed_mode as u8,
            self.action.label(),
            quality_choice,
            finish_choice,
            self.output_mode as u8,
            // The seed details name the batch and Generate forever, so a change
            // to either recomputes the summary.
            self.batch_runs.max(1),
            self.auto_queue,
        );
        if let Some((k, summary)) = self.effective_summary_cache.borrow().as_ref()
            && *k == key
        {
            return summary.clone();
        }
        let summary = self.compute_effective_run_summary();
        *self.effective_summary_cache.borrow_mut() = Some((key, summary.clone()));
        summary
    }

    /// Every numeric seed value in a prompt, by node, for the Fixed check.
    fn seed_values(prompt: &Prompt) -> Vec<(String, serde_json::Number)> {
        let mut out = Vec::new();
        for (id, node) in prompt {
            for key in ["seed", "noise_seed"] {
                if let Some(v) = node.inputs.get(key).and_then(Value::as_number) {
                    out.push((format!("{id}:{key}"), v.clone()));
                }
            }
        }
        out
    }

    fn compute_effective_run_summary(&self) -> EffectiveRunSummary {
        let Some(wf) = self.active_workflow().cloned() else {
            return EffectiveRunSummary {
                quality: comfy_core::models::Quality::Final,
                finish: comfy_core::finish::Finish::Off,
                finish_available: false,
                seed_mode: self.seed_mode,
                fixed_seed: None,
                run_count: self.batch_runs.max(1),
                auto_queue: self.auto_queue,
                output_mode: self.output_mode,
                active_loras: Vec::new(),
                changed_fields: Vec::new(),
                pristine: false,
                saved_available: false,
                saved_unavailable_reason: Some("No workflow is open.".into()),
                blocked_reason: None,
            };
        };
        let quality = self.next_run_quality(&wf);
        let finish = self.next_run_finish(&wf);
        let finish_available = !self.finish_options(&wf).is_empty();
        let saved_reason = self.saved_exact_blocker(&wf);
        let effective = self.effective_prompt_of(&wf);
        let fixed_seed = Self::seed_values(&effective)
            .first()
            .and_then(|(_, v)| v.as_i64());
        let active_loras: Vec<(String, f64)> = self
            .workflow_loras(&wf)
            .into_iter()
            .filter(|(_, _, _, on)| *on)
            .map(|(_, name, strength, _)| (name, strength))
            .collect();
        let blocked_reason = if wf.bypassed.is_empty() {
            None
        } else {
            bypass_nodes(&effective, &wf.bypassed, &self.definitions)
                .err()
                .or_else(|| {
                    self.draft_prompt().and_then(|draft| {
                        bypass_nodes(&draft.prompt, &draft.bypassed, &self.definitions).err()
                    })
                })
        };
        let mut changed_fields = Vec::new();
        if let (Some(base), Some(draft_wf)) = (self.baseline_for(&wf), self.draft_prompt()) {
            let saved_shape = if base.bypassed.is_empty() {
                base.prompt.clone()
            } else {
                bypass_nodes(&base.prompt, &base.bypassed, &self.definitions)
                    .unwrap_or_else(|_| base.prompt.clone())
            };
            let draft_shape = if draft_wf.bypassed.is_empty() {
                draft_wf.prompt.clone()
            } else {
                bypass_nodes(&draft_wf.prompt, &draft_wf.bypassed, &self.definitions)
                    .unwrap_or_else(|_| draft_wf.prompt.clone())
            };
            changed_fields = comfy_core::capabilities::draft_diff(&saved_shape, &draft_shape);
            // A seed value is a draft edit only while seeds are Fixed. Random
            // hands out a new seed each run and Increment counts up from the
            // graph value, so in those modes the runtime owns the numbers and
            // a moved seed is no edit (nor is choosing the mode itself).
            if self.seed_mode != SeedMode::Fixed {
                changed_fields.retain(|f| *f != DraftField::Seed);
            }
            if quality == comfy_core::models::Quality::Draft
                && !changed_fields.contains(&DraftField::Quality)
            {
                changed_fields.push(DraftField::Quality);
            }
            // A chosen finish rewrites the end of the graph; when the diff
            // found nothing else to name it, Settings carries it.
            if finish != comfy_core::finish::Finish::Off
                && !changed_fields.contains(&DraftField::Settings)
            {
                changed_fields.push(DraftField::Settings);
            }
            changed_fields.sort();
            changed_fields.dedup();
        }
        // Pristine means Reset would have nothing to undo: the graph matches
        // the saved copy with seeds set aside only where the mode owns them,
        // and no deliberate Fast or Finish choice stands. With no saved copy
        // there is nothing to match.
        let pristine = self.baseline_for(&wf).is_some_and(|base| {
            self.draft_is_pristine_for(&wf)
                && quality == comfy_core::models::Quality::Final
                && finish == comfy_core::finish::Finish::Off
                && (self.seed_mode != SeedMode::Fixed
                    || Self::seed_values(&effective) == Self::seed_values(&base.prompt))
        });
        EffectiveRunSummary {
            quality,
            finish,
            finish_available,
            seed_mode: self.seed_mode,
            fixed_seed,
            run_count: self.batch_runs.max(1),
            auto_queue: self.auto_queue,
            output_mode: self.output_mode,
            active_loras,
            changed_fields,
            pristine,
            saved_available: saved_reason.is_none(),
            saved_unavailable_reason: saved_reason,
            blocked_reason,
        }
    }

    /// The draft prompt as the next run would submit it: edits applied, source bound,
    /// finish and quality chosen. Read-only, for the run-row diff (brief 4.2).
    pub fn draft_prompt(&self) -> Option<comfy_core::types::Workflow> {
        let mut wf = self.active_workflow()?.clone();
        if let Some((nid, key, _)) = primary_prompt_target(&wf.prompt) {
            if let Some(n) = wf.prompt.get_mut(&nid) {
                n.inputs
                    .insert(key, self.prompt_edit.text.clone().into());
            }
        }
        if let Some((nid, key, _)) = negative_prompt_text(&wf.prompt) {
            if let Some(n) = wf.prompt.get_mut(&nid) {
                n.inputs
                    .insert(key, self.negative_edit.text.clone().into());
            }
        }
        let wf = self.build_run(wf)?;
        let finish = self.next_run_finish(&wf);
        let wf = if self.action == ActionKind::Create
            && finish != comfy_core::finish::Finish::Off
            && let Some(model) = self.finish_upscaler(&wf)
            && let Some(prompt) = comfy_core::finish::with_finish(&wf.prompt, finish, &model)
        {
            Workflow {
                prompt,
                ..wf
            }
        } else {
            wf
        };
        let family = self.capabilities(&wf).family;
        let prompt = comfy_core::models::apply_quality(
            &run_prompt(&wf.prompt, self.seed_mode, 0),
            family,
            self.next_run_quality(&wf),
        );
        Some(Workflow { prompt, ..wf })
    }

    /// What changed between a submitted job and the draft (brief 4.2), memoised on
    /// the job and the draft revision so a frame never recomputes it.
    pub fn draft_diff_vs(&self, job: &QueuedJob) -> Vec<DraftField> {
        let draft_finish = self
            .active_workflow()
            .map(|w| self.next_run_finish(w))
            .unwrap_or_default();
        let draft_quality = self
            .active_workflow()
            .map(|w| self.next_run_quality(w))
            .unwrap_or_default();
        let key = format!(
            "{}|{}|{}|{}|{}|{}|{}|{:?}|{}|{:?}",
            job.prompt_id,
            self.draft_revision,
            self.active_workflow_id,
            draft_quality.label(),
            self.seed_mode as u8,
            self.action.label(),
            self.batch_runs,
            draft_finish,
            self.source.as_deref().unwrap_or(""),
            job.quality,
        );
        if let Some((k, fields)) = self.draft_diff_cache.borrow().as_ref()
            && *k == key
        {
            return fields.clone();
        }
        let draft_wf = self.draft_prompt();
        let mut fields = match &draft_wf {
            Some(wf) => draft_diff(&job.prompt, &wf.prompt),
            None => Vec::new(),
        };
        if self.seed_mode == SeedMode::Random {
            fields.retain(|f| *f != DraftField::Seed);
        }
        let wf_name = self.active_workflow().map(|w| w.name.clone());
        if let Some(name) = wf_name
            && name != job.workflow_name
            && !fields.contains(&DraftField::Workflow)
        {
            fields.push(DraftField::Workflow);
        }
        if job.quality != draft_quality && !fields.contains(&DraftField::Quality) {
            fields.push(DraftField::Quality);
        }
        if job.batch_runs != self.batch_runs.max(1) && !fields.contains(&DraftField::Images) {
            fields.push(DraftField::Images);
        }
        // A changed finish or source changes the submitted graph without naming a
        // field of its own, so it counts as Settings.
        if (draft_finish != job.finish
            || self.action != job.action
            || self.source != job.source)
            && !fields.contains(&DraftField::Settings)
        {
            fields.push(DraftField::Settings);
        }
        // Quality changes the step count, which on its own must not also read as a
        // Settings change. It is quality alone only when Steps is the sole
        // generic parameter that moved: a CFG, sampler or Strength change
        // riding along must keep its Settings badge.
        if fields.contains(&DraftField::Quality) && fields.contains(&DraftField::Settings)
            && draft_finish == job.finish
            && self.action == job.action
            && self.source == job.source
            && let Some(wf) = &draft_wf
        {
            fn param_at<'a>(ps: &'a [TakeParam], k: &str) -> &'a str {
                ps.iter()
                    .find(|(n, _)| n == k)
                    .map(|(_, v)| v.as_str())
                    .unwrap_or("")
            }
            let rp = prompt_params(&job.prompt);
            let dp = prompt_params(&wf.prompt);
            let named = ["Prompt", "Avoid", "Model", "Size", "Seed", "LoRAs"];
            let mut keys: Vec<&str> = rp
                .iter()
                .chain(dp.iter())
                .map(|(k, _)| k.as_str())
                .filter(|k| !named.contains(k))
                .collect();
            keys.sort_unstable();
            keys.dedup();
            let only_steps = keys
                .iter()
                .all(|k| *k == "Steps" || param_at(&rp, k) == param_at(&dp, k));
            if only_steps {
                fields.retain(|f| *f != DraftField::Settings);
            }
        }
        fields.sort();
        fields.dedup();
        *self.draft_diff_cache.borrow_mut() = Some((key, fields.clone()));
        fields
    }

    /// Follow the caret across illustration fields, the full prompt and Avoid.
    pub fn tag_field(&self) -> Option<TagField> {
        if self.sheet_active() && !self.sheet.full && self.sheet.picker.is_none()
            && let Some(i) = self.sheet.edits.iter().position(|e| e.focused)
        {
            Some(TagField::Field(i))
        } else if self.prompt_edit.focused {
            Some(TagField::Prompt)
        } else if self.negative_edit.focused {
            Some(TagField::Avoid)
        } else {
            None
        }
    }

    fn tag_edit(&self, field: TagField) -> &TextEdit {
        match field {
            TagField::Field(i) => &self.sheet.edits[i],
            TagField::Prompt => &self.prompt_edit,
            TagField::Avoid => &self.negative_edit,
        }
    }

    pub fn current_tag_suggestions(&self) -> std::rc::Rc<[Suggestion]> {
        let Some(field) = self.tag_field().filter(|_| !self.tags_dismissed) else {
            return Default::default();
        };
        let edit = self.tag_edit(field);
        let caret = edit.focus.min(edit.text.len());
        let mut cache = self.tag_suggestions.borrow_mut();
        if let Some((text, pos, items)) = cache.as_ref()
            && *text == edit.text
            && *pos == caret
        {
            return items.clone();
        }
        let items: std::rc::Rc<[Suggestion]> = token_at(&edit.text, caret)
            .map(|t| search_tags(&self.tags, &t.query, 6, &used_tags(&edit.text)))
            .unwrap_or_default()
            .into();
        *cache = Some((edit.text.clone(), caret, items.clone()));
        items
    }

    pub fn accept_tag_suggestion(&mut self, index: usize) -> bool {
        let Some(field) = self.tag_field() else {
            return false;
        };
        let edit = self.tag_edit(field);
        let caret = edit.focus.min(edit.text.len());
        let Some(tok) = token_at(&edit.text, caret) else {
            return false;
        };
        let used = used_tags(&edit.text);
        let suggestions = search_tags(&self.tags, &tok.query, 6, &used);
        let Some(chosen) = suggestions.get(index) else {
            return false;
        };
        let (next_text, next_caret) = insert_tag(
            &self.tag_edit(field).text,
            &tok,
            &chosen.tag.name,
            self.tag_style,
        );
        let edit = match field {
            TagField::Field(i) => &mut self.sheet.edits[i],
            TagField::Prompt => &mut self.prompt_edit,
            TagField::Avoid => &mut self.negative_edit,
        };
        edit.replace_text(&next_text);
        edit.focus = next_caret;
        edit.anchor = next_caret;
        if let TagField::Field(i) = field {
            self.edit_field(i);
            return true;
        }
        self.tag_index = 0;
        self.sync_prompt_edits_to_workflow();
        true
    }

    pub fn update_control_value(&mut self, node_id: &str, key: &str, value: Value) {
        if key == "unet_name" && self.workspace_mode == WorkspaceMode::App
            && let Some(file) = value.as_str()
            && self.route_qwen_model(file)
        {
            return;
        }
        // The prompt fields hold a token-free draft: typed text lives only in
        // the edits until a submit, save, graph open or switch syncs it. A
        // control change therefore must not copy the graph's older prompt
        // text back over the fields, or a blurred draft (even a cleared one)
        // would resurrect after any size, model or LoRA change. Only a write
        // to the prompt target itself may follow the graph, and never over
        // the field being typed in.
        let (pos_target, neg_target) = self
            .active_workflow()
            .map(|w| {
                (
                    primary_prompt_target(&w.prompt).map(|(n, k, _)| (n, k)),
                    negative_prompt_text(&w.prompt).map(|(n, k, _)| (n, k)),
                )
            })
            .unwrap_or((None, None));
        if let Some(n) = self
            .active_workflow_mut()
            .and_then(|w| w.prompt.get_mut(node_id))
        {
            n.inputs.insert(key.into(), value);
        }
        self.draft_revision = self.draft_revision.wrapping_add(1);
        let (graph_pos, graph_neg) = self
            .active_workflow()
            .map(|wf| {
                (
                    prompt_text(&wf.prompt),
                    negative_prompt_text(&wf.prompt)
                        .map(|(_, _, t)| t)
                        .unwrap_or_default(),
                )
            })
            .unwrap_or_default();
        if pos_target.is_some_and(|(n, k)| n == node_id && k == key)
            && !self.prompt_edit.focused
            && graph_pos != self.prompt_edit.text
        {
            self.prompt_edit.replace_text(&graph_pos);
        }
        if neg_target.is_some_and(|(n, k)| n == node_id && k == key)
            && !self.negative_edit.focused
            && graph_neg != self.negative_edit.text
        {
            self.negative_edit.replace_text(&graph_neg);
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
                    // The run-row diff memoises on the draft revision, so a
                    // LoRA add must move it or the badges keep the old answer.
                    self.draft_revision = self.draft_revision.wrapping_add(1);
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
                    self.draft_revision = self.draft_revision.wrapping_add(1);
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
        self.roll_fields();
        self.sync_prompt_edits_to_workflow();
        self.record_prompt_history(&self.prompt_edit.text.clone());
        let Some(wf) = self.active_workflow().cloned() else {
            return;
        };
        let Some(wf) = self.build_run(wf) else { return };
        // An unsupported bypass stops the run here with its reason, instead of
        // queueing part of a batch and failing inside submission.
        if !wf.bypassed.is_empty()
            && let Err(err) = bypass_nodes(&wf.prompt, &wf.bypassed, &self.definitions)
        {
            self.status_banner = Some(err);
            return;
        }
        let count = self.batch_runs.max(1);
        self.submit_run(
            wf,
            self.action,
            self.source.clone(),
            self.seed_mode,
            count,
            now,
        );
        // Increment means the next press continues where this one stopped, so the
        // same seeds (and the same images) never come back by accident. Generate forever
        // starts from a locked seed and counts up, so each picture is new.
        if (self.seed_mode == SeedMode::Increment
            || (self.auto_queue && self.seed_mode == SeedMode::Fixed))
            && let Some(wf) = self.active_workflow_mut()
        {
            wf.prompt = run_prompt(&wf.prompt, SeedMode::Increment, count as u64);
        }
    }

    /// Generate forever: while it is on, a new picture starts as each one finishes, from
    /// the prompt and settings as they are then. Turning it on starts the first one when
    /// nothing of ours is running; turning it off lets the current picture finish.
    pub fn set_generate_forever(&mut self, on: bool, now: f64) {
        if on && self.run_disabled().is_some() {
            return;
        }
        if on != self.auto_queue {
            // A finish from a previous on-period must not cap the typing pause
            // of the next one.
            self.auto_finished_at = -1.0;
        }
        self.auto_queue = on;
        if on && self.queue.is_empty() {
            self.generate(now);
            if self.queue.is_empty() {
                // Nothing could start (a source still uploading, say), so nothing repeats.
                self.auto_queue = false;
            }
        }
    }

    /// When the next Auto run may start (brief 4.3): 1.0 s after the last Prompt or
    /// Avoid edit, at most 4.0 s after the finish. `None` while Auto is off or a job
    /// of ours is still queued or running.
    pub fn auto_due(&self) -> Option<f64> {
        if !self.auto_queue || !self.queue.is_empty() {
            return None;
        }
        if self.auto_finished_at < 0.0 {
            return Some(self.clock);
        }
        let typing_due = if self.last_draft_edit_at >= 0.0 {
            self.last_draft_edit_at + 1.0
        } else {
            self.auto_finished_at
        };
        Some(
            self.auto_finished_at
                .max(typing_due)
                .min(self.auto_finished_at + 4.0),
        )
    }

    /// Generate forever ends when a run fails or the server goes away, with a word on why.
    fn end_generate_forever(&mut self, why: &str) {
        if self.auto_queue {
            self.auto_queue = false;
            self.auto_finished_at = -1.0;
            self.push_toast(NoticeTone::Info, format!("Generate forever stopped: {why}"), None);
        }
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
            self.capture_baseline(&copy);
            self.workflows.push(copy);
            self.sync_prompt_edits_to_workflow();
            self.select_workflow(&id);
        }
        self.open_chip = None;
        self.enter_graph_mode();
    }

    /// Make the take again: the same workflow, model and settings it was made with, and a
    /// new seed. The run lands in the take's own project and keeps the take's quality, so a
    /// Final never comes back as a Draft because the chip changed since.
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
        let project = Some(r.project.clone().unwrap_or_else(|| "default".into()));
        self.submit_job(
            wf,
            r.action,
            r.parent.clone(),
            SeedMode::Random,
            1,
            self.clock,
            comfy_core::models::Quality::Final,
            comfy_core::finish::Finish::Off,
            project,
        );
    }

    /// How a workflow's Create runs can end: empty when it saves no picture or the server
    /// has no upscale model.
    pub fn finish_options(&self, wf: &Workflow) -> Vec<comfy_core::finish::Finish> {
        if self.action != ActionKind::Create {
            return Vec::new();
        }
        let has = !comfy_core::finish::upscaler_files(&self.definitions).is_empty();
        comfy_core::finish::finishes_for(&wf.prompt, has)
    }

    /// The finish this draft chose on purpose for a workflow, when it can
    /// still take it. A finish merely restored from settings never counts, so
    /// the result is Off until the draft chooses one.
    pub fn finish_for(&self, wf: &Workflow) -> comfy_core::finish::Finish {
        if !self.finish_explicit.contains(&wf.id) {
            return comfy_core::finish::Finish::Off;
        }
        let chosen = self.finishes.get(&wf.id).copied().unwrap_or_default();
        if self.finish_options(wf).contains(&chosen) { chosen } else { Default::default() }
    }

    /// The next finish for the active workflow: off, 4×, then 2× refined where it fits.
    /// Cycling starts from the finish the next run would actually use, and is
    /// itself a deliberate choice for this draft.
    pub fn cycle_finish(&mut self) {
        let Some(wf) = self.active_workflow() else { return };
        let options = self.finish_options(wf);
        let now = self.next_run_finish(wf);
        let id = wf.id.clone();
        let next = options
            .iter()
            .position(|f| *f == now)
            .map(|i| options[(i + 1) % options.len()])
            .unwrap_or_default();
        if next == comfy_core::finish::Finish::Off {
            self.finishes.remove(&id);
        } else {
            self.finishes.insert(id.clone(), next);
        }
        self.finish_explicit.insert(id);
        self.draft_revision = self.draft_revision.wrapping_add(1);
        self.preferences_dirty = true;
    }

    /// The upscale model a finish would use for a workflow's pictures.
    pub fn finish_upscaler(&self, wf: &Workflow) -> Option<String> {
        let anime = comfy_core::workflows::looks_anime(&wf.prompt).unwrap_or(false);
        comfy_core::finish::pick_upscaler(&comfy_core::finish::upscaler_files(&self.definitions), anime)
    }

    fn submit_run(
        &mut self,
        mut wf: Workflow,
        action: ActionKind,
        parent: Option<String>,
        seed_mode: SeedMode,
        count: u32,
        now: f64,
    ) {
        // A Create run with an upscale chosen ends with it, so one job makes the finished
        // picture. Only the run changes; the workflow stays as it is.
        let finish = self.next_run_finish(&wf);
        if action == ActionKind::Create
            && finish != comfy_core::finish::Finish::Off
            && let Some(model) = self.finish_upscaler(&wf)
            && let Some(prompt) = comfy_core::finish::with_finish(&wf.prompt, finish, &model)
        {
            wf.prompt = prompt;
        }
        let quality = self.next_run_quality(&wf);
        self.submit_job(wf, action, parent, seed_mode, count, now, quality, finish, None)
    }

    #[allow(clippy::too_many_arguments)]
    fn submit_job(
        &mut self,
        mut wf: Workflow,
        action: ActionKind,
        parent: Option<String>,
        seed_mode: SeedMode,
        count: u32,
        now: f64,
        quality: comfy_core::models::Quality,
        finish: comfy_core::finish::Finish,
        project: Option<String>,
    ) {
        let family = self.capabilities(&wf).family;
        let project = project.unwrap_or_else(|| self.active_project.clone());
        if self.viewer_fullscreen && project == self.active_project {
            crate::viewer::show_latest(self);
        }
        // Generating from the viewer keeps the panel as it is when it closes.
        if let Some(vp) = self.viewer_panel.as_mut() {
            vp.before = None;
        }
        if self.demo_mode || self.connection == ConnectionState::Connected {
            self.status_banner = None;
        }
        // A locked seed with a batch of four would make four copies of one picture, so
        // the batch counts up from the locked seed instead.
        let seed_mode = if seed_mode == SeedMode::Fixed && count > 1 {
            SeedMode::Increment
        } else {
            seed_mode
        };
        // Generate rolls the first draft before computing quality and finish.
        // Only ordinary Generate submits multiple jobs. Replays use one exact snapshot.
        for i in 0..count {
            if i > 0 && self.roll_fields() {
                self.sync_prompt_edits_to_workflow();
                self.record_prompt_history(&self.prompt_edit.text.clone());
                if let Some((id, key, _)) = primary_prompt_target(&wf.prompt)
                    && let Some(node) = wf.prompt.get_mut(&id)
                {
                    node.inputs.insert(key, self.prompt_edit.text.clone().into());
                }
            }
            let seeded = comfy_core::models::apply_quality(
                &run_prompt(&wf.prompt, seed_mode, i as u64),
                family,
                quality,
            );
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
            // Demo animation simulates a clip in memory and never submits a graph.
            let final_prompt = if self.demo_mode && action == ActionKind::Animate {
                unbypassed
            } else {
                match temporary_prompt(unbypassed, &self.definitions) {
                    Ok(prompt) => prompt,
                    Err(reason) => {
                        self.auto_queue = false;
                        self.status_banner = Some(reason);
                        return;
                    }
                }
            };
            let prompt_id = Uuid::new_v4().to_string();
            let summary = prompt_text(&final_prompt);

            if self.demo_mode {
                let start_now = self.queue.is_empty()
                    && !matches!(self.run_phase, ActiveRunPhase::Running { .. });
                self.queue.push(QueuedJob {
                    prompt_id: prompt_id.clone(),
                    workflow_name: wf.name.clone(),
                    summary,
                    state: if start_now {
                        JobState::Running {
                            step: 1,
                            max: demo_steps(action),
                            node: Some("5".into()),
                        }
                    } else {
                        JobState::Queued
                    },
                    action,
                    parent: parent.clone(),
                    project: project.clone(),
                    prompt: final_prompt,
                    quality,
                    batch_runs: count,
                    finish,
                    source: parent.clone(),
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
                        "studio_action": action, "studio_parent":parent, "studio_project":project,
                        "create_time": SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
                        "preview_method": preview,
                    }
                });
                // Queued until the server says it started. Nothing is "running"
                // on our word alone.
                self.queue.push(QueuedJob {
                    prompt_id: prompt_id.clone(),
                    workflow_name: wf.name.clone(),
                    summary,
                    state: JobState::Queued,
                    action,
                    parent: parent.clone(),
                    project: project.clone(),
                    prompt: final_prompt,
                    quality,
                    batch_runs: count,
                    finish,
                    source: parent.clone(),
                });
                let epoch = self.connection_gen;
                let retry = self.retry_context(parent.as_deref(), &payload);
                rt.spawn(async move {
                    let message = match client
                        .request_json(&server, "/prompt", "POST", Some(&payload))
                        .await
                    {
                        Ok(reply) => {
                            let assigned = reply["prompt_id"]
                                .as_str()
                                .filter(|id| {
                                    !id.is_empty()
                                        && id
                                            .bytes()
                                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                                })
                                .unwrap_or(&prompt_id)
                                .to_owned();
                            WorkerMessage::PromptAccepted {
                                requested: prompt_id,
                                assigned,
                            }
                        }
                        Err(err) => {
                            crate::source::submission_failure(err, prompt_id, retry, payload)
                        }
                    };
                    let _ = tx.send(WorkerMessage::Scoped(epoch, Box::new(message)));
                    waker();
                });
            }
        }
    }

    /// Stop our own running and queued jobs, then submit the current prompt. The stop
    /// is scoped to our prompt ids, so another client's work on the server carries on.
    pub fn interrupt_and_generate(&mut self, now: f64) {
        if self.demo_mode {
            self.stop_runs();
            self.generate(now);
            return;
        }
        self.auto_queue = false;
        if self.run_disabled().is_some() {
            return;
        }
        let (running, pending) = self.take_active_jobs(true);
        self.request_stop(running, pending, None);
        self.generate(now);
    }

    /// Stop everything of ours: the running job and every queued one.
    pub fn stop_runs(&mut self) {
        self.change_source_intent();
        self.auto_queue = false;
        if self.demo_mode {
            let (running, _) = self.take_active_jobs(true);
            let _ = running;
            self.run_phase = ActiveRunPhase::Stopped;
            self.demo_next_tick = None;
            self.live_preview_image = None;
            return;
        }
        let (running, pending) = self.take_active_jobs(true);
        self.run_phase = ActiveRunPhase::Stopped;
        self.live_preview_image = None;
        self.request_stop(running, pending, Some("Stopped your runs."));
    }

    /// Remove our active jobs from the queue. The running one is kept on the feed as a
    /// Stopped tile when `keep_running` is set; queued ones simply go away.
    fn take_active_jobs(&mut self, keep_running: bool) -> (Option<String>, Vec<String>) {
        let mut running = None;
        let mut pending = Vec::new();
        for mut job in std::mem::take(&mut self.queue) {
            if job.running() {
                running = Some(job.prompt_id.clone());
                if keep_running {
                    job.state = JobState::Cancelled;
                    self.settle(job);
                }
            } else {
                pending.push(job.prompt_id);
            }
        }
        (running, pending)
    }

    /// Keep a failed or stopped job on the feed, newest first, at most 24 of them.
    pub(crate) fn settle(&mut self, job: QueuedJob) {
        self.settled.retain(|j| j.prompt_id != job.prompt_id);
        self.settled.insert(0, job);
        self.settled.truncate(24);
    }

    /// Ask the server to drop `pending` from its queue and to interrupt `running`
    /// only while that prompt is the one executing (`/interrupt` with a prompt id).
    fn request_stop(&self, running: Option<String>, pending: Vec<String>, note: Option<&str>) {
        if running.is_none() && pending.is_empty() {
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
        let epoch = self.connection_gen;
        let note = note.map(str::to_string);
        rt.spawn(async move {
            if !pending.is_empty() {
                let _ = client.delete_queue_items(&server, &pending).await;
            }
            if let Some(pid) = running {
                let _ = client
                    .request_json(
                        &server,
                        "/interrupt",
                        "POST",
                        Some(&json!({ "prompt_id": pid })),
                    )
                    .await;
            }
            if let Some(note) = note {
                let _ = tx.send(WorkerMessage::Scoped(
                    epoch,
                    Box::new(WorkerMessage::SavedMessage(note)),
                ));
                waker();
            }
        });
    }

    fn update_demo_preview(&mut self, step: u32, max_steps: u32) {
        if !self.live_preview || !self.window_visible {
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
        if self.profile.ssh != raw_ssh || self.profile.service != raw_service {
            self.reset_service_control();
        }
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
        // Reconnecting to the same server keeps the queue but invalidates its requests.
        self.queue_watch = QueueWatch {
            confirmed: self.queue.iter().map(|job| job.prompt_id.clone()).collect(),
            ..Default::default()
        };
        self.sources = Default::default();
        let epoch = self.connection_gen;
        self.demo_mode = false;
        self.last_demo_mode = false;
        self.connection = ConnectionState::Connecting;
        self.reconnect_at = None;
        self.workflow_sync_active = false;
        self.workflow_sync_baseline = None;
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

        self.workflow_sync_active = true;
        let server = self.profile.url.clone();
        let covers = self.comparison_covers.clone();
        let filter = self.workflow_filter();
        let client_id = self.client_id.clone();

        // Spawn WebSocket listener
        let tx_ws = tx.clone();
        let waker_ws = waker.clone();
        if let Ok(handle) = spawn_socket_listener(rt.handle(), &server, &client_id, move |ev| {
            if matches!(ev, SocketEvent::StatusChanged) {
                return;
            }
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
            let (object_info_res, history_res, helper_res) = tokio::join!(
                client.request_json(&server, "/object_info", "GET", None),
                client.request_json(&server, "/history?max_items=200", "GET", None),
                client.request_json(&server, "/comfy-studio/status", "GET", None),
            );
            let (defs, node_list_problem) = match object_info_res {
                Ok(v) => {
                    let (defs, skipped) = tokio::task::spawn_blocking(move || {
                        comfy_core::types::parse_node_definitions(v)
                    })
                    .await
                    .unwrap_or_default();
                    let problem = if defs.is_empty() {
                        Some("ComfyUI sent an empty node list".to_string())
                    } else {
                        (skipped > 0).then(|| {
                            format!("{skipped} custom nodes couldn't be read and are left out")
                        })
                    };
                    (defs, problem)
                }
                Err(e) => (
                    NodeDefinitions::new(),
                    Some(format!("Couldn't read the node list: {e}")),
                ),
            };
            let history = history_res.unwrap_or_else(|_| json!({}));
            let history_server = server.clone();
            let results = tokio::task::spawn_blocking(move || {
                results_from_history(&history, &history_server)
                    .into_iter()
                    .filter(|r| r.by_studio)
                    .collect::<Vec<_>>()
            })
            .await
            .unwrap_or_default();
            let helper_installed = helper_res
                .ok()
                .and_then(|v| v.get("delete").and_then(Value::as_bool))
                .unwrap_or(false);

            let defs = Arc::new(defs);
            let _ = tx.send(WorkerMessage::Scoped(
                epoch,
                Box::new(WorkerMessage::Connected {
                    stats,
                    definitions: (*defs).clone(),
                    node_list_problem,
                    results,
                    helper_installed,
                }),
            ));
            waker();

            // Hydrate tags, server workflows, and model folders concurrently so
            // slow endpoints do not stall the others.
            let tags_fut = async {
                if let Ok(Some(csv)) = client.fetch_text(&server, TAG_CSV_ROUTE).await {
                    let parsed = tokio::task::spawn_blocking(move || parse_tag_csv(&csv))
                        .await
                        .unwrap_or_default();
                    if !parsed.is_empty() {
                        let _ = tx.send(WorkerMessage::Scoped(
                            epoch,
                            Box::new(WorkerMessage::TagsLoaded(parsed)),
                        ));
                        waker();
                    }
                }
            };

            let workflows_fut = async {
                // Load server workflows & recipes using the live node definitions so editor
                // graphs map their widget values instead of landing with empty inputs.
                let sync = fetch_server_workflows(&client, &server, &defs, covers, filter).await;
                let _ = tx.send(WorkerMessage::Scoped(
                    epoch,
                    Box::new(WorkerMessage::WorkflowsLoaded {
                        sync,
                        announce: false,
                    }),
                ));
                waker();
            };

            let models_fut = async {
                if let Ok(Value::Array(folders_val)) =
                    client.request_json(&server, "/models", "GET", None).await
                {
                    let folders: Vec<String> = folders_val
                        .iter()
                        .filter_map(Value::as_str)
                        .map(ToOwned::to_owned)
                        .collect();
                    // Read every folder with bounded concurrency, then open the first
                    // non-empty folder so the page never opens empty when models exist.
                    let sem = Arc::new(tokio::sync::Semaphore::new(6));
                    let mut set = tokio::task::JoinSet::new();
                    for folder in &folders {
                        let sem = Arc::clone(&sem);
                        let client = Arc::clone(&client);
                        let server = server.clone();
                        let folder = folder.clone();
                        set.spawn(async move {
                            let _permit = sem.acquire_owned().await;
                            let files: Vec<String> = client
                                .request_json(&server, &format!("/models/{folder}"), "GET", None)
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
                            (folder, files)
                        });
                    }
                    let mut library = BTreeMap::new();
                    while let Some(res) = set.join_next().await {
                        if let Ok((folder, files)) = res {
                            library.insert(folder, files);
                        }
                    }
                    let first = crate::manager_views::first_model_folder(&folders, &library)
                        .unwrap_or_else(|| "checkpoints".into());
                    let files = library.get(&first).cloned().unwrap_or_default();
                    let _ = tx.send(WorkerMessage::Scoped(
                        epoch,
                        Box::new(WorkerMessage::ModelLibraryLoaded(library)),
                    ));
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
            };

            tokio::join!(tags_fut, workflows_fut, models_fut);
        });
    }

    /// Returns a bundled preset cover image, decoding it on first use so app
    /// startup skips 12 eager JPEG decodes when Workflows is not open.
    pub fn preset_art_image(&self, name: &'static str) -> Option<Image> {
        if let Some(img) = self.preset_art.borrow().get(name) {
            return Some(img.clone());
        }
        let cache = self.image_cache.as_ref()?;
        let (_, bytes) = crate::preset_art::ART.iter().find(|(n, _)| *n == name)?;
        let img = cache.load(*bytes);
        self.preset_art.borrow_mut().insert(name, img.clone());
        Some(img)
    }

    /// Preloads and waits for all bundled preset cover art (used by headless
    /// `--scene` captures that render the Workflows page on their only frame).
    pub fn preload_preset_art(&self) {
        for (name, _) in crate::preset_art::ART {
            if let Some(img) = self.preset_art_image(name) {
                let _ = img.wait();
            }
        }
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
        (self.retry_until.is_some()
            || matches!(self.windows_service_action, Some("start" | "restart")))
            && self.connection != ConnectionState::Connected
    }

    /// Whether a service control is set up, so the one offline verb can be Start.
    pub fn can_start_service(&self) -> bool {
        !self.demo_mode
            && !self.is_starting()
            && !self.windows_service_busy()
            && self.connection == ConnectionState::Disconnected
            && !self.profile_ssh_edit.text.trim().is_empty()
            && !self.profile_service_edit.text.trim().is_empty()
    }

    /// The one verb for the current connection situation (brief 6.3), shared by the
    /// title strip, the banner and the stage and footer actions.
    pub fn connect_verb(&self) -> &'static str {
        if self.can_start_service() {
            "Start ComfyUI"
        } else {
            "Connect"
        }
    }

    /// Do the thing `connect_verb` names.
    pub fn connect_action(&mut self) {
        if self.can_start_service() {
            self.trigger_service_action("start");
        } else if !self.demo_mode {
            self.connect_live_server();
        }
    }

    /// The banner sentence for the offline situations in brief 6.3.
    pub fn offline_banner_text(&self) -> String {
        let host = self.profile.url.clone();
        let host = host
            .strip_prefix("http://")
            .or_else(|| host.strip_prefix("https://"))
            .unwrap_or(&host);
        let host = host.split('/').next().unwrap_or(host);
        let host = host.rsplit('@').next().unwrap_or(host);
        let host = host.split(':').next().unwrap_or(host);
        if self.connect_verb() == "Start ComfyUI" {
            format!("ComfyUI isn't running on {host}.")
        } else {
            format!("Can't reach ComfyUI at {host}.")
        }
    }

    pub fn trigger_service_action(&mut self, action: &'static str) {
        if self.windows_service_busy() {
            return;
        }
        if matches!(action, "stop" | "restart")
            && !self.queue.is_empty()
            && (self.demo_mode || !is_managed_windows_service(&self.profile_service_edit.text))
        {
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
        let server = self.profile_url_edit.text.trim().to_string();
        let windows = is_managed_windows_service(&unit);
        if windows {
            if !self.service_profile_edits_match() {
                self.service_failed(
                    "Select Connect to save this Windows ComfyUI profile first.".into(),
                );
                return;
            }
            self.windows_service_action = Some(action);
        }
        self.service_request += 1;
        let request = self.service_request;
        self.service_message = None;
        self.service_state = match action {
            "start" | "restart" => ServiceState::Activating,
            "stop" => ServiceState::Deactivating,
            _ => ServiceState::Unknown,
        };
        // Windows checks readiness on the host. Legacy launchers still rely on HTTP
        // retries while ComfyUI loads its nodes and models.
        match (action, windows) {
            ("start" | "restart", false) => {
                let now = self.clock;
                self.retry_until = Some(now + STARTUP_WINDOW.as_secs_f64());
                self.reconnect_at = Some(now + 3.0);
                if self.connection != ConnectionState::Connected {
                    self.connection = ConnectionState::Disconnected;
                    self.status_banner = Some("Waiting for ComfyUI to start...".into());
                }
            }
            ("start" | "restart", true) if self.connection != ConnectionState::Connected => {
                self.status_banner = Some("Waiting for ComfyUI to start...".into());
            }
            ("stop", _) => {
                self.retry_until = None;
                self.reconnect_at = None;
            }
            _ => {}
        }
        rt.spawn(async move {
            let message = match server_service(&server, &ssh, &unit, action).await {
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

    pub fn windows_service_busy(&self) -> bool {
        self.windows_service_action.is_some()
    }

    fn service_profile_edits_match(&self) -> bool {
        self.profile_ssh_edit.text.trim() == self.profile.ssh
            && self.profile_service_edit.text.trim() == self.profile.service
            && server_url(&self.profile_url_edit.text)
                .is_ok_and(|url| url.as_str().trim_end_matches('/') == self.profile.url)
    }

    fn reset_service_control(&mut self) {
        self.service_request += 1;
        self.windows_service_action = None;
        self.retry_until = None;
        self.service_state = ServiceState::Unset;
        self.service_message = None;
        self.service_confirm_action = None;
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
        if let Some(index) = self
            .toasts
            .iter()
            .position(|t| t.tone == tone && t.message == message)
        {
            let mut existing = self.toasts.remove(index);
            existing.action = action;
            existing.expires_at = expires_at;
            self.toasts.push(existing);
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
            NoticeAction::UseWorkflowPrompt => {
                if let Some((id, _, _)) = self.workflow_prompt_restore.take()
                    && self.active_workflow_id == id
                {
                    self.use_workflow_prompt();
                }
            }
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
        if self.sheet_active() && self.sheet.picker.take().is_some() {
            return true;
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
        if self.open_select.take().is_some()
            || std::mem::take(&mut self.generate_menu_open)
            || self.open_chip.take().is_some()
        {
            return true;
        }
        if std::mem::take(&mut self.queue_popover_open) {
            return true;
        }
        if self.sidebar.is_open() {
            self.sidebar.set_open(false);
            return true;
        }
        if self.tune_drawer_is_visible() {
            self.tune_drawer_open = false;
            return true;
        }
        if self.inspect {
            if std::mem::take(&mut self.inspect_panel) {
                return true;
            }
            self.inspect = false;
            return true;
        }
        if self.viewer_fullscreen {
            // Esc order (brief 3.3): popovers, pickers, inspection, then the viewer.
            // The docked panel is not dismissed by Esc; a focused prompt field
            // blurs first through its own key handler.
            self.close_viewer();
            return true;
        }
        self.gallery_detail_id.take().is_some()
    }

    /// Both Create layouts temporarily show a single picture without changing the layout switch.
    pub fn inspecting_create(&self) -> bool {
        self.inspect
            && self.page == Page::Studio
            && self.workspace_mode == WorkspaceMode::App
            && !self.viewer_fullscreen
    }

    /// Whether the Tune drawer is mounted on the current page.
    pub fn can_open_tune_drawer(&self) -> bool {
        self.page == Page::Studio && self.workspace_mode == WorkspaceMode::App
    }

    pub fn tune_drawer_is_visible(&self) -> bool {
        self.tune_drawer_open
            && self.can_open_tune_drawer()
            && (!self.viewer_fullscreen
                || !crate::panel::panel_open(self, crate::viewer::Host::Viewer))
    }

    /// Close the detail view and stop any clip it was playing.
    pub fn close_viewer(&mut self) {
        if crate::viewer::prompt_in_viewer(self) {
            self.tune_drawer_open = false;
            self.open_chip = None;
            self.open_select = None;
            self.generate_menu_open = false;
        }
        self.viewer_fullscreen = false;
        self.inspect = false;
        self.inspect_panel = false;
        self.restore_viewer_draft();
        self.stop_playback();
    }

    /// A text field has focus, so single-letter shortcuts and arrows belong to it.
    pub fn typing(&self) -> bool {
        if self.sheet_active() && !self.sheet.full && !self.panel_details {
            let typing = match self.sheet.picker {
                Some(_) => self.sheet.search.focused,
                None => self.sheet.edits.iter().any(|edit| edit.focused),
            };
            if typing {
                return true;
            }
        }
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
            || self.open_select.is_some()
            || self.tune_drawer_is_visible()
            || self.compare_view.is_some()
    }

    pub fn arm_action_in_viewer(&mut self, action: ActionKind, id: &str, allow_run: bool) {
        let Some(take) = self.take(id) else { return };
        if let Some(reason) = self.action_blocker(action, take) {
            self.push_toast(NoticeTone::Info, reason, None);
            return;
        }
        self.arm_action(action, id, allow_run);
        if self.source.as_deref() == Some(id) && self.action == action {
            self.panel_viewer = true;
            self.panel_details = false;
            self.save_settings();
        }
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

    /// Lock the seed a take was made with. The seed chip in the prompt bar shows it is
    /// locked, so the same picture coming back is never a mystery.
    pub fn reuse_result_seed(&mut self, result_id: &str) {
        let Some(res) = self.results.iter().find(|r| r.id == result_id) else {
            return;
        };
        let seed = take_seed(&res.prompt);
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
                self.push_toast(NoticeTone::Success, "Seed locked", None);
            }
        }
    }

    /// Put `text` on the system clipboard at the next poll.
    pub fn copy_to_clipboard(&mut self, text: String) {
        self.pending_copy = Some(text);
    }

    /// Copy a take's prompt, so it can be pasted into the panel while another take is open.
    pub fn copy_result_prompt(&mut self, result_id: &str) {
        let Some(res) = self.take(result_id) else {
            return;
        };
        let pos = prompt_text(&res.prompt);
        if pos.is_empty() {
            self.push_toast(NoticeTone::Info, "This take has no prompt to copy.", None);
            return;
        }
        self.copy_to_clipboard(pos);
        self.push_toast(NoticeTone::Success, "Prompt copied", None);
    }

    pub fn reuse_result_prompt(&mut self, result_id: &str) {
        let Some(res) = self.take(result_id) else {
            return;
        };
        let pos = prompt_text(&res.prompt);
        let neg = negative_prompt_text(&res.prompt).map(|(_, _, text)| text);
        if pos.is_empty() && neg.as_deref().is_none_or(str::is_empty) {
            self.push_toast(NoticeTone::Info, "This take has no prompt to reuse.", None);
            return;
        }
        let copied = !pos.is_empty();
        if copied {
            self.prompt_edit.replace_text(&pos);
            self.copy_to_clipboard(pos);
        }
        self.negative_edit
            .replace_text(neg.as_deref().unwrap_or(""));
        self.sync_prompt_edits_to_workflow();
        if self.compare_view.is_some() {
            crate::compare::close(self);
        }
        self.page = Page::Studio;
        self.workspace_mode = WorkspaceMode::App;
        if self.viewer_fullscreen {
            self.panel_viewer = true;
            self.panel_details = false;
            self.save_settings();
        }
        self.focus_composer = true;
        let done = if copied {
            "Reused and copied the prompt."
        } else {
            "Reused the prompt."
        };
        self.push_toast(NoticeTone::Success, done, None);
    }

    fn workflow_filter(&self) -> WorkflowFilter {
        WorkflowFilter {
            show_all: self.show_all_workflows,
            keep: self.quick_pins.iter().chain([&self.active_workflow_id]).cloned().collect(),
        }
    }

    pub fn refresh_server_workflows(&mut self) {
        if self.demo_mode
            || self.connection != ConnectionState::Connected
            || self.workflow_sync_active
        {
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
        self.workflow_sync_active = true;
        let server = self.profile.url.clone();
        let filter = self.workflow_filter();
        let covers = self.comparison_covers.clone();
        let defs = self.definitions.clone();
        let epoch = self.connection_gen;
        rt.spawn(async move {
            let sync = fetch_server_workflows(&client, &server, &defs, covers, filter).await;
            let _ = tx.send(WorkerMessage::Scoped(
                epoch,
                Box::new(WorkerMessage::WorkflowsLoaded {
                    sync,
                    announce: true,
                }),
            ));
            waker();
        });
    }

    pub(crate) fn reconcile_server_workflows(
        &mut self,
        sync: ServerWorkflowSync,
        can_choose_initial_workflow: bool,
    ) {
        self.comparison_covers = sync.covers;
        // Token-free typing keeps the draft only in the text fields. Commit it to
        // the active workflow's graph first, so the unsaved-edits check below sees
        // it and a newer server revision cannot replace the workflow under the
        // draft. This writes no graph revision, so typing stays cheap.
        self.sync_prompt_edits_to_workflow();
        let server = &self.profile.url;
        let mut existing = HashMap::new();
        let mut local = Vec::new();
        for wf in self.workflows.drain(..) {
            if wf.server.as_ref() == Some(server)
                && let Some(path) = wf.server_file.clone()
            {
                existing.insert(path, wf);
            } else {
                local.push(wf);
            }
        }

        let has_local_edits = |wf: &Workflow| {
            has_unsaved_edits(wf)
                || (wf.source == WorkflowSource::Server
                    && (!wf.pinned.is_empty() || !wf.bypassed.is_empty()))
        };
        let mut active_updated = false;
        let mut synced = Vec::new();
        for mut fresh in sync.workflows {
            let path = fresh
                .server_file
                .as_ref()
                .expect("fetched workflow has a path");
            // The server copy is the workflow's template, even when local edits stay.
            let id = existing.get(path).map_or(fresh.id.clone(), |old| old.id.clone());
            self.prompt_templates.insert(id, PromptTemplate::of(&fresh.prompt));
            // And it is the latest saved copy Reset and Run as saved use, even
            // when the draft on top of it is preserved below.
            self.capture_baseline(&fresh);
            if let Some(old) = existing.remove(path) {
                if has_local_edits(&old)
                    || (old.server_revision == fresh.server_revision
                        && old.synced_hash == fresh.synced_hash)
                {
                    synced.push(old);
                    continue;
                }
                fresh.id = old.id;
                self.negative_baselines.remove(&fresh.id);
                active_updated |= fresh.id == self.active_workflow_id;
            }
            synced.push(fresh);
        }
        for (path, old) in existing {
            let listed_directory = sync.complete_dirs.iter().any(|dir| {
                path.strip_prefix(dir)
                    .is_some_and(|tail| tail.starts_with('/'))
            });
            if !listed_directory || sync.listed.contains(&path) || has_local_edits(&old) {
                synced.push(old);
            } else {
                self.negative_baselines.remove(&old.id);
            }
        }

        synced.sort_by_cached_key(|wf| (wf.name.to_ascii_lowercase(), wf.id.clone()));
        self.workflows = synced;
        self.workflows.extend(local);
        self.open_tabs
            .retain(|id| self.workflows.iter().any(|w| &w.id == id));
        self.route_cache.get_mut().clear();
        self.graph_revision += 1;

        if active_updated {
            // The workflow object was replaced under the same id: reload its
            // fields from the fresh graph instead of selecting it again.
            self.reload_active_workflow_fields();
        } else if self.active_workflow().is_none() {
            let id = self
                .choices(self.action, self.source.as_deref())
                .into_iter()
                .next()
                .or_else(|| self.workflows.first())
                .map(|wf| wf.id.clone());
            if let Some(id) = id {
                self.select_workflow(&id);
            }
        } else if can_choose_initial_workflow
            && self.action == ActionKind::Create
            && !self.auto_queue
            && self.queue.is_empty()
            && !self.prompt_edit.focused
            && self
                .active_workflow()
                .is_some_and(|w| w.source == WorkflowSource::Starter)
            && comfy_core::workflows::starter_workflows()
                .into_iter()
                .find(|w| w.id == self.active_workflow_id)
                .is_some_and(|w| {
                    prompt_text(&w.prompt) == self.prompt_edit.text
                        && negative_prompt_text(&w.prompt)
                            .map_or(String::new(), |(_, _, text)| text)
                            == self.negative_edit.text
                })
        {
            let preferred = self.action_workflows.get(&ActionKind::Create);
            let choice = self
                .choices(ActionKind::Create, None)
                .into_iter()
                .find(|w| preferred.map_or(w.source == WorkflowSource::Server, |id| id == &w.id));
            if let Some(id) = choice
                .map(|w| w.id.clone())
                .filter(|id| id != &self.active_workflow_id)
            {
                self.select_workflow(&id);
            }
        }
    }

    /// Put everything a take was made with back in the prompt bar: its workflow, model,
    /// size, steps, LoRAs, prompt and seed. When the workflow it came from is still here
    /// and has the same nodes, the take's values go into it; otherwise the take's own
    /// recipe opens as a new workflow, so nothing the take used is lost or guessed.
    pub fn reuse_result_all(&mut self, result_id: &str) {
        let Some(res) = self.results.iter().find(|r| r.id == result_id).cloned() else {
            return;
        };
        if res.prompt.is_empty() {
            self.reuse_result_prompt(result_id);
            return;
        }
        // Chosen on purpose, so closing the viewer keeps it.
        if let Some(vp) = self.viewer_panel.as_mut() {
            vp.before = None;
        }
        self.restore_take_settings(&res, false);
        self.push_toast(NoticeTone::Success, "Settings restored", None);
    }

    /// The viewer's quiet Reuse: the panel takes on the shown take's settings with no
    /// toast, no page change and no source upload, and keeps the seed mode. Takes with
    /// no recorded prompt leave the panel as it is.
    pub fn load_take_into_panel(&mut self, result_id: &str) {
        let Some(res) = self.results.iter().find(|r| r.id == result_id).cloned() else {
            return;
        };
        if res.prompt.is_empty() {
            return;
        }
        self.restore_take_settings(&res, true);
    }

    /// The viewer moved to a take, by opening or by navigation. The panel follows it;
    /// the first load remembers the draft it replaces so closing can bring it back.
    pub fn viewer_shows_take(&mut self, result_id: &str) {
        if self
            .viewer_panel
            .as_ref()
            .is_some_and(|vp| vp.take == result_id)
        {
            return;
        }
        let current = self.panel_draft();
        let before = match self.viewer_panel.take() {
            // Edited since the last load: that edit is the draft now, so keep it on close.
            Some(vp) if vp.loaded != current => None,
            Some(vp) => vp.before,
            None => Some(current),
        };
        self.load_take_into_panel(result_id);
        self.viewer_panel = Some(ViewerPanel {
            take: result_id.to_string(),
            loaded: self.panel_draft(),
            before,
        });
    }

    fn panel_draft(&self) -> PanelDraft {
        let (quality, finish) = self
            .active_workflow()
            .map(|wf| self.draft_options_of(wf))
            .unwrap_or((None, None));
        PanelDraft {
            action: self.action,
            source: self.source.clone(),
            workflow: self.active_workflow().cloned(),
            prompt: self.prompt_edit.text.clone(),
            negative: self.negative_edit.text.clone(),
            quality,
            finish,
            batch_runs: self.batch_runs,
        }
    }

    /// Closing the viewer: an untouched panel goes back to the draft from before it opened.
    fn restore_viewer_draft(&mut self) {
        let Some(vp) = self.viewer_panel.take() else {
            return;
        };
        let Some(before) = vp.before else { return };
        let current = self.panel_draft();
        if current != vp.loaded || current == before {
            return;
        }
        let had_workflow = before.workflow.is_some();
        if let Some(wf) = before.workflow {
            let id = wf.id.clone();
            match self.workflows.iter_mut().find(|w| w.id == id) {
                Some(slot) => *slot = wf,
                None => self.workflows.push(wf),
            }
            self.graph_revision += 1;
            self.route_cache.get_mut().remove(&id);
            // No source while switching, so the switch uploads nothing.
            self.source = None;
            if self.active_workflow_id == id {
                // Same workflow: reload the restored draft instead of selecting
                // it again, which would sync the take's texts over it.
                self.reload_active_workflow_fields();
            } else {
                // As-is: the slot above already holds the restored draft, so a
                // saved reload on arrival would discard it.
                self.select_workflow_as_is(&id);
            }
            match before.finish {
                Some(f) => {
                    self.finish_explicit.insert(id.clone());
                    if f == comfy_core::finish::Finish::Off {
                        self.finishes.remove(&id);
                    } else {
                        self.finishes.insert(id.clone(), f);
                    }
                }
                None => {
                    self.finish_explicit.remove(&id);
                    self.finishes.remove(&id);
                }
            };
            let restored_key = self
                .workflows
                .iter()
                .find(|w| w.id == id)
                .map(Self::baseline_key);
            if let Some(key) = restored_key {
                match before.quality {
                    Some(q) => {
                        self.draft_quality.insert(key, q);
                    }
                    None => {
                        self.draft_quality.remove(&key);
                    }
                }
            }
        }
        if self.source != before.source || self.action != before.action {
            self.change_source_intent();
        }
        self.action = before.action;
        self.source = before.source;
        self.prompt_edit.replace_text(&before.prompt);
        self.negative_edit.replace_text(&before.negative);
        self.quality = before
            .quality
            .unwrap_or(comfy_core::models::Quality::Final);
        self.batch_runs = before.batch_runs;
        self.preferences_dirty = true;
        self.sync_quality_explicit_flag();
        if had_workflow {
            self.snapshot_active_draft();
        }
    }

    fn restore_take_settings(&mut self, res: &GenerationResult, quiet: bool) {
        // Back to the action the take was made with, on the same source when it is here.
        match res.parent.as_deref() {
            Some(parent) if res.action.needs_source() && self.take(parent).is_some() => {
                if quiet {
                    // In memory only: no arming, which would select the source and
                    // could upload it. Generate prepares the source when it runs.
                    if self.action != res.action || self.source.as_deref() != Some(parent) {
                        self.change_source_intent();
                        self.drafts
                            .insert(self.action, self.prompt_edit.text.clone());
                    }
                    self.action = res.action;
                    self.source = Some(parent.to_string());
                    crate::compare::close(self);
                    self.batch_runs = if res.action == ActionKind::Vary {
                        self.vary_count.max(1)
                    } else {
                        1
                    };
                } else {
                    let parent = parent.to_string();
                    self.arm_action(res.action, &parent, false);
                }
            }
            _ => {
                if self.source.is_some() || self.action != ActionKind::Create {
                    self.detach_source();
                }
            }
        }
        // A take made as a draft carries the draft step count; bring back Draft rather
        // than writing those few steps into the workflow for good.
        let family = self
            .capabilities(&Workflow {
                name: res.workflow.clone(),
                prompt: res.prompt.clone(),
                ..starter_workflow()
            })
            .family;
        let draft = comfy_core::models::profile(family).draft_steps;
        let was_draft = draft > 0
            && res.prompt.values().any(|n| {
                n.class_type.to_ascii_lowercase().contains("sampler")
                    && n.inputs.get("steps").and_then(|v| v.as_u64()) == Some(u64::from(draft))
            });
        // Save and preview outputs swap with the output mode, so they count as one kind.
        let same_kind = |a: &str, b: &str| {
            let output = |c: &str| matches!(c, "SaveImage" | "PreviewImage");
            a == b || output(a) && output(b)
        };
        let fits = |w: &Workflow| {
            w.name == res.workflow
                && !w.prompt.is_empty()
                && w.prompt.iter().all(|(id, n)| {
                    res.prompt
                        .get(id)
                        .is_some_and(|m| same_kind(&m.class_type, &n.class_type))
                })
        };
        let target = self
            .active_workflow()
            .filter(|w| fits(w))
            .or_else(|| self.workflows.iter().find(|w| fits(w)))
            .map(|w| w.id.clone());
        let id = match target {
            Some(id) => {
                if let Some(wf) = self.workflows.iter_mut().find(|w| w.id == id) {
                    for (nid, node) in wf.prompt.iter_mut() {
                        let Some(from) = res.prompt.get(nid) else {
                            continue;
                        };
                        let sampler = node.class_type.to_ascii_lowercase().contains("sampler");
                        for (key, value) in &from.inputs {
                            // Links stay as the workflow wires them; only values move.
                            if value.is_array() || !node.inputs.contains_key(key) {
                                continue;
                            }
                            if was_draft && sampler && key == "steps" {
                                continue;
                            }
                            node.inputs.insert(key.clone(), value.clone());
                        }
                    }
                }
                self.graph_revision += 1;
                self.route_cache.get_mut().remove(&id);
                id
            }
            None => {
                let key = format!("take-{}", res.prompt_id);
                if !self.workflows.iter().any(|w| w.id == key) {
                    let take_wf = Workflow {
                        id: key.clone(),
                        source: WorkflowSource::Result,
                        name: res.workflow.clone(),
                        prompt: res.prompt.clone(),
                        pinned: vec![],
                        ..starter_workflow()
                    };
                    self.capture_baseline(&take_wf);
                    self.workflows.push(take_wf);
                }
                key
            }
        };
        let source = if quiet {
            self.source.take()
        } else {
            self.source.clone()
        };
        // As-is: the destination graph already carries the take's values, so a
        // saved reload on arrival would discard them.
        self.select_workflow_as_is(&id);
        self.source = source;
        if !quiet && take_seed(&res.prompt).is_some() {
            self.seed_mode = SeedMode::Fixed;
        }
        let take_quality = if was_draft {
            comfy_core::models::Quality::Draft
        } else {
            comfy_core::models::Quality::Final
        };
        self.quality = take_quality;
        // History reuse is explicit for the take's own draft only: its quality
        // and finish count as chosen there and nowhere else.
        if let Some(wf) = self.workflows.iter().find(|w| w.id == id).cloned() {
            self.draft_quality.insert(Self::baseline_key(&wf), take_quality);
        }
        self.sync_quality_explicit_flag();
        // An upscaled take brings its upscale back too.
        match comfy_core::finish::finish_of(&res.prompt) {
            comfy_core::finish::Finish::Off => {
                self.finishes.remove(&id);
            }
            f => {
                self.finishes.insert(id.clone(), f);
            }
        }
        self.finish_explicit.insert(id.clone());
        // The text fields mirror the workflow; refresh them from the restored values.
        let pos = prompt_text(&res.prompt);
        let neg = negative_prompt_text(&res.prompt)
            .map(|(_, _, t)| t)
            .unwrap_or_default();
        self.prompt_edit.replace_text(&pos);
        self.negative_edit.replace_text(&neg);
        self.sync_prompt_edits_to_workflow();
        self.preferences_dirty = true;
        self.sync_quality_explicit_flag();
        self.snapshot_active_draft();
    }

    /// Put the active workflow's own prompt and Avoid, as loaded, back in the fields.
    pub fn use_workflow_prompt(&mut self) {
        let id = self.active_workflow_id.clone();
        if let Some(tpl) = self.prompt_template(&id) {
            self.prompt_edit.replace_text(&tpl.positive);
            if tpl.has_negative {
                self.negative_edit.replace_text(&tpl.negative);
            }
            self.sync_prompt_edits_to_workflow();
        }
    }

    /// Switch the prompt bar to another workflow or model through the one Create
    /// policy in `pick_workflow_inner`: an edited subject is kept, an untouched
    /// prompt loads the destination as it stands. Picking the open workflow again
    /// keeps its edits.
    pub fn switch_workflow_keeping_prompt(&mut self, workflow_id: &str) {
        if workflow_id == self.active_workflow_id {
            return;
        }
        self.pick_workflow_inner(workflow_id, None);
    }

    /// The order workflows take in the quick switcher and its overflow list: yours first,
    /// then presets and starters, by name. It never depends on which one is active.
    fn quick_order(&self, list: &mut [&Workflow]) {
        list.sort_by_cached_key(|w| {
            (
                match w.source {
                    WorkflowSource::Server => 0,
                    WorkflowSource::Preset => 1,
                    WorkflowSource::Imported | WorkflowSource::Result => 2,
                    WorkflowSource::Starter => 3,
                },
                comfy_core::workflows::starter_preference(&w.id),
                w.name.to_lowercase(),
                w.id.clone(),
            )
        });
    }

    /// Every workflow the current action can run, in the quick switcher's order. The
    /// overflow list shows these.
    pub fn quick_all(&self) -> Vec<&Workflow> {
        let mut list = self.choices(self.action, self.source.as_deref());
        self.quick_order(&mut list);
        list
    }

    /// The quick switcher's set for the current action, at most `QUICK_WORKFLOWS`: the
    /// pinned workflows in their own order, then the free slots filled by the workflows
    /// picked most lately (else the first in `quick_order`), shown in `quick_order`.
    ///
    /// The set only changes when a workflow from outside it is picked, pinned or unpinned,
    /// so stepping with Mod+[ and Mod+] always lands on the same neighbours. The active
    /// workflow is not forced in: when it is outside the set, the overflow button names it.
    pub fn quick_workflows(&self) -> Vec<&Workflow> {
        let all = self.quick_all();
        let mut set: Vec<&Workflow> = self
            .quick_pins
            .iter()
            .filter_map(|id| all.iter().find(|w| &w.id == id).copied())
            .take(QUICK_WORKFLOWS)
            .collect();
        let free = QUICK_WORKFLOWS - set.len();
        let unpinned: Vec<&Workflow> =
            all.iter().copied().filter(|w| !self.quick_pins.contains(&w.id)).collect();
        let mut fill: Vec<&Workflow> = self
            .quick_recent
            .iter()
            .filter_map(|id| unpinned.iter().find(|w| &w.id == id).copied())
            .take(free)
            .collect();
        for w in &unpinned {
            if fill.len() >= free {
                break;
            }
            if !fill.iter().any(|f| f.id == w.id) {
                fill.push(w);
            }
        }
        self.quick_order(&mut fill);
        set.extend(fill);
        set
    }

    /// Note a pick for the quick switcher's free slots.
    pub fn note_quick_use(&mut self, id: &str) {
        if self.quick_recent.first().map(String::as_str) == Some(id) {
            return;
        }
        self.quick_recent.retain(|r| r != id);
        self.quick_recent.insert(0, id.to_string());
        self.quick_recent.truncate(QUICK_RECENT);
        self.preferences_dirty = true;
    }

    /// Pin a workflow to the quick switcher, or unpin it. Pins are capped at
    /// `QUICK_WORKFLOWS`; a pin past that is refused with a word.
    pub fn toggle_quick_pin(&mut self, id: &str) {
        if let Some(pos) = self.quick_pins.iter().position(|p| p == id) {
            self.quick_pins.remove(pos);
        } else if self.quick_pins.len() >= QUICK_WORKFLOWS {
            self.push_toast(NoticeTone::Info, "Unpin a workflow first, five fit", None);
            return;
        } else {
            self.quick_pins.push(id.to_string());
        }
        self.preferences_dirty = true;
    }

    /// Move a pinned workflow one place left (-1) or right (+1) among the pins.
    pub fn move_quick_pin(&mut self, id: &str, delta: isize) {
        let Some(pos) = self.quick_pins.iter().position(|p| p == id) else {
            return;
        };
        let to = pos as isize + delta;
        if to < 0 || to as usize >= self.quick_pins.len() {
            return;
        }
        self.quick_pins.swap(pos, to as usize);
        self.preferences_dirty = true;
    }

    /// Mod+[ and Mod+] step through the quick switcher's workflows, keeping the prompt's
    /// subject. They work while typing in the prompt, so a subject can go from one model to
    /// the next without leaving the field. A run already queued keeps its own prompt. From
    /// a workflow outside the set, Mod+] goes to the first and Mod+[ to the last.
    pub fn cycle_workflow_quick(&mut self, delta: isize) {
        let ids: Vec<String> = self.quick_workflows().iter().map(|w| w.id.clone()).collect();
        let next = match ids.iter().position(|id| *id == self.active_workflow_id) {
            Some(_) if ids.len() < 2 => return,
            Some(cur) => (cur as isize + delta).rem_euclid(ids.len() as isize) as usize,
            None if ids.is_empty() => return,
            None if delta > 0 => 0,
            None => ids.len() - 1,
        };
        let id = ids[next].clone();
        self.pick_workflow(&id);
    }

    /// Ctrl+Shift+[ and Ctrl+Shift+] step through the workflow's model files (brief 5).
    pub fn cycle_model_quick(&mut self, delta: isize) {
        let Some(wf) = self.active_workflow().cloned() else {
            return;
        };
        let controls = self.controls(&wf);
        let Some(mc) = controls
            .iter()
            .find(|c| matches!(c.key.as_str(), "ckpt_name" | "unet_name" | "model_name"))
            .cloned()
        else {
            return;
        };
        let family = self.capabilities(&wf).family;
        let choices = self.model_choices(&wf, &mc, family);
        if choices.len() < 2 {
            return;
        }
        let cur_name = mc.value.as_str().unwrap_or_default();
        let cur = choices.iter().position(|c| c == cur_name).unwrap_or(0);
        let next =
            (cur as isize + delta).rem_euclid(choices.len() as isize) as usize;
        let name = choices[next].clone();
        self.choose_model(&mc.node_id, &mc.key, &name);
    }

    /// Back to a new seed every run.
    pub fn unlock_seed(&mut self) {
        self.seed_mode = SeedMode::Random;
        self.preferences_dirty = true;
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
                self.capture_baseline(&wf);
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
        self.capture_baseline(&copy);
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

    /// Stop one job of ours. A queued job leaves the server queue; the running one is
    /// interrupted by its own prompt id and stays on the feed as Stopped.
    pub fn cancel_queue_job(&mut self, prompt_id: &str) {
        let Some(pos) = self.queue.iter().position(|j| j.prompt_id == prompt_id) else {
            return;
        };
        let mut job = self.queue.remove(pos);
        let was_running = job.running();
        if was_running {
            self.auto_queue = false;
            job.state = JobState::Cancelled;
            self.settle(job);
            self.run_phase = ActiveRunPhase::Stopped;
            self.live_preview_image = None;
        }
        if self.demo_mode {
            if was_running {
                self.start_next_demo_job(self.clock);
            }
            return;
        }
        if was_running {
            self.request_stop(Some(prompt_id.to_string()), Vec::new(), None);
        } else {
            self.request_stop(None, vec![prompt_id.to_string()], None);
        }
    }

    pub fn stop_current_job(&mut self) {
        if let Some(pid) = self
            .queue
            .iter()
            .find(|j| j.running())
            .map(|j| j.prompt_id.clone())
        {
            self.cancel_queue_job(&pid);
        }
    }

    pub fn clear_queued_jobs(&mut self) {
        self.auto_queue = false;
        let pending: Vec<String> = self
            .queue
            .iter()
            .filter(|j| !j.running())
            .map(|j| j.prompt_id.clone())
            .collect();
        self.queue.retain(|j| j.running());
        if self.demo_mode {
            if self.queue.is_empty() {
                self.run_phase = ActiveRunPhase::Idle;
                self.demo_next_tick = None;
                self.live_preview_image = None;
            }
            return;
        }
        self.request_stop(None, pending, Some("Cleared your queued runs."));
    }

    /// Run a failed or stopped job again with the same graph and seed.
    pub fn retry_settled(&mut self, prompt_id: &str) {
        let Some(pos) = self.settled.iter().position(|j| j.prompt_id == prompt_id) else {
            return;
        };
        let job = self.settled.remove(pos);
        let wf = Workflow {
            name: job.workflow_name.clone(),
            prompt: job.prompt.clone(),
            ..starter_workflow()
        };
        self.submit_job(
            wf,
            job.action,
            job.parent.clone(),
            SeedMode::Fixed,
            1,
            self.clock,
            job.quality,
            job.finish,
            Some(job.project.clone()),
        );
    }

    pub fn dismiss_settled(&mut self, prompt_id: &str) {
        self.settled.retain(|j| j.prompt_id != prompt_id);
    }

    /// Start the next queued demo job, if any.
    fn start_next_demo_job(&mut self, now: f64) {
        if let Some(next) = self.queue.first_mut() {
            let max = demo_steps(next.action);
            next.state = JobState::Running {
                step: 1,
                max,
                node: Some("5".into()),
            };
            self.run_phase = ActiveRunPhase::Running {
                prompt_id: next.prompt_id.clone(),
                step: 1,
                max_steps: max,
                node_id: Some("5".into()),
                started_at: now,
            };
            self.demo_next_tick = Some(now + 0.08);
        } else {
            self.demo_next_tick = None;
        }
    }

    /// Mount the next page. Tiles request their assets when they become visible.
    pub fn load_more_assets(&mut self) {
        self.asset_fetch_limit = self.asset_fetch_limit.saturating_add(24);
    }

    /// Fetch one result's asset on demand instead of capping at the first 12.
    /// Load a still's cached display copy off the UI thread and post it back.
    /// Returns false when no runtime is available to spawn on.
    fn spawn_still_disk_load(&mut self, res: &GenerationResult) -> bool {
        let (Some(rt), Some(sender), Some(waker), Some(cache)) = (
            self.tokio_rt.clone(),
            self.tx.clone(),
            self.waker.clone(),
            self.image_cache.clone(),
        ) else {
            return false;
        };
        if !self.fetching_assets.insert(res.id.clone()) {
            return true;
        }
        let key = crate::media::still_key(&self.profile.url, &res.asset);
        let evict_key = key.clone();
        let rid = res.id.clone();
        let epoch = self.connection_gen;
        rt.spawn(async move {
            let loaded = tokio::task::spawn_blocking(move || {
                let bytes = crate::media::load_still_disk(&key)?;
                match crate::media::load_cached_display(&cache, bytes) {
                    Ok(done) => Some(done),
                    Err(_) => {
                        crate::media::evict_still_disk(&evict_key);
                        None
                    }
                }
            })
            .await;
            let msg = match loaded {
                Ok(Some((image, full))) => WorkerMessage::AssetReady {
                    result_id: rid,
                    image,
                    full,
                    _permit: None,
                },
                _ => WorkerMessage::StillMissed(rid),
            };
            let _ = sender.send(WorkerMessage::Scoped(epoch, Box::new(msg)));
            waker();
        });
        true
    }

    /// Test seam: deliver `fetch_override` bytes after a real delay on the
    /// runtime, so cold stepping sees a fetch genuinely in flight.
    #[cfg(test)]
    fn spawn_override_fetch(
        &mut self,
        res: &GenerationResult,
        bytes: Result<Vec<u8>, String>,
        delay: Duration,
    ) -> bool {
        let (Some(rt), Some(sender), Some(waker), Some(cache)) = (
            self.tokio_rt.clone(),
            self.tx.clone(),
            self.waker.clone(),
            self.image_cache.clone(),
        ) else {
            return false;
        };
        if !self.fetching_assets.insert(res.id.clone()) {
            return true;
        }
        let rid = res.id.clone();
        let epoch = self.connection_gen;
        rt.spawn(async move {
            tokio::time::sleep(delay).await;
            let msg = match bytes {
                Ok(bytes) => {
                    let decoded =
                        tokio::task::spawn_blocking(move || crate::media::load_display(&cache, bytes))
                            .await;
                    match decoded {
                        Ok(Ok((image, full, _png))) => WorkerMessage::AssetReady {
                            result_id: rid,
                            image,
                            full,
                            _permit: None,
                        },
                        Ok(Err(e)) => WorkerMessage::AssetFailed(rid, e),
                        Err(e) => WorkerMessage::AssetFailed(rid, e.to_string()),
                    }
                }
                Err(e) => WorkerMessage::AssetFailed(rid, e),
            };
            let _ = sender.send(WorkerMessage::Scoped(epoch, Box::new(msg)));
            waker();
        });
        true
    }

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
        let Some(res) = self
            .result_index(result_id)
            .map(|i| self.results[i].clone())
        else {
            return;
        };
        if self.demo_mode {
            if let Some(art) = self.demo_art.get(result_id).copied() {
                self.render_demo_poster(&res, art)
            }
            return;
        }
        // Offline, the disk cache is the picture (brief 7): no network fetch can
        // start, so a cached still shows instead of the Offline well. The read
        // and decode run off the UI thread like the online path.
        if self.connection != ConnectionState::Connected {
            if res.asset.kind == "temp" {
                return;
            }
            if self.spawn_still_disk_load(&res) {
                return;
            }
            // No runtime to read off-thread: a bounded synchronous read of
            // the disk cache only. Offline never falls through to a network
            // fetch, and a copy that no longer decodes is evicted.
            let key = crate::media::still_key(&self.profile.url, &res.asset);
            if let Some(bytes) = crate::media::load_still_disk(&key) {
                let decoded = self
                    .image_cache
                    .clone()
                    .and_then(|cache| crate::media::load_cached_display(&cache, bytes).ok());
                match decoded {
                    Some((image, full)) => {
                        self.learn_dimensions(result_id, full.or(image.size()));
                        self.cache_image(result_id.to_string(), image);
                    }
                    None => crate::media::evict_still_disk(&key),
                }
            }
            return;
        }
        #[cfg(test)]
        if let Some(fetch) = self.fetch_override.clone() {
            if self.fetch_delay > Duration::ZERO {
                // The hook runs now; delivery waits the delay out on the
                // runtime, so the take stays in flight instead of landing
                // inside this call. Without a runtime, the sync seam below runs.
                let bytes = fetch(&res.asset);
                if self.spawn_override_fetch(&res, bytes, self.fetch_delay) {
                    return;
                }
            }
            match fetch(&res.asset) {
                Ok(bytes) => {
                    if let Some(cache) = self.image_cache.clone()
                        && let Ok((image, full)) = crate::media::load_still(&cache, bytes)
                    {
                        self.learn_dimensions(result_id, full.or(image.size()));
                        self.cache_image(result_id.to_string(), image);
                    }
                }
                Err(e) => {
                    let tries = self.asset_retry.get(result_id).map_or(0, |r| r.0) + 1;
                    let wait = f64::from(1u32 << (tries - 1).min(4));
                    self.asset_retry
                        .insert(result_id.to_string(), (tries, self.clock + wait));
                    let _ = e;
                }
            }
            return;
        }
        self.fetch_assets_for(&[res], 1);
    }

    /// Every tile on screen should end up with its picture. Visibility only fires when
    /// a tile scrolls in, so a tile that was already showing when its picture was
    /// dropped (reconnect, a refreshed history, a failed download) asks again here.
    fn refill_visible_assets(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        if self.demo_mode
            || self.visible_images.is_empty()
            || self.tokio_rt.is_none()
            || self.client.is_none()
            || self.tx.is_none()
            || self.waker.is_none()
        {
            return false;
        }
        let (wanted, next_retry) = self.visible_assets_wanted(now);
        if let Some(at) = next_retry {
            tx.wake_after(Duration::from_secs_f64((at - now).max(0.05)));
        }
        if wanted.is_empty() {
            return false;
        }
        let n = wanted.len();
        self.fetch_assets_for(&wanted, n) > 0
    }

    /// The visible takes whose picture is neither here nor on its way, and the
    /// earliest time a failed one may be tried again.
    pub(crate) fn visible_assets_wanted(
        &self,
        now: f64,
    ) -> (Vec<Arc<GenerationResult>>, Option<f64>) {
        let mut wanted = Vec::new();
        let mut next_retry: Option<f64> = None;
        if self.demo_mode {
            return (wanted, None);
        }
        for id in &self.visible_images {
            if self.result_images.contains_key(id)
                || self.clip_paths.contains_key(id)
                || self.missing_files.contains(id)
                || self.fetching_assets.contains(id)
            {
                continue;
            }
            if let Some((tries, at)) = self.asset_retry.get(id) {
                if *tries >= 5 {
                    continue;
                }
                if now < *at {
                    next_retry = Some(next_retry.map_or(*at, |n: f64| n.min(*at)));
                    continue;
                }
            }
            if let Some(i) = self.result_index(id) {
                wanted.push(self.results[i].clone());
            }
        }
        (wanted, next_retry)
    }

    /// A take whose size was never recorded learns it from its decoded picture, so its
    /// tile gets the right shape instead of a square.
    fn learn_dimensions(&mut self, id: &str, size: Option<[u32; 2]>) {
        let Some([w, h]) = size else {
            return;
        };
        if w == 0 || h == 0 {
            return;
        }
        let Some(i) = self.result_index(id) else {
            return;
        };
        if self.results[i].dimensions.is_some() {
            return;
        }
        let mut res = (*self.results[i]).clone();
        res.dimensions = Some(comfy_core::types::Dimensions {
            width: w,
            height: h,
        });
        self.results[i] = Arc::new(res);
        self.invalidate_takes();
    }

    pub fn modal_open(&self) -> bool {
        self.service_confirm_action.is_some()
            || self.delete_confirm_id.is_some()
            || self.rename_tab_id.is_some()
            || self.shortcut_sheet_open
            || self.save_dialog_open
            || self.settings_open
            || self.palette_open
    }

    /// True when ambient GPU animations (dither clocks, breathing loops) should run.
    pub fn animations_active(&self) -> bool {
        !self.reduced_motion.get() && self.window_focused && self.window_visible
    }

    /// True when main-pane animations are uncovered and should run.
    pub fn background_animations_active(&self) -> bool {
        self.animations_active()
            && !self.viewer_fullscreen
            && self.compare_view.is_none()
            && !self.modal_open()
    }

    /// True when the Create panel's live-run indicator is visible and should animate.
    pub fn panel_animations_active(&self) -> bool {
        self.animations_active()
            && self.compare_view.is_none()
            && !self.modal_open()
            && (!self.viewer_fullscreen || self.panel_viewer)
    }

    /// Releases off-screen decoded media when the window rests or reports memory pressure.
    pub fn trim_offscreen_media(&mut self, aggressive: bool) -> usize {
        const REST_LIMIT: usize = 16;
        const REST_BYTES: u64 = 64 * 1024 * 1024;
        let footprint = |img: &Image| {
            img.size()
                .map_or(0, |[w, h]| u64::from(w) * u64::from(h) * 16 / 3)
        };
        let mut neighbours = Vec::new();
        if let Some(sel) = self.selected_result_id.clone() {
            let indices = self.shown_indices();
            if let Some(pos) = crate::viewer::visible_position(self, &indices, &sel) {
                for step in [-1isize, 1] {
                    let at = pos as isize + step;
                    if at >= 0 && (at as usize) < indices.len() {
                        neighbours.push(self.results[indices[at as usize]].id.clone());
                    }
                }
            }
        }
        let shown_id = crate::viewer::shown(self).res.map(|r| r.id.clone());
        let tray = self.tray().to_vec();
        let keep_visible = !aggressive || self.window_visible;
        let mut dropped = 0usize;
        let mut bytes: u64 = self.result_images.values().map(footprint).sum();
        while aggressive || self.result_images.len() > REST_LIMIT || bytes > REST_BYTES {
            let Some(i) = self.image_recency.iter().position(|id| {
                !(self.selected_result_id.as_ref() == Some(id)
                    || shown_id.as_ref() == Some(id)
                    || neighbours.contains(id)
                    || self.source.as_ref() == Some(id)
                    || tray.contains(id)
                    || (keep_visible && self.visible_images.contains(id)))
            }) else {
                break;
            };
            let Some(id) = self.image_recency.remove(i) else {
                break;
            };
            if let Some(image) = self.result_images.remove(&id) {
                bytes -= footprint(&image).min(bytes);
                dropped += 1;
            }
        }
        let drop_players: Vec<String> = self
            .players
            .keys()
            .filter(|id| {
                self.selected_result_id.as_ref() != Some(*id)
                    && shown_id.as_ref() != Some(*id)
                    && !tray.contains(*id)
                    && (!keep_visible || !self.visible_images.contains(*id))
            })
            .cloned()
            .collect();
        for id in drop_players {
            self.players.remove(&id);
            self.player_order.retain(|x| x != &id);
            dropped += 1;
        }
        dropped
    }

    pub fn set_image_visible(&mut self, id: &str, holder: &str, on: bool) {
        if on {
            self.visible_image_holders
                .entry(id.to_string())
                .or_default()
                .insert(holder.to_string());
            self.visible_images.insert(id.to_string());
        } else {
            let empty = match self.visible_image_holders.get_mut(id) {
                Some(holders) => {
                    holders.remove(holder);
                    holders.is_empty()
                }
                None => true,
            };
            if empty {
                self.visible_image_holders.remove(id);
                self.visible_images.remove(id);
            }
        }
    }

    /// Pin `id` for a single-slot holder (such as a side-by-side column), releasing any
    /// previous take held by `holder` since Rune does not emit `on_visible(false)` on unmount.
    pub fn set_slot_image_visible(&mut self, id: &str, holder: &str, on: bool) {
        if on {
            let stale: Vec<String> = self
                .visible_image_holders
                .iter()
                .filter(|(k, holders)| k.as_str() != id && holders.contains(holder))
                .map(|(k, _)| k.clone())
                .collect();
            for old in stale {
                self.set_image_visible(&old, holder, false);
            }
        }
        self.set_image_visible(id, holder, on);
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
        if self.result_images.len() <= LIMIT && bytes <= TARGET_BYTES {
            return;
        }
        // Neighbours of the selected take stay pinned too (brief H4): they are the
        // next step's picture, prefetched on purpose.
        let neighbours: Vec<String> = {
            let mut v = Vec::new();
            if let Some(sel) = self.selected_result_id.clone() {
                let indices = self.shown_indices();
                if let Some(pos) = crate::viewer::visible_position(self, &indices, &sel) {
                    for step in [-1isize, 1] {
                        let at = pos as isize + step;
                        if at >= 0 && (at as usize) < indices.len() {
                            v.push(self.results[indices[at as usize]].id.clone());
                        }
                    }
                }
            }
            v
        };
        while self.result_images.len() > LIMIT || bytes > TARGET_BYTES {
            let pinned = |id: &String| {
                self.selected_result_id.as_ref() == Some(id)
                    || neighbours.contains(id)
                    || self.source.as_ref() == Some(id)
                    || self.tray().contains(id)
            };
            let i = self
                .image_recency
                .iter()
                .position(|id| !pinned(id) && !self.visible_images.contains(id));
            // Never drop a picture that is on screen: its tile would stay blank, and
            // fetching it back would only push out the next one.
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
        if self.action == ActionKind::Create {
            self.sheet.record_layout(text);
        }
        if self.prompt_history.last().map(|s| s.as_str()) == Some(text) {
            self.prompt_history_index = None;
            return;
        }
        self.prompt_history.push(text.to_string());
        self.preferences_dirty = true;
        if self.prompt_history.len() > 50 {
            let expired = self.prompt_history.remove(0);
            if !self.prompt_history.contains(&expired) {
                self.sheet.forget_layout(&expired);
            }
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
            self.capture_baseline(&copy);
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
        // Only an in-place update changes what this workflow's saved copy is.
        // Recipes and new files arrive as their own workflows on the next sync.
        let saved_update = if self.save_mode == SaveMode::UpdateWorkflow {
            let mut baseline = SavedBaseline::of(&wf);
            baseline.original = patched_graph.clone();
            baseline.synced_hash = hash_workflow_state(&wf).ok();
            baseline.server_revision =
                patched_graph.as_ref().and_then(|g| comfy_core::saved_state::saved_state_signature(g).ok());
            Some((wf.id.clone(), baseline, patched_graph.clone().unwrap_or_default()))
        } else {
            None
        };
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
                                    "Could not write backup. {}",
                                    format_error_message(&err),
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
                                "Could not read the existing file for backup. {}",
                                format_error_message(&err),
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
                    let message = format!("Saved \"{name}\" to {path}");
                    let msg = match saved_update {
                        Some((workflow_id, baseline, patched_original)) => {
                            WorkerMessage::WorkflowSaved {
                                workflow_id,
                                message,
                                baseline,
                                patched_original,
                            }
                        }
                        None => WorkerMessage::SavedMessage(message),
                    };
                    let _ = tx.send(WorkerMessage::Scoped(epoch, Box::new(msg)));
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

    fn fetch_assets_for(&mut self, results: &[Arc<GenerationResult>], limit: usize) -> usize {
        let (Some(rt), Some(client), Some(sender), Some(waker)) = (
            self.tokio_rt.clone(),
            self.client.clone(),
            self.tx.clone(),
            self.waker.clone(),
        ) else {
            return 0;
        };
        let mut started = 0usize;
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
            started += 1;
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
                    if asset.kind == "temp" {
                        let bytes = c.fetch_asset(&s, &asset, &tid).await?;
                        let (image, full, _) = tokio::task::spawn_blocking(move || {
                            crate::media::load_for_screen(&cache, bytes)
                        }).await.map_err(|e| e.to_string())??;
                        return Ok((image, full, crate::media::DiskCopy::None, None));
                    }
                    // Disk first (brief 7): a still cached on a previous run or while
                    // online loads without a fetch; a fresh fetch refills the cache
                    // with a bounded, re-encoded display copy. A cached copy that
                    // no longer decodes is evicted and the server is asked again.
                    let key = crate::media::still_key(&s, &asset);
                    let disk_key = key.clone();
                    let cached = tokio::task::spawn_blocking(move || {
                        crate::media::load_still_disk(&disk_key)
                    })
                    .await
                    .unwrap_or(None);
                    let mut decoded: Option<Result<(Image, Option<[u32; 2]>), String>> = None;
                    if let Some(bytes) = cached {
                        let cache_hit = cache.clone();
                        let hit = tokio::task::spawn_blocking(move || {
                            crate::media::load_cached_display(&cache_hit, bytes)
                        })
                        .await
                        .map_err(|e| e.to_string())?;
                        match hit {
                            Ok((image, full)) => decoded = Some(Ok((image, full))),
                            Err(_) => {
                                let evict_key = key.clone();
                                let _ = tokio::task::spawn_blocking(move || {
                                    crate::media::evict_still_disk(&evict_key)
                                })
                                .await;
                            }
                        }
                    }
                    if let Some(done) = decoded {
                        done.map(|(image, full)| (image, full, crate::media::DiskCopy::None, None))
                    } else {
                        // Register the pending write before fetching and publishing
                        // AssetReady so a delete/evict cancels the deferred PNG write.
                        let persist_key = key.clone();
                        let pending = tokio::task::spawn_blocking(move || {
                            crate::media::begin_still_persist(&persist_key)
                        })
                        .await
                        .map_err(|e| e.to_string())?;
                        let bytes = c.fetch_asset(&s, &asset, &tid).await?;
                        let (image, full, disk_copy) = tokio::task::spawn_blocking(move || {
                            crate::media::load_for_screen(&cache, bytes)
                        })
                        .await
                        .map_err(|e| e.to_string())??;
                        Ok((image, full, disk_copy, pending))
                    }
                }
                .await;
                let (msg, disk_persist) = match result {
                    Ok((image, full, disk_copy, pending)) => (
                        WorkerMessage::AssetReady {
                            result_id: rid,
                            image,
                            full,
                            _permit: Some(permit),
                        },
                        pending.map(|p| (p, disk_copy)),
                    ),
                    Err(e) => (WorkerMessage::AssetFailed(rid, e), None),
                };
                let _ = snd.send(WorkerMessage::Scoped(epoch, Box::new(msg)));
                wk();
                // Re-encode and persist the metadata-free display copy after the UI
                // already has the decoded image.
                if let Some((pending, disk_copy)) = disk_persist
                    && !matches!(disk_copy, crate::media::DiskCopy::None)
                {
                    let _ = tokio::task::spawn_blocking(move || {
                        crate::media::persist_disk_copy(pending, disk_copy);
                    })
                    .await;
                }
            });
        }
        started
    }

    fn fetch_prompt_history(&mut self, id: String) {
        let (Some(rt), Some(client), Some(sender), Some(waker)) = (
            &self.tokio_rt,
            self.client.clone(),
            self.tx.clone(),
            self.waker.clone(),
        ) else {
            return;
        };
        if !self.queue_watch.fetching.insert(id.clone()) {
            return;
        }
        let server = self.profile.url.clone();
        let epoch = self.connection_gen;
        let confirmed = self.queue_watch.confirmed.contains(&id);
        rt.spawn(async move {
            // A terminal event and the queue can both precede the history write.
            let route = format!("/history/{id}");
            let mut reply = WorkerMessage::HistoryMissing {
                id: id.clone(),
                confirmed,
            };
            let delays = [0, 300, 700, 1500, 3000, 5000];
            for (attempt, delay) in delays.into_iter().enumerate() {
                if delay > 0 {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                match client.request_json(&server, &route, "GET", None).await {
                    Ok(mut history) => {
                        if let Some(event) = history_terminal(&id, &history[&id]) {
                            if let Some(entries) = history.as_object_mut() {
                                entries.retain(|key, _| key == &id);
                            }
                            let results = results_from_history(&history, &server)
                                .into_iter().filter(|r| r.by_studio).collect();
                            reply = WorkerMessage::HistoryResults(id, event, results);
                            break;
                        }
                    }
                    Err(err) if err.starts_with("Authentication denied") => {
                        reply = WorkerMessage::ConnectFailed(err);
                        break;
                    }
                    Err(err) if attempt + 1 == delays.len() => {
                        reply = WorkerMessage::HistoryFailed(id, err);
                        break;
                    }
                    Err(_) => {}
                }
            }
            let _ = sender.send(WorkerMessage::Scoped(epoch, Box::new(reply)));
            waker();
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
        }
    }

    /// Mirror the running job of ours into `run_phase`, which the capsule, graph and
    /// detail views read. Only our own jobs ever reach it.
    fn sync_run_phase(&mut self, now: f64) {
        let Some(job) = self.queue.iter().find(|j| j.running()) else {
            return;
        };
        let JobState::Running { step, max, node } = &job.state else {
            return;
        };
        let started_at = match &self.run_phase {
            ActiveRunPhase::Running {
                prompt_id,
                started_at,
                ..
            } if *prompt_id == job.prompt_id => *started_at,
            _ => now,
        };
        self.run_phase = ActiveRunPhase::Running {
            prompt_id: job.prompt_id.clone(),
            step: *step,
            max_steps: *max,
            node_id: node.clone(),
            started_at,
        };
    }

    /// Route one execution event to the job it belongs to. Events for prompts that
    /// are not ours change nothing and return false.
    fn route_job_event(&mut self, ev: SocketEvent, now: f64) -> bool {
        if self.queue.is_empty() && self.settled.is_empty() {
            return false;
        }
        let mut book = JobBook {
            jobs: self
                .queue
                .iter()
                .chain(&self.settled)
                .map(|j| comfy_core::jobs::Job {
                    prompt_id: j.prompt_id.clone(),
                    state: j.state.clone(),
                })
                .collect(),
        };
        let job_prompt = match &ev {
            SocketEvent::ExecutionError {
                prompt_id: Some(pid),
                ..
            } => self
                .queue
                .iter()
                .find(|j| &j.prompt_id == pid)
                .map(|j| j.prompt.clone()),
            _ => None,
        };
        let defs = &self.definitions;
        let routed = book.apply(&ev, |node| {
            job_prompt.as_ref().and_then(|p| node_label(p, defs, node))
        });
        if routed == Routed::Ignore {
            return false;
        }
        for job in self.queue.iter_mut().chain(self.settled.iter_mut()) {
            if let Some(b) = book.get(&job.prompt_id) {
                job.state = b.state.clone();
            }
        }
        match routed {
            Routed::Ignore => {}
            Routed::Changed { prompt_id } => {
                self.queue_watch.missing.remove(&prompt_id);
                self.sync_run_phase(now);
            }
            Routed::Finished { prompt_id } => {
                let dur = match &self.run_phase {
                    ActiveRunPhase::Running {
                        prompt_id: p,
                        started_at,
                        ..
                    } if *p == prompt_id => (now - started_at).max(0.1),
                    _ => 1.0,
                };
                self.refresh_stats();
                self.finish_queue_job(Some(&prompt_id));
                self.settled.retain(|j| j.prompt_id != prompt_id);
                self.live_preview_image = None;
                self.run_phase = ActiveRunPhase::Done { duration_secs: dur };
                self.sync_run_phase(now);
                self.fetch_prompt_history(prompt_id);
                if self.auto_queue && self.queue.is_empty() && !self.demo_mode {
                    // The typing pause (brief 4.3) decides in poll when the next
                    // Auto run may start; a half-typed word must not go out.
                    self.auto_finished_at = now;
                }
            }
            Routed::Failed { prompt_id } | Routed::Cancelled { prompt_id } => {
                if let Some(pos) = self.queue.iter().position(|j| j.prompt_id == prompt_id) {
                    let job = self.queue.remove(pos);
                    if let Some(f) = job.failure() {
                        let why = format!("{}.", f.title.trim_end_matches('.'));
                        self.end_generate_forever(&why);
                    }
                    self.run_phase = match job.failure() {
                        Some(f) => ActiveRunPhase::Failed {
                            message: f.title.clone(),
                        },
                        None => ActiveRunPhase::Stopped,
                    };
                    self.settle(job);
                }
                self.live_preview_image = None;
                self.refresh_stats();
                self.sync_run_phase(now);
            }
        }
        true
    }

    /// A job the server no longer has and whose history never arrived.
    fn job_lost(&mut self, prompt_id: &str) {
        if let Some(pos) = self.queue.iter().position(|j| j.prompt_id == prompt_id) {
            let mut job = self.queue.remove(pos);
            job.state = JobState::Failed(JobFailure {
                title: "Run missing from ComfyUI".into(),
                hint: "ComfyUI no longer lists this run in its queue or history.".into(),
                node: None,
                raw: String::new(),
            });
            self.settle(job);
            self.end_generate_forever("ComfyUI lost track of the run.");
            if self.queue.iter().all(|j| !j.running()) {
                self.run_phase = ActiveRunPhase::Idle;
                self.live_preview_image = None;
            }
        }
    }

    // One snapshot for the whole batch. A healthy socket can still miss events.
    fn watch_queue(&mut self, now: f64, ui: &mut rune::Tx) {
        let watch = &mut self.queue_watch;
        let active = |id: &String| self.queue.iter().any(|j| &j.prompt_id == id);
        watch.confirmed.retain(active);
        watch.missing.retain(active);
        if self.demo_mode
            || self.queue.is_empty()
            || matches!(
                self.connection,
                ConnectionState::Disconnected | ConnectionState::Denied
            )
        {
            watch.next_check = None;
            watch.failures = 0;
            watch.last_ws_event = None;
            return;
        }
        if watch.snapshot_pending
            || self
                .queue
                .iter()
                .all(|j| watch.fetching.contains(&j.prompt_id))
        {
            return;
        }
        let due = *watch.next_check.get_or_insert(now + 2.0);
        if now < due {
            ui.wake_after(Duration::from_secs_f64(due - now));
            return;
        }
        let (Some(rt), Some(client), Some(tx), Some(waker)) = (
            &self.tokio_rt,
            self.client.clone(),
            self.tx.clone(),
            self.waker.clone(),
        ) else {
            return;
        };
        watch.snapshot_pending = true;
        let ids = self
            .queue
            .iter()
            .filter(|j| !watch.fetching.contains(&j.prompt_id))
            .map(|j| j.prompt_id.clone())
            .collect();
        let server = self.profile.url.clone();
        let epoch = self.connection_gen;
        rt.spawn(async move {
            let result = client
                .request_json(&server, "/queue", "GET", None)
                .await
                .and_then(|value| {
                    if value["queue_running"].is_array() && value["queue_pending"].is_array() {
                        Ok(ServerQueue::parse(&value))
                    } else {
                        Err("Invalid ComfyUI queue response.".into())
                    }
                });
            let message = match result {
                Err(err) if err.starts_with("Authentication denied") => {
                    WorkerMessage::ConnectFailed(err)
                }
                result => WorkerMessage::QueueSnapshot(ids, result),
            };
            let _ = tx.send(WorkerMessage::Scoped(epoch, Box::new(message)));
            waker();
        });
    }

    /// Whether the single-view chevrons show now (brief 3.4): shown while
    /// the pointer moved over the stage within 2 s, or while a chevron
    /// holds keyboard focus.
    pub fn chevrons_visible(&self) -> bool {
        self.chev_prev_focused
            || self.chev_next_focused
            || self.clock - self.stage_pointer_at <= 2.0
    }

    pub fn poll(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        self.clock = now;
        let mut changed = false;
        if let Some(key) = self.reveal_key.take() {
            tx.scroll_into_view(key);
            changed = true;
        }
        // Chevron idle fade: commit once when visibility flips so the
        // fade starts on time without busy frames in between.
        let chev = self.chevrons_visible();
        if chev != self.chev_visible {
            self.chev_visible = chev;
            changed = true;
        }
        // A resting window sleeps until an event or an armed wake, so the
        // 2 s fade deadline needs its own wake while the pair shows
        // unfocused. Once the flip above hides the pair this stops (no
        // repeated wake after the deadline), a focused pair needs none,
        // and inspection mounts no chevrons to fade.
        if chev && !self.inspect && !self.chev_prev_focused && !self.chev_next_focused {
            let due = self.stage_pointer_at + 2.0;
            tx.wake_after(Duration::from_secs_f64((due - now).max(0.05)));
        }
        if std::mem::take(&mut self.focus_composer) {
            self.sheet.picker = None;
            if self.sheet_active() && !self.sheet.full {
                tx.scroll_into_view("sheet-base");
            } else {
                tx.scroll_into_view("prompt-composer");
            }
            tx.focus("positive-prompt-field", false);
            changed = true
        }
        if let Some(text) = self.pending_copy.take() {
            tx.copy(text);
        }
        // A chip popover opened since the last poll: put keyboard focus
        // on its selected (or first eligible) option, ring showing.
        if std::mem::take(&mut self.chip_focus)
            && self.open_chip.is_some()
            && let Some(key) = crate::composer::chip_focus_key(self)
        {
            tx.focus(key, true);
            changed = true;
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
        self.poll_updates(now, tx);

        // Drain background worker messages. Coalesce preview frames so only the newest
        // frame in a burst is hashed and decoded, and skip commits on ignored socket events.
        let mut latest_preview: Option<Vec<u8>> = None;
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
            let mut msg_changed = true;
            match msg {
                WorkerMessage::Update(event) => self.apply_update_event(event, tx),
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
                WorkerMessage::StillMissed(id) => {
                    self.fetching_assets.remove(&id);
                }
                WorkerMessage::AssetFailed(id, error) => {
                    self.fetching_assets.remove(&id);
                    if !error.contains("404") {
                        // Back off 1, 2, 4 seconds, then stop asking until it is shown again.
                        let tries = self.asset_retry.get(&id).map_or(0, |r| r.0) + 1;
                        let wait = f64::from(1u32 << (tries - 1).min(4));
                        self.asset_retry.insert(id.clone(), (tries, self.clock + wait));
                    }
                    if error.contains("404") {
                        if self.source.as_ref() == Some(&id) {
                            self.push_toast(
                                NoticeTone::Error,
                                "The source image is no longer on the server.",
                                None,
                            );
                        }
                        self.file_gone(id);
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
                        Err(e) if e.contains("404") => self.file_gone(id),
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
                    node_list_problem,
                    results,
                    helper_installed,
                } => {
                    if let Some(p) = &node_list_problem {
                        self.push_toast(NoticeTone::Error, p.clone(), None);
                    }
                    self.node_list_problem = node_list_problem;
                    self.connection = ConnectionState::Connected;
                    self.reconnect_at = None;
                    if self.retry_until.take().is_some()
                        && self.service_state == ServiceState::Activating
                    {
                        self.service_state = ServiceState::Active;
                    }
                    if !is_managed_windows_service(&self.profile.service) {
                        self.service_message = None;
                    }
                    self.status_banner = None;
                    self.stats = Some(stats);
                    if !definitions.is_empty() {
                        self.definitions = definitions;
                        self.graph_revision += 1;
                        self.route_cache.get_mut().clear();
                        self.adopt_starter_models();
                        self.prefer_runnable_create_starter();
                    }
                    if self.workflow_sync_active {
                        self.workflow_sync_baseline =
                            Some((self.active_workflow_id.clone(), self.graph_revision));
                    }
                    self.helper_installed = helper_installed;
                    self.result_images.clear();
                    self.image_recency.clear();
                    self.fetching_assets.clear();
                    self.asset_retry.clear();
                    self.apply_history_results(results);
                    let first = self.feed_results().next().map(|r| r.id.clone());
                    self.selected_result_id = first;
                    if self.source.is_some() {
                        self.prepare_source(false);
                    }
                }
                WorkerMessage::ConnectFailed(err) => {
                    self.workflow_sync_active = false;
                    self.workflow_sync_baseline = None;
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
                        changed = true;
                        continue;
                    }
                    self.connection = ConnectionState::Disconnected;
                    self.end_generate_forever("the connection to ComfyUI dropped.");
                    let retrying = self.retry_until.is_some_and(|until| now < until);
                    if retrying {
                        self.status_banner =
                            Some("Starting ComfyUI. This can take a minute.".into());
                    } else if self.retry_until.is_none() && self.service_message.is_none() {
                        self.status_banner = Some(self.offline_banner_text());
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
                WorkerMessage::WorkflowsLoaded { sync, announce } => {
                    let was_syncing = std::mem::replace(&mut self.workflow_sync_active, false);
                    let can_choose_initial_workflow = self
                        .workflow_sync_baseline
                        .take()
                        .is_some_and(|(id, revision)| {
                            id == self.active_workflow_id && revision == self.graph_revision
                        });
                    if self.demo_mode || self.connection != ConnectionState::Connected {
                        changed |= was_syncing;
                        continue;
                    }
                    let count = sync.workflows.len();
                    let incomplete = sync.incomplete;
                    self.reconcile_server_workflows(sync, can_choose_initial_workflow);
                    if announce {
                        let (tone, text) = if incomplete {
                            (
                                NoticeTone::Error,
                                "Some server workflows could not be synced.".into(),
                            )
                        } else {
                            let noun = if count == 1 { "workflow" } else { "workflows" };
                            (
                                NoticeTone::Success,
                                format!("Synced {count} {noun} from the server."),
                            )
                        };
                        self.push_toast(tone, text, None);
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
                WorkerMessage::ModelLibraryLoaded(library) => {
                    self.model_library = library;
                    self.model_revision += 1;
                }
                WorkerMessage::PromptAccepted {
                    requested,
                    assigned,
                } => {
                    if let Some(job) = self.queue.iter_mut().find(|j| j.prompt_id == requested) {
                        job.prompt_id = assigned.clone();
                        self.queue_watch.confirmed.insert(assigned);
                    }
                }
                WorkerMessage::HistoryResults(id, event, results) => {
                    // Keep the lookup marked in flight while routing success so the
                    // normal completion path cannot schedule a second request.
                    if self.queue.iter().any(|j| j.prompt_id == id) {
                        self.route_job_event(event, now);
                    }
                    self.queue_watch.fetching.remove(&id);
                    self.apply_history_results(results);
                }
                WorkerMessage::ImageImported(result, role) => {
                    self.image_imported(*result, role);
                }
                WorkerMessage::HistoryFailed(id, err) => {
                    self.queue_watch.fetching.remove(&id);
                    self.status_banner = Some(err);
                }
                WorkerMessage::HistoryMissing { id, confirmed } => {
                    self.queue_watch.fetching.remove(&id);
                    if self.queue.iter().any(|j| j.prompt_id == id) {
                        // Recheck the queue after retries. A stale snapshot may
                        // have missed a slow submission or a still-running job.
                        if confirmed {
                            self.queue_watch.missing.insert(id);
                        }
                        self.queue_watch.next_check = Some(now);
                    } else {
                        self.push_toast(
                            NoticeTone::Error,
                            "A finished image never arrived from ComfyUI. It may still be in its output folder.",
                            None,
                        );
                    }
                }
                WorkerMessage::QueueSnapshot(ids, result) => {
                    self.queue_watch.snapshot_pending = false;
                    msg_changed = false;
                    match result {
                        Ok(server) => {
                            self.queue_watch.failures = 0;
                            for id in ids {
                                let Some(job) = self.queue.iter().find(|j| j.prompt_id == id) else {
                                    continue;
                                };
                                let missing = self.queue_watch.missing.remove(&id);
                                if server.running.contains(&id) {
                                    self.queue_watch.confirmed.insert(id.clone());
                                    if !job.running() {
                                        msg_changed |= self.route_job_event(
                                            SocketEvent::ExecutionStart { prompt_id: id },
                                            now,
                                        );
                                    }
                                } else if server.pending.contains(&id) {
                                    self.queue_watch.confirmed.insert(id);
                                } else if missing {
                                    self.job_lost(&id);
                                    msg_changed = true;
                                } else {
                                    self.fetch_prompt_history(id);
                                }
                            }
                            let ws_healthy = self.connection == ConnectionState::Connected
                                && self.queue_watch.missing.is_empty()
                                && self
                                    .queue
                                    .iter()
                                    .all(|j| self.queue_watch.confirmed.contains(&j.prompt_id))
                                && self
                                    .queue_watch
                                    .last_ws_event
                                    .is_some_and(|at| now - at <= 6.0);
                            let interval = if ws_healthy { 6.0 } else { 2.0 };
                            self.queue_watch.next_check = Some(now + interval);
                        }
                        Err(_) => {
                            self.queue_watch.failures =
                                self.queue_watch.failures.saturating_add(1);
                            let backoff =
                                f64::from((2u32 << self.queue_watch.failures.min(3)).min(15));
                            self.queue_watch.next_check = Some(now + backoff);
                        }
                    }
                }
                WorkerMessage::PromptSubmitFailed { prompt_id, message } => {
                    self.end_generate_forever("ComfyUI didn't take the last run.");
                    if let Some(pos) = self.queue.iter().position(|j| j.prompt_id == prompt_id) {
                        let mut job = self.queue.remove(pos);
                        let defs = &self.definitions;
                        let failure =
                            friendly_submit_error(&message, |id| node_label(&job.prompt, defs, id));
                        if self.viewer_fullscreen {
                            let text = if failure.hint.is_empty() {
                                failure.title.clone()
                            } else {
                                format!("{}. {}", failure.title.trim_end_matches('.'), failure.hint)
                            };
                            self.push_toast(NoticeTone::Error, text, None);
                        }
                        self.run_phase = ActiveRunPhase::Failed {
                            message: failure.title.clone(),
                        };
                        job.state = JobState::Failed(failure);
                        self.settle(job);
                    }
                }
                WorkerMessage::AssetReady {
                    result_id,
                    image,
                    full,
                    ..
                } => {
                    self.fetching_assets.remove(&result_id);
                    self.asset_retry.remove(&result_id);
                    if let Some(r) = self.take(&result_id) {
                        // A picture that just finished comes in with its reveal; ones
                        // loading from history land quietly.
                        if just_made(r.created) && !self.reduced_motion.get() {
                            tx.animated();
                        }
                        self.learn_dimensions(&result_id, full.or(image.size()));
                        self.cache_image(result_id, image);
                    }
                }
                WorkerMessage::Socket(ev) => match ev {
                    SocketEvent::Session(id) => {
                        // Some servers assign their own session despite the URL clientId.
                        self.client_id = id;
                        msg_changed = false;
                    }
                    SocketEvent::Executing {
                        prompt_id: Some(id),
                        node_id: None,
                    } if self.queue.iter().any(|j| j.prompt_id == id) => {
                        // A trailing null node also follows errors and interruptions.
                        // Let history decide if the actual terminal event was missed.
                        self.fetch_prompt_history(id);
                        msg_changed = false;
                    }
                    SocketEvent::Connection { state, message } => {
                        let prev_conn = self.connection;
                        let prev_banner = self.status_banner.clone();
                        if !(self.connection == ConnectionState::Disconnected
                            && state == ConnectionState::Connecting)
                        {
                            let was = self.connection;
                            self.connection = state;
                            if matches!(state, ConnectionState::Disconnected | ConnectionState::Denied) {
                                self.end_generate_forever("the connection to ComfyUI dropped.");
                            }
                            if state == ConnectionState::Connected {
                                self.reconnect_at = None;
                                self.status_banner = None;
                                if was != ConnectionState::Connected {
                                    self.queue_watch.failures = 0;
                                    self.queue_watch.next_check = Some(now);
                                }
                            }
                        }
                        if let Some(m) = message {
                            self.status_banner = Some(m);
                        }
                        msg_changed =
                            self.connection != prev_conn || self.status_banner != prev_banner;
                    }
                    SocketEvent::Preview { bytes, .. } => {
                        latest_preview = Some(bytes);
                        msg_changed = false;
                    }
                    ev @ (SocketEvent::ExecutionStart { .. }
                    | SocketEvent::Executing { .. }
                    | SocketEvent::Progress { .. }
                    | SocketEvent::ExecutionSuccess { .. }
                    | SocketEvent::ExecutionError { .. }
                    | SocketEvent::ExecutionInterrupted { .. }) => {
                        let terminal = matches!(
                            ev,
                            SocketEvent::ExecutionSuccess { .. }
                                | SocketEvent::ExecutionError { .. }
                                | SocketEvent::ExecutionInterrupted { .. }
                        );
                        msg_changed = self.route_job_event(ev, now);
                        if msg_changed {
                            self.queue_watch.last_ws_event = Some(now);
                            if terminal {
                                latest_preview = None;
                            }
                        }
                    }
                    SocketEvent::StatusChanged => {
                        msg_changed = false;
                    }
                },
                WorkerMessage::ServiceStatus { request, result }
                    if request == self.service_request =>
                {
                    let windows_action = self.windows_service_action.take();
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
                            match (windows_action, state_str.as_str()) {
                                (Some("start" | "restart"), "active")
                                    if self.service_profile_edits_match() =>
                                {
                                    self.connect_live_server();
                                }
                                (Some("stop"), "inactive") => {
                                    self.connection_gen =
                                        self.connection_gen.wrapping_add(1).max(1);
                                    if let Some(old) = self.socket_task.take() {
                                        old.abort();
                                    }
                                    self.workflow_sync_active = false;
                                    self.workflow_sync_baseline = None;
                                    self.connection = ConnectionState::Disconnected;
                                    self.end_generate_forever("ComfyUI was stopped.");
                                    self.status_banner = Some("ComfyUI stopped.".into());
                                }
                                _ => {}
                            }
                        }
                        Err(err) => self.service_failed(err),
                    }
                }
                WorkerMessage::LauncherFailed { request, error }
                    if request == self.service_request && self.retry_until.is_some() =>
                {
                    self.service_failed(error);
                }
                WorkerMessage::ServiceStatus { .. } | WorkerMessage::LauncherFailed { .. } => {
                    msg_changed = false;
                }
                WorkerMessage::SavedMessage(msg) => {
                    self.push_toast(NoticeTone::Success, msg, None);
                }
                WorkerMessage::WorkflowSaved {
                    workflow_id,
                    message,
                    baseline,
                    patched_original,
                } => {
                    self.push_toast(NoticeTone::Success, message, None);
                    if let Some(slot) = self.workflows.iter_mut().find(|w| w.id == workflow_id) {
                        slot.original = Some(patched_original);
                        slot.synced_hash = baseline.synced_hash.clone();
                        slot.server_revision = baseline.server_revision.clone();
                        let key = Self::baseline_key(slot);
                        self.saved_baselines.insert(key.clone(), baseline);
                        // The saved draft is the baseline now, so no stash for
                        // this workflow may resurrect the pre-save edits.
                        self.stashed_drafts.remove(&key);
                        self.draft_revision = self.draft_revision.wrapping_add(1);
                        if self.active_workflow_id == workflow_id {
                            self.snapshot_active_draft();
                        }
                    }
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
            changed |= msg_changed;
        }
        // Previews carry no prompt id; decode only the newest frame in the batch,
        // and only while a job of ours is running in a visible window.
        if let Some(bytes) = latest_preview
            && self.live_preview
            && self.window_visible
            && self.queue.iter().any(|j| j.running())
            && let Some(cache) = &self.image_cache
        {
            self.live_preview_image = Some(cache.load(bytes));
            changed = true;
        }

        self.watch_queue(now, tx);
        changed |= self.refill_visible_assets(now, tx);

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
                                // An upscaled Create run comes back at its finished size.
                                ActionKind::Create => {
                                    let k = match comfy_core::finish::finish_of(&job.prompt) {
                                        comfy_core::finish::Finish::Upscale => 4,
                                        comfy_core::finish::Finish::Refine => 2,
                                        comfy_core::finish::Finish::Off => 1,
                                    };
                                    (k > 1)
                                        .then_some(comfy_core::types::Dimensions {
                                            width: 1024 * k,
                                            height: 1024 * k,
                                        })
                                        .or(dims)
                                }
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

                        if !self.queue.is_empty() {
                            self.start_next_demo_job(now);
                            tx.wake_after(std::time::Duration::from_millis(80));
                        } else if self.auto_queue {
                            self.demo_next_tick = None;
                            self.run_phase = ActiveRunPhase::Done {
                                duration_secs: duration,
                            };
                            // Same typing pause as the live path (brief 4.3, B10).
                            self.auto_finished_at = now;
                            tx.wake_after(std::time::Duration::from_millis(50));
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

        // Generate forever: start the next run once the typing pause passes. If the
        // next run cannot start, Auto turns off with the reason (brief 4.3) instead
        // of staying on with nothing queued.
        if let Some(due) = self.auto_due() {
            if now >= due {
                if let Some(reason) = self.run_disabled() {
                    let why = format!("{reason}.");
                    self.auto_finished_at = -1.0;
                    self.end_generate_forever(&why);
                    changed = true;
                } else {
                    self.auto_finished_at = -1.0;
                    self.generate(now);
                    if self.queue.is_empty() && self.auto_queue {
                        self.end_generate_forever("A source image is still uploading.");
                    }
                    changed = true;
                }
            } else {
                tx.wake_after(Duration::from_secs_f64((due - now).max(0.05)));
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
            self.status_banner =
                Some("ComfyUI didn't start within two minutes. Check its console.".into());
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

        // "Your prompt" is kept a second after typing pauses, so a restart keeps it
        // even when nothing else committed the field.
        if self.draft_revision != self.your_prompt_rev
            && self.your_prompt.as_deref() != Some(self.prompt_edit.text.as_str())
        {
            let due = self.last_draft_edit_at + 1.0;
            if self.last_draft_edit_at >= 0.0 && now < due {
                tx.wake_after(Duration::from_millis(((due - now).max(0.05) * 1000.0) as u64));
            } else {
                self.your_prompt_rev = self.draft_revision;
                if self.active_split().is_some() {
                    self.sync_prompt_edits_to_workflow();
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
                    || old.single_view != self.single_view
                    || old.finishes != self.finishes
                    || old.your_prompt != self.your_prompt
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

        if self.sheet_active() && !self.sheet.full {
            changed |= self.sheet.reconcile(&self.prompt_edit.text);
        }
        changed
    }
}

#[derive(Default)]
pub struct ServerWorkflowSync {
    pub(crate) workflows: Vec<Workflow>,
    pub(crate) covers: ComparisonCovers,
    listed: HashSet<String>,
    complete_dirs: HashSet<&'static str>,
    incomplete: bool,
}

pub(crate) fn import_server_workflow(
    raw: &Value,
    relative: &str,
    defs: &NodeDefinitions,
    server: &str,
) -> Result<Workflow, String> {
    let mut wf = import_workflow(raw, relative, defs, WorkflowSource::Server, Some(server.into()))?;
    let path = format!("{WORKFLOW_DIR}/{relative}");
    wf.id = format!("workflow:{server}:{path}");
    wf.server_file = Some(path);
    wf.server_revision = comfy_core::saved_state::saved_state_signature(raw).ok();
    wf.synced_hash = hash_workflow_state(&wf).ok();
    Ok(wf)
}

#[derive(Default)]
struct WorkflowFilter {
    show_all: bool,
    keep: HashSet<String>,
}

// Match the old pack entries by relative path. New files and copies in other
// folders stay discoverable, including the optimized versions of these graphs.
fn archived_workflow(relative: &str) -> bool {
    let path = relative.to_ascii_lowercase();
    path.split('/').any(|part| part == "archive")
        || matches!(
            path.as_str(),
            "characterbase/40-base-sheet.json"
                | "characterbase/41-base-dress.json"
                | "characterbase/42-base-ink.json"
                | "characterbase/43-base-sheet-ink.json"
                | "characterbase/44-draw-ink.json"
                | "characterbase/45-draw.json"
                | "studioart/02-role-identity.json"
                | "studioart/04-role-pose.json"
                | "studioart/05-animaedit.json"
                | "studioart/07-anima-artists.json"
                | "studioart/08-preview.json"
                | "studioart/09a-day.json"
                | "studioart/09b-dusk.json"
                | "studioart/09c-night.json"
                | "studioart/09d-cutout.json"
                | "studioart/09e-expression.json"
                | "studioart/10-base-merge.json"
                | "studioart/11-base-mel.json"
                | "studioart/12-animaedit-colour.json"
                | "studioart/13-animaedit-tamed.json"
                | "studioart/14-animaedit-moss.json"
                | "studioart/15-animaedit-krea.json"
                | "studioart/17-moss-diives.json"
                | "studioart/18-diving-diives-ixy.json"
                | "studioart/19-krea-route.json"
                | "studioart/20-diives-mel-body.json"
                | "studioart/23-animaedit-moss-fast.json"
                | "studioart/36-krea-mado-test-2.json"
        )
}

async fn fetch_server_workflows(
    client: &Arc<ComfyClient>,
    server: &str,
    defs: &NodeDefinitions,
    previous: ComparisonCovers,
    filter: WorkflowFilter,
) -> ServerWorkflowSync {
    // The optional file shares the workflow sync's connection generation. A slow
    // or missing file must not turn an otherwise successful sync into an error.
    let covers = async {
        let route = userdata_route("comfy-studio/workflow-covers.json", None);
        let request = client.fetch_text(server, &route);
        let Ok(Ok(Some(text))) = tokio::time::timeout(Duration::from_secs(5), request).await else {
            return ComparisonCovers::default();
        };
        let server = server.to_owned();
        tokio::task::spawn_blocking(move || ComparisonCovers::decode(&server, &text, previous))
            .await
            .unwrap_or_default()
    };
    let (mut sync, covers) = tokio::join!(fetch_workflow_files(client, server, defs, filter), covers);
    sync.covers = covers;
    sync
}

async fn fetch_workflow_files(
    client: &Arc<ComfyClient>,
    server: &str,
    defs: &NodeDefinitions,
    filter: WorkflowFilter,
) -> ServerWorkflowSync {
    let list_dir = |dir: &'static str| {
        let route = format!(
            "/userdata?dir={}&recurse=true",
            comfy_core::server_files::percent_encode_component(dir),
        );
        async move {
            let res = match client.request_json(server, &route, "GET", None).await {
                Ok(Value::Array(files)) => Ok(files),
                Err(error)
                    if serde_json::from_str::<Value>(&error)
                        .ok()
                        .is_some_and(|v| v["status"] == 404) =>
                {
                    Ok(Vec::new())
                }
                _ => Err(()),
            };
            (dir, res)
        }
    };
    let (wf_list, recipe_list) = tokio::join!(list_dir(WORKFLOW_DIR), list_dir(RECIPE_DIR));

    let mut sync = ServerWorkflowSync::default();
    let mut to_fetch: Vec<(usize, &'static str, String, String, String)> = Vec::new();
    for (dir, listing) in [wf_list, recipe_list] {
        let Ok(files) = listing else {
            sync.incomplete = true;
            continue;
        };
        let prefix = format!("{dir}/");
        let mut complete = true;
        for entry in &files {
            let Some(name) = entry
                .as_str()
                .or_else(|| entry.get("path").and_then(Value::as_str))
            else {
                complete = false;
                continue;
            };
            let normalized = name.replace('\\', "/");
            let relative = normalized.trim_start_matches('/');
            let relative = relative.strip_prefix(&prefix).unwrap_or(relative);
            if !relative.ends_with(".json") {
                continue;
            }
            let path = format!("{dir}/{relative}");
            if dir == WORKFLOW_DIR && !filter.show_all && archived_workflow(relative)
                && !filter.keep.contains(&format!("workflow:{server}:{path}"))
            {
                continue;
            }
            if !sync.listed.insert(path.clone()) {
                continue;
            }
            let route = userdata_route(&path, None);
            let order = to_fetch.len();
            to_fetch.push((order, dir, relative.to_owned(), path, route));
        }
        if complete {
            sync.complete_dirs.insert(dir);
        } else {
            sync.incomplete = true;
        }
    }

    let sem = Arc::new(tokio::sync::Semaphore::new(6));
    let mut set = tokio::task::JoinSet::new();
    for (order, dir, relative, path, route) in to_fetch {
        let sem = Arc::clone(&sem);
        let client = Arc::clone(client);
        let server = server.to_owned();
        set.spawn(async move {
            let _permit = sem.acquire_owned().await;
            let raw = client.request_json(&server, &route, "GET", None).await.ok();
            (order, dir, relative, path, raw)
        });
    }

    let mut fetched = Vec::new();
    while let Some(res) = set.join_next().await {
        if let Ok(item) = res {
            fetched.push(item);
        } else {
            sync.incomplete = true;
        }
    }
    fetched.sort_unstable_by_key(|(order, _, _, _, _)| *order);

    for (_, dir, relative, path, raw) in fetched {
        let Some(raw) = raw else {
            sync.incomplete = true;
            continue;
        };
        if dir == RECIPE_DIR {
            // This directory may also hold JSON files that are not recipes.
            if let Some(wf) = workflow_from_recipe(&raw, &path, server) {
                sync.workflows.push(wf);
            }
        } else if let Ok(wf) = import_server_workflow(&raw, &relative, defs, server) {
            if !filter.show_all && !filter.keep.contains(&wf.id) && !defs.is_empty()
                && (!missing_nodes(&wf.prompt, defs).is_empty()
                    || !comfy_core::workflows::missing_models(&wf.prompt, defs).is_empty())
            {
                sync.listed.remove(&path);
                continue;
            }
            sync.workflows.push(wf);
        } else {
            sync.incomplete = true;
        }
    }
    sync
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
    fn finish_queue_job_drops_by_prompt_id_only() {
        let mut app = StudioApp::init_with_settings(AppSettings::default());
        app.queue = vec![
            QueuedJob {
                prompt_id: "p1".into(),
                workflow_name: "WF".into(),
                summary: "one".into(),
                state: JobState::Running {
                    step: 0,
                    max: 0,
                    node: None,
                },
                ..Default::default()
            },
            QueuedJob {
                prompt_id: "p2".into(),
                workflow_name: "WF".into(),
                summary: "two".into(),
                state: JobState::Queued,
                ..Default::default()
            },
            QueuedJob {
                prompt_id: "p3".into(),
                workflow_name: "WF".into(),
                summary: "three".into(),
                state: JobState::Queued,
                ..Default::default()
            },
        ];

        // Drop the middle job by prompt id (out-of-order completion or error).
        app.finish_queue_job(Some("p2"));
        assert_eq!(app.queue.len(), 2);
        assert!(app.queue[0].running());
        assert_eq!(app.queue[1].prompt_id, "p3");

        // Finishing the running job does not make the next one "running": only the
        // server's execution_start does that.
        app.finish_queue_job(Some("p1"));
        assert_eq!(app.queue.len(), 1);
        assert!(!app.queue[0].running());
    }

    fn live_app_with(ids: &[&str]) -> StudioApp {
        let mut app = StudioApp::init_with_settings(AppSettings::default());
        app.demo_mode = false;
        app.queue = ids
            .iter()
            .map(|id| QueuedJob {
                prompt_id: (*id).into(),
                workflow_name: "WF".into(),
                ..Default::default()
            })
            .collect();
        app
    }

    #[test]
    fn live_generate_recovers_without_socket_or_reconnect() {
        generate_fixture(false);
    }

    #[test]
    fn live_generate_handles_assigned_ids_and_success_before_history() {
        generate_fixture(true);
    }

    fn generate_fixture(early_success: bool) {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let mut app = StudioApp::init();
        app.demo_mode = false;
        app.last_demo_mode = false;
        app.connection = ConnectionState::Connected;
        app.profile.url = format!("http://{}", listener.local_addr().unwrap());
        app.definitions.clear();
        app.client = Some(Arc::new(ComfyClient::new().unwrap()));
        app.tokio_rt = Some(Arc::new(tokio::runtime::Runtime::new().unwrap()));
        let (tx, rx) = mpsc::channel();
        app.tx = Some(tx);
        app.rx = Some(rx);
        app.waker = Some(Arc::new(|| {}));
        let before = app.results.len();
        let epoch = app.connection_gen;
        let mut ui = rune::Tx::default();
        let sender = app.tx.clone().unwrap();
        if early_success {
            sender
                .send(WorkerMessage::Socket(SocketEvent::Session(
                    "assigned".into(),
                )))
                .unwrap();
            app.poll(0.0, &mut ui);
            assert_eq!(app.client_id, "assigned");
        }
        app.generate(0.0);
        assert_eq!(app.queue.len(), 1);
        assert_eq!(app.queue[0].state, JobState::Queued);
        let requested = app.queue[0].prompt_id.clone();
        let id = if early_success {
            "server-id".to_owned()
        } else {
            requested.clone()
        };
        let expected = id.clone();
        let client_id = app.client_id.clone();
        let server = std::thread::spawn(move || {
            let mut payload = Value::Null;
            let mut snapshots = 0;
            let mut reads = 0;
            for incoming in listener.incoming() {
                let mut stream = incoming.unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut request = String::new();
                reader.read_line(&mut request).unwrap();
                let mut size = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        size = n.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; size];
                reader.read_exact(&mut body).unwrap();
                let response = match request.split_whitespace().nth(1).unwrap() {
                    "/prompt" => {
                        assert!(payload.is_null(), "duplicate submission");
                        payload = serde_json::from_slice(&body).unwrap();
                        assert_eq!(payload["prompt_id"], requested);
                        assert_eq!(payload["client_id"], client_id);
                        let nodes = payload["prompt"].as_object().unwrap();
                        assert!(nodes.values().any(|n| n["class_type"] == "PreviewImage"));
                        assert!(nodes.values().all(|n| n["class_type"] != "SaveImage"));
                        json!({"prompt_id": id})
                    }
                    "/queue" => {
                        snapshots += 1;
                        let running = if snapshots == 1 {
                            &id
                        } else {
                            "another-client"
                        };
                        json!({"queue_running": [[1, running]], "queue_pending": []})
                    }
                    path if path == format!("/history/{id}") => {
                        reads += 1;
                        if reads == 1 {
                            if early_success {
                                json!({(id.clone()): {"status":{"completed":false},"outputs":{}}})
                            } else {
                                json!({})
                            }
                        } else {
                            json!({(id.clone()): {
                                "prompt": [1, id, payload["prompt"], payload["extra_data"]],
                                "outputs": {"9": {"images": [
                                    {"filename":"new.png","type":"output","subfolder":""}
                                ]}},
                                "status": {"status_str":"success","completed":true}
                            }})
                        }
                    }
                    "/system_stats" => json!({}),
                    path => panic!("unexpected request {path}"),
                }
                .to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
                    response.len()
                )
                .unwrap();
                if reads == 2 {
                    break;
                }
            }
            assert_eq!(snapshots, if early_success { 0 } else { 2 });
        });
        let mut running = false;
        for tick in 1..=300 {
            let now = tick as f64 * 0.1;
            app.poll(now, &mut ui);
            if early_success && !running && app.queue[0].prompt_id == expected {
                sender
                    .send(WorkerMessage::Socket(SocketEvent::Progress {
                        prompt_id: Some(expected.clone()),
                        node_id: Some("3".into()),
                        value: 4,
                        max: 8,
                    }))
                    .unwrap();
                app.poll(now, &mut ui);
                assert_eq!(app.queue[0].state.progress(), Some(0.5));
                for _ in 0..2 {
                    sender
                        .send(WorkerMessage::Socket(SocketEvent::ExecutionSuccess {
                            prompt_id: Some(expected.clone()),
                        }))
                        .unwrap();
                }
            }
            running |= app.queue.iter().any(QueuedJob::running);
            if app.results.len() > before {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            running,
            "never left Queued: {:?}",
            app.queue.first().map(|j| &j.state)
        );
        assert!(app.queue.is_empty());
        assert!(matches!(app.run_phase, ActiveRunPhase::Done { .. }));
        assert_eq!(app.connection_gen, epoch);
        assert_eq!(app.results.len(), before + 1);
        let result = &app.results[0];
        assert_eq!(result.prompt_id, expected);
        assert_eq!(result.asset.filename, "new.png");
        assert_eq!(app.selected_result_id.as_ref(), Some(&result.id));
        assert!(app.feed_results().any(|r| r.id == result.id));
        server.join().unwrap();
        app.poll(100.0, &mut ui);
        assert!(app.queue_watch.next_check.is_none());
        assert!(!app.queue_watch.snapshot_pending);
        assert!(app.queue_watch.fetching.is_empty());
    }

    #[test]
    fn history_distinguishes_terminal_failures_interrupts_and_outputless_success() {
        let entry = json!({"outputs":{}, "status":{
            "completed":false, "status_str":"error",
            "messages":[["execution_interrupted",{}]]
        }});
        assert!(matches!(
            history_terminal("a", &entry),
            Some(SocketEvent::ExecutionInterrupted { .. })
        ));
        let entry = json!({"status":{"messages":[
            ["execution_error",{"exception_message":"out of memory"}]
        ]}});
        let mut app = live_app_with(&["a", "b"]);
        app.auto_queue = true;
        app.route_job_event(history_terminal("a", &entry).unwrap(), 1.0);
        assert!(!app.auto_queue);
        assert!(app.settled[0].failure().is_some());
        assert_eq!(app.queue[0].prompt_id, "b");
        let entry = json!({"outputs":{}, "status":{"completed":true}});
        app.route_job_event(history_terminal("b", &entry).unwrap(), 2.0);
        assert!(app.queue.is_empty());
    }

    #[test]
    fn stale_queue_snapshot_cannot_reset_progress_or_finish_a_newer_job() {
        let mut app = live_app_with(&["running", "newer"]);
        app.connection = ConnectionState::Connected;
        let (sender, receiver) = mpsc::channel();
        app.rx = Some(receiver);
        sender
            .send(WorkerMessage::HistoryMissing {
                id: "running".into(),
                confirmed: true,
            })
            .unwrap();
        sender
            .send(WorkerMessage::Socket(SocketEvent::Progress {
                prompt_id: Some("running".into()),
                value: 3,
                max: 4,
                node_id: None,
            }))
            .unwrap();
        sender
            .send(WorkerMessage::QueueSnapshot(
                vec!["running".into()],
                Ok(ServerQueue {
                    pending: vec!["running".into()],
                    running: vec!["newer".into(), "foreign".into()],
                }),
            ))
            .unwrap();
        app.poll(1.0, &mut rune::Tx::default());
        assert_eq!(app.queue.len(), 2);
        assert_eq!(app.queue[0].state.progress(), Some(0.75));
        assert_eq!(app.queue[1].state, JobState::Queued);
        assert!(app.queue_watch.missing.is_empty());
    }

    #[test]
    fn queue_watch_backs_off_on_errors_and_relaxes_when_ws_is_healthy() {
        let mut app = live_app_with(&["running"]);
        app.connection = ConnectionState::Connected;
        let (sender, receiver) = mpsc::channel();
        app.rx = Some(receiver);

        // Consecutive /queue failures back off exponentially (4, 8, 15 s).
        sender
            .send(WorkerMessage::QueueSnapshot(
                vec!["running".into()],
                Err("timeout".into()),
            ))
            .unwrap();
        app.poll(10.0, &mut rune::Tx::default());
        assert_eq!(app.queue_watch.failures, 1);
        assert_eq!(app.queue_watch.next_check, Some(14.0));

        sender
            .send(WorkerMessage::QueueSnapshot(
                vec!["running".into()],
                Err("timeout".into()),
            ))
            .unwrap();
        app.poll(14.0, &mut rune::Tx::default());
        assert_eq!(app.queue_watch.failures, 2);
        assert_eq!(app.queue_watch.next_check, Some(22.0));

        sender
            .send(WorkerMessage::QueueSnapshot(
                vec!["running".into()],
                Err("timeout".into()),
            ))
            .unwrap();
        app.poll(22.0, &mut rune::Tx::default());
        assert_eq!(app.queue_watch.failures, 3);
        assert_eq!(app.queue_watch.next_check, Some(37.0));

        // A live WS progress event + healthy snapshot resets failures and relaxes to 6 s.
        sender
            .send(WorkerMessage::Socket(SocketEvent::Progress {
                prompt_id: Some("running".into()),
                value: 2,
                max: 8,
                node_id: None,
            }))
            .unwrap();
        sender
            .send(WorkerMessage::QueueSnapshot(
                vec!["running".into()],
                Ok(ServerQueue {
                    running: vec!["running".into()],
                    pending: vec![],
                }),
            ))
            .unwrap();
        app.poll(40.0, &mut rune::Tx::default());
        assert_eq!(app.queue_watch.failures, 0);
        assert_eq!(app.queue_watch.next_check, Some(46.0));
    }

    #[test]
    fn a_finished_run_never_flips_back_to_running() {
        let mut app = live_app_with(&["a"]);
        app.route_job_event(
            SocketEvent::ExecutionStart {
                prompt_id: "a".into(),
            },
            1.0,
        );
        assert!(matches!(app.run_phase, ActiveRunPhase::Running { .. }));
        app.route_job_event(
            SocketEvent::ExecutionSuccess {
                prompt_id: Some("a".into()),
            },
            2.0,
        );
        app.route_job_event(
            SocketEvent::Executing {
                prompt_id: Some("a".into()),
                node_id: None,
            },
            2.1,
        );
        assert!(app.queue.is_empty());
        assert!(
            matches!(app.run_phase, ActiveRunPhase::Done { .. }),
            "{:?}",
            app.run_phase
        );
    }

    #[test]
    fn another_clients_prompt_changes_nothing() {
        let mut app = live_app_with(&["ours"]);
        app.route_job_event(
            SocketEvent::ExecutionStart {
                prompt_id: "theirs".into(),
            },
            1.0,
        );
        app.route_job_event(
            SocketEvent::ExecutionError {
                prompt_id: Some("theirs".into()),
                node_id: None,
                node_type: None,
                exception_type: None,
                message: "boom".into(),
            },
            1.5,
        );
        assert!(matches!(app.run_phase, ActiveRunPhase::Idle));
        assert!(app.settled.is_empty());
        assert_eq!(app.queue[0].state, JobState::Queued);
    }

    #[test]
    fn a_failed_run_stays_on_the_feed_until_dismissed() {
        let mut app = live_app_with(&["a", "b"]);
        app.route_job_event(
            SocketEvent::ExecutionStart {
                prompt_id: "a".into(),
            },
            1.0,
        );
        app.route_job_event(
            SocketEvent::ExecutionError {
                prompt_id: Some("a".into()),
                node_id: Some("8".into()),
                node_type: Some("VAEDecode".into()),
                exception_type: Some("torch.OutOfMemoryError".into()),
                message: "CUDA out of memory.".into(),
            },
            2.0,
        );
        assert_eq!(app.queue.len(), 1);
        assert_eq!(app.settled.len(), 1);
        assert_eq!(
            app.settled[0].failure().unwrap().title,
            "Ran out of GPU memory"
        );
        assert!(app.status_banner.is_none(), "no raw banner");
        app.dismiss_settled("a");
        assert!(app.settled.is_empty());
    }

    #[test]
    fn stopping_one_job_leaves_the_others_queued() {
        let mut app = live_app_with(&["a", "b", "c"]);
        app.route_job_event(
            SocketEvent::ExecutionStart {
                prompt_id: "a".into(),
            },
            1.0,
        );
        app.cancel_queue_job("b");
        assert_eq!(
            app.queue
                .iter()
                .map(|j| j.prompt_id.as_str())
                .collect::<Vec<_>>(),
            ["a", "c"]
        );
        app.cancel_queue_job("a");
        assert_eq!(app.queue.len(), 1);
        assert_eq!(app.settled[0].state, JobState::Cancelled);
        // The server's own interrupted message for it is then a no-op.
        app.route_job_event(
            SocketEvent::ExecutionInterrupted {
                prompt_id: Some("a".into()),
            },
            2.0,
        );
        assert_eq!(app.settled.len(), 1);
    }

    #[test]
    fn a_submit_error_becomes_a_readable_failure_tile() {
        let mut app = live_app_with(&["a"]);
        app.queue[0].prompt = serde_json::from_value(json!({
            "4": {"class_type": "CheckpointLoaderSimple", "inputs": {}, "_meta": {"title": "Load Checkpoint"}}
        }))
        .unwrap();
        let (tx, rx) = mpsc::channel();
        app.rx = Some(rx);
        tx.send(WorkerMessage::PromptSubmitFailed {
            prompt_id: "a".into(),
            message: json!({"node_errors": {"4": {"errors": [{"message": "Value not in list", "details": "ckpt_name: 'x' not in []"}], "class_type": "CheckpointLoaderSimple"}}}).to_string(),
        })
        .unwrap();
        let mut rt = rune::Tx::default();
        app.poll(1.0, &mut rt);
        assert!(app.queue.is_empty());
        assert_eq!(
            app.settled[0].failure().unwrap().title,
            "No models in checkpoints on the server"
        );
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
        app.panel_viewer = false;
        app.palette_open = true;
        app.settings_open = true;
        app.save_dialog_open = true;
        app.shortcut_sheet_open = true;
        app.rename_tab_id = Some("wf1".into());
        app.delete_confirm_id = Some("r2".into());
        app.service_confirm_action = Some("stop");
        app.sidebar.set_open(true);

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
        assert!(app.compare_view.is_none() && app.viewer_fullscreen);
        assert!(app.dismiss_top_overlay());
        assert!(!app.generate_menu_open && app.queue_popover_open);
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

    fn seeds_of(prompt: &Prompt) -> Vec<u64> {
        prompt
            .values()
            .filter_map(|n| n.inputs.get("seed").or_else(|| n.inputs.get("noise_seed")))
            .filter_map(|v| v.as_u64())
            .collect()
    }

    fn steps_of(prompt: &Prompt) -> Vec<u64> {
        prompt
            .values()
            .filter_map(|n| n.inputs.get("steps"))
            .filter_map(|v| v.as_u64())
            .collect()
    }

    #[test]
    fn switching_model_keeps_what_you_typed() {
        let mut app = StudioApp::init();
        app.select_workflow("starter-sdxl");
        app.prompt_edit.replace_text("a lighthouse in fog");
        app.sync_prompt_edits_to_workflow();
        app.switch_workflow_keeping_prompt("starter-anima");
        assert_eq!(app.active_workflow_id, "starter-anima");
        assert_eq!(app.prompt_edit.text, "a lighthouse in fog");
        let wf = app.active_workflow().unwrap();
        assert_eq!(prompt_text(&wf.prompt), "a lighthouse in fog");
        // And back again, still yours.
        app.switch_workflow_keeping_prompt("starter-sdxl");
        assert_eq!(app.prompt_edit.text, "a lighthouse in fog");
    }

    /// Gives a workflow its own head and subject, as a saved workflow on a server has: the
    /// text is both its prompt and its stored template.
    fn own_prompt(app: &mut StudioApp, id: &str, text: &str) {
        app.select_workflow(id);
        app.prompt_edit.replace_text(text);
        app.sync_prompt_edits_to_workflow();
        let wf = app.workflows.iter().find(|w| w.id == id).unwrap();
        app.prompt_templates.insert(id.into(), PromptTemplate::of(&wf.prompt));
    }

    /// Two style workflows with the two-part prompt, as the workflow pack ships them.
    fn two_part_app() -> StudioApp {
        let mut app = StudioApp::init();
        for (id, style) in [("mel", "@mel, masterpiece"), ("moss", "by moss, by diives")] {
            let wf = comfy_core::workflows::split_prompt_example(id, style, "1girl, solo, full body, standing");
            app.capture_baseline(&wf);
            app.workflows.push(wf);
        }
        app
    }

    fn split_of(app: &StudioApp, id: &str) -> comfy_core::workflows::SplitPrompt {
        let wf = app.workflows.iter().find(|w| w.id == id).unwrap();
        comfy_core::workflows::split_prompt(&wf.prompt).unwrap()
    }

    #[test]
    fn your_prompt_follows_style_switches_and_style_resets() {
        let mut app = two_part_app();
        app.pick_workflow("mel");
        assert_eq!(app.prompt_edit.text, "1girl, solo, full body, standing", "first visit shows the default");
        assert_eq!(app.style_edit.text, "@mel, masterpiece");
        assert_eq!(app.your_prompt, None, "an untouched default is not kept");

        app.prompt_edit.replace_text("rukia kuchiki, kimono, sitting");
        app.style_edit.replace_text("@mel, masterpiece, lineart");
        assert!(app.style_changed());
        app.pick_workflow("moss");
        assert_eq!(app.prompt_edit.text, "rukia kuchiki, kimono, sitting");
        assert_eq!(app.style_edit.text, "by moss, by diives");
        assert!(!app.style_changed());
        // The app fills the two values; the graph joins them.
        let moss = split_of(&app, "moss");
        assert_eq!(moss.yours, "rukia kuchiki, kimono, sitting");
        assert_eq!(moss.style, "by moss, by diives");

        // Back on @mel: the unsaved Style edit is gone, the prompt stays.
        app.pick_workflow("mel");
        assert_eq!(app.style_edit.text, "@mel, masterpiece");
        assert_eq!(app.prompt_edit.text, "rukia kuchiki, kimono, sitting");

        // Through a one-field workflow and back: still the same prompt.
        app.pick_workflow("starter-sdxl");
        assert!(app.active_split().is_none());
        assert_eq!(app.style_edit.text, "");
        app.pick_workflow("moss");
        assert_eq!(app.prompt_edit.text, "rukia kuchiki, kimono, sitting");

        // Reset puts the saved Style back.
        app.style_edit.replace_text("by moss");
        app.sync_prompt_edits_to_workflow();
        assert_eq!(split_of(&app, "moss").style, "by moss");
        app.reset_style();
        assert_eq!(app.style_edit.text, "by moss, by diives");
        assert_eq!(split_of(&app, "moss").style, "by moss, by diives");
    }

    #[test]
    fn a_saved_style_survives_the_switch() {
        let mut app = two_part_app();
        app.pick_workflow("mel");
        app.style_edit.replace_text("@mel, masterpiece, flat color");
        app.sync_prompt_edits_to_workflow();
        // Saving makes the edited graph the workflow's saved copy.
        let wf = app.active_workflow().unwrap().clone();
        app.capture_baseline(&wf);
        app.pick_workflow("moss");
        app.pick_workflow("mel");
        assert_eq!(app.style_edit.text, "@mel, masterpiece, flat color");
        assert!(!app.style_changed());
    }

    #[test]
    fn your_prompt_persists_across_restarts() {
        let mut app = two_part_app();
        app.pick_workflow("mel");
        app.prompt_edit.replace_text("makima, suit, office");
        // Typing alone commits it after a pause, with no switch or run.
        crate::composer::tags_follow_typing_pub(&mut app);
        app.last_draft_edit_at = 0.0;
        let mut tx = rune::Tx::default();
        app.poll(5.0, &mut tx);
        assert_eq!(app.your_prompt.as_deref(), Some("makima, suit, office"));
        let snap = app.settings_snapshot();
        assert_eq!(snap.your_prompt.as_deref(), Some("makima, suit, office"));
        let back: AppSettings = serde_json::from_str(&serde_json::to_string(&snap).unwrap()).unwrap();

        let mut next = StudioApp::init_with_settings(back);
        for (id, style) in [("mel", "@mel, masterpiece"), ("moss", "by moss, by diives")] {
            let wf = comfy_core::workflows::split_prompt_example(id, style, "1girl, solo, full body, standing");
            next.capture_baseline(&wf);
            next.workflows.push(wf);
        }
        next.pick_workflow("moss");
        assert_eq!(next.prompt_edit.text, "makima, suit, office");
        // Older settings files without the field still load.
        let legacy: AppSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.your_prompt, None);
    }

    #[test]
    fn a_workflow_without_the_pair_keeps_its_one_prompt() {
        let mut app = two_part_app();
        app.pick_workflow("mel");
        app.prompt_edit.replace_text("rukia kuchiki, kimono");
        app.pick_workflow("starter-sdxl");
        // The one-field workflow loads as it always has.
        let sdxl = app.workflows.iter().find(|w| w.id == "starter-sdxl").unwrap();
        assert_eq!(app.prompt_edit.text, prompt_text(&sdxl.prompt));
        assert!(!app.style_changed());
        // Its LoRA triggers and prompt behave as before: nothing is split.
        app.prompt_edit.replace_text("a lighthouse");
        app.sync_prompt_edits_to_workflow();
        assert_eq!(prompt_text(&app.active_workflow().unwrap().prompt), "a lighthouse");
        assert_eq!(app.your_prompt.as_deref(), Some("rukia kuchiki, kimono"), "one-field typing is not Your prompt");
    }

    #[test]
    fn reuse_brings_back_both_parts_of_a_two_part_take() {
        let mut app = two_part_app();
        app.pick_workflow("mel");
        app.prompt_edit.replace_text("makima, suit");
        app.style_edit.replace_text("@mel, masterpiece, sketch");
        app.sync_prompt_edits_to_workflow();
        let mut take = app
            .results
            .iter()
            .find(|r| !r.prompt.is_empty() && r.action == ActionKind::Create)
            .map(|r| (**r).clone())
            .unwrap();
        take.id = "split-take".into();
        take.prompt_id = "split-take".into();
        take.parent = None;
        take.workflow = "mel".into();
        take.prompt = app.active_workflow().unwrap().prompt.clone();
        app.results.insert(0, take.into());

        app.pick_workflow("moss");
        app.prompt_edit.replace_text("rukia, kimono");
        app.reuse_result_all("split-take");
        assert_eq!(app.active_workflow_id, "mel");
        assert_eq!(app.prompt_edit.text, "makima, suit");
        assert_eq!(app.style_edit.text, "@mel, masterpiece, sketch");
        let mel = split_of(&app, "mel");
        assert_eq!((mel.yours.as_str(), mel.style.as_str()), ("makima, suit", "@mel, masterpiece, sketch"));
        // The reused prompt is the person's prompt from here on.
        app.pick_workflow("moss");
        assert_eq!(app.prompt_edit.text, "makima, suit");

        // A take without the pair falls back to the one-field prompt.
        let plain = app
            .results
            .iter()
            .find(|r| r.id != "split-take" && !r.prompt.is_empty() && r.action == ActionKind::Create)
            .cloned()
            .unwrap();
        app.reuse_result_prompt(&plain.id);
        assert_eq!(app.prompt_edit.text, prompt_text(&plain.prompt));
    }

    const ANIMA_OWN: &str = "masterpiece, best quality, safe, makima, red hair, office";
    const KREA_OWN: &str = "manga_sketch, full color illustration, vibrant colors, a castle";

    #[test]
    fn a_cleared_prompt_never_costs_the_target_its_head() {
        let mut app = StudioApp::init();
        own_prompt(&mut app, "starter-krea2-create", KREA_OWN);
        own_prompt(&mut app, "starter-anima", ANIMA_OWN);
        // Clear the prompt on Anima (Avoid still typed), switch to Krea 2.
        app.prompt_edit.replace_text("");
        app.negative_edit.replace_text("lowres");
        app.pick_workflow("starter-krea2-create");
        assert_eq!(app.prompt_edit.text, "manga_sketch, full color illustration, vibrant colors");
        // Type a subject and go back: Anima's head returns.
        app.prompt_edit.replace_text("manga_sketch, full color illustration, vibrant colors, a lighthouse");
        app.pick_workflow("starter-anima");
        assert_eq!(app.prompt_edit.text, "masterpiece, best quality, safe, a lighthouse");
        // And Krea 2 still has its head on the next visit.
        app.pick_workflow("starter-krea2-create");
        assert_eq!(app.prompt_edit.text, "manga_sketch, full color illustration, vibrant colors, a lighthouse");
        // Clearing the subject is an edit too: the loaded subject does not come
        // back on its own. (An untouched prompt is the one that loads as saved;
        // see `an_untouched_prompt_loads_the_destination_as_saved`.)
        app.prompt_edit.replace_text("");
        app.negative_edit.replace_text("");
        app.pick_workflow("starter-anima");
        assert_eq!(app.prompt_edit.text, "masterpiece, best quality, safe");
    }

    #[test]
    fn a_replaced_prompt_keeps_the_workflows_own_tags_and_can_be_restored() {
        let mut app = StudioApp::init();
        own_prompt(&mut app, "starter-krea2-create", KREA_OWN);
        own_prompt(&mut app, "starter-anima", ANIMA_OWN);
        // Replace Anima's prompt outright, switch away and back.
        app.prompt_edit.replace_text("a lighthouse");
        app.pick_workflow("starter-krea2-create");
        assert_eq!(app.prompt_edit.text, "manga_sketch, full color illustration, vibrant colors, a lighthouse");
        app.pick_workflow("starter-anima");
        assert_eq!(app.prompt_edit.text, "masterpiece, best quality, safe, a lighthouse");
        // "Use the workflow's prompt" brings back the original, not the draft.
        assert!(app.workflow_prompt_restore.is_some());
        app.run_toast_action(NoticeAction::UseWorkflowPrompt);
        assert_eq!(app.prompt_edit.text, ANIMA_OWN);
        assert_eq!(prompt_text(&app.active_workflow().unwrap().prompt), ANIMA_OWN);
        // The template itself never moved.
        assert_eq!(app.prompt_templates["starter-anima"].positive, ANIMA_OWN);
        assert_eq!(app.prompt_templates["starter-krea2-create"].positive, KREA_OWN);
    }

    #[test]
    fn switching_workflows_keeps_the_subject_and_swaps_the_trigger_tags() {
        let mut app = StudioApp::init();
        own_prompt(&mut app, "starter-krea2-create", "manga_sketch, full color illustration, vibrant colors, a castle");
        own_prompt(&mut app, "starter-sdxl", "a lighthouse");
        own_prompt(&mut app, "starter-anima", "masterpiece, best quality, safe, makima, red hair, office");
        // Edit the subject, so there is something of the person's to carry.
        app.prompt_edit.replace_text("masterpiece, best quality, safe, makima, red hair, rooftop");
        app.prompt_edit.focus = app.prompt_edit.text.len();
        app.prompt_edit.anchor = app.prompt_edit.focus;

        app.switch_workflow_keeping_prompt("starter-krea2-create");
        assert_eq!(app.active_workflow_id, "starter-krea2-create");
        assert_eq!(
            app.prompt_edit.text,
            "manga_sketch, full color illustration, vibrant colors, makima, red hair, rooftop"
        );
        assert_eq!(prompt_text(&app.active_workflow().unwrap().prompt), app.prompt_edit.text);
        assert_eq!(app.prompt_edit.focus, app.prompt_edit.text.len(), "the caret stays at the end");

        // A workflow with no head of its own runs the bare subject.
        app.switch_workflow_keeping_prompt("starter-sdxl");
        assert_eq!(app.prompt_edit.text, "makima, red hair, rooftop");

        // Back to the first workflow: its own head comes back with the subject.
        app.switch_workflow_keeping_prompt("starter-anima");
        assert_eq!(app.prompt_edit.text, "masterpiece, best quality, safe, makima, red hair, rooftop");
    }

    #[test]
    fn a_queued_run_keeps_its_prompt_when_the_workflow_changes() {
        let mut app = StudioApp::init();
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        own_prompt(&mut app, "starter-krea2-create", "manga_sketch, a castle");
        own_prompt(&mut app, "starter-anima", "masterpiece, safe, makima");
        app.generate(0.0);
        assert!(!app.queue.is_empty());
        let queued: Vec<_> = app.queue.iter().map(|j| (j.prompt_id.clone(), j.prompt.clone())).collect();
        app.switch_workflow_keeping_prompt("starter-krea2-create");
        app.prompt_edit.replace_text("manga_sketch, makima in the rain");
        app.sync_prompt_edits_to_workflow();
        let after: Vec<_> = app.queue.iter().map(|j| (j.prompt_id.clone(), j.prompt.clone())).collect();
        assert_eq!(queued, after, "the switch leaves queued and running jobs alone");
        assert_eq!(prompt_text(&app.queue[0].prompt), "masterpiece, safe, makima");
    }

    /// Adds server workflows named like a real server's, cloned from the Anima starter.
    fn add_server_workflows(app: &mut StudioApp, names: &[&str]) -> Vec<String> {
        let base = app.workflows.iter().find(|w| w.id == "starter-anima").unwrap().clone();
        let ids: Vec<String> = (0..names.len()).map(|i| format!("srv-{i}")).collect();
        for (id, name) in ids.iter().zip(names) {
            let mut w = base.clone();
            w.id = id.clone();
            w.name = (*name).into();
            w.server_file = Some(format!("workflows/{name}.json"));
            app.workflows.push(w);
        }
        app.graph_revision += 1;
        ids
    }

    const LONG_NAMES: [&str; 7] = [
        "JANIMA Anima - BunnySlop HiRes",
        "JANIMA Anima - Clean HiRes",
        "Anima Aesthetic v1.1 - Beach",
        "One Obsession Anima v5 Turbo - Beach",
        "Krea2 Sick Ollie - Manga Sketch",
        "Zeta Portrait",
        "Zeta Portrait Night",
    ];

    fn quick_ids(app: &StudioApp) -> Vec<String> {
        app.quick_workflows().iter().map(|w| w.id.clone()).collect()
    }

    #[test]
    fn the_quick_switcher_steps_in_a_fixed_order() {
        let mut app = StudioApp::init();
        add_server_workflows(&mut app, &LONG_NAMES);
        app.prompt_edit.replace_text("makima");
        let start_set = quick_ids(&app);
        assert_eq!(start_set.len(), QUICK_WORKFLOWS, "{start_set:?}");
        // Start inside the set and go all the way round, then back one.
        let start = start_set[0].clone();
        app.pick_workflow(&start);
        let order = quick_ids(&app);
        let mut seen = vec![start.clone()];
        for _ in 1..order.len() {
            app.cycle_workflow_quick(1);
            seen.push(app.active_workflow_id.clone());
            assert_eq!(quick_ids(&app), order, "stepping never moves the set");
        }
        app.cycle_workflow_quick(1);
        assert_eq!(app.active_workflow_id, start, "round and back to the start");
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), order.len());
        assert!(app.prompt_edit.text.ends_with("makima"), "{}", app.prompt_edit.text);
        // Next then Previous comes back to where it was.
        app.cycle_workflow_quick(1);
        app.cycle_workflow_quick(-1);
        assert_eq!(app.active_workflow_id, start);
        assert_eq!(quick_ids(&app), order);
    }

    #[test]
    fn an_active_workflow_outside_the_set_leaves_the_set_alone() {
        let mut app = StudioApp::init();
        let ids = add_server_workflows(&mut app, &LONG_NAMES);
        for id in &ids[..5] {
            app.toggle_quick_pin(id);
        }
        let set = quick_ids(&app);
        assert_eq!(set, ids[..5].to_vec(), "pins show in pin order");
        // A workflow from the overflow list is active but not in the set.
        app.pick_workflow(&ids[6]);
        assert_eq!(app.active_workflow_id, ids[6]);
        assert_eq!(quick_ids(&app), set, "the set holds");
        // Next goes to the first, Previous from outside goes to the last.
        app.cycle_workflow_quick(1);
        assert_eq!(app.active_workflow_id, ids[0]);
        app.pick_workflow(&ids[6]);
        app.cycle_workflow_quick(-1);
        assert_eq!(app.active_workflow_id, ids[4]);
        assert_eq!(quick_ids(&app), set);
        // A sixth pin is refused.
        app.toggle_quick_pin(&ids[6]);
        assert_eq!(app.quick_pins.len(), QUICK_WORKFLOWS);
    }

    #[test]
    fn recently_used_workflows_fill_free_slots_and_pins_reorder() {
        let mut app = StudioApp::init();
        let ids = add_server_workflows(&mut app, &LONG_NAMES);
        app.toggle_quick_pin(&ids[4]);
        app.toggle_quick_pin(&ids[1]);
        assert_eq!(&quick_ids(&app)[..2], &[ids[4].clone(), ids[1].clone()]);
        app.move_quick_pin(&ids[1], -1);
        assert_eq!(&quick_ids(&app)[..2], &[ids[1].clone(), ids[4].clone()]);
        app.move_quick_pin(&ids[1], -1);
        assert_eq!(app.quick_pins, vec![ids[1].clone(), ids[4].clone()], "the first stays first");
        // A workflow picked from the overflow list joins the free slots and stays.
        let outside = app
            .quick_all()
            .iter()
            .map(|w| w.id.clone())
            .find(|id| !quick_ids(&app).contains(id))
            .unwrap();
        app.pick_workflow(&outside);
        let set = quick_ids(&app);
        assert!(set.contains(&outside), "{set:?}");
        assert_eq!(set.len(), QUICK_WORKFLOWS);
        for _ in 0..7 {
            app.cycle_workflow_quick(1);
            assert_eq!(quick_ids(&app), set);
        }
        // Pins and recent picks are kept with the settings.
        let snap = app.settings_snapshot();
        assert_eq!(snap.quick_pins, app.quick_pins);
        assert_eq!(snap.quick_recent.first(), Some(&app.active_workflow_id));
    }

    /// Anima with the BunnySlop LoRA on and its trigger in the head, as on the server.
    fn bunnyslop(app: &mut StudioApp) {
        let wf = app.workflows.iter_mut().find(|w| w.id == "starter-anima").unwrap();
        wf.prompt.get_mut("8").unwrap().inputs.insert("lora_name".into(), json!("BunnySlop_anima_v1.safetensors"));
        own_prompt(app, "starter-anima", "@sl0p, masterpiece, best quality, safe, makima, red hair");
    }

    #[test]
    fn a_lora_switch_takes_its_trigger_with_it() {
        let mut app = StudioApp::init();
        bunnyslop(&mut app);
        let synced = app.active_workflow().unwrap().synced_hash.clone();
        app.prompt_edit.focus = app.prompt_edit.text.len();
        app.toggle_lora("8");
        assert!(app.active_workflow().unwrap().bypassed.contains(&"8".to_string()));
        assert_eq!(app.prompt_edit.text, "masterpiece, best quality, safe, makima, red hair");
        assert_eq!(app.prompt_edit.focus, app.prompt_edit.text.len(), "the caret stays at the end");
        // Nothing is saved and the workflow's saved state is untouched.
        assert_eq!(app.active_workflow().unwrap().synced_hash, synced);
        assert_eq!(app.prompt_templates["starter-anima"].positive, "@sl0p, masterpiece, best quality, safe, makima, red hair");
        app.toggle_lora("8");
        assert_eq!(app.prompt_edit.text, "@sl0p, masterpiece, best quality, safe, makima, red hair");
        assert!(app.active_workflow().unwrap().bypassed.is_empty());
    }

    #[test]
    fn a_lora_switch_applies_to_the_next_run_only() {
        let mut app = StudioApp::init();
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        bunnyslop(&mut app);
        app.generate(0.0);
        let queued: Vec<_> = app.queue.iter().map(|j| j.prompt.clone()).collect();
        assert!(queued[0].contains_key("8"), "the first run has the LoRA");
        app.toggle_lora("8");
        let after: Vec<_> = app.queue.iter().map(|j| j.prompt.clone()).collect();
        assert_eq!(queued, after, "queued runs keep their LoRA and prompt");
        app.generate(0.0);
        let next = &app.queue.last().unwrap().prompt;
        assert!(!next.contains_key("8"), "the next run goes without the LoRA");
        assert!(!prompt_text(next).contains("@sl0p"), "{}", prompt_text(next));
    }

    #[test]
    fn switching_back_to_a_workflow_with_its_lora_off_leaves_the_trigger_out() {
        let mut app = StudioApp::init();
        own_prompt(&mut app, "starter-krea2-create", KREA_OWN);
        bunnyslop(&mut app);
        app.toggle_lora("8");
        app.pick_workflow("starter-krea2-create");
        assert_eq!(app.prompt_edit.text, KREA_OWN, "an untouched subject loads the destination as saved");
        app.pick_workflow("starter-anima");
        assert_eq!(app.prompt_edit.text, "masterpiece, best quality, safe, makima, red hair");
    }

    /// Gives a workflow its own prompt and Avoid as loaded, template included.
    fn own_texts(app: &mut StudioApp, id: &str, positive: &str, negative: &str) {
        app.select_workflow(id);
        app.prompt_edit.replace_text(positive);
        app.negative_edit.replace_text(negative);
        app.sync_prompt_edits_to_workflow();
        let wf = app.workflows.iter().find(|w| w.id == id).unwrap().clone();
        app.prompt_templates.insert(id.into(), PromptTemplate::of(&wf.prompt));
        // As on the server, the loaded texts are also the saved copy.
        app.capture_baseline(&wf);
    }

    #[test]
    fn an_edited_subject_carries_once_and_avoid_stays_with_its_workflow() {
        let mut app = StudioApp::init();
        own_texts(
            &mut app,
            "starter-anima",
            "masterpiece, best quality, safe, makima, red hair",
            "neg anima",
        );
        own_texts(
            &mut app,
            "starter-krea2-create",
            "manga_sketch, full color illustration, vibrant colors, a castle",
            "neg krea",
        );
        // Back on Anima, edit only the subject and its Avoid.
        app.select_workflow("starter-anima");
        app.prompt_edit
            .replace_text("masterpiece, best quality, safe, makima in the rain");
        app.negative_edit.replace_text("neg anima edited");

        app.pick_workflow("starter-krea2-create");
        assert_eq!(
            app.prompt_edit.text,
            "manga_sketch, full color illustration, vibrant colors, makima in the rain"
        );
        assert_eq!(
            app.prompt_edit.text.matches("manga_sketch").count(),
            1,
            "target tags appear exactly once"
        );
        assert_eq!(app.negative_edit.text, "neg krea", "Avoid never transfers");

        // Switching back keeps the edited subject and Anima's own Avoid draft.
        app.pick_workflow("starter-anima");
        assert_eq!(
            app.prompt_edit.text,
            "masterpiece, best quality, safe, makima in the rain"
        );
        assert_eq!(app.negative_edit.text, "neg anima edited");

        // Reset restores the saved texts and clears the changed fields.
        assert!(app.reset_to_saved());
        assert_eq!(
            app.prompt_edit.text,
            "masterpiece, best quality, safe, makima, red hair"
        );
        assert_eq!(app.negative_edit.text, "neg anima");
        let summary = app.effective_run_summary();
        assert!(summary.pristine, "{summary:?}");
        assert!(summary.changed_fields.is_empty(), "{summary:?}");

        // Selecting the open workflow again keeps unsynced edits.
        app.prompt_edit.replace_text("typed but not synced");
        app.select_workflow("starter-anima");
        assert_eq!(app.prompt_edit.text, "typed but not synced");
        assert_eq!(
            prompt_text(&app.active_workflow().unwrap().prompt),
            "typed but not synced"
        );
    }

    #[test]
    fn an_untouched_prompt_loads_the_destination_as_saved() {
        let mut app = StudioApp::init();
        own_texts(
            &mut app,
            "starter-anima",
            "masterpiece, best quality, safe, makima, red hair",
            "neg anima",
        );
        own_texts(
            &mut app,
            "starter-krea2-create",
            "manga_sketch, full color illustration, vibrant colors, a castle",
            "neg krea",
        );
        app.select_workflow("starter-anima");
        // Fields still hold Anima's saved texts: nothing was edited here.
        app.pick_workflow("starter-krea2-create");
        assert_eq!(
            app.prompt_edit.text,
            "manga_sketch, full color illustration, vibrant colors, a castle"
        );
        assert_eq!(app.negative_edit.text, "neg krea");
    }

    #[test]
    fn run_as_saved_replays_the_saved_graph_and_keeps_the_draft() {
        let mut app = StudioApp::init();
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        app.select_workflow("starter-anima");
        let saved = app
            .baseline_for(app.active_workflow().unwrap())
            .expect("saved copy")
            .prompt
            .clone();
        // Draft edits plus sticky-looking preferences that must not leak in.
        app.update_control_value("5", "steps", json!(99));
        app.toggle_lora("8");
        app.prompt_edit.replace_text("draft only subject");
        app.quality = comfy_core::models::Quality::Draft;
        app.finishes
            .insert("starter-anima".into(), comfy_core::finish::Finish::Upscale);
        app.output_mode = OutputMode::Preview;
        let draft_prompt_before = app.active_workflow().unwrap().prompt.clone();
        let fields_before = app.prompt_edit.text.clone();

        app.run_as_saved(0.0).expect("saved graph runs");
        let job = app.queue.last().expect("one run queued");
        assert_eq!(job.prompt, temporary_prompt(saved, &app.definitions).unwrap());
        assert_eq!(job.quality, comfy_core::models::Quality::Final);
        assert_eq!(job.finish, comfy_core::finish::Finish::Off);
        assert_eq!(
            app.active_workflow().unwrap().prompt,
            draft_prompt_before,
            "the draft is untouched, field texts included"
        );
        assert!(app.active_workflow().unwrap().bypassed.contains(&"8".to_string()));
        assert_eq!(app.prompt_edit.text, fields_before);
        assert_eq!(app.quality, comfy_core::models::Quality::Draft);
        assert_eq!(app.output_mode, OutputMode::Preview);
        assert_eq!(
            app.finishes.get("starter-anima"),
            Some(&comfy_core::finish::Finish::Upscale)
        );
    }

    #[test]
    fn run_as_saved_refuses_ambiguous_or_missing_saved_graphs() {
        let mut app = StudioApp::init();
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        // Conversion issues on the saved copy block exact replay.
        let mut wf = app
            .workflows
            .iter()
            .find(|w| w.id == "starter-anima")
            .unwrap()
            .clone();
        wf.id = "srv-ambiguous".into();
        wf.name = "Ambiguous".into();
        wf.source = WorkflowSource::Server;
        wf.server = Some("http://127.0.0.1:8188".into());
        wf.server_file = Some("workflows/Ambiguous.json".into());
        wf.issues = vec!["LoraLoader #8: bypassed nodes need API-format export.".into()];
        app.workflows.push(wf.clone());
        app.capture_baseline(&wf);
        app.select_workflow("srv-ambiguous");
        let summary = app.effective_run_summary();
        assert!(!summary.saved_available);
        let err = app.run_as_saved(0.0).expect_err("ambiguous saved graph");
        assert!(err.contains("cannot be replayed exactly"), "{err}");
        assert!(app.queue.is_empty(), "nothing partial is queued");

        // An editor graph that does not round-trip is ambiguous too.
        let mut wf = wf.clone();
        wf.id = "srv-unverifiable".into();
        wf.server_file = Some("workflows/Unverifiable.json".into());
        wf.issues = Vec::new();
        wf.original = Some(json!({ "nodes": "not an array" }));
        app.workflows.push(wf.clone());
        app.capture_baseline(&wf);
        app.select_workflow("srv-unverifiable");
        let err = app.run_as_saved(0.0).expect_err("unverifiable editor graph");
        assert!(err.contains("editor graph"), "{err}");
        assert!(app.queue.is_empty());

        // And a workflow with no saved copy at all says so.
        let mut wf = wf.clone();
        wf.id = "srv-nobaseline".into();
        wf.server_file = Some("workflows/NoBaseline.json".into());
        wf.original = None;
        app.workflows.push(wf);
        app.select_workflow("srv-nobaseline");
        let err = app.run_as_saved(0.0).expect_err("no saved copy");
        assert!(err.contains("no saved copy"), "{err}");
        assert!(app.queue.is_empty(), "{:?}", app.queue.len());
    }

    #[test]
    fn an_untouched_draft_runs_full_without_a_finish_despite_sticky_settings() {
        let mut app = StudioApp::init();
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        app.select_workflow("starter-anima");
        let saved = app
            .baseline_for(app.active_workflow().unwrap())
            .expect("saved copy")
            .prompt
            .clone();
        // Settings as a previous build could have left them: loaded, not chosen.
        app.quality = comfy_core::models::Quality::Draft;
        app.finishes
            .insert("starter-anima".into(), comfy_core::finish::Finish::Upscale);
        let summary = app.effective_run_summary();
        assert!(summary.pristine, "{summary:?}");
        assert_eq!(summary.quality, comfy_core::models::Quality::Final);
        assert_eq!(summary.finish, comfy_core::finish::Finish::Off);
        assert!(summary.changed_fields.is_empty(), "{summary:?}");

        app.generate(0.0);
        let job = app.queue.last().expect("run queued");
        assert_eq!(job.quality, comfy_core::models::Quality::Final);
        assert_eq!(job.finish, comfy_core::finish::Finish::Off);
        assert_eq!(comfy_core::finish::finish_of(&job.prompt), comfy_core::finish::Finish::Off);
        assert_eq!(steps_of(&job.prompt), steps_of(&saved), "saved steps survive");

        // Choosing Fast on purpose this session does apply, even untouched.
        app.set_quality(comfy_core::models::Quality::Draft);
        let summary = app.effective_run_summary();
        assert_eq!(summary.quality, comfy_core::models::Quality::Draft);
        assert!(summary.changed_fields.contains(&DraftField::Quality), "{summary:?}");
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        app.generate(0.0);
        let job = app.queue.last().expect("run queued");
        assert_ne!(steps_of(&job.prompt), steps_of(&saved), "explicit Draft lowers steps");

        // And cycling the finish chip on purpose applies the finish.
        app.cycle_finish();
        let summary = app.effective_run_summary();
        assert_eq!(summary.finish, comfy_core::finish::Finish::Upscale, "{summary:?}");
    }

    /// Adds a saved server workflow with its own texts as its latest saved
    /// copy, as a fetch from a server would leave it.
    fn add_saved_server(
        app: &mut StudioApp,
        id: &str,
        name: &str,
        server: &str,
        positive: &str,
        negative: &str,
    ) -> String {
        let mut w = app
            .workflows
            .iter()
            .find(|w| w.id == "starter-anima")
            .unwrap()
            .clone();
        w.id = id.into();
        w.name = name.into();
        w.source = WorkflowSource::Server;
        w.server = Some(server.into());
        w.server_file = Some(format!("workflows/{name}.json"));
        if let Some((nid, key, _)) = primary_prompt_target(&w.prompt) {
            w.prompt
                .get_mut(&nid)
                .unwrap()
                .inputs
                .insert(key, positive.into());
        }
        if let Some((nid, key, _)) = negative_prompt_text(&w.prompt) {
            w.prompt
                .get_mut(&nid)
                .unwrap()
                .inputs
                .insert(key, negative.into());
        }
        app.workflows.push(w.clone());
        app.capture_baseline(&w);
        app.prompt_templates.insert(id.into(), PromptTemplate::of(&w.prompt));
        id.into()
    }

    fn input_node(prompt: &Prompt, key: &str) -> String {
        prompt
            .iter()
            .find(|(_, n)| n.inputs.contains_key(key))
            .map(|(id, _)| id.clone())
            .unwrap_or_else(|| panic!("no node carries {key}"))
    }

    #[test]
    fn legacy_fast_and_finish_never_reappear_after_typing_lora_changes_or_carry() {
        let mut app = StudioApp::init();
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        app.select_workflow("starter-anima");
        let saved = app
            .baseline_for(app.active_workflow().unwrap())
            .unwrap()
            .prompt
            .clone();
        // Settings as a previous build could have left them: loaded, not chosen.
        app.quality = comfy_core::models::Quality::Draft;
        app.finishes
            .insert("starter-anima".into(), comfy_core::finish::Finish::Upscale);

        // Typing alone must not resurrect them in the summary or the job.
        app.prompt_edit
            .replace_text("masterpiece, best quality, safe, a lighthouse");
        let summary = app.effective_run_summary();
        assert_eq!(summary.quality, comfy_core::models::Quality::Final, "{summary:?}");
        assert_eq!(summary.finish, comfy_core::finish::Finish::Off, "{summary:?}");
        assert_eq!(
            steps_of(&app.draft_prompt().unwrap().prompt),
            steps_of(&saved),
            "the draft the summary describes still runs the saved steps"
        );
        app.generate(0.0);
        let job = app.queue.last().expect("run queued").clone();
        assert_eq!(job.quality, comfy_core::models::Quality::Final);
        assert_eq!(job.finish, comfy_core::finish::Finish::Off);
        assert_eq!(steps_of(&job.prompt), steps_of(&saved));
        assert_eq!(comfy_core::finish::finish_of(&job.prompt), comfy_core::finish::Finish::Off);

        // A LoRA change alone must not resurrect them either.
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        app.toggle_lora("8");
        let summary = app.effective_run_summary();
        assert_eq!(summary.quality, comfy_core::models::Quality::Final, "{summary:?}");
        assert_eq!(summary.finish, comfy_core::finish::Finish::Off, "{summary:?}");
        app.generate(0.0);
        let job = app.queue.last().expect("run queued").clone();
        assert_eq!(job.quality, comfy_core::models::Quality::Final);
        assert_eq!(job.finish, comfy_core::finish::Finish::Off);
        assert!(!job.prompt.contains_key("8"), "the LoRA switch still applies");

        // Nor does carrying the subject to another workflow.
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        app.pick_workflow("starter-krea2-create");
        let summary = app.effective_run_summary();
        assert_eq!(summary.quality, comfy_core::models::Quality::Final, "{summary:?}");
        assert_eq!(summary.finish, comfy_core::finish::Finish::Off, "{summary:?}");

        // A deliberate choice stays with its own draft only.
        app.pick_workflow("starter-anima");
        app.set_quality(comfy_core::models::Quality::Draft);
        assert_eq!(
            app.effective_run_summary().quality,
            comfy_core::models::Quality::Draft
        );
        app.pick_workflow("starter-krea2-create");
        assert_eq!(
            app.effective_run_summary().quality,
            comfy_core::models::Quality::Final,
            "explicit Fast on Anima never leaks to Krea 2"
        );
        app.pick_workflow("starter-anima");
        assert_eq!(
            app.effective_run_summary().quality,
            comfy_core::models::Quality::Draft,
            "and it is still Anima's own choice on return"
        );
    }

    #[test]
    fn explicit_fast_and_finish_then_reset_restores_the_saved_graph() {
        let mut app = StudioApp::init();
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        app.select_workflow("starter-anima");
        let base = app
            .baseline_for(app.active_workflow().unwrap())
            .unwrap()
            .clone();
        app.seed_mode = SeedMode::Increment;
        app.output_mode = OutputMode::Preview;

        app.set_quality(comfy_core::models::Quality::Draft);
        app.cycle_finish();
        let chosen_finish = app.effective_run_summary().finish;
        assert_ne!(chosen_finish, comfy_core::finish::Finish::Off);

        app.prompt_edit.replace_text("draft only subject");
        app.negative_edit.replace_text("draft only negative");
        app.toggle_lora("8");
        if let Some(wf) = app.active_workflow_mut() {
            for n in wf.prompt.values_mut() {
                for key in ["seed", "noise_seed"] {
                    if n.inputs.contains_key(key) {
                        n.inputs.insert(key.into(), json!(424242));
                    }
                }
            }
        }
        let summary = app.effective_run_summary();
        assert_eq!(summary.quality, comfy_core::models::Quality::Draft, "{summary:?}");
        assert_eq!(summary.finish, chosen_finish, "{summary:?}");
        assert!(summary.changed_fields.contains(&DraftField::Quality), "{summary:?}");

        assert!(app.reset_to_saved());
        let wf = app.active_workflow().unwrap().clone();
        assert_eq!(wf.prompt, base.prompt, "the whole graph is the saved copy, seeds included");
        assert_eq!(seeds_of(&wf.prompt), seeds_of(&base.prompt));
        assert_eq!(wf.bypassed, base.bypassed);
        assert_eq!(app.prompt_edit.text, prompt_text(&base.prompt));
        assert_eq!(
            app.negative_edit.text,
            negative_prompt_text(&base.prompt).map(|(_, _, t)| t).unwrap_or_default()
        );
        let summary = app.effective_run_summary();
        assert!(summary.pristine, "{summary:?}");
        assert_eq!(summary.quality, comfy_core::models::Quality::Final);
        assert_eq!(summary.finish, comfy_core::finish::Finish::Off);
        assert!(summary.changed_fields.is_empty(), "{summary:?}");
        assert_eq!(app.quality, comfy_core::models::Quality::Final);
        assert!(!app.quality_explicit);
        assert!(app.explicit_quality_for(&wf).is_none());
        assert!(app.explicit_finish_for(&wf).is_none());
        assert!(!app.finish_explicit.contains(&wf.id));
        assert!(app.finishes.get(&wf.id).is_none(), "the chosen finish is cleared");
        assert!(!app.has_stashed_draft());
        // Visible seed and output preferences are independent of the reset.
        assert_eq!(app.seed_mode, SeedMode::Increment);
        assert_eq!(app.output_mode, OutputMode::Preview);

        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        app.generate(0.0);
        let job = app.queue.last().expect("run queued").clone();
        assert_eq!(job.quality, comfy_core::models::Quality::Final);
        assert_eq!(job.finish, comfy_core::finish::Finish::Off);
        assert_eq!(steps_of(&job.prompt), steps_of(&base.prompt));
    }

    #[test]
    fn fast_alone_and_finish_alone_mark_edited_and_reset_clears() {
        let mut app = StudioApp::init();
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        app.select_workflow("starter-anima");
        let summary = app.effective_run_summary();
        assert!(summary.pristine, "starts as saved: {summary:?}");
        // The active LoRAs ride along for the details, at their graph strengths.
        let on: Vec<(String, f64)> = app
            .workflow_loras(app.active_workflow().unwrap())
            .into_iter()
            .filter(|(_, _, _, on)| *on)
            .map(|(_, name, strength, _)| (name, strength))
            .collect();
        assert!(!on.is_empty() && summary.active_loras == on, "{summary:?}");

        // Fast alone is an edit Reset can undo.
        app.set_quality(comfy_core::models::Quality::Draft);
        let summary = app.effective_run_summary();
        assert_eq!(summary.quality, comfy_core::models::Quality::Draft);
        assert!(!summary.pristine, "Fast alone leaves saved: {summary:?}");
        assert!(summary.changed_fields.contains(&DraftField::Quality), "{summary:?}");
        assert!(app.reset_to_saved());
        let summary = app.effective_run_summary();
        assert!(summary.pristine && summary.quality == comfy_core::models::Quality::Final, "{summary:?}");

        // Finish alone is an edit Reset can undo.
        app.cycle_finish();
        let summary = app.effective_run_summary();
        assert_ne!(summary.finish, comfy_core::finish::Finish::Off, "{summary:?}");
        assert!(!summary.pristine, "Finish alone leaves saved: {summary:?}");
        assert!(!summary.changed_fields.is_empty(), "{summary:?}");
        assert!(app.reset_to_saved());
        let summary = app.effective_run_summary();
        assert!(summary.pristine && summary.finish == comfy_core::finish::Finish::Off, "{summary:?}");

        // Turning a LoRA off drops it from the active list the details show.
        let before = app.effective_run_summary().active_loras.len();
        app.toggle_lora("8");
        assert_eq!(app.effective_run_summary().active_loras.len(), before - 1);
    }

    #[test]
    fn a_fixed_seed_edit_is_an_edit_but_the_modes_are_not() {
        let mut app = StudioApp::init();
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        app.select_workflow("starter-anima");
        let base_seeds = seeds_of(&app.active_workflow().unwrap().prompt);
        assert!(base_seeds.iter().all(|s| *s != 424242), "{base_seeds:?}");

        // Choosing Fixed alone changes no value: still as saved.
        app.seed_mode = SeedMode::Fixed;
        let summary = app.effective_run_summary();
        assert!(summary.pristine, "the mode alone is no edit: {summary:?}");
        assert_eq!(summary.seed_mode, SeedMode::Fixed);

        // A manual seed edit while Fixed is a draft edit named Seed.
        if let Some(wf) = app.active_workflow_mut() {
            for n in wf.prompt.values_mut() {
                for key in ["seed", "noise_seed"] {
                    if n.inputs.contains_key(key) {
                        n.inputs.insert(key.into(), json!(424242));
                    }
                }
            }
        }
        app.graph_revision = app.graph_revision.wrapping_add(1);
        let summary = app.effective_run_summary();
        assert!(!summary.pristine, "Fixed seed edit leaves saved: {summary:?}");
        assert!(summary.changed_fields.contains(&DraftField::Seed), "{summary:?}");
        assert_eq!(summary.fixed_seed, Some(424242), "{summary:?}");

        // Reset restores the saved seed and keeps the Fixed mode preference.
        assert!(app.reset_to_saved());
        assert_eq!(seeds_of(&app.active_workflow().unwrap().prompt), base_seeds);
        let summary = app.effective_run_summary();
        assert!(summary.pristine && summary.seed_mode == SeedMode::Fixed, "{summary:?}");

        // In Random the runtime owns the numbers: the same graph edit is no
        // edit, and neither is the output choice.
        app.seed_mode = SeedMode::Random;
        if let Some(wf) = app.active_workflow_mut() {
            for n in wf.prompt.values_mut() {
                for key in ["seed", "noise_seed"] {
                    if n.inputs.contains_key(key) {
                        n.inputs.insert(key.into(), json!(777));
                    }
                }
            }
        }
        app.graph_revision = app.graph_revision.wrapping_add(1);
        app.output_mode = OutputMode::Preview;
        let summary = app.effective_run_summary();
        assert!(summary.pristine, "Random owns the seed values: {summary:?}");
        assert!(!summary.changed_fields.contains(&DraftField::Seed), "{summary:?}");
        assert_eq!(summary.output_mode, OutputMode::Preview);
        // Back to Fixed, that value is what the next run would use.
        app.seed_mode = SeedMode::Fixed;
        let summary = app.effective_run_summary();
        assert!(!summary.pristine && summary.fixed_seed == Some(777), "{summary:?}");
    }

    #[test]
    fn a_workflow_without_a_saved_copy_is_never_pristine() {
        let mut app = StudioApp::init();
        app.seed_mode = SeedMode::Fixed;
        app.output_mode = OutputMode::Save;
        let mut wf = app
            .workflows
            .iter()
            .find(|w| w.id == "starter-anima")
            .unwrap()
            .clone();
        wf.id = "srv-unbaselined".into();
        wf.name = "Unbaselined".into();
        wf.source = WorkflowSource::Server;
        wf.server = Some("http://127.0.0.1:8188".into());
        wf.server_file = Some("workflows/Unbaselined.json".into());
        app.workflows.push(wf);
        app.select_workflow("srv-unbaselined");
        let summary = app.effective_run_summary();
        assert!(!summary.pristine, "{summary:?}");
        assert!(!summary.saved_available, "{summary:?}");
        assert!(
            summary.saved_unavailable_reason.as_deref().is_some_and(|r| r.contains("no saved copy")),
            "{summary:?}"
        );
        assert_eq!(summary.seed_mode, SeedMode::Fixed);
        assert_eq!(summary.output_mode, OutputMode::Save);
        assert!(!app.reset_to_saved(), "nothing to reset to");
    }

    #[test]
    fn saved_server_switch_stashes_edits_and_restores_only_on_request() {
        let mut app = StudioApp::init();
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        let a = add_saved_server(
            &mut app,
            "srv-a",
            "Alpha",
            "http://srv-a.test:8188",
            "masterpiece, best quality, safe, makima, red hair",
            "neg a saved",
        );
        let b = add_saved_server(
            &mut app,
            "srv-b",
            "Beta",
            "http://srv-a.test:8188",
            "manga_sketch, full color illustration, vibrant colors, a castle",
            "neg b saved",
        );
        let base_a = app.saved_baselines[&StudioApp::baseline_key(
            &app.workflows.iter().find(|w| w.id == a).unwrap().clone(),
        )]
        .clone();
        let base_b = app.saved_baselines[&StudioApp::baseline_key(
            &app.workflows.iter().find(|w| w.id == b).unwrap().clone(),
        )]
        .clone();
        app.select_workflow(&a);

        // Unsaved edits on A: subject, Avoid, model, size, a LoRA bypass, and
        // deliberate Fast and Finish choices.
        app.prompt_edit
            .replace_text("masterpiece, best quality, safe, makima in the rain");
        app.negative_edit.replace_text("neg a edited");
        let model_node = input_node(&app.active_workflow().unwrap().prompt, "ckpt_name");
        app.update_control_value(&model_node, "ckpt_name", json!("edited-model.safetensors"));
        let size_node = input_node(&app.active_workflow().unwrap().prompt, "width");
        app.update_control_value(&size_node, "width", json!(640));
        app.toggle_lora("8");
        app.set_quality(comfy_core::models::Quality::Draft);
        app.cycle_finish();
        let chosen_finish = app.effective_run_summary().finish;
        assert_ne!(chosen_finish, comfy_core::finish::Finish::Off);
        assert_eq!(
            app.effective_run_summary().quality,
            comfy_core::models::Quality::Draft
        );

        // On B only the edited subject carries, under B's own head. B's Avoid,
        // model, size and bypasses are its saved ones, and none of A's draft
        // choices leak.
        app.pick_workflow(&b);
        assert_eq!(
            app.prompt_edit.text,
            "manga_sketch, full color illustration, vibrant colors, makima in the rain"
        );
        assert_eq!(app.negative_edit.text, "neg b saved");
        let wf_b = app.active_workflow().unwrap().clone();
        assert_eq!(inputs_of(&wf_b.prompt, "ckpt_name"), inputs_of(&base_b.prompt, "ckpt_name"));
        assert_eq!(inputs_of(&wf_b.prompt, "width"), inputs_of(&base_b.prompt, "width"));
        assert_eq!(wf_b.bypassed, base_b.bypassed);
        let summary = app.effective_run_summary();
        assert_eq!(summary.quality, comfy_core::models::Quality::Final, "{summary:?}");
        assert_eq!(summary.finish, comfy_core::finish::Finish::Off, "{summary:?}");
        assert!(!app.has_stashed_draft(), "B has no stash of its own yet");

        // Back on A: its latest saved copy with only the carried subject, and
        // its earlier edits waiting in the stash.
        app.pick_workflow(&a);
        assert_eq!(
            app.prompt_edit.text,
            "masterpiece, best quality, safe, makima in the rain"
        );
        assert_eq!(app.negative_edit.text, "neg a saved");
        let wf_a = app.active_workflow().unwrap().clone();
        assert_eq!(inputs_of(&wf_a.prompt, "ckpt_name"), inputs_of(&base_a.prompt, "ckpt_name"));
        assert_eq!(inputs_of(&wf_a.prompt, "width"), inputs_of(&base_a.prompt, "width"));
        assert_eq!(wf_a.bypassed, base_a.bypassed);
        let summary = app.effective_run_summary();
        assert_eq!(summary.quality, comfy_core::models::Quality::Final, "{summary:?}");
        assert_eq!(summary.finish, comfy_core::finish::Finish::Off, "{summary:?}");
        assert!(app.has_stashed_draft());

        // An untouched revisit destroys nothing: pass through B and back
        // without editing A, and the stash is still there.
        app.pick_workflow(&b);
        app.pick_workflow(&a);
        assert_eq!(app.negative_edit.text, "neg a saved", "still the saved copy");
        assert!(app.has_stashed_draft(), "the untouched revisit kept the stash");

        // Selecting the open workflow again keeps what was typed.
        app.prompt_edit
            .replace_text("masterpiece, best quality, safe, untouched typed subject");
        app.select_workflow(&a);
        assert_eq!(
            app.prompt_edit.text,
            "masterpiece, best quality, safe, untouched typed subject"
        );
        app.pick_workflow(&a);
        assert_eq!(
            app.prompt_edit.text,
            "masterpiece, best quality, safe, untouched typed subject"
        );

        // Restoration is explicit, and brings every edit and choice back.
        assert!(app.restore_stashed_draft());
        assert_eq!(
            app.prompt_edit.text,
            "masterpiece, best quality, safe, makima in the rain"
        );
        assert_eq!(app.negative_edit.text, "neg a edited");
        let wf_a = app.active_workflow().unwrap().clone();
        assert_eq!(inputs_of(&wf_a.prompt, "ckpt_name"), vec![json!("edited-model.safetensors")]);
        assert_eq!(inputs_of(&wf_a.prompt, "width"), vec![json!(640)]);
        assert!(wf_a.bypassed.contains(&"8".to_string()), "the LoRA bypass is back");
        let summary = app.effective_run_summary();
        assert_eq!(summary.quality, comfy_core::models::Quality::Draft, "{summary:?}");
        assert_eq!(summary.finish, chosen_finish, "{summary:?}");
        let draft = app.draft_prompt().expect("draft prompt");
        assert_eq!(comfy_core::finish::finish_of(&draft.prompt), summary.finish);
        assert_ne!(steps_of(&draft.prompt), steps_of(&base_a.prompt), "Fast lowers the steps");
        assert!(!app.has_stashed_draft());
        assert!(!app.restore_stashed_draft(), "the stash was consumed");

        // A stash never copies across servers: the same file name on another
        // server loads its own saved copy and finds no stash there.
        app.negative_edit.replace_text("neg a edited again");
        app.pick_workflow(&b);
        let c = add_saved_server(
            &mut app,
            "srv-c",
            "Alpha",
            "http://srv-b.test:8188",
            "manga_sketch, a castle on another server",
            "neg c saved",
        );
        app.pick_workflow(&c);
        assert_eq!(app.negative_edit.text, "neg c saved");
        assert!(!app.has_stashed_draft(), "A's stash stays on A's server");
        assert!(!app.restore_stashed_draft());
        app.pick_workflow(&a);
        assert!(app.has_stashed_draft(), "and it is still waiting on A");
    }

    #[test]
    fn a_local_tab_without_a_baseline_keeps_its_draft_across_switches() {
        let mut app = StudioApp::init();
        let mut local = app
            .workflows
            .iter()
            .find(|w| w.id == "starter-anima")
            .unwrap()
            .clone();
        local.id = "local-tab".into();
        local.source = WorkflowSource::Preset;
        local.server = None;
        local.server_file = None;
        app.workflows.push(local);
        // No baseline is captured for it.
        app.select_workflow("local-tab");
        app.prompt_edit.replace_text("local only words");
        app.sync_prompt_edits_to_workflow();
        app.pick_workflow("starter-anima");
        app.pick_workflow("local-tab");
        assert_eq!(app.prompt_edit.text, "local only words");
        assert!(!app.has_stashed_draft());
    }

    #[test]
    fn run_as_saved_turns_auto_off_so_no_generic_run_follows() {
        let mut app = StudioApp::init();
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        app.select_workflow("starter-anima");
        let saved = app
            .baseline_for(app.active_workflow().unwrap())
            .unwrap()
            .prompt
            .clone();
        app.prompt_edit.replace_text("draft only subject");
        app.auto_queue = true;
        app.auto_finished_at = 10.0;
        app.clock = 20.0;
        app.run_as_saved(20.0).expect("saved graph runs");
        assert_eq!(app.queue.len(), 1, "only the exact replay is queued");
        let job = app.queue.last().unwrap().clone();
        assert_eq!(job.prompt, temporary_prompt(saved, &app.definitions).unwrap());
        assert_eq!(job.quality, comfy_core::models::Quality::Final);
        assert_eq!(job.finish, comfy_core::finish::Finish::Off);
        assert!(!app.auto_queue, "Auto must not follow with a generic draft run");
        assert!(app.auto_due().is_none());
    }

    /// Adds a saved server workflow running the Turbo hires shape: a 10-step
    /// first pass, a 1.5x latent upscale, then a 5-step second pass.
    fn add_preset_turbo_server(app: &mut StudioApp, id: &str, name: &str) -> String {
        let mut w = app
            .workflows
            .iter()
            .find(|w| w.id == "starter-anima")
            .unwrap()
            .clone();
        w.id = id.into();
        w.name = name.into();
        w.source = WorkflowSource::Server;
        w.server = Some("http://srv-a.test:8188".into());
        w.server_file = Some(format!("workflows/{name}.json"));
        w.prompt = serde_json::from_value(json!({
            "71": {"class_type": "CLIPLoader", "inputs": {"clip_name": "qwen_3_06b_base.safetensors"}},
            "72": {"class_type": "VAELoader", "inputs": {"vae_name": "qwen_image_vae.safetensors"}},
            "74": {"class_type": "EmptyLatentImage", "inputs": {"width": 832, "height": 1216, "batch_size": 1}},
            "75": {"class_type": "CLIPTextEncode", "inputs": {"clip": ["71", 0], "text": "neg"}},
            "76": {"class_type": "KSampler", "inputs": {"model": ["78", 0], "positive": ["77", 0], "negative": ["75", 0], "latent_image": ["74", 0], "seed": 11, "steps": 10, "cfg": 1, "sampler_name": "euler", "scheduler": "simple", "denoise": 1}},
            "77": {"class_type": "CLIPTextEncode", "inputs": {"clip": ["71", 0], "text": "pos"}},
            "78": {"class_type": "UNETLoader", "inputs": {"unet_name": "One obsession_animaV5turbo.safetensors"}},
            "82": {"class_type": "PreviewImage", "inputs": {"images": ["93", 0]}},
            "91": {"class_type": "LatentUpscaleBy", "inputs": {"samples": ["76", 0], "upscale_method": "bislerp", "scale_by": 1.5}},
            "92": {"class_type": "KSampler", "inputs": {"model": ["78", 0], "positive": ["77", 0], "negative": ["75", 0], "latent_image": ["91", 0], "seed": 11, "steps": 5, "cfg": 1, "sampler_name": "euler", "scheduler": "simple", "denoise": 0.4}},
            "93": {"class_type": "VAEDecode", "inputs": {"samples": ["92", 0], "vae": ["72", 0]}}
        }))
        .unwrap();
        w.bypassed = Vec::new();
        w.pinned = Vec::new();
        w.issues = Vec::new();
        w.original = None;
        app.workflows.push(w.clone());
        app.capture_baseline(&w);
        app.prompt_templates
            .insert(id.into(), PromptTemplate::of(&w.prompt));
        // The demo definitions do not carry these classes; register bare
        // ones so routing sees the graph as complete.
        for class in [
            "CLIPLoader",
            "VAELoader",
            "EmptyLatentImage",
            "CLIPTextEncode",
            "KSampler",
            "UNETLoader",
            "PreviewImage",
            "LatentUpscaleBy",
            "VAEDecode",
        ] {
            app.definitions.insert(class.into(), Default::default());
        }
        id.into()
    }

    #[test]
    fn preset_choice_applies_to_the_draft_only() {
        let mut app = StudioApp::init();
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        let a = add_preset_turbo_server(&mut app, "srv-turbo", "TurboHires");
        app.select_workflow(&a);
        let saved = app
            .baseline_for(app.active_workflow().unwrap())
            .unwrap()
            .prompt
            .clone();

        // Discovery alone applies nothing: the next run is the saved graph.
        let choices = app.preset_choices();
        assert_eq!(choices.len(), 2, "{choices:?}");
        assert_eq!(choices[0].id, "turbo-er_sde");
        assert_eq!(choices[0].label, "Set both samplers to er_sde (now euler)");
        assert!(!choices[0].selected);
        assert_eq!(choices[1].label, "Set both samplers to euler_ancestral (now euler)");
        assert!(!choices[1].selected);
        let draft = app.draft_prompt().expect("draft prompt");
        assert_eq!(draft.prompt["76"].inputs["sampler_name"], json!("euler"));
        assert!(app.effective_run_summary().pristine);

        // Applying rewrites both passes in the draft and its change tracking.
        assert!(app.apply_preset_choice("turbo-er_sde"));
        let draft = app.draft_prompt().expect("draft prompt");
        assert_eq!(draft.prompt["76"].inputs["sampler_name"], json!("er_sde"));
        assert_eq!(draft.prompt["92"].inputs["sampler_name"], json!("er_sde"));
        assert_eq!(steps_of(&draft.prompt), vec![10, 5]);
        let summary = app.effective_run_summary();
        assert!(!summary.pristine, "{summary:?}");
        assert!(summary.changed_fields.contains(&DraftField::Settings), "{summary:?}");
        assert_eq!(
            app.baseline_for(app.active_workflow().unwrap()).unwrap().prompt["76"].inputs["sampler_name"],
            json!("euler"),
            "the saved copy never moves"
        );
        // Tapping the choice already in force is a no-op success.
        assert!(app.apply_preset_choice("turbo-er_sde"));

        // Submission prep carries the choice into the queued prompt.
        assert_eq!(app.run_disabled(), None, "banner: {:?}", app.status_banner);
        app.generate(0.0);
        let job = app.queue.last().expect("run queued").clone();
        assert_eq!(job.prompt["76"].inputs["sampler_name"], json!("er_sde"));
        assert_eq!(job.prompt["92"].inputs["sampler_name"], json!("er_sde"));

        // A stale graph refuses the tap and changes nothing.
        app.update_control_value("76", "steps", json!(12));
        assert!(!app.apply_preset_choice("turbo-euler_ancestral"));
        assert!(
            app.status_banner.as_deref().unwrap_or_default().contains("no longer fits"),
            "{:?}",
            app.status_banner
        );
        assert_eq!(app.draft_prompt().unwrap().prompt["76"].inputs["sampler_name"], json!("er_sde"));
        app.update_control_value("76", "steps", json!(10));

        // A disabled pass refuses too.
        app.toggle_node_bypass("92");
        assert!(app.preset_choices().is_empty());
        assert!(!app.apply_preset_choice("turbo-euler_ancestral"));
        app.toggle_node_bypass("92");
        assert_eq!(app.preset_choices().len(), 2);

        // Exact replay ignores the draft choice and turns Auto off.
        app.auto_queue = true;
        app.run_as_saved(0.0).expect("saved graph runs");
        let replay = app.queue.last().unwrap().clone();
        assert_eq!(replay.prompt, saved, "the saved graph, preset included nowhere");
        assert!(!app.auto_queue, "exact replay must not trigger Auto");
        assert_eq!(app.draft_prompt().unwrap().prompt["76"].inputs["sampler_name"], json!("er_sde"));

        // Reset restores the baseline choice entirely.
        assert!(app.reset_to_saved());
        assert_eq!(app.draft_prompt().unwrap().prompt["76"].inputs["sampler_name"], json!("euler"));
        assert!(app.effective_run_summary().pristine);
        assert!(app.preset_choices().iter().all(|c| !c.selected), "back to the saved euler pair");
    }

    #[test]
    fn preset_edit_rides_along_in_the_stash_and_keeps_the_baseline() {
        let mut app = StudioApp::init();
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        let a = add_preset_turbo_server(&mut app, "srv-turbo", "TurboHires");
        let b = add_saved_server(
            &mut app,
            "srv-b",
            "Beta",
            "http://srv-a.test:8188",
            "manga_sketch, full color illustration, vibrant colors, a castle",
            "neg b saved",
        );
        app.select_workflow(&a);
        assert!(app.apply_preset_choice("turbo-er_sde"));

        app.pick_workflow(&b);
        app.pick_workflow(&a);
        // Back as saved, with the preset edit waiting in the stash.
        assert_eq!(app.draft_prompt().unwrap().prompt["76"].inputs["sampler_name"], json!("euler"));
        assert!(app.has_stashed_draft());
        assert!(app.restore_stashed_draft());
        assert_eq!(app.draft_prompt().unwrap().prompt["76"].inputs["sampler_name"], json!("er_sde"));
        assert_eq!(app.draft_prompt().unwrap().prompt["92"].inputs["sampler_name"], json!("er_sde"));
        assert_eq!(
            app.baseline_for(app.active_workflow().unwrap()).unwrap().prompt["76"].inputs["sampler_name"],
            json!("euler"),
            "restoring the stash never touches the saved copy"
        );
    }

    #[test]
    fn an_unsupported_bypass_blocks_generate_with_its_reason() {
        let mut app = StudioApp::init();
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        app.select_workflow("starter-sdxl");
        // The EmptyLatent has no linked input to pass a bypass through.
        app.toggle_node_bypass("4");
        let summary = app.effective_run_summary();
        let blocked = summary.blocked_reason.clone().expect("blocked reason");
        assert!(blocked.contains("Cannot bypass"), "{blocked}");
        assert!(!summary.pristine, "an unsupported bypass is a draft edit: {summary:?}");
        let wf = app.active_workflow().unwrap().clone();
        assert!(app.workflow_blocker(&wf).is_some(), "the blocker names the bypass");
        app.generate(0.0);
        assert!(app.queue.is_empty(), "nothing is queued");
        assert!(
            app.status_banner.as_deref().is_some_and(|m| m.contains("Cannot bypass")),
            "{:?}",
            app.status_banner
        );
        // Turning it back on clears the block.
        app.toggle_node_bypass("4");
        assert!(app.effective_run_summary().blocked_reason.is_none());
    }

    #[test]
    fn reset_uses_the_latest_saved_copy_after_a_refresh_keeps_the_draft() {
        let mut app = StudioApp::init();
        app.demo_mode = false;
        let server = "http://127.0.0.1:8188";
        app.profile.url = server.into();
        let mut wf = starter_workflow();
        wf.id = "srv-reset".into();
        wf.name = "Resettable".into();
        wf.source = WorkflowSource::Server;
        wf.pinned.clear();
        wf.server = Some(server.into());
        wf.server_file = Some("workflows/Resettable.json".into());
        wf.synced_hash = hash_workflow_state(&wf).ok();
        app.reconcile_server_workflows(
            ServerWorkflowSync {
                workflows: vec![wf.clone()],
                complete_dirs: HashSet::from([WORKFLOW_DIR]),
                ..Default::default()
            },
            true,
        );
        app.select_workflow("srv-reset");
        app.prompt_edit.replace_text("my unsaved draft");
        app.sync_prompt_edits_to_workflow();

        let mut fresh = wf.clone();
        fresh.id = "fresh-uuid".into();
        fresh.server_revision = Some("rev-2".into());
        fresh.prompt = with_input(&fresh.prompt, "2", "text", json!("newer server words"));
        fresh.synced_hash = hash_workflow_state(&fresh).ok();
        app.reconcile_server_workflows(
            ServerWorkflowSync {
                workflows: vec![fresh],
                complete_dirs: HashSet::from([WORKFLOW_DIR]),
                ..Default::default()
            },
            false,
        );
        assert_eq!(
            app.prompt_edit.text, "my unsaved draft",
            "the refresh preserves unsaved work"
        );
        assert!(app.reset_to_saved());
        assert_eq!(
            app.prompt_edit.text, "newer server words",
            "reset uses the latest successful saved copy"
        );
        assert!(app.effective_run_summary().pristine);
    }

    #[test]
    fn a_saved_upscale_graph_offers_no_finish_in_the_summary() {
        let mut app = StudioApp::init();
        app.select_workflow("starter-anima");
        let mut wf = app.active_workflow().unwrap().clone();
        wf.id = "srv-krea-split".into();
        wf.name = "Krea Split".into();
        wf.source = WorkflowSource::Server;
        wf.server = Some(app.profile.url.clone());
        wf.server_file = Some("workflows/Krea Split.json".into());
        wf.prompt = serde_json::from_value(json!({
            "1": {"class_type": "UNETLoader", "inputs": {"unet_name": "krea2_turbo_fp8_scaled.safetensors"}},
            "2": {"class_type": "LoraLoaderModelOnly", "inputs": {"model": ["1", 0], "lora_name": "detail.safetensors", "strength_model": 0.55}},
            "3": {"class_type": "KSampler", "inputs": {"model": ["2", 0], "positive": ["4", 0], "negative": ["5", 0], "latent_image": ["6", 0], "seed": 7, "steps": 9, "cfg": 1.0, "sampler_name": "euler", "scheduler": "simple", "denoise": 1.0}},
            "4": {"class_type": "CLIPTextEncode", "inputs": {"text": "a castle", "clip": ["1", 1]}},
            "5": {"class_type": "CLIPTextEncode", "inputs": {"text": "blurry", "clip": ["1", 1]}},
            "6": {"class_type": "EmptyLatentImage", "inputs": {"width": 832, "height": 1216, "batch_size": 1}},
            "7": {"class_type": "VAEDecode", "inputs": {"samples": ["3", 0], "vae": ["1", 2]}},
            "8": {"class_type": "UpscaleModelLoader", "inputs": {"model_name": "RealESRGAN_x4plus_anime_6B.pth"}},
            "9": {"class_type": "ImageUpscaleWithModel", "inputs": {"upscale_model": ["8", 0], "image": ["7", 0]}},
            "10": {"class_type": "ImageScaleBy", "inputs": {"image": ["9", 0], "upscale_method": "lanczos", "scale_by": 0.375}},
            "11": {"class_type": "SaveImage", "inputs": {"images": ["10", 0], "filename_prefix": "x"}}
        }))
        .unwrap();
        wf.bypassed.clear();
        app.workflows.push(wf.clone());
        app.capture_baseline(&wf);
        app.select_workflow("srv-krea-split");
        // Even a sticky finish choice cannot add a second upscale.
        app.finishes
            .insert("srv-krea-split".into(), comfy_core::finish::Finish::Upscale);
        let summary = app.effective_run_summary();
        assert!(!summary.finish_available, "{summary:?}");
        assert_eq!(summary.finish, comfy_core::finish::Finish::Off);
        assert!(summary.pristine, "{summary:?}");
        // A LoRA strength edit shows as a changed LoRA field.
        app.update_control_value("2", "strength_model", json!(0.8));
        let summary = app.effective_run_summary();
        assert!(summary.changed_fields.contains(&DraftField::Loras), "{summary:?}");
        assert!(app.reset_to_saved());
        let wf = app.active_workflow().unwrap();
        assert_eq!(wf.prompt["2"].inputs["strength_model"], json!(0.55));
    }

    #[test]
    fn rerun_keeps_the_takes_settings_quality_and_project() {
        let mut app = StudioApp::init();
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        let take = app
            .results
            .iter()
            .find(|r| !r.prompt.is_empty() && r.action == ActionKind::Create)
            .cloned()
            .unwrap();
        app.quality = comfy_core::models::Quality::Draft;
        app.active_project = "elsewhere".into();
        app.rerun(&take.id);
        let job = app.queue.last().unwrap();
        assert_eq!(
            steps_of(&job.prompt),
            steps_of(&take.prompt),
            "Draft never shrinks a rerun"
        );
        assert_eq!(
            job.project,
            take.project.clone().unwrap_or_else(|| "default".into())
        );
        assert_eq!(prompt_text(&job.prompt), prompt_text(&take.prompt));
    }

    #[test]
    fn reuse_all_puts_the_takes_settings_back() {
        let mut app = StudioApp::init();
        let take = app
            .results
            .iter()
            .find(|r| !r.prompt.is_empty() && r.action == ActionKind::Create)
            .cloned()
            .unwrap();
        // Change the workflow the take came from so there is something to restore.
        let wf_id = app
            .workflows
            .iter()
            .find(|w| w.name == take.workflow)
            .map(|w| w.id.clone())
            .unwrap();
        app.select_workflow(&wf_id);
        if let Some(wf) = app.active_workflow_mut() {
            for n in wf.prompt.values_mut() {
                if n.inputs.contains_key("steps") {
                    n.inputs.insert("steps".into(), 3.into());
                }
            }
        }
        app.prompt_edit.replace_text("something else");
        app.sync_prompt_edits_to_workflow();
        app.seed_mode = SeedMode::Random;

        app.reuse_result_all(&take.id);
        let wf = app.active_workflow().unwrap();
        assert_eq!(wf.id, wf_id);
        assert_eq!(steps_of(&wf.prompt), steps_of(&take.prompt));
        assert_eq!(seeds_of(&wf.prompt), seeds_of(&take.prompt));
        assert_eq!(app.prompt_edit.text, prompt_text(&take.prompt));
        assert_eq!(app.seed_mode, SeedMode::Fixed);
    }

    fn inputs_of(prompt: &Prompt, key: &str) -> Vec<Value> {
        let mut ids: Vec<&String> = prompt.keys().collect();
        ids.sort();
        ids.into_iter()
            .filter_map(|id| prompt[id].inputs.get(key).cloned())
            .filter(|v| !v.is_array())
            .collect()
    }

    #[test]
    fn vary_uses_the_models_that_made_the_picture_when_the_server_has_no_checkpoints() {
        use comfy_core::types::NodeDefinition;
        let mut app = StudioApp::init();
        let mut defs = app.definitions.clone();
        let mut add = |class: &str, key: &str, value: &str| {
            let def = defs.entry(class.into()).or_insert_with(NodeDefinition::default);
            let spec = def
                .input
                .required
                .entry(key.into())
                .or_insert_with(|| json!([[]]));
            if let Some(list) = spec.get_mut(0).and_then(Value::as_array_mut) {
                list.push(value.into());
            }
        };
        add("UNETLoader", "unet_name", "anima-preview.safetensors");
        add("CLIPLoader", "clip_name", "qwen_3_4b.safetensors");
        add("VAELoader", "vae_name", "qwen_image_vae.safetensors");
        defs.entry("EmptySD3LatentImage".into()).or_default();
        // The server's checkpoints folder is empty.
        defs.get_mut("CheckpointLoaderSimple")
            .unwrap()
            .input
            .required
            .insert("ckpt_name".into(), json!([[]]));
        app.definitions = defs;
        app.route_cache.get_mut().clear();
        app.graph_revision += 1;
        app.adopt_starter_models();

        let mut take = app.results[0].as_ref().clone();
        take.id = "unet-take".into();
        take.animated = false;
        take.media = MediaKind::Image;
        take.action = ActionKind::Create;
        take.server = app.project_server().to_owned();
        take.prompt = serde_json::from_value(json!({
            "1": {"class_type": "UNETLoader", "inputs": {"unet_name": "anima-preview.safetensors", "weight_dtype": "default"}},
            "2": {"class_type": "CLIPLoader", "inputs": {"clip_name": "qwen_3_4b.safetensors", "type": "stable_diffusion"}},
            "3": {"class_type": "VAELoader", "inputs": {"vae_name": "qwen_image_vae.safetensors"}},
            "4": {"class_type": "CLIPTextEncode", "inputs": {"text": "a lighthouse", "clip": ["2", 0]}},
            "5": {"class_type": "CLIPTextEncode", "inputs": {"text": "", "clip": ["2", 0]}},
            "6": {"class_type": "EmptySD3LatentImage", "inputs": {"width": 1024, "height": 1024, "batch_size": 1}},
            "7": {"class_type": "KSampler", "inputs": {"model": ["1", 0], "positive": ["4", 0], "negative": ["5", 0], "latent_image": ["6", 0], "seed": 1, "steps": 30, "cfg": 4.0, "sampler_name": "euler", "scheduler": "simple", "denoise": 1.0}},
            "8": {"class_type": "VAEDecode", "inputs": {"samples": ["7", 0], "vae": ["3", 0]}},
            "9": {"class_type": "SaveImage", "inputs": {"images": ["8", 0], "filename_prefix": "x"}}
        }))
        .unwrap();
        app.results.insert(0, Arc::new(take));
        app.invalidate_takes();

        // The built-in variation names a checkpoint, so on its own Vary would fail.
        let starter = app.workflows.iter().find(|w| w.id == "starter-vary").unwrap();
        assert!(app.allowed_actions(starter).is_empty());
        let take = app.take("unet-take").unwrap().clone();
        assert_eq!(app.action_blocker(ActionKind::Vary, &take), None);

        app.arm_action(ActionKind::Vary, "unet-take", false);
        let w = app.active_workflow().unwrap();
        assert!(w.id.starts_with("vary-from-"), "picked {}", w.id);
        assert_eq!(w.name, "Vary with anima-preview");
        assert_eq!(w.prompt["1"].inputs["unet_name"], json!("anima-preview.safetensors"));
        assert!(w.prompt.values().any(|n| n.class_type == "LoadImage"));
        assert_eq!(app.action, ActionKind::Vary);
    }

    /// The saved 01-turbo-pinup recipe as a server workflow, beside a selected
    /// take from the server's history whose own graph is an unrelated mask job
    /// with a short character prompt.
    fn recipe_and_mask_take(recipe: Prompt) -> StudioApp {
        let mut app = StudioApp::init();
        app.definitions.clear();
        let mut w = app.workflows.iter().find(|w| w.id == "starter-anima").unwrap().clone();
        w.id = "srv-pinup".into();
        w.name = "StudioArt/01-turbo-pinup".into();
        w.source = WorkflowSource::Server;
        w.server = Some(app.project_server().into());
        w.server_file = Some("workflows/StudioArt/01-turbo-pinup.json".into());
        w.prompt = recipe;
        w.bypassed.clear();
        app.workflows.push(w.clone());
        app.capture_baseline(&w);
        app.prompt_templates.insert(w.id.clone(), PromptTemplate::of(&w.prompt));
        app.graph_revision += 1;
        let mut take = app.results[0].as_ref().clone();
        take.id = "mask-take".into();
        take.animated = false;
        take.media = MediaKind::Image;
        take.action = ActionKind::Create;
        take.server = app.project_server().to_owned();
        take.asset.filename = "alive-batch-makima-idle-s1_00125_.png".into();
        take.asset.subfolder = "masks".into();
        take.asset.kind = "output".into();
        take.input_ref = None;
        take.prompt = serde_json::from_value(json!({
            "1": {"class_type": "CLIPTextEncode", "inputs": {"text": "makima \\(chainsaw man\\), "}}
        }))
        .unwrap();
        app.results.insert(0, Arc::new(take));
        app.invalidate_takes();
        app.select_result("mask-take");
        app
    }

    fn pinup() -> Prompt {
        serde_json::from_str(include_str!("../../comfy-core/testdata/turbo_pinup_api.json")).unwrap()
    }

    /// Every saved value of the recipe the bug report names, as the next run sends it.
    fn assert_runs_as_saved(app: &StudioApp, saved: &Prompt, guide: &str) {
        let run = app.draft_prompt().expect("a runnable draft").prompt;
        let input = |id: &str, key: &str| run[id].inputs[key].clone();
        assert_eq!(input("4", "text"), saved["4"].inputs["text"], "full positive prompt");
        assert_eq!(app.prompt_edit.text, saved["4"].inputs["text"].as_str().unwrap());
        assert_eq!(input("10", "image"), json!(guide), "line guide");
        assert_eq!(input("13", "text"), saved["13"].inputs["text"], "LoRA tag");
        for key in ["steps", "cfg", "sampler_name", "scheduler", "denoise"] {
            assert_eq!(input("7", key), saved["7"].inputs[key], "sampler {key}");
        }
        for key in ["width", "height", "batch_size"] {
            assert_eq!(input("6", key), saved["6"].inputs[key], "size {key}");
        }
    }

    /// Bug report: picking the recipe with a mask take selected bound the mask to
    /// the line guide and replaced the prompt with the mask's "makima" prompt.
    #[test]
    fn a_guide_recipe_keeps_its_prompt_guide_and_settings_with_a_take_selected() {
        let saved = pinup();
        let mut app = recipe_and_mask_take(saved.clone());
        assert_eq!(app.selected_result_id.as_deref(), Some("mask-take"));
        app.pick_workflow("srv-pinup");
        assert_eq!(app.active_workflow_id, "srv-pinup");
        assert_eq!(app.action, ActionKind::Create);
        assert!(app.source.is_none(), "no take was picked as a source");
        let guide = "mado_cache_stand_neutral-pad_f7b0b67e16d8976e.png";
        assert_runs_as_saved(&app, &saved, guide);

        // Vary on that take never routes through the guide recipe.
        app.arm_action(ActionKind::Vary, "mask-take", false);
        assert_ne!(app.active_workflow_id, "srv-pinup");
        // Back on Create, the recipe is as saved.
        app.arm_action(ActionKind::Create, "mask-take", false);
        app.pick_workflow("srv-pinup");
        assert_runs_as_saved(&app, &saved, guide);
    }

    /// Bug report: arming a source action on a saved workflow replaced its own
    /// prompt with the take's. An explicitly picked take still fills the source.
    #[test]
    fn vary_on_a_saved_workflow_keeps_its_prompt_and_binds_only_the_picked_take() {
        let mut saved = pinup();
        // The img2img form of the recipe: the loader is also the starting latent.
        saved.insert(
            "20".into(),
            serde_json::from_value(json!({"class_type": "VAEEncode", "inputs": {"pixels": ["10", 0], "vae": ["3", 0]}}))
                .unwrap(),
        );
        saved.get_mut("7").unwrap().inputs.insert("latent_image".into(), json!(["20", 0]));
        let mut app = recipe_and_mask_take(saved.clone());
        app.arm_action(ActionKind::Vary, "mask-take", false);
        assert_eq!(app.active_workflow_id, "srv-pinup");
        assert_eq!(app.action, ActionKind::Vary);
        assert_eq!(app.source.as_deref(), Some("mask-take"));
        assert_runs_as_saved(&app, &saved, "masks/alive-batch-makima-idle-s1_00125_.png [output]");
    }

    #[test]
    fn pickers_name_built_in_workflows_by_their_model() {
        let app = StudioApp::init();
        let name = |id: &str| app.preset_name(app.workflows.iter().find(|w| w.id == id).unwrap());
        assert_eq!(name("starter-sdxl"), "SDXL");
        assert_eq!(name("starter-anima-dit"), "Anima");
        assert_eq!(name("starter-h3-gguf-create"), "MiniMax H3 Image GGUF");
        assert_eq!(name("starter-h3-gguf-edit"), "MiniMax H3 Image GGUF edit");
        assert_eq!(name("starter-flux3-edit"), "Flux 3 edit");
        assert_eq!(name("starter-edit"), "Flux Kontext");
        // No two built-in workflows share a name in a list.
        let mut names: Vec<String> = app.workflows.iter().map(|w| app.preset_name(w)).collect();
        let total = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), total);
        // Variations and upscalers say what they do instead.
        assert_eq!(name("starter-vary"), "Image variation");
        assert_eq!(name("starter-upscale-refine"), "Upscale and refine");
        // A built-in workflow the demo server can't run says what it needs.
        let anima = app.workflows.iter().find(|w| w.id == "starter-anima-dit").unwrap();
        assert!(app.workflow_blocker(anima).unwrap().starts_with("Needs a model like anima"));
        assert!(app.blocked_starters(ActionKind::Create).iter().any(|(w, _)| w.id == "starter-anima-dit"));
        let sdxl = app.workflows.iter().find(|w| w.id == "starter-sdxl").unwrap();
        assert_eq!(app.workflow_blocker(sdxl), None);
    }


    #[test]
    fn upscale_follows_the_style_of_the_picture() {
        let mut app = StudioApp::init();
        app.action_workflows.clear();
        // The refine pass runs on Anima, so the server needs its model.
        app.definitions
            .get_mut("UNETLoader")
            .and_then(|d| d.input.required.get_mut("unet_name"))
            .and_then(|v| v.get_mut(0))
            .and_then(Value::as_array_mut)
            .unwrap()
            .push(json!("anima-base-v1.0.safetensors"));
        app.route_cache.get_mut().clear();
        app.graph_revision += 1;
        let take = |app: &StudioApp, file: &str| {
            app.results
                .iter()
                .find(|r| r.asset.filename == file)
                .map(|r| r.id.clone())
                .unwrap()
        };
        let anime = take(&app, "observatory_starlight_0003.png");
        let photo = take(&app, "courtyard_dusk_0004.png");
        let ids = |app: &StudioApp, id: &str| -> Vec<String> {
            app.choices(ActionKind::Upscale, Some(id))
                .iter()
                .map(|w| w.id.clone())
                .collect()
        };
        assert_eq!(
            ids(&app, &anime),
            ["starter-upscale", "starter-upscale-refine", "starter-seedvr2-upscale"]
        );
        assert_eq!(ids(&app, &photo)[0], "starter-seedvr2-upscale");
        // Upscaling a photo doesn't make SeedVR2 the anime pictures' choice too.
        app.arm_action(ActionKind::Upscale, &photo, false);
        assert_eq!(app.active_workflow_id, "starter-seedvr2-upscale");
        assert_eq!(ids(&app, &anime)[0], "starter-upscale");
        // A route picked by hand leads for every picture.
        app.pick_workflow("starter-upscale-refine");
        assert_eq!(ids(&app, &photo)[0], "starter-upscale-refine");
        app.action_workflows.clear();

        // Without the SeedVR2 node, photos fall back to the plain upscale model.
        for class in ["SeedVR2LoadDiTModel", "SeedVR2LoadVAEModel", "SeedVR2VideoUpscaler"] {
            app.definitions.remove(class);
        }
        app.route_cache.get_mut().clear();
        app.graph_revision += 1;
        assert_eq!(ids(&app, &photo), ["starter-upscale", "starter-upscale-refine"]);
    }

    #[test]
    fn minimax_h3_leads_each_mode_when_the_server_has_it() {
        let mut app = StudioApp::init();
        app.action_workflows.clear();
        // The server has H3's diffusion models; its encoders and VAEs come in with the
        // starters' own option lists.
        app.definitions
            .get_mut("UNETLoader")
            .and_then(|d| d.input.required.get_mut("unet_name"))
            .and_then(|v| v.get_mut(0))
            .and_then(Value::as_array_mut)
            .unwrap()
            .extend([
                json!("minimax_h3_image_pruned_int8_convrot.safetensors"),
                json!("minimax_h3_fl2va_pruned_int8_convrot.safetensors"),
            ]);
        app.route_cache.get_mut().clear();
        app.graph_revision += 1;
        let take = app
            .feed_results()
            .find(|r| !r.animated && r.media == MediaKind::Image && app.eligible_source(r))
            .map(|r| r.id.clone())
            .unwrap();
        let first = |app: &StudioApp, a: ActionKind| {
            app.choices(a, Some(&take))
                .first()
                .map(|w| w.id.clone())
                .unwrap_or_default()
        };
        assert_eq!(first(&app, ActionKind::Edit), "starter-h3-edit");
        assert_eq!(first(&app, ActionKind::Animate), "starter-h3-animate");
        app.select_workflow("starter-sdxl");
        app.prefer_runnable_create_starter();
        assert_eq!(app.active_workflow_id, "starter-h3-create");
        assert!(
            !app.action_workflows.contains_key(&ActionKind::Create),
            "picking for them isn't their pick"
        );

        // Someone who picked Anima for anime keeps it, launch after launch.
        app.definitions
            .get_mut("UNETLoader")
            .and_then(|d| d.input.required.get_mut("unet_name"))
            .and_then(|v| v.get_mut(0))
            .and_then(Value::as_array_mut)
            .unwrap()
            .push(json!("anima_aesthetic_v1.1.safetensors"));
        app.route_cache.get_mut().clear();
        app.graph_revision += 1;
        app.adopt_starter_models();
        let anima = app.workflows.iter().find(|w| w.id == "starter-anima-dit").unwrap();
        assert_eq!(anima.prompt["1"].inputs["unet_name"], json!("anima_aesthetic_v1.1.safetensors"));
        assert_eq!(anima.prompt["4"].inputs["width"], json!(1024), "Anima's own size");
        app.pick_workflow("starter-anima-dit");
        app.select_workflow("starter-sdxl");
        app.prefer_runnable_create_starter();
        assert_eq!(app.active_workflow_id, "starter-anima-dit");
        app.action_workflows.remove(&ActionKind::Create);

        // Without H3's models on the server, the other built-ins take over.
        let unets = app
            .definitions
            .get_mut("UNETLoader")
            .and_then(|d| d.input.required.get_mut("unet_name"))
            .and_then(|v| v.get_mut(0))
            .and_then(Value::as_array_mut)
            .unwrap();
        unets.retain(|v| !v.as_str().unwrap_or("").contains("minimax"));
        app.route_cache.get_mut().clear();
        app.graph_revision += 1;
        assert!(!first(&app, ActionKind::Edit).starts_with("starter-h3"));
        assert!(!first(&app, ActionKind::Animate).starts_with("starter-h3"));
        app.select_workflow("starter-sdxl");
        app.prefer_runnable_create_starter();
        assert!(!app.active_workflow_id.starts_with("starter-h3"));
    }

    #[test]
    fn qwen_model_pick_switches_the_whole_graph_and_preserves_the_anima_draft() {
        let mut app = StudioApp::init();
        let model = "qwen_image_2.1_int8_convrot.safetensors";
        let speed = r"speed\Qwen-Image-2.1-viggle-turbo-v0.2.1-6step-lora-r128.safetensors";
        app.definitions.get_mut("UNETLoader").unwrap().input.required
            .insert("unet_name".into(), json!([[model, "anima-base-v1.0.safetensors"]]));
        app.definitions.get_mut("LoraLoaderModelOnly").unwrap().input.required
            .insert("lora_name".into(), json!(["COMBO", {"options": [speed]}]));
        app.adopt_starter_models();
        app.select_workflow("starter-anima-dit");
        app.prompt_edit.replace_text("a teapot on a blue table");
        app.choose_model("1", "unet_name", model);
        assert_eq!(app.active_workflow_id, "starter-qwen21-create");
        assert_eq!(app.prompt_edit.text, "a teapot on a blue table");
        let graph = &app.active_workflow().unwrap().prompt;
        assert_eq!(graph["2"].inputs["clip_name"], "qwen3vl_8b_int8_convrot.safetensors");
        assert_eq!(graph["3"].inputs["vae_name"], "qwen_image_2.1_vae_bf16.safetensors");
        assert_eq!(graph["7"].inputs["steps"], 6);
        assert_eq!(graph["11"].inputs["lora_name"], speed);
        assert_eq!(primary_prompt_target(graph).unwrap().1, "prompt");
        assert_eq!(negative_prompt_text(graph).unwrap().1, "negative_prompt");
        app.select_workflow("starter-anima-dit");
        assert_eq!(app.prompt_edit.text, "a teapot on a blue table");
        assert_ne!(app.active_workflow().unwrap().prompt["1"].inputs["unet_name"], model);
    }

    #[test]
    fn choosing_a_model_from_another_size_class_leaves_the_size_alone() {
        let mut app = StudioApp::init();
        app.select_workflow("starter-sdxl");
        let (node, key) = app
            .active_workflow()
            .unwrap()
            .prompt
            .iter()
            .find(|(_, n)| n.inputs.contains_key("ckpt_name"))
            .map(|(id, _)| (id.clone(), "ckpt_name"))
            .unwrap();
        let size = |app: &StudioApp| {
            let p = &app.active_workflow().unwrap().prompt;
            let n = p.values().find(|n| n.inputs.contains_key("width")).unwrap();
            (
                n.inputs["width"].as_u64().unwrap(),
                n.inputs["height"].as_u64().unwrap(),
            )
        };
        let before = size(&app);
        // Model only: SD 1.5 at the SDXL size stays put until the person resizes.
        app.choose_model(&node, key, "v1-5-pruned-emaonly.safetensors");
        assert_eq!(size(&app), before);
        app.choose_model(&node, key, "animagine-xl-4.0.safetensors");
        assert_eq!(size(&app), before);
    }

    #[test]
    fn turbo_model_swap_is_model_only_and_applying_the_profile_is_explicit() {
        let mut app = StudioApp::init();
        app.switch_workflow_keeping_prompt("starter-anima-dit");
        let (node, key) = app
            .active_workflow()
            .unwrap()
            .prompt
            .iter()
            .find(|(_, n)| n.inputs.contains_key("unet_name"))
            .map(|(id, _)| (id.clone(), "unet_name"))
            .unwrap();
        let sampler = app
            .active_workflow()
            .unwrap()
            .prompt
            .iter()
            .find(|(_, n)| n.class_type.to_ascii_lowercase().contains("sampler"))
            .map(|(id, _)| id.clone())
            .unwrap();
        // A short er_sde second pass behind the main sampler.
        if let Some(wf) = app.active_workflow_mut() {
            wf.prompt.insert(
                "42".into(),
                comfy_core::types::PromptNode {
                    class_type: "KSamplerAdvanced".into(),
                    inputs: [
                        ("model".into(), json!([sampler.clone(), 0])),
                        ("steps".into(), json!(5)),
                        ("cfg".into(), json!(4.0)),
                        ("sampler_name".into(), json!("er_sde")),
                        ("scheduler".into(), json!("karras")),
                    ]
                    .into_iter()
                    .collect(),
                    _meta: None,
                },
            );
        }
        app.route_cache.get_mut().remove(&app.active_workflow_id.clone());
        let input = |app: &StudioApp, key: &str| {
            app.active_workflow().unwrap().prompt[&sampler].inputs[key].clone()
        };
        let second = |app: &StudioApp, key: &str| {
            app.active_workflow().unwrap().prompt["42"].inputs[key].clone()
        };
        // Start from values the Turbo profile does not use.
        app.update_control_value(&sampler, "sampler_name", json!("dpmpp_2m"));
        app.update_control_value(&sampler, "scheduler", json!("karras"));
        assert_eq!(input(&app, "steps"), json!(30));

        // Picking the Turbo file alone changes only the file.
        app.choose_model(&node, key, "One obsession_animaV5turbo.safetensors");
        assert_eq!(input(&app, "steps"), json!(30), "no silent sampler rewrite");
        assert_eq!(input(&app, "cfg"), json!(4.0));
        assert_eq!(input(&app, "sampler_name"), json!("dpmpp_2m"));
        assert_eq!(second(&app, "steps"), json!(5), "the er_sde pass is untouched");
        assert_eq!(second(&app, "sampler_name"), json!("er_sde"));

        // The recommendation reports the Turbo profile without applying it.
        let profile = app
            .model_sampling_recommendation("One obsession_animaV5turbo.safetensors")
            .expect("Turbo profile");
        assert_eq!(profile.steps, 10);
        assert_eq!(profile.sampler_name, "euler");

        // Applying it on purpose writes the profile passes fed by the loader.
        assert!(app.apply_sampling_recommendation(&node, "One obsession_animaV5turbo.safetensors"));
        assert_eq!(input(&app, "steps"), json!(10), "Turbo steps");
        assert_eq!(input(&app, "cfg"), json!(1.0), "Turbo CFG");
        assert_eq!(input(&app, "sampler_name"), json!("euler"), "Turbo sampler");
        assert_eq!(input(&app, "scheduler"), json!("simple"), "Turbo scheduler");
        assert_eq!(second(&app, "steps"), json!(10), "fed passes take the profile");

        // Switching models again rewrites nothing, and a hand edit stands until
        // the recommendation is applied again on purpose.
        app.choose_model(&node, key, "anima-base-v1.0.safetensors");
        assert_eq!(input(&app, "steps"), json!(10), "no silent restore");
        app.update_control_value(&sampler, "steps", json!(20));
        app.choose_model(&node, key, "Anima-Turbo-v1.1.safetensors");
        assert_eq!(input(&app, "steps"), json!(20), "hand edit kept");
        assert!(app.apply_sampling_recommendation(&node, "Anima-Turbo-v1.1.safetensors"));
        assert_eq!(input(&app, "steps"), json!(10), "explicit apply wins");
        assert!(!app.apply_sampling_recommendation(&node, "anima-base-v1.0.safetensors"));
    }

    #[test]
    fn krea2_turbo_model_swap_is_model_only_until_the_profile_is_applied() {
        let mut app = StudioApp::init();
        app.switch_workflow_keeping_prompt("starter-krea2-create");
        let (node, key) = app
            .active_workflow()
            .unwrap()
            .prompt
            .iter()
            .find(|(_, n)| n.inputs.contains_key("unet_name"))
            .map(|(id, _)| (id.clone(), "unet_name"))
            .unwrap();
        let sampler = app
            .active_workflow()
            .unwrap()
            .prompt
            .iter()
            .find(|(_, n)| n.class_type.to_ascii_lowercase().contains("sampler"))
            .map(|(id, _)| id.clone())
            .unwrap();
        let input = |app: &StudioApp, key: &str| {
            app.active_workflow().unwrap().prompt[&sampler].inputs[key].clone()
        };
        app.update_control_value(&sampler, "steps", json!(28));
        app.update_control_value(&sampler, "cfg", json!(3.0));
        app.update_control_value(&sampler, "sampler_name", json!("dpmpp_2m"));
        app.update_control_value(&sampler, "scheduler", json!("karras"));

        app.choose_model(&node, key, "krea2_turbo_fp8_scaled.safetensors");
        assert_eq!(input(&app, "steps"), json!(28), "model only");
        assert_eq!(input(&app, "cfg"), json!(3.0));

        assert!(app.apply_sampling_recommendation(&node, "krea2_turbo_fp8_scaled.safetensors"));
        assert_eq!(input(&app, "steps"), json!(8), "Krea 2 Turbo steps");
        assert_eq!(input(&app, "cfg"), json!(1.0), "Krea 2 Turbo CFG");
        assert_eq!(input(&app, "sampler_name"), json!("euler"), "Krea 2 Turbo sampler");
        assert_eq!(input(&app, "scheduler"), json!("simple"), "Krea 2 Turbo scheduler");

        app.choose_model(&node, key, "sick_ollie_krea2_mxfp8.safetensors");
        assert_eq!(input(&app, "steps"), json!(8), "no silent restore");
    }

    #[test]
    fn reuse_brings_back_model_size_and_sampler_from_another_workflow() {
        let mut app = StudioApp::init();
        let take = app
            .results
            .iter()
            .find(|r| !r.prompt.is_empty() && r.action == ActionKind::Create)
            .cloned()
            .unwrap();
        let wf_id = app
            .workflows
            .iter()
            .find(|w| w.name == take.workflow)
            .map(|w| w.id.clone())
            .unwrap();
        // Scramble everything the take used, then move to a different workflow.
        app.select_workflow(&wf_id);
        if let Some(wf) = app.active_workflow_mut() {
            for n in wf.prompt.values_mut() {
                for (k, v) in [
                    ("ckpt_name", Value::from("other.safetensors")),
                    ("width", 640.into()),
                    ("height", 1536.into()),
                    ("cfg", 1.5.into()),
                    ("sampler_name", "euler".into()),
                ] {
                    if n.inputs.contains_key(k) {
                        n.inputs.insert(k.into(), v);
                    }
                }
            }
        }
        let other = app
            .workflows
            .iter()
            .find(|w| w.id != wf_id && !w.prompt.is_empty())
            .map(|w| w.id.clone())
            .unwrap();
        app.select_workflow(&other);
        app.quality = comfy_core::models::Quality::Draft;

        app.reuse_result_all(&take.id);
        let wf = app.active_workflow().unwrap();
        assert_eq!(wf.id, wf_id);
        for key in ["ckpt_name", "width", "height", "cfg", "sampler_name", "steps"] {
            assert_eq!(inputs_of(&wf.prompt, key), inputs_of(&take.prompt, key), "{key}");
        }
        assert_eq!(app.quality, comfy_core::models::Quality::Final);
        let neg = negative_prompt_text(&take.prompt).map(|(_, _, t)| t).unwrap_or_default();
        assert_eq!(app.negative_edit.text, neg);
    }

    #[test]
    fn reusing_a_draft_take_brings_back_draft_not_its_steps() {
        let mut app = StudioApp::init();
        let mut take = app
            .results
            .iter()
            .find(|r| !r.prompt.is_empty() && r.action == ActionKind::Create)
            .map(|r| (**r).clone())
            .unwrap();
        let wf = Workflow {
            name: take.workflow.clone(),
            prompt: take.prompt.clone(),
            ..starter_workflow()
        };
        let family = app.capabilities(&wf).family;
        let draft = comfy_core::models::profile(family).draft_steps;
        if draft == 0 {
            return;
        }
        take.prompt = comfy_core::models::apply_quality(
            &take.prompt,
            family,
            comfy_core::models::Quality::Draft,
        );
        take.id = "draft-take".into();
        take.prompt_id = "draft-take".into();
        app.results.insert(0, Arc::new(take.clone()));
        app.invalidate_takes();
        let wf_id = app
            .workflows
            .iter()
            .find(|w| w.name == take.workflow)
            .map(|w| w.id.clone())
            .unwrap();
        let before = steps_of(&app.workflows.iter().find(|w| w.id == wf_id).unwrap().prompt);

        app.reuse_result_all("draft-take");
        assert_eq!(app.quality, comfy_core::models::Quality::Draft);
        assert_eq!(steps_of(&app.active_workflow().unwrap().prompt), before);
    }

    #[test]
    fn a_tile_already_on_screen_asks_again_for_a_dropped_picture() {
        let mut app = StudioApp::init();
        app.demo_mode = false;
        let id = app.results[0].id.clone();
        app.visible_images.insert(id.clone());
        app.result_images.clear();
        app.fetching_assets.clear();
        let (wanted, _) = app.visible_assets_wanted(0.0);
        assert!(wanted.iter().any(|r| r.id == id));
        // A failed download waits before it is tried again, then gives up after five.
        app.asset_retry.insert(id.clone(), (1, 1.0));
        let (wanted, retry) = app.visible_assets_wanted(0.0);
        assert!(!wanted.iter().any(|r| r.id == id));
        assert_eq!(retry, Some(1.0));
        assert!(app.visible_assets_wanted(1.5).0.iter().any(|r| r.id == id));
        app.asset_retry.insert(id.clone(), (5, 0.0));
        assert!(!app.visible_assets_wanted(9.0).0.iter().any(|r| r.id == id));
    }

    #[test]
    fn a_locked_seed_batch_makes_different_pictures() {
        let mut app = StudioApp::init();
        app.queue.clear();
        app.run_phase = ActiveRunPhase::Idle;
        app.select_workflow("starter-sdxl");
        app.seed_mode = SeedMode::Fixed;
        app.batch_runs = 2;
        app.generate(0.0);
        let seeds: Vec<u64> = app.queue.iter().flat_map(|j| seeds_of(&j.prompt)).collect();
        assert_eq!(seeds.len(), 2);
        assert_eq!(seeds[1], seeds[0] + 1);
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
                url: "http://192.0.2.1:8188".into(),
                ssh_host: String::new(),
                service: String::new(),
            },
            ServerProfile {
                name: "Server B".into(),
                url: "http://192.0.2.2:8188".into(),
                ssh_host: String::new(),
                service: String::new(),
            },
        ];
        let covers = ComparisonCovers::decode(
            &app.server_profiles[0].url,
            &crate::preset_art::test_manifest(),
            ComparisonCovers::default(),
        );
        app.comparison_covers = covers.clone();
        assert!(!app.comparison_covers.images.is_empty());
        app.switch_server_profile(1);
        assert!(app.comparison_covers.images.is_empty());
        assert!(app.results.is_empty());
        assert!(
            app.workflows
                .iter()
                .all(|w| w.source != WorkflowSource::Server)
        );
        assert_ne!(app.connection_gen, old_gen);

        // A stale response stamped with the old generation is ignored.
        app.connection = ConnectionState::Connected;
        let _ = tx.send(WorkerMessage::Scoped(
            old_gen,
            Box::new(WorkerMessage::WorkflowsLoaded {
                sync: ServerWorkflowSync { covers, ..Default::default() },
                announce: false,
            }),
        ));
        let _ = tx.send(WorkerMessage::Scoped(
            old_gen,
            Box::new(WorkerMessage::HistoryResults(
                "old".into(),
                SocketEvent::ExecutionSuccess {
                    prompt_id: Some("old".into()),
                },
                demo_results(),
            )),
        ));
        let mut rune_tx = rune::Tx::default();
        app.poll(1.0, &mut rune_tx);
        assert!(app.results.is_empty());
        assert!(app.comparison_covers.images.is_empty());
    }

    #[test]
    fn service_stop_and_restart_require_confirmation_when_queued() {
        let mut app = StudioApp::init();
        app.queue.push(QueuedJob {
            prompt_id: "p1".into(),
            workflow_name: "SDXL Studio".into(),
            summary: "test".into(),
            state: JobState::Running {
                step: 0,
                max: 0,
                node: None,
            },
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
    fn windows_service_reports_host_queue_refusal_and_ignores_stale_stop() {
        let mut app = StudioApp::init();
        let (tx, rx) = mpsc::channel();
        app.demo_mode = false;
        app.last_demo_mode = false;
        app.profile.service = comfy_core::client::WINDOWS_COMFYUI_SERVICE.into();
        app.profile_service_edit.replace_text(&app.profile.service);
        app.connection = ConnectionState::Connected;
        app.rx = Some(rx);
        app.service_request = 1;
        app.windows_service_action = Some("stop");
        let refusal = "Stop refused: ComfyUI has 0 running and 1 queued jobs.";
        tx.send(WorkerMessage::ServiceStatus {
            request: 1,
            result: Err(refusal.into()),
        })
        .unwrap();
        let mut rune_tx = rune::Tx::default();
        app.poll(1.0, &mut rune_tx);
        assert_eq!(app.service_message.as_deref(), Some(refusal));
        assert_eq!(app.connection, ConnectionState::Connected);
        assert!(!app.windows_service_busy());

        app.reset_service_control();
        tx.send(WorkerMessage::ServiceStatus {
            request: 1,
            result: Ok("inactive".into()),
        })
        .unwrap();
        app.poll(2.0, &mut rune_tx);
        assert_eq!(app.connection, ConnectionState::Connected);

        app.windows_service_action = Some("stop");
        tx.send(WorkerMessage::ServiceStatus {
            request: app.service_request,
            result: Ok("inactive".into()),
        })
        .unwrap();
        app.poll(3.0, &mut rune_tx);
        assert_eq!(app.connection, ConnectionState::Disconnected);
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
                state: JobState::Running {
                    step: 0,
                    max: 0,
                    node: None,
                },
                ..Default::default()
            },
            QueuedJob {
                prompt_id: "pending-2".into(),
                workflow_name: "SDXL Studio".into(),
                summary: "queued".into(),
                state: JobState::Queued,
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
    fn workflow_cleanup_preserves_optimized_and_unrelated_files() {
        for name in [
            "StudioArt/16-turbo-krea.json",
            "StudioArt/22-moss-diives-fast.json",
            "StudioArt/25-moss-diives-20.json",
            "StudioArt/26-moss-diives-turbo.json",
            "My art/05-animaedit.json",
            "CharacterBase/New.json",
            "Archive study.json",
        ] {
            assert!(!archived_workflow(name), "{name}");
        }
    }

    fn workflow_sync_fixture(manifest: Option<String>) -> ServerWorkflowSync {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        let graph = json!({
            "nodes": [{
                "id": 1, "type": "CLIPTextEncode", "inputs": [],
                "widgets_values": ["Text from the server"]
            }],
            "links": []
        });
        let fixture = std::thread::spawn(move || {
            let mut responses = HashMap::from([
                (
                    "/userdata?dir=workflows&recurse=true",
                    Some(json!([
                        {"path": "/workflows/nested/Picture.json"},
                        "nested\\Picture.json",
                        "StudioArt\\Archive\\old.json",
                        "CharacterBase/40-base-sheet.json",
                        "/workflows/StudioArt/05-animaedit.json",
                        "Unavailable.json",
                        "MissingModel.json",
                    ]).to_string()),
                ),
                ("/userdata/workflows%2Fnested%2FPicture.json", Some(graph.to_string())),
                ("/userdata/workflows%2FUnavailable.json", Some(json!({
                    "1": {"class_type": "UnavailableNode", "inputs": {}}
                }).to_string())),
                ("/userdata/workflows%2FMissingModel.json", Some(json!({
                    "1": {"class_type": "CheckpointLoaderSimple", "inputs": {"ckpt_name": "missing.safetensors"}}
                }).to_string())),
                (
                    "/userdata?dir=comfy-studio%2Frecipes&recurse=true",
                    Some("[]".to_string()),
                ),
                ("/userdata/comfy-studio%2Fworkflow-covers.json", manifest),
            ]);
            while !responses.is_empty() {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut lines = BufReader::new(&stream).lines();
                let request = lines.next().unwrap().unwrap();
                let path = request.strip_prefix("GET ").unwrap().strip_suffix(" HTTP/1.1").unwrap();
                let body = responses.remove(path).expect("one GET per userdata file");
                for line in lines {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                let status = if body.is_some() { "200 OK" } else { "404 Not Found" };
                let body = body.unwrap_or_default();
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len(),
                )
                .unwrap();
            }
        });
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let client = Arc::new(ComfyClient::new().unwrap());
        let sync = runtime.block_on(fetch_server_workflows(
            &client, &server, &sdxl_defs(), ComparisonCovers::default(), WorkflowFilter::default(),
        ));
        fixture.join().unwrap();
        assert!(!sync.incomplete);
        assert_eq!(sync.workflows.len(), 1);
        sync
    }

    #[test]
    fn server_workflow_sync_tolerates_missing_or_invalid_comparison_covers() {
        for manifest in [None, Some("invalid".into())] {
            let sync = workflow_sync_fixture(manifest);
            assert!(sync.covers.images.is_empty());
        }
    }

    #[test]
    fn server_workflow_sync_maps_widgets_from_live_definitions() {
        let sync = workflow_sync_fixture(Some(crate::preset_art::test_manifest()));
        let wf = &sync.workflows[0];
        assert_eq!(
            wf.server_file.as_deref(),
            Some("workflows/nested/Picture.json")
        );
        assert_eq!(prompt_text(&wf.prompt), "Text from the server");
        assert!(sync.covers.images.contains_key(wf.server_file.as_ref().unwrap()));
        assert!(!has_unsaved_edits(wf));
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
        wf_a.pinned.clear();
        wf_a.server = Some(server.into());
        wf_a.server_file = Some("workflows/Alpha.json".into());
        wf_a.synced_hash = hash_workflow_state(&wf_a).ok();

        let mut wf_b = starter_workflow();
        wf_b.id = "srv-b".into();
        wf_b.name = "Beta".into();
        wf_b.source = WorkflowSource::Server;
        wf_b.pinned.clear();
        wf_b.server = Some(server.into());
        wf_b.server_file = Some("workflows/Beta.json".into());
        wf_b.synced_hash = hash_workflow_state(&wf_b).ok();

        let mut recipe = wf_b.clone();
        recipe.id = "recipe-b".into();
        recipe.source = WorkflowSource::Preset;
        recipe.server_file = Some(format!("{RECIPE_DIR}/Beta.json"));
        recipe.synced_hash = hash_workflow_state(&recipe).ok();

        app.reconcile_server_workflows(
            ServerWorkflowSync {
                workflows: vec![wf_a.clone(), wf_b, recipe],
                complete_dirs: HashSet::from([WORKFLOW_DIR]),
                ..Default::default()
            },
            true,
        );
        // Server workflows lead the list and auto-select over the clean starter.
        assert_eq!(app.workflows[0].name, "Alpha");
        assert_eq!(app.active_workflow_id, "srv-a");
        assert!(!app.unsaved(&app.workflows[0]));

        // Re-sync with Beta removed and Alpha updated: keeps Alpha's id, prunes Beta.
        let mut wf_a2 = wf_a;
        wf_a2.id = "new-uuid".into();
        wf_a2.prompt = with_input(&wf_a2.prompt, "2", "text", json!("updated prompt"));
        wf_a2.synced_hash = hash_workflow_state(&wf_a2).ok();
        app.reconcile_server_workflows(
            ServerWorkflowSync {
                workflows: vec![wf_a2],
                complete_dirs: HashSet::from([WORKFLOW_DIR, RECIPE_DIR]),
                ..Default::default()
            },
            false,
        );
        assert_eq!(app.active_workflow_id, "srv-a");
        assert_eq!(app.prompt_edit.text, "updated prompt");
        assert!(!app.workflows.iter().any(|w| w.name == "Beta"));

        // A failed file read still lists its path. Keep the loaded version until a retry.
        app.reconcile_server_workflows(
            ServerWorkflowSync {
                listed: HashSet::from(["workflows/Alpha.json".into()]),
                complete_dirs: HashSet::from([WORKFLOW_DIR]),
                incomplete: true,
                ..Default::default()
            },
            false,
        );
        assert_eq!(app.active_workflow_id, "srv-a");

        // Even a confirmed remote deletion must preserve unsaved local changes.
        app.prompt_edit.replace_text("local edit");
        app.sync_prompt_edits_to_workflow();
        app.reconcile_server_workflows(
            ServerWorkflowSync {
                complete_dirs: HashSet::from([WORKFLOW_DIR]),
                ..Default::default()
            },
            false,
        );
        assert_eq!(app.active_workflow_id, "srv-a");
        assert_eq!(
            prompt_text(&app.active_workflow().unwrap().prompt),
            "local edit"
        );
    }

    #[test]
    fn token_free_draft_survives_a_newer_server_revision() {
        let mut app = StudioApp::init();
        app.demo_mode = false;
        let server = "http://127.0.0.1:8188";
        app.profile.url = server.into();
        let mut wf = starter_workflow();
        wf.id = "srv-draft".into();
        wf.name = "Drafty".into();
        wf.source = WorkflowSource::Server;
        wf.pinned.clear();
        wf.server = Some(server.into());
        wf.server_file = Some("workflows/Drafty.json".into());
        wf.synced_hash = hash_workflow_state(&wf).ok();
        app.reconcile_server_workflows(
            ServerWorkflowSync {
                workflows: vec![wf.clone()],
                complete_dirs: HashSet::from([WORKFLOW_DIR]),
                ..Default::default()
            },
            true,
        );
        // Select it directly: auto-select depends on saved settings the test
        // must not inherit.
        app.select_workflow("srv-draft");
        assert_eq!(app.active_workflow_id, "srv-draft");

        // Typed token-free: the texts live only in the fields, never synced.
        app.prompt_edit.replace_text("typed but not synced");
        app.negative_edit.replace_text("avoid typed too");
        let mut fresh = wf.clone();
        fresh.id = "fresh-uuid".into();
        fresh.server_revision = Some("rev-2".into());
        fresh.prompt = with_input(&fresh.prompt, "2", "text", json!("server words"));
        fresh.synced_hash = hash_workflow_state(&fresh).ok();
        app.reconcile_server_workflows(
            ServerWorkflowSync {
                workflows: vec![fresh],
                complete_dirs: HashSet::from([WORKFLOW_DIR]),
                ..Default::default()
            },
            false,
        );
        assert_eq!(app.active_workflow_id, "srv-draft", "the draft keeps its workflow");
        assert_eq!(app.prompt_edit.text, "typed but not synced");
        assert_eq!(app.negative_edit.text, "avoid typed too");
        assert_eq!(
            prompt_text(&app.active_workflow().unwrap().prompt),
            "typed but not synced"
        );

        // Avoid-only change, prompt back at the workflow text.
        app.prompt_edit.replace_text(prompt_text(&wf.prompt));
        app.negative_edit.replace_text("only avoid changed");
        let mut fresh = wf.clone();
        fresh.id = "fresh-uuid-2".into();
        fresh.server_revision = Some("rev-3".into());
        fresh.prompt = with_input(&fresh.prompt, "2", "text", json!("server words 3"));
        fresh.synced_hash = hash_workflow_state(&fresh).ok();
        app.reconcile_server_workflows(
            ServerWorkflowSync {
                workflows: vec![fresh],
                complete_dirs: HashSet::from([WORKFLOW_DIR]),
                ..Default::default()
            },
            false,
        );
        assert_eq!(app.active_workflow_id, "srv-draft");
        assert_eq!(app.negative_edit.text, "only avoid changed");
        assert_eq!(app.prompt_edit.text, prompt_text(&wf.prompt));

        // An intentionally empty draft is still a local edit.
        app.prompt_edit.replace_text("");
        app.negative_edit.replace_text("");
        let mut fresh = wf.clone();
        fresh.id = "fresh-uuid-3".into();
        fresh.server_revision = Some("rev-4".into());
        fresh.synced_hash = hash_workflow_state(&fresh).ok();
        app.reconcile_server_workflows(
            ServerWorkflowSync {
                workflows: vec![fresh],
                complete_dirs: HashSet::from([WORKFLOW_DIR]),
                ..Default::default()
            },
            false,
        );
        assert_eq!(app.active_workflow_id, "srv-draft");
        assert_eq!(app.prompt_edit.text, "", "empty draft survives the newer revision");
    }

    #[test]
    fn avoid_only_and_empty_drafts_survive_workflow_switches() {
        let mut app = StudioApp::init();
        app.prompt_edit.replace_text("");
        app.negative_edit.replace_text("no hands");
        app.switch_workflow_keeping_prompt("starter-anima");
        assert_eq!(app.prompt_edit.text, "", "an empty prompt is not replaced");
        assert_eq!(
            app.negative_edit.text, "lowres, bad anatomy, text, cropped",
            "Avoid never transfers across workflows"
        );
        // Back on SDXL its own Avoid draft is still there.
        app.switch_workflow_keeping_prompt("starter-sdxl");
        assert_eq!(app.negative_edit.text, "no hands");

        app.negative_edit.replace_text("");
        app.switch_workflow_keeping_prompt("starter-anima-dit");
        assert_eq!(app.prompt_edit.text, "");
        assert_eq!(
            app.negative_edit.text,
            "worst quality, low quality, score_1, score_2, score_3, blurry, jpeg artifacts, sepia",
            "the destination's own Avoid loads"
        );

        // The caret survives a kept-prompt switch.
        app.prompt_edit.replace_text("0123456789ABCDEF");
        app.prompt_edit.focus = 5;
        app.prompt_edit.anchor = 5;
        app.switch_workflow_keeping_prompt("starter-anima");
        assert_eq!(app.prompt_edit.text, "0123456789ABCDEF");
        assert_eq!(app.prompt_edit.focus, 5);
        assert_eq!(app.prompt_edit.anchor, 5);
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

    /// The app's first take with a prompt, and a copy of it named `empty-take` with none.
    fn takes_with_and_without_prompt(app: &mut StudioApp) -> (String, String) {
        let full = app.results.iter().find(|r| !prompt_text(&r.prompt).is_empty()).unwrap();
        let (id, text) = (full.id.clone(), prompt_text(&full.prompt));
        let mut empty = (**full).clone();
        empty.id = "empty-take".into();
        empty.prompt.clear();
        app.results.push(Arc::new(empty));
        app.invalidate_takes();
        (id, text)
    }

    #[test]
    fn copy_prompt_puts_the_takes_prompt_on_the_clipboard() {
        let mut app = StudioApp::init();
        let (id, text) = takes_with_and_without_prompt(&mut app);
        app.page = Page::Gallery;
        app.prompt_edit.replace_text("my draft");
        crate::stage::run_tile_menu(&mut app, &id, "Copy prompt");
        assert_eq!(app.pending_copy.as_deref(), Some(text.as_str()));
        assert_eq!(app.toasts.last().unwrap().message, "Prompt copied");
        // Copy only copies: the panel and page stay as they were.
        assert_eq!(app.prompt_edit.text, "my draft");
        assert_eq!(app.page, Page::Gallery);
    }

    #[test]
    fn prompt_only_also_copies_the_prompt() {
        let mut app = StudioApp::init();
        let (id, text) = takes_with_and_without_prompt(&mut app);
        crate::stage::run_tile_menu(&mut app, &id, "Prompt only");
        assert_eq!(app.prompt_edit.text, text);
        assert_eq!(app.pending_copy.as_deref(), Some(text.as_str()));
        assert_eq!(app.toasts.last().unwrap().message, "Reused and copied the prompt.");
    }

    #[test]
    fn a_take_without_a_prompt_copies_nothing() {
        let mut app = StudioApp::init();
        takes_with_and_without_prompt(&mut app);
        app.copy_result_prompt("empty-take");
        assert_eq!(app.pending_copy, None);
        assert_eq!(app.toasts.last().unwrap().message, "This take has no prompt to copy.");
        app.reuse_result_prompt("empty-take");
        assert_eq!(app.pending_copy, None);
    }

    #[test]
    fn the_take_menu_lists_copy_prompt_after_prompt_only() {
        let mut app = StudioApp::init();
        let (id, _) = takes_with_and_without_prompt(&mut app);
        let take = app.take(&id).unwrap().clone();
        let names: Vec<_> = crate::stage::tile_menu_entries(&app, &take)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        let at = names.iter().position(|n| *n == "Prompt only").unwrap();
        assert_eq!(names.get(at + 1), Some(&"Copy prompt"), "{names:?}");
    }

    #[test]
    fn a_copy_reaches_the_clipboard_and_mod_shift_c_copies_the_selected_take() {
        use rune::{Env, Key, KeyEvent, Mods, Runtime};
        let mut app = StudioApp::init();
        let (id, text) = takes_with_and_without_prompt(&mut app);
        app.page = Page::Studio;
        app.workspace_mode = WorkspaceMode::App;
        app.selected_result_id = Some(id);
        let mut rt = Runtime::new(app, crate::view, (1440., 900.), Env::new(true, 1.));
        rt.on_key = Some(crate::on_key);
        rt.poll = Some(crate::poll);
        rt.frame(0.);
        rt.key(KeyEvent {
            key: Key::Command('c'),
            mods: Mods { cmd: true, shift: true, ..Default::default() },
        });
        rt.frame(0.016);
        assert_eq!(rt.state.pending_copy, None, "poll hands the text to the clipboard");
        assert_eq!(rt.take_copy_request().as_deref(), Some(text.as_str()));
    }

    #[test]
    fn blurred_draft_survives_control_changes() {
        let mut app = StudioApp::init();
        let wf_id = app.active_workflow_id.clone();
        let (width_node, steps_node) = {
            let wf = app.active_workflow().unwrap().clone();
            let controls = app.controls(&wf);
            (
                controls.iter().find(|c| c.key == "width").unwrap().node_id.clone(),
                controls.iter().find(|c| c.key == "steps").unwrap().node_id.clone(),
            )
        };

        // Type real text in Prompt and Avoid, then blur both fields. The
        // graph still holds the workflow's own texts until a sync point.
        app.prompt_edit.replace_text("a lighthouse in fog");
        app.negative_edit.replace_text("no blurry edges");
        app.prompt_edit.focused = true;
        app.negative_edit.focused = true;
        app.prompt_edit.focused = false;
        app.negative_edit.focused = false;
        let graph_before = prompt_text(&app.active_workflow().unwrap().prompt);
        assert_ne!(graph_before, "a lighthouse in fog", "typing stayed token-free");

        // Size and steps changes are draft edits, not prompt writes.
        app.update_control_value(&width_node, "width", json!(768));
        app.update_control_value(&steps_node, "steps", json!(12));
        assert_eq!(app.prompt_edit.text, "a lighthouse in fog");
        assert_eq!(app.negative_edit.text, "no blurry edges");
        // The next run payload carries the typed draft.
        let payload = app.draft_prompt().expect("a draft prompt");
        assert_eq!(prompt_text(&payload.prompt), "a lighthouse in fog");

        // Avoid-only draft: the prompt sits at the graph text, Avoid moved.
        app.sync_prompt_edits_to_workflow();
        app.negative_edit.replace_text("only avoid changed");
        app.update_control_value(&width_node, "width", json!(1024));
        assert_eq!(app.negative_edit.text, "only avoid changed");
        assert_eq!(
            app.prompt_edit.text,
            prompt_text(&app.active_workflow().unwrap().prompt)
        );

        // Intentionally cleared fields stay cleared.
        app.prompt_edit.replace_text("");
        app.negative_edit.replace_text("");
        app.update_control_value(&width_node, "width", json!(640));
        assert_eq!(app.prompt_edit.text, "", "a cleared prompt is not resurrected");
        assert_eq!(app.negative_edit.text, "");

        // Typing in the focused field is never overwritten.
        app.prompt_edit.replace_text("still typing");
        app.prompt_edit.focused = true;
        app.update_control_value(&width_node, "width", json!(512));
        assert_eq!(app.prompt_edit.text, "still typing");
        app.prompt_edit.focused = false;

        // Writing the prompt target itself does follow the graph, blurred.
        let (node, key, _) = primary_prompt_target(&app.active_workflow().unwrap().prompt)
            .expect("starter has a prompt target");
        app.update_control_value(&node, &key, json!("written by the graph"));
        assert_eq!(app.prompt_edit.text, "written by the graph");
        assert_eq!(app.active_workflow_id, wf_id);
    }

    fn snapshot_job(app: &StudioApp) -> QueuedJob {
        let wf = app.active_workflow().expect("an active workflow");
        let draft = app.draft_prompt().expect("a draft prompt");
        QueuedJob {
            prompt_id: "snapshot-job".into(),
            workflow_name: wf.name.clone(),
            prompt: draft.prompt.clone(),
            quality: app.quality,
            batch_runs: app.batch_runs.max(1),
            finish: app.finish_for(wf),
            action: app.action,
            source: app.source.clone(),
            ..Default::default()
        }
    }

    fn control_target(app: &StudioApp, key: &str) -> (String, String) {
        let wf = app.active_workflow().unwrap().clone();
        app.controls(&wf)
            .iter()
            .find(|c| c.key == key)
            .map(|c| (c.node_id.clone(), c.key.clone()))
            .unwrap_or_else(|| panic!("no {key} control"))
    }

    #[test]
    fn lora_add_and_remove_invalidate_the_run_diff() {
        let mut app = StudioApp::init();
        let job = snapshot_job(&app);
        assert!(
            app.draft_diff_vs(&job).is_empty(),
            "the snapshot matches the draft"
        );
        let lora = comfy_core::workflows::lora_choices(&app.definitions)
            .first()
            .cloned()
            .expect("demo definitions offer a LoRA");
        app.add_lora_to_active(&lora);
        assert!(
            app.draft_diff_vs(&job).contains(&DraftField::Loras),
            "adding a LoRA invalidates the memoised diff"
        );
        let node = app
            .active_workflow()
            .unwrap()
            .prompt
            .iter()
            .find(|(_, n)| n.inputs.contains_key("lora_name"))
            .map(|(id, _)| id.clone())
            .expect("the LoRA node was added");
        app.remove_lora_from_active(&node);
        assert!(
            !app.draft_diff_vs(&job).contains(&DraftField::Loras),
            "removing the LoRA invalidates the diff again"
        );
    }

    #[test]
    fn quality_alone_is_not_settings_but_generic_changes_are() {
        use comfy_core::models::Quality;

        // Quality only: the step count moves with it, nothing else.
        let mut app = StudioApp::init();
        let job = snapshot_job(&app);
        app.set_quality(Quality::Draft);
        assert_eq!(
            app.draft_diff_vs(&job),
            vec![DraftField::Quality],
            "quality alone reads as Quality, not Settings"
        );

        // CFG only: a generic Settings change, no Quality.
        let mut app = StudioApp::init();
        let job = snapshot_job(&app);
        let (node, key) = control_target(&app, "cfg");
        app.update_control_value(&node, &key, json!(7.5));
        let diff = app.draft_diff_vs(&job);
        assert!(diff.contains(&DraftField::Settings), "CFG change: {diff:?}");
        assert!(!diff.contains(&DraftField::Quality));

        // Quality plus CFG: Settings stays, with its own change.
        let mut app = StudioApp::init();
        let job = snapshot_job(&app);
        let (node, key) = control_target(&app, "cfg");
        app.update_control_value(&node, &key, json!(7.5));
        app.set_quality(Quality::Draft);
        let diff = app.draft_diff_vs(&job);
        assert!(diff.contains(&DraftField::Quality), "{diff:?}");
        assert!(
            diff.contains(&DraftField::Settings),
            "Quality plus CFG keeps Settings: {diff:?}"
        );

        // Quality plus Strength (denoise): Settings stays too. The old
        // hand-listed check only compared CFG, Guidance, Sampler and
        // Scheduler, so this change was silently dropped.
        let mut app = StudioApp::init();
        let job = snapshot_job(&app);
        let (node, key) = control_target(&app, "denoise");
        app.update_control_value(&node, &key, json!(0.6));
        app.quality = Quality::Draft;
        let diff = app.draft_diff_vs(&job);
        assert!(
            diff.contains(&DraftField::Settings),
            "Quality plus Strength keeps Settings: {diff:?}"
        );
    }

    #[test]
    fn results_to_graph_keeps_the_prior_draft() {
        let mut app = StudioApp::init();
        let home_id = app.active_workflow_id.clone();
        app.prompt_edit.replace_text("draft before the graph");
        app.negative_edit.replace_text("avoid before the graph");
        assert_ne!(
            prompt_text(&app.active_workflow().unwrap().prompt),
            "draft before the graph",
            "the draft is token-free until the graph opens"
        );
        let take_id = app
            .results
            .iter()
            .find(|r| !r.prompt.is_empty())
            .map(|r| r.id.clone())
            .expect("a demo take with a prompt");
        app.open_result_in_graph(&take_id);
        assert_eq!(app.workspace_mode, WorkspaceMode::Graph);
        app.select_workflow(&home_id);
        assert_eq!(app.prompt_edit.text, "draft before the graph");
        assert_eq!(app.negative_edit.text, "avoid before the graph");
    }
}
