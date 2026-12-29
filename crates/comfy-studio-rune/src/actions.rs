use crate::state::{NoticeTone, Page, StudioApp, WorkspaceMode};
use comfy_core::{
    capabilities::*,
    prompt_head::{carry_caret, join_head, prompt_starter, split_head_known},
    types::*,
    workflows::{
        GraphEdge, GraphNodePosition, bypass_nodes, controls_for, graph_layout,
        prompt_text,
        starter_workflow,
    },
};
use std::{cell::OnceCell, rc::Rc};

pub struct CachedRoute {
    capabilities: WorkflowCapabilities,
    missing: Vec<String>,
    missing_models: Vec<comfy_core::workflows::MissingModel>,
    bypass_error: Option<String>,
    key: String,
    controls: OnceCell<Rc<[Control]>>,
    layout: OnceCell<Rc<GraphLayout>>,
    unsaved: OnceCell<bool>,
    models: std::cell::RefCell<Option<(String, ModelFamily, Rc<[String]>)>>,
}
pub type GraphLayout = (Vec<GraphNodePosition>, Vec<GraphEdge>);
#[derive(Default)]
pub struct Choices {
    revision: (u64, u64, usize),
    preferred: std::collections::BTreeMap<ActionKind, String>,
    ordered: [Vec<usize>; 5],
}

pub fn demo_steps(action: ActionKind) -> u32 {
    match action {
        ActionKind::Create | ActionKind::Vary => 24,
        ActionKind::Animate | ActionKind::Edit => 20,
        ActionKind::Upscale => 4,
    }
}
impl StudioApp {
    pub fn refresh_stats(&self) {
        if self.demo_mode {
            return;
        }
        if let (Some(rt), Some(c), Some(tx), Some(wake)) = (
            &self.tokio_rt,
            self.client.clone(),
            self.tx.clone(),
            self.waker.clone(),
        ) {
            let server = self.profile.url.clone();
            let epoch = self.connection_gen;
            rt.spawn(async move {
                if let Ok(value) = c.request_json(&server, "/system_stats", "GET", None).await
                    && let Ok(stats) = serde_json::from_value(value)
                {
                    let _ = tx.send(crate::state::WorkerMessage::Scoped(
                        epoch,
                        Box::new(crate::state::WorkerMessage::StatsRefreshed(stats)),
                    ));
                    wake()
                }
            });
        }
    }
    /// The server no longer has a take's file. Temp files are cleared when ComfyUI
    /// restarts, so a temp take whose file is gone leaves the feed and the gallery by
    /// itself; a saved one stays, marked missing, so nothing kept vanishes silently.
    pub fn file_gone(&mut self, id: String) {
        let temp = self
            .results
            .iter()
            .any(|r| r.id == id && r.asset.kind == "temp");
        if temp && self.source.as_deref() != Some(id.as_str()) {
            self.remove_local_take(&id);
        } else {
            self.missing_files.insert(id);
        }
    }
    pub fn remove_local_take(&mut self, id: &str) {
        // A locally removed or confirmed-deleted take must not keep showing from
        // the stills disk cache on a later visit.
        if let Some(r) = self.results.iter().find(|r| r.id == id) {
            let key = crate::media::still_key(&self.profile.url, &r.asset);
            crate::media::evict_still_disk(&key);
        }
        if let Some(r) = self.results.iter().find(|r| r.id == id)
            && let Some(p) = self
                .projects
                .iter_mut()
                .find(|p| p.id == r.project.as_deref().unwrap_or("default"))
            && !p.removed.iter().any(|v| v == id)
        {
            p.removed.push(id.into());
        }
        self.preferences_dirty |= self.favorites.remove(id);
        self.demo_frames.remove(id);
        self.demo_art.remove(id);
        self.player_order.retain(|x| x != id);
        self.demo_group.retain(|active| active != id);
        if self.demo_group.is_empty() {
            self.playing_demo = None
        }
        self.results.retain(|r| r.id != id);
        self.invalidate_takes();
        self.result_images.remove(id);
        self.image_recency.retain(|i| i != id);
        self.visible_images.remove(id);
        self.visible_image_holders.remove(id);
        self.players.remove(id);
        self.clip_paths.remove(id);
        self.missing_files.remove(id);
        for p in &mut self.projects {
            p.compare.retain(|i| i != id)
        }
        if self.selected_result_id.as_deref() == Some(id) {
            let first = self.feed_results().next().map(|r| r.id.clone());
            self.selected_result_id = first
        }
        if self.source.as_deref() == Some(id) {
            self.detach_source()
        }
        self.mark_projects_changed()
    }

    pub(crate) fn creating_image(&self) -> bool {
        self.action == ActionKind::Create
            && self.active_workflow().is_some_and(|w| self.capabilities(w).output == Some(MediaKind::Image))
    }

