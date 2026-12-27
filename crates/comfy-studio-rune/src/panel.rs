//! The Create panel (brief 3.3): one docked column that replaces the viewer prompt
//! pill, the Tune drawer and the viewer info column. It edits only the draft; a
//! submitted run is a snapshot nothing here can change. The prompt fields bind the
//! same edits as the floating composer, so text, caret and undo survive every
//! layout change, and the field is drawn in exactly one place at a time.

use crate::composer;
use crate::icons;
use crate::state::{ActiveRunPhase, StudioApp};
use crate::theme::{StudioTheme, Type};
use crate::ui;
use crate::viewer::Host;
use comfy_core::capabilities::DraftField;
use comfy_core::types::{ActionKind, SeedMode};
use rune::{Cursor, El, Key, ScrollSpec, Tx, col, el, icon, memo, row, scene_clock, spacer, text};

/// Panel width by content width (brief 3.2): 360, then 320, then 300. Nothing
/// collapses below 300, so the stage keeps at least about 370 px at the minimum.
pub fn panel_width(content_width: f32) -> f32 {
    if content_width >= 1040.0 {
        360.0
    } else if content_width >= 760.0 {
        320.0
    } else {
        300.0
    }
}

pub fn panel_open(s: &StudioApp, host: Host) -> bool {
    if s.inspect && s.can_open_tune_drawer() {
        return s.inspect_panel && (host == Host::Viewer) == s.viewer_fullscreen;
    }
    if host != Host::Viewer && s.sheet_active() {
        return true;
    }
    match host {
        Host::Single => s.panel_single,
        Host::Feed => s.panel_feed,
        Host::Viewer => s.panel_viewer && s.can_open_tune_drawer(),
    }
}

pub fn toggle_panel(s: &mut StudioApp, host: Host) {
    if s.inspect {
        s.inspect_panel = !s.inspect_panel;
        if s.inspect_panel {
            s.panel_details = false;
        }
        return;
    }
    if host != Host::Viewer && s.sheet_active() {
        s.show_sheet(false);
        return;
    }
    match host {
        Host::Single => s.panel_single = !s.panel_single,
        Host::Feed => s.panel_feed = !s.panel_feed,
        Host::Viewer => s.panel_viewer = !s.panel_viewer,
    }
    s.save_settings();
}

/// How many times the panel body actually built, on this thread. B2
/// watches this: a live preview frame alone must not rebuild the panel.
/// Thread-local so parallel tests cannot pollute each other's counts;
/// the app builds panels on its main thread.
thread_local! {
    static PANEL_BUILDS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static PANEL_OVERLAY_BUILDS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

pub fn panel_build_count() -> u64 {
    PANEL_BUILDS.with(|c| c.get())
}

/// How many times the open All-controls Select menu (the volatile overlay
/// split out of the memo) built. Counted separately so overlay work is
/// visible beside the body count, never hidden inside it.
pub fn panel_overlay_build_count() -> u64 {
    PANEL_OVERLAY_BUILDS.with(|c| c.get())
}

/// The whole-panel memo version: everything the body reads, hashed cheaply.
/// A live preview frame changes none of it, so preview frames rebuild
/// nothing (B2). Typing changes the text hashes and rebuilds, as it should.
/// Anything the body draws from belongs here: theme, filter and numeric
/// edits, tag highlight, section toggles, the run phase in full. A field
/// left out is served stale from the cache until something else moves.
/// A small FxHash-style mixer for the memo version. This runs on every
/// frame, hit or miss, so it stays cheaper than SipHash; it only has to
/// change when something the body reads changes.
struct FastHash(u64);

impl std::hash::Hasher for FastHash {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        const SEED: u64 = 0x517c_c1b7_2722_0a95;
        let mut chunks = bytes.chunks_exact(8);
        for c in &mut chunks {
            let v = u64::from_le_bytes(c.try_into().unwrap());
            self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(SEED);
        }
        let rem = chunks.remainder();
        if !rem.is_empty() {
            let mut buf = [0u8; 8];
            buf[..rem.len()].copy_from_slice(rem);
            let v = u64::from_le_bytes(buf) ^ (rem.len() as u64);
            self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(SEED);
        }
    }

    fn write_u8(&mut self, n: u8) {
        self.write_u64(u64::from(n));
    }

    fn write_u32(&mut self, n: u32) {
        self.write_u64(u64::from(n));
    }

    fn write_u64(&mut self, n: u64) {
        const SEED: u64 = 0x517c_c1b7_2722_0a95;
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(SEED);
    }

    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }
}

fn panel_version(s: &StudioApp, width: f32, t: &StudioTheme) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = FastHash(0);
    width.to_bits().hash(&mut h);
    // The body paints with the theme; a light/dark flip must rebuild it.
    t.dark.hash(&mut h);
    (t.p.accent, t.p.canvas, t.p.raised, t.p.ink).hash(&mut h);
    s.draft_revision.hash(&mut h);
    s.graph_revision.hash(&mut h);
    s.panel_details.hash(&mut h);
    s.inspect.hash(&mut h);
    s.panel_controls_open.hash(&mut h);
    s.panel_avoid_open.hash(&mut h);
    s.panel_style_open.hash(&mut h);
    s.lora_add_open.hash(&mut h);
    s.chip_anchor.as_deref().hash(&mut h);
    fn hash_edit(edit: &rune::TextEdit, h: &mut impl Hasher) {
        edit.text.hash(h);
        edit.focus.hash(h);
        edit.anchor.hash(h);
        edit.focused.hash(h);
        match edit.preedit() {
            Some((text, _)) => {
                1u8.hash(h);
                text.hash(h);
            }
            None => 0u8.hash(h),
        }
    }
    for edit in [&s.prompt_edit, &s.negative_edit, &s.style_edit] {
        hash_edit(edit, &mut h);
    }
    s.sheet_active().hash(&mut h);
    s.viewer_fullscreen.hash(&mut h);
    if s.sheet_active() {
        s.sheet.full.hash(&mut h);
        s.sheet.picker.hash(&mut h);
        s.sheet.random.hash(&mut h);
        s.sheet.library_revision.hash(&mut h);
        s.sheet.library_limit.hash(&mut h);
        for edit in &s.sheet.edits {
            hash_edit(edit, &mut h);
        }
        hash_edit(&s.sheet.search, &mut h);
    }
    hash_edit(&s.controls_filter, &mut h);
    // The docked LoRA search reads the shared picker query while it is open.
    if s.lora_add_open {
        hash_edit(&s.chip_search, &mut h);
    }
    hash_edit(&s.number_edit, &mut h);
    s.number_target
        .as_ref()
        .map(|t| (t.node_id.as_str(), t.key.as_str()))
        .hash(&mut h);
    s.editing_control_id.as_deref().hash(&mut h);
    s.tag_index.hash(&mut h);
    s.show_negative.hash(&mut h);
    s.tags_dismissed.hash(&mut h);
    s.tags.len().hash(&mut h);
    s.live_preview.hash(&mut h);
    s.auto_queue.hash(&mut h);
    (s.auto_queue && s.auto_due().is_some_and(|due| due > s.clock)).hash(&mut h);
    match &s.run_phase {
        ActiveRunPhase::Running {
            prompt_id,
            step,
            max_steps,
            ..
        } => {
            1u8.hash(&mut h);
            prompt_id.hash(&mut h);
            step.hash(&mut h);
            max_steps.hash(&mut h);
        }
        ActiveRunPhase::Failed { message } => {
            2u8.hash(&mut h);
            message.hash(&mut h);
        }
        ActiveRunPhase::Idle => 0u8.hash(&mut h),
        ActiveRunPhase::Done { duration_secs } => {
            3u8.hash(&mut h);
            duration_secs.to_bits().hash(&mut h);
        }
        ActiveRunPhase::Stopped => 4u8.hash(&mut h),
    }
    for job in &s.queue {
        job.prompt_id.hash(&mut h);
        job.workflow_name.hash(&mut h);
        match &job.state {
            comfy_core::jobs::JobState::Running { step, max, .. } => {
                1u8.hash(&mut h);
                step.hash(&mut h);
                max.hash(&mut h);
            }
            comfy_core::jobs::JobState::Queued => 0u8.hash(&mut h),
            comfy_core::jobs::JobState::Done => 2u8.hash(&mut h),
            comfy_core::jobs::JobState::Failed(_) => 3u8.hash(&mut h),
            comfy_core::jobs::JobState::Cancelled => 4u8.hash(&mut h),
        }
    }
    s.queue.len().hash(&mut h);
    (s.connection as u8).hash(&mut h);
    // The footer reads these directly: demo mode and the port/service state
    // pick the offline verb, the retry window says whether a start is in
    // flight, and run_disabled carries the Generate help text (model and
    // control availability, the source blocker). The source status covers
    // upload and source error states the footer surfaces through it.
    s.demo_mode.hash(&mut h);
    s.port_open.hash(&mut h);
    (s.service_state as u8).hash(&mut h);
    s.is_starting().hash(&mut h);
    s.connect_verb().hash(&mut h);
    s.helper_installed.hash(&mut h);
    s.run_disabled().hash(&mut h);
    match s.source_status() {
        Some((message, retry)) => {
            1u8.hash(&mut h);
            message.hash(&mut h);
            retry.hash(&mut h);
        }
        None => 0u8.hash(&mut h),
    }
    s.active_workflow_id.hash(&mut h);
    // The quick switcher's set follows pins and recent picks.
    s.quick_pins.hash(&mut h);
    s.quick_recent.hash(&mut h);
    s.action.label().hash(&mut h);
    s.source.as_deref().hash(&mut h);
    s.quality.label().hash(&mut h);
    (s.seed_mode as u8).hash(&mut h);
    s.batch_runs.hash(&mut h);
    s.profile.url.hash(&mut h);
    s.section_model_open.hash(&mut h);
    s.section_loras_open.hash(&mut h);
    s.section_size_open.hash(&mut h);
    s.section_sampling_open.hash(&mut h);
    s.section_pinned_open.hash(&mut h);
    s.section_all_open.hash(&mut h);
    (s.output_mode as u8).hash(&mut h);
    s.panel_animations_active().hash(&mut h);
    if let Some(wf) = s.active_workflow() {
        // The chosen finish raw; whether it still applies follows graph and
        // definition changes, which bump graph_revision on their own.
        s.finishes.get(&wf.id).copied().hash(&mut h);
        let loras = wf
            .prompt
            .values()
            .filter(|n| n.inputs.contains_key("lora_name"))
            .count();
        loras.hash(&mut h);
    }
    // What the next run uses against the saved copy: memoised, so this is a clone.
    let summary = s.effective_run_summary();
    summary.quality.label().hash(&mut h);
    summary.finish.label().hash(&mut h);
    (summary.finish_available, summary.pristine, summary.saved_available).hash(&mut h);
    for f in &summary.changed_fields {
        f.label().hash(&mut h);
    }
    summary.blocked_reason.hash(&mut h);
    summary.saved_unavailable_reason.hash(&mut h);
    s.open_chip.as_deref().hash(&mut h);
    s.open_select.as_deref().hash(&mut h);
    s.selected_result_id.as_deref().hash(&mut h);
    // The Details body reads the shown take; Make does not, and computing it
    // scans the take index, so only pay for it on that tab. Deletability
    // rides along: it flips with the helper state and the take's own flags,
    // with no other version input moving.
    if s.panel_details {
        match crate::viewer::shown(s).res {
            Some(r) => {
                r.id.hash(&mut h);
                s.can_delete_result(r).hash(&mut h);
                s.favorites.contains(&r.id).hash(&mut h);
                s.tray().iter().any(|id| id == &r.id).hash(&mut h);
                // Open-comparison availability turns on when the tray
                // reaches two takes, which leaves the membership boolean
                // above unchanged when it crosses. Missing-file state for
                // this take likewise rides along for the Details body.
                (s.tray().len() >= 2).hash(&mut h);
                s.missing_files.contains(&r.id).hash(&mut h);
            }
            None => 0u8.hash(&mut h),
        }
    }
    if let Some(sel) = s.selected_result_id.as_deref() {
        s.favorites.contains(sel).hash(&mut h);
        s.tray().iter().any(|id| id == sel).hash(&mut h);
    }
    h.finish()
}

