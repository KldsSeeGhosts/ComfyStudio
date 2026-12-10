use crate::state::{NoticeTone, Page, SamplerValueRestore, StudioApp, WorkspaceMode};
use comfy_core::{
    capabilities::*,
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
    pub fn pick_workflow(&mut self, id: &str) {
        // Brief 4.4: every Create switch keeps a non-empty draft prompt and Avoid. With
        // nothing typed, the target's own prompt as loaded comes in.
        let keep = !self.prompt_edit.text.trim().is_empty()
            || !self.negative_edit.text.trim().is_empty();
        self.pick_workflow_inner(id, keep);
    }

    pub(crate) fn pick_workflow_inner(&mut self, id: &str, keep: bool) {
        let Some(w) = self.workflows.iter().find(|w| w.id == id) else {
            return;
        };
        let actions = self.allowed_actions(w);
        self.preferences_dirty = true;
        // Caret and anchor before the switch resets them.
        let (caret_pos, caret_neg) = (
            (self.prompt_edit.focus, self.prompt_edit.anchor),
            (self.negative_edit.focus, self.negative_edit.anchor),
        );
        // Capture the draft before switching. The target's own texts come from its stored
        // template (as loaded), never from its draft, so a cleared or replaced prompt on
        // one visit never costs the workflow its head.
        self.sync_prompt_edits_to_workflow();
        let (pos, neg) = (self.prompt_edit.text.clone(), self.negative_edit.text.clone());
        let known = self.known_heads();
        let own = self.prompt_template(id).map(|mut t| {
            t.head = self.effective_head(id);
            t
        });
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
        // Restore the kept draft (never over an armed action's own draft handling). The
        // subject carries over; the head (trigger and quality tags) is the target
        // workflow's own, so each model keeps the tags it was set up with. A cleared
        // prompt gets the head alone; with nothing typed at all (no prompt, no Avoid) the
        // workflow's own prompt as loaded comes in. Caret and anchor survive the replace.
        if self.active_workflow_id == id {
            self.note_quick_use(id);
        }
        if !armed && self.active_workflow_id == id {
            let Some(own) = own else { return };
            use comfy_core::prompt_head::{carry_caret, carry_prompt, split_head_known};
            let (pf, pa) = caret_pos;
            let (nf, na) = caret_neg;
            let carried = if keep { carry_prompt(&pos, &own.head, &known) } else { own.positive.clone() };
            self.prompt_edit.replace_text(&carried);
            self.prompt_edit.focus = carry_caret(&pos, &carried, pf, &known);
            self.prompt_edit.anchor = carry_caret(&pos, &carried, pa, &known);
            if !keep {
                // Nothing typed: the workflow's own Avoid.
                if own.has_negative {
                    self.negative_edit.replace_text(&own.negative);
                }
            } else if own.has_negative {
                // An intentionally empty Avoid stays empty.
                if !neg.trim().is_empty() {
                    self.negative_edit.replace_text(&neg);
                } else if let Some(aside) = self.aside_negative.take()
                    && !aside.trim().is_empty()
                {
                    self.negative_edit.replace_text(&aside);
                } else {
                    self.negative_edit.replace_text(&neg);
                }
                if self.negative_edit.text == neg {
                    self.negative_edit.focus = nf.min(self.negative_edit.text.len());
                    self.negative_edit.anchor = na.min(self.negative_edit.text.len());
                }
            } else if !neg.trim().is_empty() {
                self.aside_negative = Some(neg.clone());
            }
            // Only a different subject is worth a word: flipping back and forth between
            // workflows that already hold this subject stays quiet.
            let subject = |p: &str| split_head_known(p, &known).1.to_string();
            if keep && subject(&own.positive) != subject(&carried) {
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
        }
    }
    fn ensure_route(&self, w: &Workflow) {
        let mut cache = self.route_cache.borrow_mut();
        if cache.contains_key(&w.id) {
            return;
        }
        let resolved;
        let prompt = if w.bypassed.is_empty() {
            &w.prompt
        } else {
            resolved = bypass_nodes(&w.prompt, &w.bypassed, &self.definitions).unwrap_or_default();
            &resolved
        };
        cache.insert(
            w.id.clone(),
            CachedRoute {
                capabilities: classify(prompt),
                missing: missing_nodes(prompt, &self.definitions),
                missing_models: comfy_core::workflows::missing_models(prompt, &self.definitions),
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

    /// Picks a model file in the active workflow. When the new model was trained at a
    /// different size than the old one (Anima or SDXL at about 1 MP, H3 Image at 4 MP),
    /// the picture size moves to the new model's, keeping its shape.
    pub fn choose_model(&mut self, node_id: &str, key: &str, name: &str) {
        use comfy_core::{capabilities::model_family, models::native_area};
        let before = self
            .active_workflow()
            .and_then(|w| w.prompt.get(node_id))
            .and_then(|n| n.inputs.get(key))
            .and_then(serde_json::Value::as_str)
            .map(model_family);
        let workflow_id = self
            .active_workflow()
            .map(|w| w.id.clone())
            .unwrap_or_default();
        self.update_control_value(node_id, key, serde_json::json!(name));
        self.apply_model_sampling(&workflow_id, node_id, key, name);
        let after = native_area(model_family(name));
        let Some((area, multiple)) = after else {
            return;
        };
        if before.map(native_area) == Some(after) {
            return;
        }
        let size = self.active_workflow().and_then(|w| {
            w.prompt.iter().find_map(|(id, n)| {
                let w = n.inputs.get("width")?.as_u64()?;
                let h = n.inputs.get("height")?.as_u64()?;
                Some((id.clone(), w as u32, h as u32))
            })
        });
        if let Some((id, w, h)) = size {
            let (nw, nh) = comfy_core::capabilities::fit_dims(w, h, area, multiple);
            if (nw, nh) != (w, h) {
                self.undo_size = Some((id.clone(), u64::from(w), u64::from(h)));
                self.update_control_value(&id, "width", serde_json::json!(nw));
                self.update_control_value(&id, "height", serde_json::json!(nh));
                let family_name =
                    comfy_core::models::profile(model_family(name)).name;
                self.push_toast(
                    crate::state::NoticeTone::Info,
                    format!("Size changed to {nw} × {nh} for {family_name}"),
                    Some(("Undo".into(), crate::state::NoticeAction::UndoSize)),
                );
            }
        }
    }

    /// Follows a model switch at the sampler nodes fed by the loader. A
    /// distilled file (see `comfy_core::sampling`) gets its recommended
    /// steps, CFG, sampler and scheduler, and the values it replaced are
    /// remembered for this workflow and loader. Switching back to a full
    /// model restores each remembered value that still holds the profile
    /// value. A value edited by hand in between no longer matches, so the
    /// hand edit wins and nothing restores over it.
    fn apply_model_sampling(
        &mut self,
        workflow_id: &str,
        node_id: &str,
        key: &str,
        name: &str,
    ) {
        use comfy_core::sampling::{sampling_profile_for_model, sampler_nodes_for_model};
        let restore_key = format!("{workflow_id}|{node_id}|{key}");
        if let Some(profile) = sampling_profile_for_model(name) {
            let Some(prompt) = self.active_workflow().map(|w| w.prompt.clone()) else {
                return;
            };
            let targets = sampler_nodes_for_model(&prompt, node_id);
            let mut writes: Vec<(String, String, serde_json::Value)> = Vec::new();
            {
                let stored = self.sampler_restores.entry(restore_key).or_default();
                for node in &targets {
                    let Some(inputs) = prompt.get(node).map(|n| &n.inputs) else {
                        continue;
                    };
                    for (input_key, value) in profile.values() {
                        let Some(current) = inputs.get(input_key) else {
                            continue;
                        };
                        if let Some(entry) = stored
                            .iter_mut()
                            .find(|e| e.node_id == *node && e.key == input_key)
                        {
                            if current == &entry.applied {
                                entry.applied = value.clone();
                                writes.push((node.clone(), input_key.to_string(), value));
                            }
                        } else {
                            stored.push(SamplerValueRestore {
                                node_id: node.clone(),
                                key: input_key.to_string(),
                                original: current.clone(),
                                applied: value.clone(),
                            });
                            writes.push((node.clone(), input_key.to_string(), value));
                        }
                    }
                }
            }
            for (node, input_key, value) in writes {
                self.update_control_value(&node, &input_key, value);
            }
        } else if let Some(entries) = self.sampler_restores.remove(&restore_key) {
            for entry in entries {
                let current = self
                    .active_workflow()
                    .and_then(|w| w.prompt.get(&entry.node_id))
                    .and_then(|n| n.inputs.get(&entry.key))
                    .cloned();
                if current.as_ref() == Some(&entry.applied) {
                    self.update_control_value(&entry.node_id, &entry.key, entry.original);
                }
            }
        }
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
        } else {
            let mut w = starter_workflow();
            w.id = wid.clone();
            w.name = format!("Vary with {model}");
            w.source = WorkflowSource::Result;
            w.prompt = prompt;
            w.pinned = pinned;
            w.opens_in_app_mode = true;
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
        let defs = std::mem::take(&mut self.definitions);
        for w in self
            .workflows
            .iter_mut()
            .filter(|w| w.source == WorkflowSource::Starter)
        {
            comfy_core::workflows::adopt_server_models(&mut w.prompt, &defs, &prefer);
        }
        self.definitions = defs;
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
        let text = if a == ActionKind::Edit {
            self.drafts.get(&a).cloned().unwrap_or_default()
        } else {
            source_prompt
        };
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
            self.workflows.push(Workflow {
                id: key.clone(),
                source: WorkflowSource::Result,
                name: format!("{} (take)", r.workflow),
                prompt: r.prompt.clone(),
                pinned: vec![],
                ..starter_workflow()
            })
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