    /// Start a new subject in the current draft. Keep the saved template intact
    /// for explicit restore and record each replacement in its field's undo stack.
    pub(crate) fn new_prompt(&mut self) {
        let id = &self.active_workflow_id;
        let Some(template) = self.prompt_template(id) else { return };
        let starter = prompt_starter(&self.effective_head(id));
        self.prompt_edit.replace_text_recorded(starter);
        if template.has_negative {
            self.negative_edit.replace_text_recorded(template.negative);
        }
        self.prompt_history_index = None;
        crate::composer::tags_follow_typing(self);
        self.sync_prompt_edits_to_workflow();
        self.focus_composer = true;
    }

    /// Switch to a workflow through the one Create policy every entry point shares
    /// (picker, tabs, shortcuts, image column): carry only a subject the person
    /// actually edited, under the target workflow's own head. An untouched prompt
    /// loads the destination as it stands, Avoid never travels between workflows,
    /// and picking the open workflow again keeps its edits.
    pub fn pick_workflow(&mut self, id: &str) {
        self.pick_workflow_inner(id, None);
    }

    /// Only the Workflows page explicitly offers to carry even an unedited
    /// subject. Other entry points keep the automatic edited-subject policy.
    pub(crate) fn pick_workflow_inner(&mut self, id: &str, keep_subject: Option<bool>) {
        let Some(w) = self.workflows.iter().find(|w| w.id == id) else {
            return;
        };
        let actions = self.allowed_actions(w);
        self.preferences_dirty = true;
        let (pf, pa) = (self.prompt_edit.focus, self.prompt_edit.anchor);
        // Capture the draft before switching, then read it against the source
        // workflow's saved subject: only a subject that differs was edited here.
        let source_id = self.active_workflow_id.clone();
        self.sync_prompt_edits_to_workflow();
        let pos = self.prompt_edit.text.clone();
        let known = self.known_heads();
        let (_, subject) = split_head_known(&pos, &known);
        let carry_subject = match keep_subject {
            Some(keep) => keep && !subject.is_empty(),
            None => self.prompt_template(&source_id)
                .is_some_and(|tpl| subject != split_head_known(&tpl.positive, &known).1),
        };
        let mut armed = false;
        if actions.contains(&self.action) {
            self.action_workflows.insert(self.action, id.into());
            self.select_workflow(id);
        } else if let Some(action) = actions.first().copied() {
            self.action_workflows.insert(action, id.into());
            if action == ActionKind::Create {
                self.detach_source();
                self.select_workflow(id)
            } else if let Some(source) = self
                .source
                .clone()
                .or_else(|| self.selected_result_id.clone())
                .filter(|sid| {
                    self.results
                        .iter()
                        .any(|r| &r.id == sid && self.eligible_source(r))
                })
                && self
                    .choices(action, Some(&source))
                    .first()
                    .is_some_and(|w| w.id == id)
            {
                armed = true;
                self.arm_action(action, &source, false)
            } else {
                self.select_workflow(id);
                self.push_toast(NoticeTone::Info, "Pick a take to use this on", None);
            }
        } else {
            self.select_workflow(id);
        }
        if self.active_workflow_id == id {
            self.note_quick_use(id);
        }
        // Create carry, once: an edited subject moves under the target's own head
        // (exactly once); the target's Avoid stays its own, loaded by the select
        // above. Untouched prompts and same-workflow picks leave the fields as
        // loaded. Source actions keep their own handling in `arm_action`.
        if !armed
            && self.active_workflow_id == id
            && source_id != id
            && self.action == ActionKind::Create
            && carry_subject
            // A two-part workflow already holds the person's own prompt in
            // "Your prompt"; nothing is carried into it.
            && self.active_split().is_none()
            && let Some(own) = self.prompt_template(id)
        {
            // Selection can restore saved LoRA switches over a stashed draft.
            let head = self.effective_head(id);
            let (_, saved_subject) = split_head_known(&own.positive, &known);
            // Keep the separator when a cleared subject lands on a saved starter.
            let saved_starter = saved_subject.is_empty() && own.positive.trim_end().ends_with(',');
            let carried = if subject.is_empty() && saved_starter && self.creating_image() {
                prompt_starter(&head)
            } else {
                join_head(&head, subject)
            };
            self.prompt_edit.replace_text(&carried);
            self.prompt_edit.focus = carry_caret(&pos, &carried, pf, &known);
            self.prompt_edit.anchor = carry_caret(&pos, &carried, pa, &known);
            // Only a different subject is worth a word: flipping back and forth between
            // workflows that already hold this subject stays quiet.
            if saved_subject != subject {
                self.workflow_prompt_restore =
                    Some((id.to_string(), own.positive.clone(), own.negative.clone()));
                self.push_toast(
                    NoticeTone::Info,
                    "Kept your prompt",
                    Some((
                        "Use the workflow's prompt".into(),
                        crate::state::NoticeAction::UseWorkflowPrompt,
                    )),
                );
            }
            self.sync_prompt_edits_to_workflow();
            // The carried subject is part of how this draft arrived, so an
            // untouched stay must not overwrite an earlier stash for it.
            self.snapshot_active_draft();
        }
    }
    fn ensure_route(&self, w: &Workflow) {
        let mut cache = self.route_cache.borrow_mut();
        if cache.contains_key(&w.id) {
            return;
        }
        let resolved;
        let mut bypass_error = None;
        let prompt = if w.bypassed.is_empty() {
            &w.prompt
        } else {
            match bypass_nodes(&w.prompt, &w.bypassed, &self.definitions) {
                Ok(done) => {
                    resolved = done;
                    &resolved
                }
                Err(err) => {
                    bypass_error = Some(err);
                    resolved = w.prompt.clone();
                    &resolved
                }
            }
        };
        cache.insert(
            w.id.clone(),
            CachedRoute {
                capabilities: classify(prompt),
                missing: missing_nodes(prompt, &self.definitions),
                missing_models: comfy_core::workflows::missing_models(prompt, &self.definitions),
                bypass_error,
                key: workflow_key(w),
                controls: Default::default(),
                layout: Default::default(),
                unsaved: Default::default(),
                models: Default::default(),
            },
        );
    }
    pub fn capabilities(&self, w: &Workflow) -> WorkflowCapabilities {
        self.ensure_route(w);
        self.route_cache.borrow()[&w.id].capabilities.clone()
    }
    pub fn controls(&self, w: &Workflow) -> Rc<[Control]> {
        self.ensure_route(w);
        self.route_cache.borrow()[&w.id]
            .controls
            .get_or_init(|| controls_for(&w.prompt, &self.definitions).into())
            .clone()
    }
    pub fn graph_layout(&self, w: &Workflow) -> Rc<GraphLayout> {
        self.ensure_route(w);
        self.route_cache.borrow()[&w.id]
            .layout
            .get_or_init(|| Rc::new(graph_layout(w, &self.definitions)))
            .clone()
    }
    pub fn available_actions(&self) -> [bool; 5] {
        self.ensure_choices();
        self.choice_cache
            .borrow()
            .ordered
            .each_ref()
            .map(|list| !list.is_empty())
    }
    pub fn unsaved(&self, w: &Workflow) -> bool {
        self.ensure_route(w);
        *self.route_cache.borrow()[&w.id]
            .unsaved
            .get_or_init(|| comfy_core::workflows::has_unsaved_edits(w))
    }
    pub fn model_choices(&self, w: &Workflow, c: &Control, f: ModelFamily) -> Rc<[String]> {
        self.ensure_route(w);
        let routes = self.route_cache.borrow();
        let mut cache = routes[&w.id].models.borrow_mut();
        if let Some((id, family, values)) = cache.as_ref()
            && id == &c.id
            && *family == f
        {
            return values.clone();
        }
        let values: Rc<[String]> = compatible_models(c, f)
            .into_iter()
            .map(str::to_owned)
            .collect();
        *cache = Some((c.id.clone(), f, values.clone()));
        values
    }
    pub fn eligible_source(&self, r: &GenerationResult) -> bool {
        !r.animated && r.media == MediaKind::Image && r.server == self.project_server()
    }
    pub fn allowed_actions(&self, w: &Workflow) -> Vec<ActionKind> {
        self.ensure_route(w);
        let cache = self.route_cache.borrow();
        let route = &cache[&w.id];
        let c = &route.capabilities;
        if !route.missing.is_empty() || !route.missing_models.is_empty() {
            return vec![];
        }
        c.allowed(self.workflow_actions.get(&route.key))
    }
    pub fn choices(&self, a: ActionKind, id: Option<&str>) -> Vec<&Workflow> {
        let take = id.and_then(|id| self.take(id));
        if a.needs_source() && !take.is_some_and(|r| self.eligible_source(r)) {
            return vec![];
        }
        self.ensure_choices();
        let mut out: Vec<_> = self.choice_cache.borrow().ordered[a as usize]
            .iter()
            .map(|i| &self.workflows[*i])
            .collect();
        if a == ActionKind::Upscale
            && let Some(r) = take
        {
            // Anime pictures go to the ESRGAN anime model, photos to SeedVR2.
            let anime = comfy_core::workflows::looks_anime(&r.prompt);
            out.sort_by_cached_key(|w| {
                (
                    self.action_workflows.get(&a) != Some(&w.id),
                    w.source == WorkflowSource::Starter,
                    comfy_core::workflows::upscale_preference(&w.id, anime),
                )
            });
        }
        out
    }
    fn ensure_choices(&self) {
        let revision = (
            self.connection_gen,
            self.graph_revision,
            self.workflows.len(),
        );
        let mut choices = self.choice_cache.borrow_mut();
        if choices.revision == revision && choices.preferred == self.action_workflows {
            return;
        }
        *choices = Choices {
            revision,
            preferred: self.action_workflows.clone(),
            ..Default::default()
        };
        for (i, w) in self.workflows.iter().enumerate() {
            for a in self.allowed_actions(w) {
                choices.ordered[a as usize].push(i);
            }
        }
        for a in ActionKind::ALL {
            choices.ordered[a as usize].sort_by_cached_key(|i| {
                let w = &self.workflows[*i];
                (
                    self.action_workflows.get(&a) != Some(&w.id),
                    match w.source {
                        WorkflowSource::Server => 0,
                        WorkflowSource::Preset => 1,
                        WorkflowSource::Imported | WorkflowSource::Result => 2,
                        WorkflowSource::Starter => 3,
                    },
                    comfy_core::workflows::starter_preference(&w.id),
                    w.name.to_lowercase(),
                )
            });
        }
    }
    pub fn project_server(&self) -> &str {
        if self.demo_mode {
            comfy_core::demo::DEMO_SERVER
        } else {
            &self.profile.url
        }
    }
    /// Why `a` can't run on `r` right now, in a few words; `None` when it can.
    pub fn action_blocker(&self, a: ActionKind, r: &GenerationResult) -> Option<String> {
        if !self.eligible_source(r) {
            return Some(if r.animated || r.media != MediaKind::Image {
                "Works on still pictures".into()
            } else {
                "Made on another server".into()
            });
        }
        if a == ActionKind::Vary && self.variation_prompt(r).is_some() {
            return None;
        }
        if !self.choices(a, Some(&r.id)).is_empty() {
            return None;
        }
        // Say what the closest workflow is missing, so the fix is obvious.
        let verb = a.label().to_lowercase();
        // The default models speak first, so the reason says what they need.
        let mut workflows: Vec<_> = self.workflows.iter().collect();
        workflows.sort_by_key(|w| comfy_core::workflows::starter_preference(&w.id));
        for w in workflows {
            if !self.capabilities(w).actions.contains(&a) {
                continue;
            }
            if let Some(why) = self.workflow_blocker(w) {
                return Some(why);
            }
        }
        Some(format!("No workflow can {verb} yet"))
    }