/// The panel (brief H6), memoised whole, with its volatile overlay split
/// out. Chip popovers are built by their own builders outside this call.
/// The All-controls Select menu likewise cannot ride in `layer` from inside
/// the memo: a hit runs no builder, so the menu would vanish on the next
/// idle or preview frame. The body therefore renders Select fields only,
/// and the open menu is rebuilt here, outside the memo, every frame the
/// panel draws. The text edits are in the version, so a reused prompt
/// field keeps its handlers, caret and focus.
pub fn build_create_panel(
    s: &StudioApp,
    t: &StudioTheme,
    width: f32,
    layer: &mut Vec<El>,
) -> El {
    let body = memo("create-panel", panel_version(s, width, t), || {
        count_build();
        build_panel_body(s, t, width)
    });
    if !s.panel_details
        && s.panel_controls_open
        && crate::controls::tune_open_menu(s, t, layer)
    {
        PANEL_OVERLAY_BUILDS.with(|c| c.set(c.get() + 1));
    }
    body
}

fn count_build() {
    PANEL_BUILDS.with(|c| c.set(c.get() + 1));
}

fn build_panel_head(s: &StudioApp, t: &StudioTheme, width: f32) -> Option<El> {
    if s.source.is_none() && build_run_row_shown(s).is_none() {
        return None;
    }
    let mut head = col().w_full().gap(16.0);
    if let Some(run_row) = build_run_row(s, t, width) {
        head = head.child(run_row);
    }
    if let Some(src) = s.source.as_ref().and_then(|id| s.take(id)) {
        head = head.child(
            row()
                .key("panel-source")
                .w_full()
                .center_y()
                .gap(8.0)
                .child(
                    text(format!(
                        "{} · {}",
                        s.action.label(),
                        src.asset.filename
                    ))
                    .font(Type::SMALL)
                    .color(t.p.muted)
                    .truncate()
                    .grow(1.0),
                )
                .child(
                    ui::icon_button(
                        &icons::CLOSE,
                        "Back to Create (Esc)",
                        false,
                        false,
                        t,
                        StudioApp::detach_source,
                    )
                    .key("source-detach"),
                ),
        );
    }
    Some(head)
}

/// Whether the run row has anything to show, without building it.
fn build_run_row_shown(s: &StudioApp) -> Option<()> {
    let job = s.queue.iter().find(|j| j.running()).or_else(|| s.queue.first());
    let waiting = s.auto_queue && s.auto_due().is_some_and(|due| due > s.clock);
    (job.is_some() || waiting).then_some(())
}

fn build_panel_body(s: &StudioApp, t: &StudioTheme, width: f32) -> El {
    let sheet = s.sheet_active();
    let paper = if sheet { t.p.paper } else { t.p.raised };
    let mut panel = col()
        .key("create-panel")
        .w(width)
        .h_full()
        .min_h(0.0)
        .fill(paper);
    let segmented = if sheet {
        panel = panel.radius(20.).clip_rounded(20.).border(1., t.p.raised)
            .child(crate::sheet_view::heading(t, width));
        ui::segmented(
            &["Fields", "Full prompt", "Details"],
            if s.panel_details { 2 } else { usize::from(s.sheet.full) },
            t,
            |s: &mut StudioApp, idx| {
                s.sheet.picker = None;
                s.panel_details = idx == 2;
                if idx != 2 {
                    s.sheet.full = idx == 1;
                    s.sheet.reconcile(&s.prompt_edit.text);
                }
            },
        )
    } else {
        ui::segmented(
            &["Make", "Details"],
            usize::from(s.panel_details),
            t,
            |s: &mut StudioApp, idx| s.panel_details = idx == 1,
        )
    }.key("panel-segmented");
    let mut header = row().w_full().px(16.).py(if sheet { 10. } else { 16. }).center_y().gap(6.0)
        .child(el().grow(1.0).min_w(0.0).child(segmented));
    if s.inspect {
        header = header.child(
            ui::icon_button(&icons::EXPAND, &crate::shortcuts::full_screen_label("Toggle"), false, false, t,
                rune::TxHandler::any(|tx| tx.toggle_full_screen()))
                .key("focus-fullscreen"),
        ).child(
            ui::icon_button(&icons::MINIMIZE, "Exit focus (H)", false, false, t, crate::viewer::toggle_inspect)
                .key("exit-focus"),
        );
    }
    if !sheet && !s.inspect && !s.viewer_fullscreen && s.action == ActionKind::Create {
        header = header.child(crate::sheet_view::open_button(t));
    }
    panel = panel.child(header);
    if sheet && let Some(i) = s.sheet.picker {
        return panel.child(crate::sheet_view::picker(s, t, i)).child(build_footer(s, t, width));
    }

    if s.panel_details {
        // Not memoised: the info column's root key is looked up by callers,
        // and a memo stamp would replace it.
        let body = match crate::viewer::shown(s).res {
            Some(r) => crate::viewer::build_info_column_pub(s, t, r, width),
            None => col()
                .padding(16.0)
                .child(
                    text("No take selected")
                        .font(Type::BODY)
                        .color(t.p.muted),
                ),
        };
        return panel.child(el().grow(1.0).min_h(0.0).child(body));
    }

    let mut scroll = col()
        .key("make-scroll")
        .grow(1.0)
        .min_h(0.0)
        .px(16.0)
        .gap(if sheet { 10. } else { 18. })
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    if let Some(head) = build_panel_head(s, t, width) {
        scroll = scroll.child(head.key("make-status"));
    }
    scroll = scroll.child(build_workflow_header(s, t));
    scroll = scroll.child(build_prompt_section(s, t, width).key("make-prompt"));
    scroll = scroll.child(build_panel_tail(s, t, width).key("make-settings"));
    scroll = scroll.child(el().w_full().h(4.0));
    panel = panel.child(scroll);

    // Fixed footer with a fade above it (brief 3.3): no line, tone only.
    panel = panel
        .child(
            el()
                .w_full()
                .h(16.0)
                .linear_gradient(
                    std::f32::consts::FRAC_PI_2,
                    [(0.0, rune::Color::TRANSPARENT), (1.0, paper)],
                )
                .a11y_hidden(),
        )
        .child(build_footer(s, t, width));
    panel
}

