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
    if s.inspect {
        return false;
    }
    match host {
        Host::Single => s.panel_single,
        Host::Feed => s.panel_feed,
        Host::Viewer => s.panel_viewer && s.can_open_tune_drawer(),
    }
}

pub fn toggle_panel(s: &mut StudioApp, host: Host) {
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
    s.panel_controls_open.hash(&mut h);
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
    for edit in [&s.prompt_edit, &s.negative_edit] {
        hash_edit(edit, &mut h);
    }
    hash_edit(&s.controls_filter, &mut h);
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

fn build_panel_head(s: &StudioApp, t: &StudioTheme, width: f32) -> El {
    let mut head = col().w_full().gap(20.0);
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
    head
}

fn build_panel_tail(s: &StudioApp, t: &StudioTheme) -> El {
    col()
        .w_full()
        .gap(20.0)
        .child(build_workflow_model_rows(s, t))
        .child(build_size_section(s, t))
        .child(build_settings_grid(s, t))
        .child(
            col()
                .key("chip-loras")
                .w_full()
                .gap(8.0)
                .child(text("LoRAs").font(Type::SECTION).color(t.p.faint))
                .child(composer::settings_loras(s, t)),
        )
        .child(build_all_controls(s, t))
}

fn build_panel_body(s: &StudioApp, t: &StudioTheme, width: f32) -> El {
    let mut panel = col()
        .key("create-panel")
        .w(width)
        .h_full()
        .min_h(0.0)
        .fill(t.p.raised);
    let segmented = ui::segmented(
        &["Make", "Details"],
        if s.panel_details { 1 } else { 0 },
        t,
        |s: &mut StudioApp, idx: usize| s.panel_details = idx == 1,
    )
    .key("panel-segmented");
    panel = panel.child(el().w_full().padding(16.0).child(segmented));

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
        .grow(1.0)
        .min_h(0.0)
        .px(16.0)
        .gap(20.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    scroll = scroll.child(build_panel_head(s, t, width));
    scroll = scroll.child(build_prompt_section(s, t, width));
    scroll = scroll.child(build_panel_tail(s, t));
    panel = panel.child(scroll);

    // Fixed footer with a fade above it (brief 3.3): no line, tone only.
    panel = panel
        .child(
            el()
                .w_full()
                .h(16.0)
                .linear_gradient(
                    std::f32::consts::FRAC_PI_2,
                    [(0.0, rune::Color::TRANSPARENT), (1.0, t.p.raised)],
                )
                .a11y_hidden(),
        )
        .child(build_footer(s, t));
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

fn build_prompt_section(s: &StudioApp, t: &StudioTheme, width: f32) -> El {
    let k = &t.kit;
    let suggestions = s.current_tag_suggestions();
    let avoid_focused = s.tag_field() == Some(crate::state::TagField::Avoid);
    let _ = width;
    let mut section = col().w_full().gap(6.0);
    section = section.child(ui::section_label("Prompt", t));
    let has_prompt = s
        .active_workflow()
        .is_some_and(|w| comfy_core::workflows::primary_prompt_target(&w.prompt).is_some());
    if has_prompt {
        let input = rune::text_input(&s.prompt_edit, Type::PROMPT)
            .w_full()
            .color(t.p.ink)
            .placeholder(
                match s.action {
                    ActionKind::Edit => "Describe the change",
                    ActionKind::Animate => "Describe the motion",
                    _ => "Describe what you want to see",
                },
                t.p.faint,
            )
            .caret(t.p.accent_text, k.selection())
            .on_edit(|s: &mut StudioApp| &mut s.prompt_edit)
            .on_input_paste(|s: &mut StudioApp, content, _| s.paste_images(content))
            .on_input_change(|s: &mut StudioApp, _| composer::tags_follow_typing(s))
            .on_input_key(|s: &mut StudioApp, ev, tx| prompt_key_handler(s, ev, tx, false))
            .label("Prompt")
            .key("positive-prompt-field");
        section = section.child(
            el()
                .key("prompt-composer")
                .matched("prompt-bar")
                .on_press(|s: &mut StudioApp| s.focus_composer = true)
                .w_full()
                .child(field_box(t, s.prompt_edit.focused, rune::auto_grow(input, 4, 12).px(2.0))),
        );
    } else {
        section = section.child(
            text("This workflow has no prompt")
                .font(Type::BODY)
                .color(t.p.faint),
        );
    }
    if !avoid_focused && !suggestions.is_empty() {
        section = section.child(composer::tag_row(s, t, &suggestions));
    }
    if composer::has_negative(s) {
        let mut avoid_head = row().center_y().gap(6.0);
        avoid_head = avoid_head.child(ui::section_label("Avoid", t));
        if s.negative_changed() {
            avoid_head = avoid_head.child(
                el().key("chip-avoid-dot")
                    .size(5.0, 5.0)
                    .radius(2.5)
                    .fill(t.p.accent_text),
            );
        }
        section = section.child(avoid_head);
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
        section = section.child(
            field_box(
                t,
                s.negative_edit.focused,
                rune::auto_grow(neg_input, 2, 6).px(2.0),
            ),
        );
        if avoid_focused && !suggestions.is_empty() {
            section = section.child(composer::tag_row(s, t, &suggestions));
        }
    }
    section
}

fn panel_row_button(
    s: &StudioApp,
    t: &StudioTheme,
    key: &str,
    label: &str,
    value: String,
    full_value: String,
    value_color: rune::Color,
    trailing: Option<String>,
    dot: bool,
    on_press: fn(&mut StudioApp),
) -> El {
    let _ = s;
    // The inner row must carry the bound, or `grow` on the text has nothing
    // to shrink against and a long name pushes the family and chevron past
    // the button edge (at the 300 px panel the chevron left the window).
    let mut inner = row().w_full().min_w(0.0).center_y().gap(6.0).child(
        text(value.clone())
            .font(Type::LABEL)
            .color(value_color)
            .truncate()
            .grow(1.0)
            .min_w(0.0),
    );
    if dot {
        inner = inner.child(el().size(5.0, 5.0).radius(2.5).fill(t.p.accent_text));
    }
    if let Some(trail) = trailing {
        inner = inner.child(text(trail).font(Type::SMALL).color(t.p.faint));
    }
    inner = inner.child(icon(&icons::CHEVRON_DOWN, 12.0).color(t.p.muted));
    row()
        .w_full()
        .h(32.0)
        .center_y()
        .gap(8.0)
        .child(text(label.to_string()).font(Type::SMALL).color(t.p.muted).w(84.0))
        .child(
            el()
                .key(key)
                .role("button")
                .focusable(true)
                // The accessible name carries the full value even when the
                // drawn text is shortened or truncated to fit the row.
                .label(format!("{label}: {full_value}"))
                .help(format!("Pick a {}", label.to_lowercase()))
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .px(10.0)
                .center_y()
                .radius(8.0)
                .fill(t.p.canvas)
                .hover(t.p.hover)
                .cursor(Cursor::Pointer)
                .focus_ring(2.0, 2.0, t.p.accent_text)
                .child(inner)
                .on_press(on_press),
        )
}

fn build_workflow_model_rows(s: &StudioApp, t: &StudioTheme) -> El {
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
        None => ("Model".into(), "Model".into(), t.p.ink),
    };
    let diff = s
        .queue
        .iter()
        .find(|j| j.running())
        .map(|j| s.draft_diff_vs(j))
        .unwrap_or_default();
    col()
        .w_full()
        .gap(8.0)
        .child(panel_row_button(
            s,
            t,
            "panel-workflow",
            "Workflow",
            preset.clone(),
            preset,
            t.p.ink,
            Some(family),
            false,
            |s: &mut StudioApp| composer::toggle_chip_at(s, "workflow", Some("panel-workflow")),
        ))
        .child(panel_row_button(
            s,
            t,
            "chip-model",
            "Model",
            model_value,
            model_full,
            model_color,
            None,
            diff.contains(&DraftField::Model),
            |s: &mut StudioApp| composer::toggle_chip_at(s, "model-only", Some("chip-model")),
        ))
}

fn build_size_section(s: &StudioApp, t: &StudioTheme) -> El {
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
    let mut section = col().w_full().gap(8.0).child(ui::section_label("Size", t));
    for chunk in [0..3usize, 3..5] {
        let mut prow = row().w_full().gap(6.0);
        for (label, pw, ph) in presets.iter().filter(|_| true).enumerate().filter_map(|(i, p)| chunk.contains(&i).then_some(*p)) {
            let active = cur_w == pw && cur_h == ph;
            let (rw, rh) = composer::aspect_box(pw, ph);
            let (wnid, wk) = (wc.node_id.clone(), wc.key.clone());
            let (hnid, hk) = (hc.node_id.clone(), hc.key.clone());
            prow = prow.child(
                row()
                    .role("radio")
                    .label(format!("Aspect {label}"))
                    .checked(active)
                    .focus_selected(active)
                    .cursor(Cursor::Pointer)
                    .grow(1.0)
                    .h(28.0)
                    .center()
                    .gap(6.0)
                    .radius(14.0)
                    .fill(if active { t.p.accent_bg } else { t.p.hover })
                    .focus_ring(2.0, 2.0, t.p.accent_text)
                    .on_press(move |s: &mut StudioApp| {
                        s.update_control_value(&wnid, &wk, serde_json::json!(pw));
                        s.update_control_value(&hnid, &hk, serde_json::json!(ph));
                    })
                    .child(
                        el().size(rw * 0.8, rh * 0.8)
                            .radius(1.5)
                            .border(1.25, if active { t.p.accent_text } else { t.p.ink }),
                    )
                    .child(
                        text(label.to_string())
                            .font(Type::LABEL)
                            .color(if active { t.p.accent_text } else { t.p.ink }),
                    ),
            );
        }
        section = section.child(prow);
    }
    section = section.child(
        row()
            .w_full()
            .center_y()
            .gap(8.0)
            .child(
                text(format!("{cur_w} × {cur_h}"))
                    .font(Type::NUM)
                    .color(t.p.muted),
            )
            .child(spacer())
            .child(
                composer::ghost_button(t, "chip-size", "Size", s.open_chip.as_deref() == Some("size"), |s: &mut StudioApp| {
                    composer::toggle_chip_at(s, "size", Some("chip-size"))
                })
                .child(text("Adjust").font(Type::LABEL).color(t.p.ink)),
            ),
    );
    section
}

fn grid_row(label: &str, t: &StudioTheme, control: El) -> El {
    row()
        .w_full()
        .h(32.0)
        .center_y()
        .gap(8.0)
        .child(text(label.to_string()).font(Type::SMALL).color(t.p.muted).w(84.0))
        .child(control)
}

fn build_settings_grid(s: &StudioApp, t: &StudioTheme) -> El {
    let mut grid = col().w_full().gap(8.0);
    let wf = s.active_workflow();
    let controls = wf.map(|w| s.controls(w)).unwrap_or_default();
    let steps_ctrl = controls.iter().find(|c| c.key == "steps").cloned();
    let seed_ctrl = controls
        .iter()
        .find(|c| matches!(c.key.as_str(), "seed" | "noise_seed"))
        .cloned();

    // Quality and finish show what the next run uses, not the sticky preference.
    let summary = s.effective_run_summary();
    // Quality: Fast and Full, help shows the step counts.
    if let (Some(sc), Some(w)) = (&steps_ctrl, wf) {
        use comfy_core::models::Quality;
        let full_steps = sc.value.as_u64().unwrap_or(0);
        let fast_steps = (comfy_core::models::profile(s.capabilities(w).family).draft_steps
            as u64)
            .min(full_steps.max(1));
        let mut seg = row()
            .key("chip-quality")
            .role("radiogroup")
            .label(format!("Quality {}", summary.quality.label()))
            .h(28.0)
            .padding(2.0)
            .gap(2.0)
            .center_y()
            .radius(14.0)
            .fill(t.p.hover)
            .help(format!(
                "Fast uses {fast_steps} steps for quick ideas. Full uses all {full_steps}."
            ));
        for q in [Quality::Draft, Quality::Final] {
            let on = summary.quality == q;
            seg = seg.child(
                el()
                    .role("radio")
                    .label(q.label())
                    .checked(on)
                    .focus_selected(on)
                    .h_full()
                    .px(10.0)
                    .center()
                    .radius(12.0)
                    .cursor(Cursor::Pointer)
                    .fill(if on { t.p.raised } else { rune::Color::TRANSPARENT })
                    .on_press(move |s: &mut StudioApp| s.set_quality(q))
                    .child(
                        text(q.label())
                            .font(Type::LABEL)
                            .color(if on { t.p.ink } else { t.p.muted }),
                    ),
            );
        }
        grid = grid.child(grid_row("Quality", t, seg));
    }

    // Images per run.
    if matches!(s.action, ActionKind::Create | ActionKind::Vary | ActionKind::Edit) {
        let mut seg = row()
            .key("batch-runs-cycle")
            .role("radiogroup")
            .label(format!("Images per run {}", s.batch_runs))
            .h(28.0)
            .padding(2.0)
            .gap(2.0)
            .center_y()
            .radius(14.0)
            .fill(t.p.hover);
        for n in [1u32, 2, 4] {
            let on = s.batch_runs == n;
            seg = seg.child(
                el()
                    .role("radio")
                    .label(format!("{n}"))
                    .checked(on)
                    .focus_selected(on)
                    .h_full()
                    .px(10.0)
                    .center()
                    .radius(12.0)
                    .cursor(Cursor::Pointer)
                    .fill(if on { t.p.raised } else { rune::Color::TRANSPARENT })
                    .on_press(move |s: &mut StudioApp| {
                        s.batch_runs = n;
                        if s.action == ActionKind::Vary {
                            s.vary_count = n;
                        }
                        s.draft_revision = s.draft_revision.wrapping_add(1);
                    })
                    .child(
                        text(n.to_string())
                            .font(Type::LABEL)
                            .color(if on { t.p.ink } else { t.p.muted }),
                    ),
            );
        }
        grid = grid.child(grid_row("Images", t, seg));
    }

    // Seed.
    if let Some(seed) = &seed_ctrl {
        let value = seed.value.as_i64();
        let count = s.batch_runs.max(1);
        let label = crate::run_summary_ui::seed_short(s.seed_mode, value, count, s.auto_queue);
        let mut seed_row = composer::ghost_button(
            t,
            "chip-seed",
            "Seed",
            s.seed_mode != SeedMode::Random,
            |s: &mut StudioApp| {
                composer::toggle_chip_at(s, "settings", Some("chip-seed"));
                s.reveal_key = Some("chip-seed-row".into());
            },
        )
        .help(crate::run_summary_ui::seed_text(s.seed_mode, value, count, s.auto_queue))
        .child(icon(&icons::SEED, 13.0).color(t.p.accent_text))
        .child(text(label).font(Type::NUM).color(t.p.ink));
        if s.seed_mode != SeedMode::Random {
            seed_row = seed_row.child(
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
        // Keyed so Advanced opened here can sit beside the whole row.
        grid = grid.child(grid_row("Seed", t, seed_row).key("chip-seed-row"));
    }

    // Matched preset: shown only when the draft matches a known lead. It opens Advanced
    // here, where the choices sit above the per-pass sampling fields.
    if wf.is_some() && s.action == ActionKind::Create {
        let choices = s.preset_choices();
        if !choices.is_empty() {
            let open = s.open_chip.as_deref() == Some("settings")
                && s.chip_anchor.as_deref() == Some("chip-preset");
            let current = choices.iter().any(|c| c.selected);
            let value = if current { "Matched" } else { "Choose" };
            let mut btn = composer::ghost_button(
                t,
                "chip-preset",
                "Matched preset",
                open,
                |s: &mut StudioApp| {
                    composer::toggle_chip_at(s, "settings", Some("chip-preset"));
                    // A row cut by the footer comes fully into view beside its card.
                    s.reveal_key = Some("chip-preset-row".into());
                },
            )
            .child(icon(&icons::FILTER, 13.0).color(if open { t.p.accent_text } else { t.p.muted }))
            .child(text(value).font(Type::LABEL).color(if open { t.p.accent_text } else { t.p.ink }));
            // It still opens during Generate forever, where its switch is, but the
            // choices inside wait and say why.
            if let Some(reason) = s.preset_change_blocker() {
                btn = btn.help(reason);
            }
            grid = grid.child(grid_row("Preset", t, btn).key("chip-preset-row"));
        }
    }

    // Upscale finish.
    if wf.is_some() && summary.finish_available {
        let finish = summary.finish;
        let on = finish != comfy_core::finish::Finish::Off;
        let chip = composer::ghost_button(t, "chip-upscale", &format!("Upscale {}", finish.label()), on, |s: &mut StudioApp| {
            s.cycle_finish();
        })
        .child(icon(&icons::UPSCALE, 14.0).color(if on { t.p.accent_text } else { t.p.muted }))
        .child(text(finish.label()).font(Type::LABEL).color(if on { t.p.accent_text } else { t.p.muted }));
        grid = grid.child(grid_row("Upscale", t, chip));
    }

    // Armed source-action chips (strength, length, scale).
    if let Some(w) = wf {
        let slots = comfy_core::capabilities::action_controls(s.action, &w.prompt, &controls);
        let chip = match s.action {
            ActionKind::Vary => slots.strength.map(|c| {
                ("strength".to_string(), format!("Strength {:.2}", c.value.as_f64().unwrap_or(0.55)))
            }),
            ActionKind::Animate => slots.frames.zip(slots.fps).map(|(n, f)| {
                (
                    "length".to_string(),
                    format!("{:.1} s", n.value.as_f64().unwrap_or(121.) / f.value.as_f64().unwrap_or(24.).max(1.)),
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
                    format!("{}×", crate::controls::format_num(c.value.as_f64().unwrap_or(1.) * factor)),
                )
            }),
            _ => None,
        };
        if let Some((id, value)) = chip {
            let open = s.open_chip.as_deref() == Some(id.as_str());
            let anchor = format!("chip-{id}");
            let btn = composer::ghost_button(t, &anchor.clone(), &value, open, move |s: &mut StudioApp| {
                composer::toggle_chip_at(s, &anchor.clone(), Some(&anchor.clone()))
            })
            .child(text(value).font(Type::NUM).color(if open { t.p.accent_text } else { t.p.ink }));
            let label = match s.action {
                ActionKind::Vary => "Strength",
                ActionKind::Animate => "Length",
                _ => "Scale",
            };
            grid = grid.child(grid_row(label, t, btn));
        }
    }
    grid
}

fn build_all_controls(s: &StudioApp, t: &StudioTheme) -> El {
    let mut section = col().w_full().gap(8.0);
    section = section.child(
        row()
            .key("settings-all-controls")
            .role("button")
            .label("All controls")
            .cursor(Cursor::Pointer)
            .w_full()
            .h(30.0)
            .px(9.0)
            .center_y()
            .gap(6.0)
            .radius(10.0)
            .hover(t.p.ink.alpha(0.06))
            .focus_ring(2.0, 2.0, t.p.accent_text)
            .on_press(|s: &mut StudioApp| {
                s.panel_controls_open = !s.panel_controls_open;
                s.save_settings();
            })
            .child(text("All controls").font(Type::LABEL).color(t.p.muted))
            .child(spacer())
            .child(
                icon(
                    if s.panel_controls_open {
                        &icons::CHEVRON_DOWN
                    } else {
                        &icons::CHEVRON_RIGHT
                    },
                    12.0,
                )
                .color(t.p.faint),
            ),
    );
    if s.panel_controls_open {
        // Fields only: the open Select's menu is built outside the memo by
        // `build_create_panel`, so it survives memo hits. Nothing collects
        // menus into this scratch layer.
        let mut no_menus: Vec<El> = Vec::new();
        section = section.child(crate::controls::tune_sections(s, t, &mut no_menus, false));
    }
    section = section.child(
        row()
            .key("settings-interrupt-generate")
            .role("button")
            .label("Interrupt and generate")
            .cursor(Cursor::Pointer)
            .w_full()
            .h(30.0)
            .px(9.0)
            .center_y()
            .radius(10.0)
            .hover(t.p.ink.alpha(0.06))
            .focus_ring(2.0, 2.0, t.p.accent_text)
            .on_press(|s: &mut StudioApp| s.interrupt_and_generate(scene_clock().now))
            .child(
                text("Interrupt and generate")
                    .font(Type::LABEL)
                    .color(t.p.muted),
            ),
    );
    section
}

fn build_footer(s: &StudioApp, t: &StudioTheme) -> El {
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
        row_inner = row_inner.child(composer::forever_button(s, t, enabled).size(36.0, 36.0));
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
    let mut btn = row()
        .key("generate-button")
        .role("button")
        .label(cta)
        .help(reason.map(str::to_owned).unwrap_or_else(|| {
            format!("{cta}  {}", crate::shortcuts::format_chord("mod+enter"))
        }))
        .h(36.0)
        .grow(1.0)
        .px(16.0)
        .center()
        .gap(8.0)
        .radius(10.0)
        .fill(if enabled { t.p.accent } else { t.p.ink.alpha(0.12) })
        .hover(if enabled { t.p.accent_hover } else { t.p.ink.alpha(0.12) })
        .focus_ring(2.0, 2.0, t.p.accent_text)
        .child(
            text(cta)
                .font(Type::LABEL)
                .color(if enabled { t.p.on_accent } else { t.p.faint }),
        )
        .child(
            text(crate::shortcuts::format_chord("mod+enter"))
                .font(Type::SMALL)
                .color(if enabled {
                    t.p.on_accent.alpha(0.7)
                } else {
                    t.p.faint
                }),
        );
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