    /// Why `w` can't run on this server, in a few words; `None` when it can.
    pub fn workflow_blocker(&self, w: &Workflow) -> Option<String> {
        self.ensure_route(w);
        let cache = self.route_cache.borrow();
        let route = &cache[&w.id];
        if let Some(err) = &route.bypass_error {
            return Some(err.clone());
        }
        if let Some(node) = route.missing.first() {
            if let Some(min) = minimax_min_version(node)
                && self.server_older_than(min)
            {
                return Some(format!("Needs ComfyUI {min} or later"));
            }
            return Some(format!("Needs the {node} node on the server"));
        }
        let m = route.missing_models.first()?;
        let folder = comfy_core::jobs::model_folder(&m.class_type, &m.key);
        let like = m.value.rsplit(['/', '\\']).next().unwrap_or(&m.value);
        let like = like.rsplit_once('.').map_or(like, |(stem, _)| stem);
        Some(format!("Needs a model like {like} in {folder}"))
    }

    /// The built-in workflows that could `a` but can't run here yet, each with why.
    pub fn blocked_starters(&self, a: ActionKind) -> Vec<(&Workflow, String)> {
        let mut out: Vec<_> = self
            .workflows
            .iter()
            .filter(|w| w.source == WorkflowSource::Starter)
            .filter(|w| self.capabilities(w).actions.contains(&a))
            .filter_map(|w| Some((w, self.workflow_blocker(w)?)))
            .collect();
        out.sort_by_key(|(w, _)| comfy_core::workflows::starter_preference(&w.id));
        out
    }