fn diff_value(s: &StudioApp, job: &crate::state::QueuedJob, field: DraftField) -> (String, String) {
    if field == DraftField::Workflow {
        let draft = s.active_workflow().map(|w| w.name.clone()).unwrap_or_default();
        return (job.workflow_name.clone(), draft);
    }
    if field == DraftField::Quality {
        return (job.quality.label().into(), s.effective_run_summary().quality.label().into());
    }
    if field == DraftField::Images {
        return (job.batch_runs.to_string(), s.batch_runs.max(1).to_string());
    }
    if field == DraftField::Settings
        && let Some(draft) = s.draft_prompt()
    {
        // Name the generic parameter that actually moved. Showing Steps
        // here would read "Running: 20. Next: 20" for a CFG change.
        let named = ["Prompt", "Avoid", "Model", "Size", "Seed", "LoRAs"];
        let rp = comfy_core::capabilities::prompt_params(&job.prompt);
        let dp = comfy_core::capabilities::prompt_params(&draft.prompt);
        fn at<'a>(ps: &'a [(String, String)], k: &str) -> &'a str {
            ps.iter()
                .find(|(n, _)| n == k)
                .map(|(_, v)| v.as_str())
                .unwrap_or("")
        }
        let mut keys: Vec<&str> = rp
            .iter()
            .chain(dp.iter())
            .map(|(k, _)| k.as_str())
            .filter(|k| !named.contains(k))
            .collect();
        keys.sort_unstable();
        keys.dedup();
        for k in keys {
            if at(&rp, k) != at(&dp, k) {
                return (
                    format!("{k}: {}", at(&rp, k)),
                    format!("{k}: {}", at(&dp, k)),
                );
            }
        }
        // No generic parameter moved: the Settings badge came from the
        // finish, action or source choice instead.
        let draft_finish = s.effective_run_summary().finish;
        return (job.finish.label().into(), draft_finish.label().into());
    }
    let get = |prompt: &comfy_core::types::Prompt, key: &str| {
        comfy_core::capabilities::prompt_params(prompt)
            .into_iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
            .unwrap_or_default()
    };
    let key = match field {
        DraftField::Prompt => "Prompt",
        DraftField::Avoid => "Avoid",
        DraftField::Model => "Model",
        DraftField::Size => "Size",
        DraftField::Seed => "Seed",
        DraftField::Loras => "LoRAs",
        _ => "Steps",
    };
    let draft = s.draft_prompt().map(|w| w.prompt);
    (
        get(&job.prompt, key),
        draft.map(|p| get(&p, key)).unwrap_or_default(),
    )
}