    /// What a workflow is called in pickers. A built-in one goes by the kind of model
    /// it runs, so Create lists SDXL, Anima and Flux 3 rather than three "Text to
    /// image"s. Everything else keeps its own name.
    pub fn preset_name(&self, w: &Workflow) -> String {
        let caps = self.capabilities(w);
        let family = caps.family;
        // Upscalers and variations say what they do, since their model isn't the point.
        let by_model = [ActionKind::Create, ActionKind::Edit, ActionKind::Animate]
            .iter()
            .any(|a| caps.actions.contains(a))
            && !caps.actions.contains(&ActionKind::Upscale);
        if w.source != WorkflowSource::Starter
            || !by_model
            || matches!(family, ModelFamily::Unknown | ModelFamily::Upscaler)
        {
            return w.name.clone();
        }
        if matches!(w.id.as_str(), "starter-qwen21-create" | "starter-qwen21-edit" | "starter-qwen-edit") {
            return w.name.clone();
        }
        if w.id == "starter-wan22-animate" {
            return "Wan 2.2".into();
        }
        let mut name = comfy_core::models::profile(family).name.to_string();
        if w.id.contains("-gguf-") {
            name.push_str(" GGUF");
        }
        // When the same model also has a create starter, the edit one says so, so the
        // two don't share a name in a list.
        let edit_only = caps.actions.contains(&ActionKind::Edit) && !caps.actions.contains(&ActionKind::Create);
        let has_create_twin = edit_only
            && self.workflows.iter().any(|o| {
                o.id != w.id
                    && o.source == WorkflowSource::Starter
                    && o.id.contains("-gguf-") == w.id.contains("-gguf-")
                    && {
                        let oc = self.capabilities(o);
                        oc.family == family && oc.actions.contains(&ActionKind::Create)
                    }
            });
        if has_create_twin {
            name.push_str(" edit");
        }
        name
    }

    /// The 2.1 model needs its own text encoder, conditioning and VAE. Switching
    /// just the UNet in an Anima graph fails inside the sampler.
    pub(crate) fn route_qwen_model(&mut self, file: &str) -> bool {
        let qwen = file.rsplit(['/', '\\']).next().is_some_and(|name| {
            name.eq_ignore_ascii_case("qwen_image_2.1_int8_convrot.safetensors")
        });
        let uses_qwen = self.active_workflow().is_some_and(|w| {
            w.prompt.values().any(|node| node.class_type == "TextEncodeQwenImage21")
        });
        if qwen == uses_qwen {
            return false;
        }
        let id = match (qwen, self.action) {
            (true, ActionKind::Create) => "starter-qwen21-create",
            (true, ActionKind::Edit) => "starter-qwen21-edit",
            _ => {
                self.push_toast(NoticeTone::Info, "Choose a matching workflow first.", None);
                return true;
            }
        };
        let Some(target) = self.workflows.iter().find(|w| w.id == id) else {
            return false;
        };
        if let Some(reason) = self.workflow_blocker(target) {
            self.push_toast(NoticeTone::Error, reason, None);
        } else {
            self.pick_workflow_inner(id, Some(true));
        }
        true
    }

    /// Picks a model file in the active workflow.
    /// A distilled file's recommended sampling is available separately through
    /// `model_sampling_recommendation` and applied only on request with
    /// `apply_sampling_recommendation`.
    pub fn choose_model(&mut self, node_id: &str, key: &str, name: &str) {
        self.update_control_value(node_id, key, serde_json::json!(name));
    }

    /// The recommended sampling steps, CFG, sampler and scheduler for a model
    /// file, when the file is a distilled one with a profile. Purely a
    /// recommendation: nothing changes until it is applied on purpose.
    pub fn model_sampling_recommendation(
        &self,
        name: &str,
    ) -> Option<comfy_core::sampling::SamplingProfile> {
        comfy_core::sampling::sampling_profile_for_model(name)
    }

    /// Apply a model file's recommended sampling to the sampler nodes fed by
    /// the loader at `node_id`, writing only the input keys each sampler
    /// already has. Explicit opt-in from the model picker; returns false when
    /// the file has no recommendation.
    pub fn apply_sampling_recommendation(&mut self, node_id: &str, name: &str) -> bool {
        use comfy_core::sampling::{apply_sampling_profile, sampling_profile_for_model};
        let Some(profile) = sampling_profile_for_model(name) else {
            return false;
        };
        let Some(prompt) = self.active_workflow().map(|w| w.prompt.clone()) else {
            return false;
        };
        let next = apply_sampling_profile(&prompt, node_id, profile);
        for (id, node) in &next {
            let Some(before) = prompt.get(id) else {
                continue;
            };
            for (key, value) in &node.inputs {
                if before.inputs.get(key) != Some(value) {
                    self.update_control_value(id, key, value.clone());
                }
            }
        }
        true
    }

    /// Whether the connected server reports a ComfyUI version below `min`. An unknown
    /// version counts as not older, so the missing node is named instead.
    pub fn server_older_than(&self, min: &str) -> bool {
        let parse = |v: &str| -> Option<Vec<u32>> {
            v.trim_start_matches('v')
                .split('.')
                .map(|p| p.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok())
                .collect()
        };
        let Some(have) = self.stats.as_ref().and_then(|s| parse(&s.system.comfyui_version)) else {
            return false;
        };
        parse(min).is_some_and(|min| have < min)
    }

    /// The graph that made `r`, turned into a variation of it, when it can be.
    pub fn variation_prompt(&self, r: &GenerationResult) -> Option<Prompt> {
        if r.prompt.is_empty() || r.server != self.project_server() {
            return None;
        }
        let caps = classify(&r.prompt);
        let p = if caps.actions.contains(&ActionKind::Vary) {
            r.prompt.clone()
        } else if caps.actions.contains(&ActionKind::Create) {
            comfy_core::workflows::variation_from(&r.prompt, 0.55)?
        } else {
            return None;
        };
        (missing_nodes(&p, &self.definitions).is_empty()
            && comfy_core::workflows::missing_models(&p, &self.definitions).is_empty())
        .then_some(p)
    }