/// The run row (brief 3.3): what is running, and what the next run will use.
fn build_run_row(s: &StudioApp, t: &StudioTheme, width: f32) -> Option<El> {
    let job = s.queue.iter().find(|j| j.running()).or_else(|| s.queue.first());
    let waiting = s.auto_queue && s.auto_due().is_some_and(|due| due > s.clock);
    if job.is_none() && !waiting {
        return None;
    }
    let mut col_inner = col().key("panel-run").gap(6.0);
    if let Some(job) = job {
        let (step, max, prompt_id) = match &s.run_phase {
            ActiveRunPhase::Running {
                prompt_id,
                step,
                max_steps,
                ..
            } => (*step, *max_steps, prompt_id.clone()),
            _ => match &job.state {
                comfy_core::jobs::JobState::Running { step, max, .. } => {
                    (*step, *max, job.prompt_id.clone())
                }
                _ => (0, 0, job.prompt_id.clone()),
            },
        };
        let frac = if max > 0 {
            (step as f32 / max as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        // A job still waiting in our queue is Queued, not Running: only a
        // job the server started (or the run phase tracking this job) earns
        // the live label, the pulse and the step count.
        let running = job.running()
            || matches!(
                &s.run_phase,
                ActiveRunPhase::Running { prompt_id: pid, .. } if *pid == job.prompt_id
            );
        // The run row card has 12 px padding inside the panel's 16 px, so its
        // controls are sized against the width actually left for them. Stop
        // and the waiting count stay inside that width at every panel size.
        let inner_w = (width - 56.0).max(60.0);
        let step_text = if max > 0 {
            format!("{step} / {max}")
        } else {
            "Developing".into()
        };
        let mut line1 = row().w_full().center_y().gap(8.0);
        let mut dot = el()
            .size(6.0, 6.0)
            .radius(3.0)
            .fill(if running { t.p.live } else { t.p.faint });
        if running && s.panel_animations_active() {
            dot = dot.looping(rune::LoopSpec::opacity(1.6, 0.0, 0.45, 1.0));
        }
        line1 = line1
            .child(dot)
            .child(
                text(if running { "Running" } else { "Queued" })
                    .font(Type::LABEL)
                    .color(t.p.ink),
            );
        if running {
            line1 = line1.child(text(step_text.clone()).font(Type::NUM).color(t.p.muted));
        }
        if s.queue.len() > 1 {
            let waiting_full = format!("+{} waiting", s.queue.len() - 1);
            // Dot, gap, word, step and Stop at conservative text widths; the
            // short count takes over when the full words would push Stop out.
            let est = 6.0
                + 8.0
                + 56.0
                + 8.0
                + step_text.chars().count() as f32 * 8.0
                + 8.0
                + waiting_full.chars().count() as f32 * 7.0
                + 8.0
                + 28.0;
            let waiting_text = if est <= inner_w {
                waiting_full
            } else {
                format!("+{}", s.queue.len() - 1)
            };
            line1 = line1.child(
                row()
                    .key("panel-waiting")
                    .role("button")
                    .label(format!("{} waiting", s.queue.len() - 1))
                    .cursor(Cursor::Pointer)
                    .on_press(|s: &mut StudioApp| s.queue_popover_open = true)
                    .child(text(waiting_text).font(Type::SMALL).color(t.p.muted)),
            );
        }
        let stop_id = prompt_id.clone();
        line1 = line1
            .child(spacer())
            .child(
                ui::icon_button(
                    &icons::STOP,
                    if running {
                        "Stop this run"
                    } else {
                        "Remove from queue"
                    },
                    false,
                    false,
                    t,
                    move |s: &mut StudioApp| s.cancel_queue_job(&stop_id),
                )
                .key("panel-stop")
                .size(28.0, 28.0),
            );
        col_inner = col_inner.child(line1).child(ui::progress(frac, inner_w, t));

        let diff = s.draft_diff_vs(job);
        if s.auto_queue || !diff.is_empty() {
            let mut line3 = row().key("panel-next").w_full().center_y().gap(6.0);
            if s.auto_queue {
                line3 = line3
                    .child(icon(&icons::INFINITY, 14.0).color(t.p.accent_text))
                    .child(
                        text(if diff.is_empty() {
                            "Auto runs next, same draft"
                        } else {
                            "Auto runs next with"
                        })
                        .font(Type::SMALL)
                        .color(t.p.muted),
                    );
            } else {
                line3 = line3.child(
                    text("Next run").font(Type::SMALL).color(t.p.muted),
                );
            }
            // Badges collapse to a "+N" count past what the inner width can
            // hold, so the prefix and every badge stay inside the card.
            let prefix_w = if s.auto_queue { 142.0 } else { 66.0 };
            let mut budget = (inner_w - prefix_w).max(0.0);
            let mut shown = 0usize;
            for field in diff.iter().take(4) {
                let badge_w = field.label().chars().count() as f32 * 7.5 + 24.0;
                if badge_w > budget {
                    break;
                }
                budget -= badge_w;
                shown += 1;
                let (run_v, draft_v) = diff_value(s, job, *field);
                line3 = line3.child(
                    ui::badge(field.label(), ui::BadgeTone::Neutral, t)
                        .help(format!("Running: {run_v}. Next: {draft_v}.")),
                );
            }
            if diff.len() > shown {
                line3 = line3.child(
                    text(format!("+{}", diff.len() - shown))
                        .font(Type::SMALL)
                        .color(t.p.muted),
                );
            }
            col_inner = col_inner.child(line3);
        }
    }
    if waiting {
        col_inner = col_inner.child(
            text("Waiting for you to finish typing")
                .key("panel-auto-waiting")
                .font(Type::SMALL)
                .color(t.p.muted),
        );
    }
    col_inner = col_inner.child(
        row()
            .w_full()
            .center_y()
            .gap(8.0)
            .child(
                text("Step previews")
                    .font(Type::SMALL)
                    .color(t.p.muted)
                    .grow(1.0),
            )
            .child(
                ui::switch(s.live_preview, false, t, |s: &mut StudioApp| {
                    s.live_preview = !s.live_preview;
                })
                .key("panel-previews")
                .label("Step previews"),
            ),
    );
    Some(
        el()
            .w_full()
            .radius(StudioTheme::R_MD)
            .fill(t.p.accent_bg)
            .padding(12.0)
            .child(col_inner),
    )
}

fn prompt_key_handler(s: &mut StudioApp, ev: &rune::KeyEvent, tx: &mut Tx, avoid: bool) -> bool {
    if composer::field_escape(s, ev, tx) {
        return true;
    }
    if let Some(handled) = composer::tag_keys(s, ev, tx) {
        return handled;
    }
    if composer::run_keys(s, ev) || composer::workflow_step_keys(s, ev) {
        return true;
    }
    if (ev.mods.cmd || ev.mods.ctrl) && (ev.key == Key::Up || ev.key == Key::Down) {
        let delta = if ev.key == Key::Up { 0.1 } else { -0.1 };
        if avoid {
            let caret = s.negative_edit.focus.min(s.negative_edit.text.len());
            let (text, caret) =
                comfy_core::tags::adjust_prompt_weight(&s.negative_edit.text, caret, delta);
            s.negative_edit.replace_text(&text);
            s.negative_edit.focus = caret;
            s.negative_edit.anchor = caret;
        } else {
            let caret = s.prompt_edit.focus.min(s.prompt_edit.text.len());
            let (text, caret) =
                comfy_core::tags::adjust_prompt_weight(&s.prompt_edit.text, caret, delta);
            s.prompt_edit.replace_text(&text);
            s.prompt_edit.focus = caret;
            s.prompt_edit.anchor = caret;
        }
        s.sync_prompt_edits_to_workflow();
        return true;
    }
    if !avoid && ev.mods.alt && (ev.key == Key::Up || ev.key == Key::Down) {
        s.step_prompt_history(if ev.key == Key::Up { -1 } else { 1 });
        return true;
    }
    false
}

fn field_box(t: &StudioTheme, focused: bool, child: El) -> El {
    el()
        .w_full()
        .radius(8.0)
        .fill(t.p.canvas)
        .border(1.0, if focused { t.p.accent_text } else { t.p.line_strong })
        .padding(8.0)
        .child(child)
}

/// Below the prompt: size, LoRAs, the run settings, Advanced, then All controls.
fn build_panel_tail(s: &StudioApp, t: &StudioTheme, width: f32) -> El {
    col()
        .w_full()
        .gap(22.0)
        .child(build_size_section(s, t, width))
        .child(build_lora_section(s, t))
        .child(build_settings_grid(s, t))
        .child(build_all_controls(s, t))
}

/// A quiet button that fills its cell: a soft tint, an icon, a value and an
/// optional trailing mark. Seed, Upscale, Preset and Advanced share it.
fn cell_button<M>(
    t: &StudioTheme,
    key: &str,
    label: &str,
    active: bool,
    on_press: impl rune::IntoPressHandler<M>,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .w_full()
        .min_w(0.0)
        .h(32.0)
        .px(10.0)
        .gap(7.0)
        .center_y()
        .radius(8.0)
        .fill(if active { t.p.accent_bg } else { t.p.ink.alpha(0.05) })
        .hover(if active {
            t.p.accent_bg.mix(t.p.accent_text, 0.08)
        } else {
            t.p.ink.alpha(0.1)
        })
        .focus_ring(2.0, 2.0, t.p.accent_text)
        .on_press(on_press)
}

/// A segmented track in the panel's own keys, so it never shares a key with
/// the same choice in the Advanced popover open beside it.
fn panel_segments(
    t: &StudioTheme,
    key: &str,
    label: String,
    help: Option<String>,
    labels: &[String],
    selected: Option<usize>,
    pick: impl Fn(&mut StudioApp, usize) + Clone + 'static,
) -> El {
    let mut track = row()
        .key(key)
        .role("radiogroup")
        .label(label)
        .w_full()
        .h(32.0)
        .padding(2.0)
        .gap(2.0)
        .radius(8.0)
        .fill(if t.dark { t.p.well } else { t.p.press });
    if let Some(help) = help {
        track = track.help(help);
    }
    for (i, l) in labels.iter().enumerate() {
        let on = selected == Some(i);
        let cb = pick.clone();
        let mut seg = row()
            .key(format!("{key}-{i}"))
            .role("radio")
            .label(l.clone())
            .checked(on)
            .focus_selected(on)
            .h_full()
            .grow(1.0)
            .min_w(0.0)
            .center()
            .radius(6.0)
            .cursor(Cursor::Pointer)
            .focus_ring(2.0, 2.0, t.p.accent_text)
            .on_press(move |s: &mut StudioApp| cb(s, i))
            .child(
                text(l.clone())
                    .font(Type::LABEL)
                    .color(if on { t.p.accent_text } else { t.p.muted }),
            );
        if on {
            seg = seg.fill(t.p.accent_bg).box_shadow(t.small_shadow());
        }
        track = track.child(seg);
    }
    track
}

/// The workflow and its model at the top of the panel: the workflow name is the
/// largest text in the panel, a press opens the searchable chooser, and the model
/// file sits right under it.
fn build_workflow_header(s: &StudioApp, t: &StudioTheme) -> El {
    let wf = s.active_workflow();
    let controls = wf.map(|w| s.controls(w)).unwrap_or_default();
    let model_ctrl = controls
        .iter()
        .find(|c| matches!(c.key.as_str(), "ckpt_name" | "unet_name" | "model_name"));
    let preset = wf
        .map(|w| s.preset_name(w))
        .unwrap_or_else(|| "Pick a workflow".into());
    let family = wf
        .map(|w| comfy_core::models::profile(s.capabilities(w).family).name.to_string())
        .unwrap_or_default();
    let model_missing = s.run_disabled() == Some("Pick a model");
    let (model_value, model_full, model_color) = match model_ctrl {
        _ if model_missing => ("Pick a model".to_string(), "Pick a model".to_string(), t.p.warn),
        Some(mc) => {
            let full = mc.value.as_str().unwrap_or("Model").to_string();
            (
                mc.value
                    .as_str()
                    .map(crate::controls::shorten_model_name)
                    .unwrap_or_else(|| "Model".into()),
                full,
                t.p.ink,
            )
        }
        None => ("No model input".into(), "No model input".into(), t.p.faint),
    };
    let running_diff = s
        .queue
        .iter()
        .find(|j| j.running())
        .map(|j| s.draft_diff_vs(j))
        .unwrap_or_default();
    let workflow_open = s.open_chip.as_deref() == Some("workflow")
        && s.chip_anchor.as_deref() == Some("panel-workflow");
    let model_open = s.open_chip.as_deref() == Some("model-only")
        && s.chip_anchor.as_deref() == Some("chip-model");

    let name_line = text(preset.clone())
        .font(Type::HEADING)
        .color(t.p.ink)
        .truncate()
        .min_w(0.0);
    let workflow_row = row()
        .key("panel-workflow")
        .role("button")
        .label(format!("Workflow: {preset}"))
        .help(format!("{preset}. Press to search workflows"))
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .w_full()
        .min_w(0.0)
        .h(44.0)
        .px(12.0)
        .gap(10.0)
        .center_y()
        .radius(10.0)
        .fill(if workflow_open { t.p.accent_bg } else { rune::Color::TRANSPARENT })
        .hover(t.p.hover)
        .focus_ring(2.0, 2.0, t.p.accent_text)
        .on_press(|s: &mut StudioApp| {
            composer::toggle_chip_at(s, "workflow", Some("panel-workflow"))
        })
        .child(el().grow(1.0).min_w(0.0).child(name_line))
        .child(icon(&icons::SEARCH, 14.0).color(t.p.muted));

    let mut model_inner = row()
        .w_full()
        .min_w(0.0)
        .center_y()
        .gap(8.0)
        .child(icon(&icons::MODELS, 13.0).color(t.p.muted))
        .child(
            text(model_value)
                .font(Type::LABEL)
                .color(model_color)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    if running_diff.contains(&DraftField::Model) {
        model_inner = model_inner.child(el().size(5.0, 5.0).radius(2.5).fill(t.p.accent_text));
    }
    if !family.is_empty() && !s.sheet_active() {
        model_inner = model_inner.child(text(family).font(Type::SMALL).color(t.p.faint));
    }
    model_inner = model_inner.child(icon(&icons::CHEVRON_DOWN, 12.0).color(t.p.muted));
    let mut model_row = row()
        .key("chip-model")
        .role("button")
        .label(format!("Model: {model_full}"))
        .help("Pick a model")
        .w_full()
        .min_w(0.0)
        .h(34.0)
        .px(12.0)
        .center_y()
        .radius(8.0)
        .fill(if model_open { t.p.accent_bg } else { rune::Color::TRANSPARENT })
        .child(model_inner);
    if model_ctrl.is_some() {
        model_row = model_row
            .focusable(true)
            .press_on_return()
            .cursor(Cursor::Pointer)
            .hover(t.p.hover)
            .focus_ring(2.0, 2.0, t.p.accent_text)
            .on_press(|s: &mut StudioApp| {
                composer::toggle_chip_at(s, "model-only", Some("chip-model"))
            });
    }
    if s.sheet_active() {
        return row()
            .key("panel-head")
            .w_full()
            .center_y()
            .padding(3.)
            .radius(12.)
            .fill(t.p.lilac)
            .child(el().w(0.).grow(1.).min_w(0.).child(workflow_row.h(34.)))
            .child(el().w(1.).h(18.).fill(t.p.line_strong))
            .child(el().w(0.).grow(1.2).min_w(0.).child(model_row));
    }
    col()
        .key("panel-head")
        .w_full()
        .padding(4.0)
        .gap(2.0)
        .radius(StudioTheme::R_MD)
        .fill(t.p.canvas)
        .child(workflow_row)
        .child(el().w_full().px(12.0).child(el().w_full().h(1.0).fill(t.p.line)))
        .child(model_row)
}

fn build_prompt_section(s: &StudioApp, t: &StudioTheme, width: f32) -> El {
    let k = &t.kit;
    let suggestions = s.current_tag_suggestions();
    let avoid_focused = s.tag_field() == Some(crate::state::TagField::Avoid);
    let mut section = col().w_full().gap(8.0);
    let has_prompt = s
        .active_workflow()
        .is_some_and(|w| comfy_core::workflows::primary_prompt_target(&w.prompt).is_some());
    // A two-part workflow: the person's own prompt is the big field, and the
    // workflow's Style folds away under it.
    let split = has_prompt && s.active_split().is_some();
    let fields = s.sheet_active() && !s.sheet.full;
    if has_prompt && fields {
        section = section.child(crate::sheet_view::fields(s, t, width));
    } else if has_prompt {
        let button = composer::new_prompt_button(s, t);
        if split || button.is_some() {
            let mut head = row()
                .w_full()
                .center_y()
                .child(
                    text(if split { "Your prompt" } else { "Prompt" })
                        .font(Type::HEADING)
                        .color(t.p.ink),
                )
                .child(spacer());
            if let Some(button) = button {
                head = head.child(button);
            }
            section = section.child(head);
        }
        let input = rune::text_input(&s.prompt_edit, Type::PROMPT)
            .w_full()
            .color(t.p.ink)
            .placeholder(
                match s.action {
                    ActionKind::Edit => "Describe the change",
                    ActionKind::Animate => "Describe the motion",
                    _ if split => "Character, pose, outfit, place",
                    _ => "Describe what you want to see",
                },
                t.p.faint,
            )
            .caret(t.p.accent_text, k.selection())
            .on_edit(|s: &mut StudioApp| &mut s.prompt_edit)
            .on_input_paste(|s: &mut StudioApp, content, _| s.paste_images(content))
            .on_input_change(|s: &mut StudioApp, _| composer::tags_follow_typing(s))
            .on_input_key(|s: &mut StudioApp, ev, tx| prompt_key_handler(s, ev, tx, false))
            .label(if split { "Your prompt" } else { "Prompt" })
            .key("positive-prompt-field");
        section = section.child(
            el().key("prompt-composer")
                .matched("prompt-bar")
                .on_press(|s: &mut StudioApp| s.focus_composer = true)
                .w_full()
                .child(field_box(
                    t,
                    s.prompt_edit.focused,
                    rune::auto_grow(input, 6, 14).px(4.0).py(2.0),
                )),
        );
    } else {
        section = section.child(
            text("This workflow has no prompt")
                .font(Type::BODY)
                .color(t.p.faint),
        );
    }
    if !fields && !avoid_focused && !suggestions.is_empty() {
        section = section.child(composer::tag_row(s, t, &suggestions));
    }
    if split {
        section = section.child(build_style_fold(s, t));
    }
    if !composer::has_negative(s) {
        return section;
    }
    // Avoid folds to one line that previews the saved text, so the prompt keeps
    // the room. It opens on a press, on Enter, or whenever the field has focus.
    let open = s.panel_avoid_open || s.negative_edit.focused;
    let existing = s.negative_edit.text.trim();
    let mut head = row()
        .key("panel-avoid")
        .role("button")
        .label(if open { "Hide Avoid" } else { "Edit Avoid" })
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .w_full()
        .min_w(0.0)
        .h(32.0)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .hover(t.p.hover)
        .focus_ring(2.0, 2.0, t.p.accent_text)
        .on_press(|s: &mut StudioApp, tx: &mut Tx| {
            let open = s.panel_avoid_open || s.negative_edit.focused;
            s.panel_avoid_open = !open;
            if open {
                s.negative_edit.focused = false;
            } else {
                tx.focus("negative-prompt-field", false);
            }
        })
        .child(
            icon(
                if open {
                    &icons::CHEVRON_DOWN
                } else {
                    &icons::CHEVRON_RIGHT
                },
                12.0,
            )
            .color(t.p.faint),
        )
        .child(text("Avoid").font(Type::LABEL).color(t.p.muted));
    if s.negative_changed() {
        head = head.child(
            el().key("chip-avoid-dot")
                .size(5.0, 5.0)
                .radius(2.5)
                .fill(t.p.accent_text)
                .help("Changed from the saved workflow"),
        );
    }
    if !open {
        head = head.child(
            text(if existing.is_empty() {
                "Nothing".to_string()
            } else {
                existing.replace('\n', " ")
            })
            .key("panel-avoid-preview")
            .font(Type::SMALL)
            .color(if existing.is_empty() { t.p.faint } else { t.p.ink.alpha(0.72) })
            .truncate()
            .grow(1.0)
            .min_w(0.0),
        );
    }
    section = section.child(
        el().w_full()
            .radius(8.0)
            .fill(if open { rune::Color::TRANSPARENT } else { t.p.ink.alpha(0.04) })
            .child(head),
    );
    if open {
        let neg_input = rune::text_input(&s.negative_edit, Type::BODY)
            .w_full()
            .color(t.p.ink)
            .placeholder("Things to leave out", t.p.faint)
            .caret(t.p.accent_text, k.selection())
            .on_edit(|s: &mut StudioApp| &mut s.negative_edit)
            .on_input_change(|s: &mut StudioApp, _| composer::tags_follow_typing(s))
            .on_input_key(|s: &mut StudioApp, ev, tx| prompt_key_handler(s, ev, tx, true))
            .label("Avoid")
            .key("negative-prompt-field");
        section = section.child(field_box(
            t,
            s.negative_edit.focused,
            rune::auto_grow(neg_input, 2, 6).px(4.0),
        ));
        if avoid_focused && !suggestions.is_empty() {
            section = section.child(composer::tag_row(s, t, &suggestions));
        }
    }
    section
}

/// The Style part of a two-part prompt: a fold like Avoid that previews the
/// workflow's style text, opens to edit it, and offers Reset when it differs from
/// the saved workflow.
fn build_style_fold(s: &StudioApp, t: &StudioTheme) -> El {
    let k = &t.kit;
    let open = s.panel_style_open || s.style_edit.focused;
    let existing = s.style_edit.text.trim();
    let changed = s.style_changed();
    let mut head = row()
        .key("panel-style")
        .role("button")
        .label(if open { "Hide Style" } else { "Edit Style" })
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .grow(1.0)
        .min_w(0.0)
        .h(32.0)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .hover(t.p.hover)
        .focus_ring(2.0, 2.0, t.p.accent_text)
        .on_press(|s: &mut StudioApp, tx: &mut Tx| {
            let open = s.panel_style_open || s.style_edit.focused;
            s.panel_style_open = !open;
            if open {
                s.style_edit.focused = false;
            } else {
                tx.focus("style-prompt-field", false);
            }
        })
        .child(
            icon(
                if open {
                    &icons::CHEVRON_DOWN
                } else {
                    &icons::CHEVRON_RIGHT
                },
                12.0,
            )
            .color(t.p.faint),
        )
        .child(text("Style").font(Type::LABEL).color(t.p.muted));
    if changed {
        head = head.child(
            el().key("chip-style-dot")
                .size(5.0, 5.0)
                .radius(2.5)
                .fill(t.p.accent_text)
                .help("Changed from the saved workflow"),
        );
    }
    if !open {
        head = head.child(
            text(if existing.is_empty() {
                "Nothing".to_string()
            } else {
                existing.replace('\n', " ")
            })
            .key("panel-style-preview")
            .font(Type::SMALL)
            .color(if existing.is_empty() { t.p.faint } else { t.p.ink.alpha(0.72) })
            .truncate()
            .grow(1.0)
            .min_w(0.0),
        );
    }
    let mut bar = row().w_full().min_w(0.0).center_y().gap(4.0).child(head);
    if changed {
        bar = bar.child(
            composer::ghost_button(t, "style-reset", "Reset Style to saved", false, |s: &mut StudioApp| {
                s.reset_style()
            })
            .focusable(true)
            .press_on_return()
            .help("Put the workflow's saved Style back")
            .child(text("Reset").font(Type::SMALL).color(t.p.muted)),
        );
    }
    let mut fold = col().w_full().gap(8.0).child(
        el().w_full()
            .radius(8.0)
            .fill(if open { rune::Color::TRANSPARENT } else { t.p.ink.alpha(0.04) })
            .child(bar),
    );
    if open {
        let input = rune::text_input(&s.style_edit, Type::BODY)
            .w_full()
            .color(t.p.ink)
            .placeholder("Artist, quality and style tags", t.p.faint)
            .caret(t.p.accent_text, k.selection())
            .on_edit(|s: &mut StudioApp| &mut s.style_edit)
            .on_input_change(|s: &mut StudioApp, _| composer::tags_follow_typing(s))
            .on_input_key(|s: &mut StudioApp, ev, tx| {
                composer::field_escape(s, ev, tx) || composer::run_keys(s, ev)
            })
            .label("Style")
            .key("style-prompt-field");
        fold = fold.child(field_box(
            t,
            s.style_edit.focused,
            rune::auto_grow(input, 2, 6).px(4.0),
        ));
    }
    fold
}

/// A group heading with an optional trailing control on the same line.
fn group_head(t: &StudioTheme, label: &str, trailing: Option<El>) -> El {
    let mut head = row()
        .w_full()
        .min_h(28.0)
        .center_y()
        .gap(8.0)
        .child(text(label.to_string()).font(Type::HEADING).color(t.p.ink))
        .child(spacer());
    if let Some(trailing) = trailing {
        head = head.child(trailing);
    }
    head
}

/// Aspect in one track, with the real resolution beside the heading. The
/// resolution opens the size popover for exact width and height.
fn build_size_section(s: &StudioApp, t: &StudioTheme, width: f32) -> El {
    let Some(wf) = s.active_workflow() else {
        return el();
    };
    let controls = s.controls(wf);
    let width_ctrl = controls.iter().find(|c| c.key == "width").cloned();
    let height_ctrl = controls.iter().find(|c| c.key == "height").cloned();
    let (Some(wc), Some(hc)) = (width_ctrl, height_ctrl) else {
        return el();
    };
    let cur_w = wc.value.as_i64().unwrap_or(1024);
    let cur_h = hc.value.as_i64().unwrap_or(1024);
    let presets = composer::size_presets(cur_w, cur_h, s.active_family());
    let size_open = s.open_chip.as_deref() == Some("size");
    let resolution = composer::ghost_button(
        t,
        "chip-size",
        &format!("Size {cur_w} by {cur_h}. Set exact size"),
        size_open,
        |s: &mut StudioApp| composer::toggle_chip_at(s, "size", Some("chip-size")),
    )
    .focusable(true)
    .press_on_return()
    .help("Set exact width and height")
    .child(
        text(format!("{cur_w} \u{00d7} {cur_h}"))
            .font(Type::NUM)
            .color(if size_open { t.p.accent_text } else { t.p.ink }),
    )
    .child(icon(&icons::CHEVRON_DOWN, 11.0).color(t.p.muted));
    let glyphs = width >= 340.0;
    let mut track = row()
        .key("panel-aspects")
        .role("radiogroup")
        .label("Aspect")
        .w_full()
        .h(34.0)
        .padding(2.0)
        .gap(2.0)
        .radius(8.0)
        .fill(if t.dark { t.p.well } else { t.p.press });
    for (label, pw, ph) in presets {
        let active = cur_w == pw && cur_h == ph;
        let (rw, rh) = composer::aspect_box(pw, ph);
        let (wnid, wk) = (wc.node_id.clone(), wc.key.clone());
        let (hnid, hk) = (hc.node_id.clone(), hc.key.clone());
        let fg = if active { t.p.ink } else { t.p.muted };
        let mut item = row()
            .key(format!("panel-aspect-{label}"))
            .role("radio")
            .label(format!("Aspect {label}"))
            .help(format!("{pw} \u{00d7} {ph}"))
            .checked(active)
            .focus_selected(active)
            .cursor(Cursor::Pointer)
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .center()
            .gap(5.0)
            .radius(6.0)
            .focus_ring(2.0, 2.0, t.p.accent_text)
            .on_press(move |s: &mut StudioApp| {
                s.update_control_value(&wnid, &wk, serde_json::json!(pw));
                s.update_control_value(&hnid, &hk, serde_json::json!(ph));
            });
        if active {
            item = item.fill(t.p.floating).box_shadow(t.small_shadow());
        }
        if glyphs {
            item = item.child(
                el().size(rw * 0.62, rh * 0.62)
                    .radius(1.5)
                    .border(1.25, fg),
            );
        }
        track = track.child(item.child(text(label.to_string()).font(Type::LABEL).color(fg)));
    }
    col()
        .key("panel-size")
        .w_full()
        .gap(8.0)
        .child(group_head(t, "Size", Some(resolution)))
        .child(track)
}

/// One LoRA as a card: on or off, its name and trigger, a strength you can drag
/// or type, and remove.
fn lora_card(
    s: &StudioApp,
    t: &StudioTheme,
    nid: &str,
    name: &str,
    strength: f64,
    enabled: bool,
) -> El {
    let short = composer::lora_label(name);
    let trigger = comfy_core::prompt_head::lora_trigger(name);
    let mut names = col().grow(1.0).min_w(0.0).gap(1.0).child(
        text(short.clone())
            .font(Type::LABEL)
            .color(if enabled { t.p.ink } else { t.p.faint })
            .truncate(),
    );
    if let Some(trigger) = trigger {
        names = names.child(
            text(format!("Trigger {trigger}"))
                .font(Type::SMALL)
                .color(t.p.muted)
                .truncate(),
        );
    }
    let (nid_toggle, nid_rm, nid_slide) = (nid.to_string(), nid.to_string(), nid.to_string());
    col()
        .key(format!("panel-lora-{nid}"))
        .w_full()
        .padding(10.0)
        .gap(8.0)
        .radius(10.0)
        .fill(t.p.canvas)
        .opacity(if enabled { 1.0 } else { 0.78 })
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .center_y()
                .gap(10.0)
                .child(
                    ui::switch(enabled, false, t, move |s: &mut StudioApp| {
                        s.toggle_lora(&nid_toggle)
                    })
                    .label(format!("Use {short}")),
                )
                .child(names)
                .child(
                    ui::icon_button(
                        &icons::TRASH,
                        &format!("Remove {short}"),
                        false,
                        false,
                        t,
                        move |s: &mut StudioApp| s.remove_lora_from_active(&nid_rm),
                    )
                    .key(format!("panel-lora-remove-{nid}"))
                    .size(26.0, 26.0),
                ),
        )
        .child(
            row()
                .w_full()
                .center_y()
                .gap(10.0)
                .child(
                    el().grow(1.0).min_w(0.0).child(
                        ui::slider(
                            &format!("{short} strength"),
                            strength,
                            -2.0,
                            2.0,
                            0.05,
                            t,
                            move |s: &mut StudioApp, v| {
                                let v = (v * 100.0).round() / 100.0;
                                s.update_control_value(
                                    &nid_slide,
                                    "strength_model",
                                    serde_json::json!(v),
                                )
                            },
                        )
                        .key(format!("panel-lora-slider-{nid}")),
                    ),
                )
                .child(crate::controls::number_field(
                    s,
                    t,
                    &format!("lora-{nid}"),
                    nid,
                    "strength_model",
                    strength,
                    Some(-4.0),
                    Some(4.0),
                    false,
                    56.0,
                )),
        )
}

/// Active LoRAs as cards with one Add action in the heading.
fn build_lora_section(s: &StudioApp, t: &StudioTheme) -> El {
    let Some(wf) = s.active_workflow() else {
        return el();
    };
    let loras = s.workflow_loras(wf);
    let can_add = !comfy_core::workflows::lora_choices(&s.definitions).is_empty();
    if loras.is_empty() && !can_add {
        return el();
    }
    let add = can_add.then(|| {
        composer::ghost_button(
            t,
            "panel-lora-add",
            if s.lora_add_open { "Close LoRA search" } else { "Add LoRA" },
            s.lora_add_open,
            |s: &mut StudioApp| {
                s.lora_add_open = !s.lora_add_open;
                s.chip_search.replace_text("");
                s.open_chip = None;
                s.open_select = None;
            },
        )
        .focusable(true)
        .press_on_return()
        .child(
            icon(if s.lora_add_open { &icons::CLOSE } else { &icons::PLUS }, 12.0)
                .color(if s.lora_add_open { t.p.accent_text } else { t.p.ink }),
        )
        .child(
            text(if s.lora_add_open { "Close" } else { "Add" })
                .font(Type::LABEL)
                .color(if s.lora_add_open { t.p.accent_text } else { t.p.ink }),
        )
    });
    let mut head = row().w_full().min_h(28.0).center_y().gap(8.0).child(
        text("LoRAs").font(Type::HEADING).color(t.p.ink),
    );
    if loras.is_empty() {
        head = head.child(text("None").font(Type::SMALL).color(t.p.faint));
    }
    head = head.child(spacer());
    if let Some(add) = add {
        head = head.child(add);
    }
    let mut section = col().key("chip-loras").w_full().gap(8.0).child(head);
    for (nid, name, strength, enabled) in &loras {
        section = section.child(lora_card(s, t, nid, name, *strength, *enabled));
    }
    if s.lora_add_open && can_add {
        section = section.child(
            el().key("panel-lora-search")
                .w_full()
                .padding(8.0)
                .radius(10.0)
                .fill(t.p.canvas)
                .child(composer::lora_add_list(s, t)),
        );
    }
    section
}

/// One caption over its control, half the panel wide.
fn cell(t: &StudioTheme, label: &str, control: El) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(text(label.to_string()).font(Type::SMALL).color(t.p.muted))
        .child(control)
}

/// What Advanced holds, in a few words: the passes and their steps, or the
/// one pass's steps, CFG and sampler.
fn advanced_summary(s: &StudioApp, wf: &comfy_core::types::Workflow) -> String {
    let controls = s.controls(wf);
    let num = |c: &comfy_core::types::Control| {
        c.value
            .as_f64()
            .map(crate::controls::format_num)
            .unwrap_or_default()
    };
    let passes = if s.action == ActionKind::Create {
        composer::sampling_passes(&wf.prompt, &controls)
    } else {
        Vec::new()
    };
    if passes.len() >= 2 {
        let steps: Vec<String> = passes
            .iter()
            .filter_map(|n| controls.iter().find(|c| &c.node_id == n && c.key == "steps"))
            .map(num)
            .collect();
        return format!("{} passes \u{00b7} {} steps", passes.len(), steps.join(" + "));
    }
    let mut parts = Vec::new();
    if let Some(c) = controls.iter().find(|c| c.key == "steps") {
        parts.push(format!("{} steps", num(c)));
    }
    if let Some(c) = controls.iter().find(|c| c.key == "cfg") {
        parts.push(format!("CFG {}", num(c)));
    }
    if let Some(name) = controls
        .iter()
        .find(|c| c.key == "sampler_name")
        .and_then(|c| c.value.as_str())
    {
        parts.push(name.to_string());
    }
    parts.join(" \u{00b7} ")
}

/// The run settings as a two-column grid, then Advanced.
fn build_settings_grid(s: &StudioApp, t: &StudioTheme) -> El {
    let wf = s.active_workflow();
    let controls = wf.map(|w| s.controls(w)).unwrap_or_default();
    let steps_ctrl = controls.iter().find(|c| c.key == "steps").cloned();
    let seed_ctrl = controls
        .iter()
        .find(|c| matches!(c.key.as_str(), "seed" | "noise_seed"))
        .cloned();
    // Quality and finish show what the next run uses, not the sticky preference.
    let summary = s.effective_run_summary();
    let mut cells: Vec<El> = Vec::new();

    if let (Some(sc), Some(w)) = (&steps_ctrl, wf) {
        use comfy_core::models::Quality;
        let full_steps = sc.value.as_u64().unwrap_or(0);
        let fast_steps = (comfy_core::models::profile(s.capabilities(w).family).draft_steps
            as u64)
            .min(full_steps.max(1));
        let qualities = [Quality::Draft, Quality::Final];
        cells.push(cell(
            t,
            "Quality",
            panel_segments(
                t,
                "chip-quality",
                format!("Quality {}", summary.quality.label()),
                Some(format!(
                    "Fast uses {fast_steps} steps for quick ideas. Full uses all {full_steps}."
                )),
                &qualities.map(|q| q.label().to_string()),
                qualities.iter().position(|q| *q == summary.quality),
                move |s: &mut StudioApp, i| s.set_quality(qualities[i]),
            ),
        ));
    }

    if matches!(s.action, ActionKind::Create | ActionKind::Vary | ActionKind::Edit) {
        let counts = [1u32, 2, 4];
        cells.push(cell(
            t,
            "Images",
            panel_segments(
                t,
                "batch-runs-cycle",
                format!("Images per run {}", s.batch_runs),
                None,
                &counts.map(|n| n.to_string()),
                counts.iter().position(|n| *n == s.batch_runs),
                move |s: &mut StudioApp, i| {
                    s.batch_runs = counts[i];
                    if s.action == ActionKind::Vary {
                        s.vary_count = counts[i];
                    }
                    s.draft_revision = s.draft_revision.wrapping_add(1);
                },
            ),
        ));
    }

    if let Some(seed) = &seed_ctrl {
        let value = seed.value.as_i64();
        let count = s.batch_runs.max(1);
        let label = crate::run_summary_ui::seed_short(s.seed_mode, value, count, s.auto_queue);
        let locked = s.seed_mode != SeedMode::Random;
        let mut btn = cell_button(t, "chip-seed", "Seed", locked, |s: &mut StudioApp| {
            composer::toggle_chip_at(s, "settings", Some("chip-seed"));
            s.reveal_key = Some("chip-seed-row".into());
        })
        .help(crate::run_summary_ui::seed_text(s.seed_mode, value, count, s.auto_queue))
        .child(icon(&icons::SEED, 13.0).color(if locked { t.p.accent_text } else { t.p.muted }))
        .child(
            text(label)
                .font(Type::NUM)
                .color(t.p.ink)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
        if locked {
            btn = btn.child(
                row()
                    .key("chip-seed-unlock")
                    .role("button")
                    .label("New seed each run")
                    .size(18.0, 18.0)
                    .center()
                    .radius(9.0)
                    .hover(t.p.accent_text.alpha(0.16))
                    .cursor(Cursor::Pointer)
                    .on_press(StudioApp::unlock_seed)
                    .child(icon(&icons::CLOSE, 10.0).color(t.p.accent_text)),
            );
        }
        // Keyed so Advanced opened here can sit beside the whole cell.
        cells.push(cell(t, "Seed", btn).key("chip-seed-row"));
    }

    if wf.is_some() && summary.finish_available {
        let finish = summary.finish;
        let on = finish != comfy_core::finish::Finish::Off;
        cells.push(cell(
            t,
            "Upscale",
            cell_button(
                t,
                "chip-upscale",
                &format!("Upscale {}", finish.label()),
                on,
                |s: &mut StudioApp| s.cycle_finish(),
            )
            .help("Press to cycle the finish")
            .child(icon(&icons::UPSCALE, 13.0).color(if on { t.p.accent_text } else { t.p.muted }))
            .child(
                text(finish.label())
                    .font(Type::LABEL)
                    .color(if on { t.p.accent_text } else { t.p.ink }),
            ),
        ));
    }

    // Matched preset: shown only when the draft matches a known lead. It opens
    // Advanced beside the panel, where the choices sit above the per-pass fields.
    if wf.is_some() && s.action == ActionKind::Create {
        let choices = s.preset_choices();
        if !choices.is_empty() {
            let open = s.open_chip.as_deref() == Some("settings")
                && s.chip_anchor.as_deref() == Some("chip-preset");
            let current = choices.iter().any(|c| c.selected);
            let mut btn = cell_button(t, "chip-preset", "Matched preset", open, |s: &mut StudioApp| {
                composer::toggle_chip_at(s, "settings", Some("chip-preset"));
                s.reveal_key = Some("chip-preset-row".into());
            })
            .child(icon(&icons::FILTER, 13.0).color(if open { t.p.accent_text } else { t.p.muted }))
            .child(
                text(if current { "Matched" } else { "Choose" })
                    .font(Type::LABEL)
                    .color(if open { t.p.accent_text } else { t.p.ink }),
            );
            if let Some(reason) = s.preset_change_blocker() {
                btn = btn.help(reason);
            }
            cells.push(cell(t, "Preset", btn).key("chip-preset-row"));
        }
    }

    // Armed source-action value (strength, length, scale).
    if let Some(w) = wf {
        let slots = comfy_core::capabilities::action_controls(s.action, &w.prompt, &controls);
        let chip = match s.action {
            ActionKind::Vary => slots.strength.map(|c| {
                ("strength".to_string(), format!("{:.2}", c.value.as_f64().unwrap_or(0.55)))
            }),
            ActionKind::Animate => slots.frames.zip(slots.fps).map(|(n, f)| {
                (
                    "length".to_string(),
                    format!(
                        "{:.1} s",
                        n.value.as_f64().unwrap_or(121.) / f.value.as_f64().unwrap_or(24.).max(1.)
                    ),
                )
            }),
            ActionKind::Upscale => slots.scale.map(|c| {
                let factor = slots
                    .upscale_model
                    .and_then(|m| m.value.as_str())
                    .and_then(|name| name.rsplit(['\\', '/']).next())
                    .and_then(|name| name.get(..2))
                    .and_then(|prefix| prefix.strip_suffix(['x', 'X']))
                    .and_then(|digit| digit.parse::<f64>().ok())
                    .unwrap_or(1.);
                (
                    "scale".to_string(),
                    format!(
                        "{}\u{00d7}",
                        crate::controls::format_num(c.value.as_f64().unwrap_or(1.) * factor)
                    ),
                )
            }),
            _ => None,
        };
        if let Some((id, value)) = chip {
            let open = s.open_chip.as_deref() == Some(id.as_str());
            let anchor = format!("chip-{id}");
            let label = match s.action {
                ActionKind::Vary => "Strength",
                ActionKind::Animate => "Length",
                _ => "Scale",
            };
            let press_anchor = anchor.clone();
            cells.push(cell(
                t,
                label,
                cell_button(t, &anchor, &format!("{label} {value}"), open, move |s: &mut StudioApp| {
                    composer::toggle_chip_at(s, &press_anchor, Some(&press_anchor))
                })
                .child(
                    text(value)
                        .font(Type::NUM)
                        .color(if open { t.p.accent_text } else { t.p.ink }),
                ),
            ));
        }
    }

    let mut grid = col().key("panel-settings").w_full().gap(14.0);
    let mut cells = cells.into_iter();
    while let Some(first) = cells.next() {
        let mut line = row().w_full().gap(12.0).child(first);
        line = match cells.next() {
            Some(second) => line.child(second),
            None => line.child(el().grow(1.0).min_w(0.0)),
        };
        grid = grid.child(line);
    }

    // Advanced: the pass-by-pass sampling, seed and the rest, beside the panel.
    if let Some(w) = wf {
        let open = s.open_chip.as_deref() == Some("settings")
            && s.chip_anchor.as_deref() == Some("panel-advanced");
        let summary_text = advanced_summary(s, w);
        grid = grid.child(
            el().key("panel-advanced-row").w_full().child(
                cell_button(t, "panel-advanced", "Advanced settings", open, |s: &mut StudioApp| {
                    composer::toggle_chip_at(s, "settings", Some("panel-advanced"));
                    s.reveal_key = Some("panel-advanced-row".into());
                })
                .h(36.0)
                .child(icon(&icons::SLIDERS, 14.0).color(if open { t.p.accent_text } else { t.p.muted }))
                .child(
                    text("Advanced")
                        .font(Type::LABEL)
                        .color(if open { t.p.accent_text } else { t.p.ink }),
                )
                .child(
                    text(summary_text)
                        .font(Type::SMALL)
                        .color(t.p.muted)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(icon(&icons::CHEVRON_RIGHT, 12.0).color(t.p.faint)),
            ),
        );
    }
    grid
}

fn build_all_controls(s: &StudioApp, t: &StudioTheme) -> El {
    let open = s.panel_controls_open;
    let count = s
        .active_workflow()
        .map(|w| s.controls(w).len())
        .unwrap_or_default();
    let mut section = col().w_full().gap(4.0);
    section = section.child(
        row()
            .key("settings-all-controls")
            .role("button")
            .label(if open { "Hide all controls" } else { "All controls" })
            .focusable(true)
            .press_on_return()
            .cursor(Cursor::Pointer)
            .w_full()
            .h(36.0)
            .px(10.0)
            .center_y()
            .gap(8.0)
            .radius(8.0)
            .fill(if open { rune::Color::TRANSPARENT } else { t.p.ink.alpha(0.04) })
            .hover(t.p.ink.alpha(0.08))
            .focus_ring(2.0, 2.0, t.p.accent_text)
            .on_press(|s: &mut StudioApp| {
                s.panel_controls_open = !s.panel_controls_open;
                s.save_settings();
            })
            .child(
                icon(
                    if open {
                        &icons::CHEVRON_DOWN
                    } else {
                        &icons::CHEVRON_RIGHT
                    },
                    12.0,
                )
                .color(t.p.faint),
            )
            .child(text("All controls").font(Type::LABEL).color(t.p.ink))
            .child(spacer())
            .child(
                text(format!("{count} inputs"))
                    .font(Type::SMALL)
                    .color(t.p.faint),
            ),
    );
    if open {
        // Fields only: the open Select's menu is built outside the memo by
        // `build_create_panel`, so it survives memo hits. The docked list leaves
        // out what the panel already edits above (model file, LoRAs, width and
        // height); the filter and Show advanced still reach every input.
        let mut no_menus: Vec<El> = Vec::new();
        section = section.child(crate::controls::tune_sections(s, t, &mut no_menus, false));
    }
    section.child(composer::interrupt_button(t))
}

fn build_footer(s: &StudioApp, t: &StudioTheme, width: f32) -> El {
    // The footer carries its own padding (was a wrapper element): same
    // insets, one fewer retained node for the paint walk.
    // Generate keeps its full label: when the leading buttons leave it too little
    // room (a narrow panel with Stop and Edited showing), it wraps to its own line
    // at full width instead of running past the panel's edge.
    let mut row_inner = row()
        .key("panel-footer")
        .w_full()
        .center_y()
        .gap(8.0)
        .flex_wrap()
        .px(16.0)
        .pb(16.0);
    if s.action == ActionKind::Create || s.auto_queue {
        let enabled = s.run_disabled().is_none() && composer::go_ready(s);
        let labelled = s.sheet_active() && width >= 410. && (s.queue.is_empty() || width >= 500.);
        let forever = composer::forever_button(s, t, enabled, labelled);
        row_inner = row_inner.child(if labelled { forever } else { forever.size(36., 36.) });
    }
    if !s.queue.is_empty() {
        let queued = s.queue.len();
        row_inner = row_inner.child(
            row()
                .key("stop-button")
                .role("button")
                .label("Stop")
                .help(if queued > 1 {
                    format!("Stop all {queued}")
                } else {
                    "Stop".into()
                })
                .h(36.0)
                .px(14.0)
                .gap(6.0)
                .center_y()
                .radius(18.0)
                .fill(t.p.danger.alpha(0.1))
                .hover(t.p.danger.alpha(0.18))
                .cursor(Cursor::Pointer)
                .press_scale(0.95)
                .focus_ring(2.0, 2.0, t.p.accent_text)
                .on_press(|s: &mut StudioApp| s.stop_runs())
                .child(el().size(8.0, 8.0).radius(2.0).fill(t.p.danger))
                .child(
                    text(if queued > 1 {
                        format!("Stop {queued}")
                    } else {
                        "Stop".into()
                    })
                    .font(Type::LABEL)
                    .color(t.p.danger),
                ),
        );
    }
    let offline = !composer::go_ready(s);
    if offline {
        row_inner = row_inner.child(
            ui::button(
                s.connect_verb(),
                ui::ButtonVariant::Secondary,
                ui::ButtonSize::Md,
                false,
                t,
                |s: &mut StudioApp| s.connect_action(),
            )
            .key("generate-button")
            .grow(1.0),
        );
        return row_inner;
    }
    let summary = s.effective_run_summary();
    if let Some(chip) = crate::run_summary_ui::changes_chip(s, t, &summary) {
        row_inner = row_inner.child(chip);
    }
    let reason = s.run_disabled();
    let enabled = reason.is_none();
    let cta = s.action.cta();
    // In the 328 pt saved footer, Stop and Saved leave 126 pt for Generate
    // with the Mac key glyphs. Longer labels keep their intrinsic wrap width.
    let compact = cfg!(target_os = "macos")
        && s.action == ActionKind::Create
        && summary.pristine
        && !s.queue.is_empty();
    let mut btn = row()
        .key("generate-button")
        .role("button")
        .label(cta)
        .help(reason.map(str::to_owned).unwrap_or_else(|| {
            format!("{cta}  {}", crate::shortcuts::format_chord("mod+enter"))
        }))
        .h(36.0)
        .grow(1.0)
        .px(if compact { 8.0 } else { 16.0 })
        .center()
        .gap(if compact { 4.0 } else { 8.0 })
        .radius(18.0)
        .fill(if enabled { t.p.accent } else { t.p.ink.alpha(0.12) })
        .hover(if enabled { t.p.accent_hover } else { t.p.ink.alpha(0.12) })
        .focus_ring(2.0, 2.0, t.p.accent_text)
        .child(
            text(cta)
                .font(Type::HEADING)
                .color(if enabled { t.p.on_accent } else { t.p.faint }),
        )
        .child(
            text(crate::shortcuts::format_chord("mod+enter"))
                .font(Type::SMALL)
                .color(if enabled {
                    t.p.on_accent.alpha(0.88)
                } else {
                    t.p.faint
                }),
        );
    if compact {
        btn = btn.min_w(120.0);
    }
    if enabled {
        btn = btn
            .cursor(Cursor::Pointer)
            .press_scale(0.97)
            .on_press(|s: &mut StudioApp| s.generate(scene_clock().now));
    } else {
        btn = btn.cursor(Cursor::NotAllowed).disabled(true);
    }
    row_inner.child(btn)
}