    /// Adds (or refreshes) the variation workflow built from the take's own graph and
    /// makes it the one Vary uses, so a variation loads the same models that made it.
    fn adopt_variation_of(&mut self, id: &str) -> Option<String> {
        let r = self.take(id)?.clone();
        let prompt = self.variation_prompt(&r)?;
        // One workflow per set of models: the files the graph loads name it.
        let mut models: Vec<&str> = prompt
            .values()
            .flat_map(|n| n.inputs.iter())
            .filter(|(k, _)| k.ends_with("_name") && !k.starts_with("sampler"))
            .filter_map(|(_, v)| v.as_str())
            .collect();
        models.sort_unstable();
        let key = models.join("|");
        let hash = key
            .bytes()
            .fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
        let wid = format!("vary-from-{hash:016x}");
        let model = models
            .iter()
            .find(|m| !m.contains("vae") && !m.contains("clip") && !m.contains("t5"))
            .or(models.first())
            .map(|m| m.rsplit(['/', '\\']).next().unwrap_or(m))
            .map(|m| m.rsplit_once('.').map_or(m, |(stem, _)| stem).to_owned())
            .unwrap_or_else(|| "this picture".into());
        let pinned = prompt
            .iter()
            .filter(|(_, n)| n.inputs.contains_key("denoise"))
            .map(|(nid, _)| format!("{nid}:denoise"))
            .collect();
        if let Some(w) = self.workflows.iter_mut().find(|w| w.id == wid) {
            w.prompt = prompt;
            let refreshed = w.clone();
            self.capture_baseline(&refreshed);
        } else {
            let mut w = starter_workflow();
            w.id = wid.clone();
            w.name = format!("Vary with {model}");
            w.source = WorkflowSource::Result;
            w.prompt = prompt;
            w.pinned = pinned;
            w.opens_in_app_mode = true;
            self.capture_baseline(&w);
            self.workflows.push(w);
        }
        self.route_cache.get_mut().remove(&wid);
        self.graph_revision += 1;
        self.action_workflows.insert(ActionKind::Vary, wid.clone());
        Some(wid)
    }

    /// Points the built-in workflows at models this server has, when it has one of the
    /// same kind. Ones it can't fix stay as they are and show as unavailable.
    pub fn adopt_starter_models(&mut self) {
        if self.definitions.is_empty() {
            return;
        }
        let prefer: Vec<String> = self
            .workflows
            .iter()
            .filter(|w| w.source != WorkflowSource::Starter)
            .chain(self.active_workflow())
            .flat_map(|w| w.prompt.values())
            .flat_map(|n| n.inputs.iter())
            .filter(|(k, _)| k.ends_with("_name") && !k.starts_with("sampler"))
            .filter_map(|(_, v)| v.as_str().map(str::to_owned))
            .collect();
        // Adopting the server's model files is provisioning, not a draft edit,
        // for starters nobody has edited: their adopted graphs become the saved
        // copies they run from. An edited starter keeps its older saved copy.
        let pristine_ids: std::collections::HashSet<String> = self
            .workflows
            .iter()
            .filter(|w| w.source == WorkflowSource::Starter && self.draft_is_pristine_for(w))
            .map(|w| w.id.clone())
            .collect();
        let defs = std::mem::take(&mut self.definitions);
        for w in self
            .workflows
            .iter_mut()
            .filter(|w| w.source == WorkflowSource::Starter)
        {
            if matches!(w.id.as_str(), "starter-qwen21-create" | "starter-qwen21-edit")
                && pristine_ids.contains(&w.id)
            {
                comfy_core::workflows::configure_qwen21_speed(&mut w.prompt, &defs);
            }
            comfy_core::workflows::adopt_server_models(&mut w.prompt, &defs, &prefer);
        }
        self.definitions = defs;
        let starters: Vec<Workflow> = self
            .workflows
            .iter()
            .filter(|w| pristine_ids.contains(&w.id))
            .cloned()
            .collect();
        for wf in &starters {
            self.capture_baseline(wf);
        }
        self.route_cache.get_mut().clear();
        self.graph_revision += 1;
    }

    /// While the studio is on a built-in workflow, it moves to the first built-in one this
    /// server can run, so MiniMax H3 Image leads whenever its models are there. A Create
    /// workflow picked by hand stays first in the order, so it's kept.
    /// On connect, opens Create on the model the person last picked for it when it can
    /// run (Anima for anime, say), and otherwise on the first runnable built-in, which is
    /// MiniMax H3 Image when the server has it. Picking for them isn't recorded as their
    /// pick, so installing H3 later still makes it the default.
    pub fn prefer_runnable_create_starter(&mut self) {
        if self.source.is_some()
            || self
                .active_workflow()
                .is_some_and(|w| w.source != WorkflowSource::Starter)
        {
            return;
        }
        let picked = self.action_workflows.get(&ActionKind::Create).cloned();
        let choices = self.choices(ActionKind::Create, None);
        let best = choices
            .iter()
            .find(|w| picked.as_deref() == Some(w.id.as_str()))
            .or_else(|| choices.iter().find(|w| w.source == WorkflowSource::Starter))
            .map(|w| w.id.clone());
        let Some(id) = best else {
            return;
        };
        let dirty = self.preferences_dirty;
        self.switch_workflow_keeping_prompt(&id);
        match picked {
            Some(p) => self.action_workflows.insert(ActionKind::Create, p),
            None => self.action_workflows.remove(&ActionKind::Create),
        };
        self.preferences_dirty = dirty;
    }

    pub fn arm_action(&mut self, a: ActionKind, id: &str, allow_run: bool) {
        if a == ActionKind::Create {
            self.detach_source();
            return;
        }
        if a == ActionKind::Vary {
            self.adopt_variation_of(id);
        }
        let Some(w) = self.choices(a, Some(id)).first().map(|w| w.id.clone()) else {
            self.push_toast(
                NoticeTone::Info,
                format!(
                    "No workflow on this server can {}. Add one in Workflows.",
                    a.label().to_lowercase()
                ),
                Some((
                    "Workflows".into(),
                    crate::state::NoticeAction::OpenWorkflows,
                )),
            );
            return;
        };
        self.change_source_intent();
        let source = self.results.iter().find(|r| r.id == id).unwrap();
        let dimensions = source.dimensions;
        let source_prompt = prompt_text(&source.prompt);
        let source_prompt_graph = source.prompt.clone();
        self.drafts
            .insert(self.action, self.prompt_edit.text.clone());
        self.action = a;
        self.source = None;
        crate::compare::close(self);
        self.select_workflow(&w);
        self.source = Some(id.into());
        // The first choice was picked for them, so it isn't recorded as their pick:
        // a better route installed later, or a picture of another style, still leads.
        self.select_result(id);
        self.page = Page::Studio;
        self.workspace_mode = WorkspaceMode::App;
        self.tile_menu = None;
        // A workflow the person saved (server, preset or import) keeps its own
        // prompt, or the draft they typed into it: the source picture never
        // rewrites it. Built-in and take-made variations start from the
        // source's prompt.
        let keeps_own = self.active_workflow().is_some_and(|w| {
            matches!(
                w.source,
                WorkflowSource::Server | WorkflowSource::Preset | WorkflowSource::Imported
            )
        }) && !self.prompt_edit.text.trim().is_empty();
        let text = if a == ActionKind::Edit {
            self.drafts.get(&a).cloned().unwrap_or_default()
        } else if keeps_own {
            self.prompt_edit.text.clone()
        } else {
            source_prompt
        };
        // A variation that starts from the source's prompt takes both parts when
        // the source and this workflow each have the two-part pair. A workflow
        // that keeps its own prompt keeps its own Style too.
        if !keeps_own
            && a != ActionKind::Edit
            && self.active_split().is_some()
            && let Some(style) = comfy_core::workflows::split_prompt(&source_prompt_graph)
                .map(|s| s.style)
        {
            self.style_edit.replace_text(&style);
        }
        self.prompt_edit.replace_text(&text);
        self.prompt_edit.focus = text.len();
        self.prompt_edit.anchor = if a == ActionKind::Animate {
            0
        } else {
            text.len()
        };
        self.focus_composer = self
            .active_workflow()
            .is_some_and(|w| comfy_core::workflows::primary_prompt_target(&w.prompt).is_some());
        self.batch_runs = if a == ActionKind::Vary {
            self.vary_count.max(1)
        } else {
            1
        };
        if a == ActionKind::Animate
            && let Some(d) = dimensions
        {
            let (w, h) = fit_dims(d.width, d.height, 901120, 32);
            if let Some(n) = self.active_workflow_mut().and_then(|w| {
                w.prompt.values_mut().find(|n| {
                    n.inputs.get("width").is_some_and(|v| v.is_number())
                        && n.inputs.get("height").is_some_and(|v| v.is_number())
                })
            }) {
                n.inputs.insert("width".into(), w.into());
                n.inputs.insert("height".into(), h.into());
            }
        }
        self.prepare_source(
            allow_run
                && self.run_on_press
                && !self.alt_held
                && matches!(a, ActionKind::Vary | ActionKind::Upscale),
        );
        // The armed draft as it arrived, source prompt included, is the
        // baseline for the stash guard on the way out.
        self.snapshot_active_draft();
    }
    pub fn detach_source(&mut self) {
        self.change_source_intent();
        self.drafts
            .insert(self.action, self.prompt_edit.text.clone());
        self.source = None;
        self.action = ActionKind::Create;
        if let Some(id) = self
            .choices(self.action, None)
            .first()
            .map(|w| w.id.clone())
        {
            self.select_workflow(&id)
        }
        if let Some(text) = self.drafts.get(&self.action) {
            self.prompt_edit.replace_text(text)
        }
        self.batch_runs = 1;
        self.snapshot_active_draft();
    }
    pub fn run_disabled(&self) -> Option<&'static str> {
        if !self.demo_mode && self.connection != ConnectionState::Connected {
            return Some("The server is offline");
        }
        let Some(w) = self.active_workflow() else {
            return Some("No compatible workflow");
        };
        if !self.allowed_actions(w).contains(&self.action) {
            return Some("No compatible workflow");
        }
        if self.action.needs_source() {
            if let Some(status) = self.source_run_blocker() {
                return Some(status);
            }
            if self.source.is_none() {
                return Some("Select an image in the feed first");
            }
        }
        if self.action == ActionKind::Edit && self.prompt_edit.text.trim().is_empty() {
            return Some("Describe the change");
        }
        if !self.demo_mode && w.source == WorkflowSource::Starter {
            for n in w.prompt.values() {
                for k in ["ckpt_name", "unet_name", "model_name"] {
                    if let Some(v) = n.inputs.get(k)
                        && let Some(files) = self
                            .definitions
                            .get(&n.class_type)
                            .and_then(|d| d.input.required.get(k))
                            .and_then(|v| v.get(0))
                            .and_then(|v| v.as_array())
                        && !files.contains(v)
                    {
                        return Some("Pick a model");
                    }
                }
            }
        }
        None
    }
    pub fn open_result_in_graph(&mut self, id: &str) {
        let Some(r) = self
            .results
            .iter()
            .find(|r| r.id == id && !r.prompt.is_empty())
        else {
            return;
        };
        let key = format!("take-{}", r.prompt_id);
        if !self.workflows.iter().any(|w| w.id == key) {
            let take_wf = Workflow {
                id: key.clone(),
                source: WorkflowSource::Result,
                name: format!("{} (take)", r.workflow),
                prompt: r.prompt.clone(),
                pinned: vec![],
                ..starter_workflow()
            };
            self.capture_baseline(&take_wf);
            self.workflows.push(take_wf)
        }
        crate::compare::close(self);
        // Opening a take in the graph switches workflows, which replaces the
        // prompt fields. Sync the token-free draft into the workflow being
        // left first, so returning to it finds what was typed.
        self.sync_prompt_edits_to_workflow();
        self.select_workflow(&key);
        self.page = Page::Studio;
        self.workspace_mode = WorkspaceMode::Graph;
        self.tile_menu = None;
    }
    pub fn feed_results(&self) -> impl ExactSizeIterator<Item = &GenerationResult> {
        self.project_indices(&self.active_project, false)
            .iter()
            .map(|i| self.results[*i].as_ref())
    }
    pub fn job_in_project(&self, j: &crate::state::QueuedJob) -> bool {
        (if j.project.is_empty() {
            "default"
        } else {
            &j.project
        }) == self.active_project
    }
    pub fn project(&self) -> Option<&Project> {
        self.projects.iter().find(|p| p.id == self.active_project)
    }
    pub fn tray(&self) -> &[String] {
        self.project()
            .map(|p| p.compare.as_slice())
            .unwrap_or_default()
    }
    pub fn toggle_compare(&mut self, id: &str) {
        if let Some(p) = self
            .projects
            .iter_mut()
            .find(|p| p.id == self.active_project)
        {
            if p.compare.iter().any(|x| x == id) {
                p.compare.retain(|x| x != id)
            } else if p.compare.len() < 4 {
                p.compare.push(id.into())
            } else {
                self.push_toast(
                    NoticeTone::Info,
                    "Compare holds four takes. Remove one first.",
                    None,
                );
                return;
            }
            self.save_project_metadata();
        }
    }
    pub fn toggle_favorite(&mut self, id: &str) {
        self.invalidate_takes();
        self.preferences_dirty = true;
        if !self.favorites.remove(id) {
            self.favorites.insert(id.into());
        }
    }
}

/// The first ComfyUI release with MiniMax's nodes: H3-Image came in 0.45, H3 video in 0.30.
fn minimax_min_version(node: &str) -> Option<&'static str> {
    if node.starts_with("MiniMaxH3Image") {
        Some("0.45.0")
    } else if node.starts_with("MiniMaxH3") || node.starts_with("ModelSamplingMiniMax") {
        Some("0.30.0")
    } else {
        None
    }
}
