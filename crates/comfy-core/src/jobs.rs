//! The run loop, as plain data.
//!
//! Every prompt this app submits is a [`Job`] with its own [`JobState`]. Socket
//! events are routed to a job by prompt id, so another client's prompts on the same
//! server never touch ours, and the trailing `executing` message with no node that
//! ComfyUI sends after every prompt can never start a phantom run.
//!
//! Nothing here does I/O, so the whole state machine is unit tested.

use serde_json::Value;

use crate::types::SocketEvent;

/// What one submitted prompt is doing right now.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum JobState {
    /// Accepted by us, waiting on the server.
    #[default]
    Queued,
    /// The server started it. `max == 0` means no progress event yet, which is
    /// almost always a model loading, so the UI says so instead of "0 / 1".
    Running {
        step: u32,
        max: u32,
        node: Option<String>,
    },
    /// The server finished it; results come from `/history`.
    Done,
    /// It failed, with a message a person can read.
    Failed(JobFailure),
    /// Someone stopped it, from this app or another.
    Cancelled,
}

impl JobState {
    pub fn is_active(&self) -> bool {
        matches!(self, Self::Queued | Self::Running { .. })
    }
    pub fn is_running(&self) -> bool {
        matches!(self, Self::Running { .. })
    }
    /// 0..=1 sampler progress, or `None` while a model loads or the job waits.
    pub fn progress(&self) -> Option<f32> {
        match self {
            Self::Running { step, max, .. } if *max > 0 => {
                Some((*step as f32 / *max as f32).clamp(0.0, 1.0))
            }
            _ => None,
        }
    }
    /// The one short label a tile shows for this state.
    pub fn label(&self, queue_position: Option<usize>) -> String {
        match self {
            Self::Queued => match queue_position {
                Some(0) | None => "Waiting for the server".into(),
                Some(1) => "Up next".into(),
                Some(n) => format!("Queued, {} ahead", n - 1),
            },
            Self::Running { max: 0, .. } => "Loading model".into(),
            Self::Running { step, max, .. } => format!("Step {step} of {max}"),
            Self::Done => "Finishing".into(),
            Self::Failed(f) => f.title.clone(),
            Self::Cancelled => "Stopped".into(),
        }
    }
}

/// A failure in plain words, with the original text kept for "Details".
#[derive(Clone, Debug, PartialEq, Default)]
pub struct JobFailure {
    /// One short sentence, for example "Ran out of GPU memory".
    pub title: String,
    /// What to try, or where it happened, in one sentence.
    pub hint: String,
    /// The node that failed, by its title or class, when known.
    pub node: Option<String>,
    /// The server's own text, untouched, for a Details view and bug reports.
    pub raw: String,
}

/// What a socket event means for our jobs.
#[derive(Clone, Debug, PartialEq)]
pub enum Routed {
    /// Not about any job of ours, or no change.
    Ignore,
    /// One of our jobs changed state.
    Changed { prompt_id: String },
    /// One of our jobs finished: fetch its history.
    Finished { prompt_id: String },
    /// One of our jobs failed.
    Failed { prompt_id: String },
    /// One of our jobs was stopped.
    Cancelled { prompt_id: String },
}

/// One submitted prompt.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub prompt_id: String,
    pub state: JobState,
}

/// Our jobs, oldest first. Order is submission order, which is also the order the
/// server runs them in when they come from one client.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JobBook {
    pub jobs: Vec<Job>,
}

impl JobBook {
    pub fn get(&self, prompt_id: &str) -> Option<&Job> {
        self.jobs.iter().find(|j| j.prompt_id == prompt_id)
    }
    fn get_mut(&mut self, prompt_id: &str) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|j| j.prompt_id == prompt_id)
    }
    pub fn submit(&mut self, prompt_id: impl Into<String>) {
        let prompt_id = prompt_id.into();
        if self.get(&prompt_id).is_none() {
            self.jobs.push(Job {
                prompt_id,
                state: JobState::Queued,
            });
        }
    }
    pub fn running(&self) -> Option<&Job> {
        self.jobs.iter().find(|j| j.state.is_running())
    }
    pub fn active(&self) -> impl Iterator<Item = &Job> {
        self.jobs.iter().filter(|j| j.state.is_active())
    }
    /// 1-based position among jobs still waiting, counting the running one as 0.
    pub fn queue_position(&self, prompt_id: &str) -> Option<usize> {
        let running = usize::from(self.running().is_some());
        self.jobs
            .iter()
            .filter(|j| j.state == JobState::Queued)
            .position(|j| j.prompt_id == prompt_id)
            .map(|p| p + running)
    }
    pub fn set(&mut self, prompt_id: &str, state: JobState) -> bool {
        match self.get_mut(prompt_id) {
            Some(job) if job.state != state => {
                job.state = state;
                true
            }
            _ => false,
        }
    }
    pub fn remove(&mut self, prompt_id: &str) -> Option<Job> {
        let pos = self.jobs.iter().position(|j| j.prompt_id == prompt_id)?;
        Some(self.jobs.remove(pos))
    }

    /// Apply one socket event. `node_title` names a node id for error messages.
    pub fn apply(&mut self, ev: &SocketEvent, node_title: impl Fn(&str) -> Option<String>) -> Routed {
        match ev {
            SocketEvent::ExecutionStart { prompt_id } => self.start(prompt_id),
            SocketEvent::Executing {
                prompt_id: Some(pid),
                node_id: Some(node),
            } => {
                let changed = self.start(pid);
                if let Some(Job {
                    state: JobState::Running { node: cur, .. },
                    ..
                }) = self.get_mut(pid)
                {
                    *cur = Some(node.clone());
                }
                changed
            }
            // ComfyUI sends `executing` with no node after every prompt, after
            // `execution_success` or `execution_error`. It ends a run that somehow
            // missed both; it never starts one.
            SocketEvent::Executing {
                prompt_id: Some(pid),
                node_id: None,
            } => match self.get(pid).map(|j| &j.state) {
                Some(JobState::Running { .. } | JobState::Queued) => {
                    self.set(pid, JobState::Done);
                    Routed::Finished {
                        prompt_id: pid.clone(),
                    }
                }
                _ => Routed::Ignore,
            },
            SocketEvent::Executing { prompt_id: None, .. } => Routed::Ignore,
            SocketEvent::Progress {
                value,
                max,
                node_id,
                prompt_id,
            } => {
                // Older servers leave prompt_id out of progress; fall back to the
                // job of ours that is running, and to nothing if none is.
                let pid = match prompt_id {
                    Some(pid) if self.get(pid).is_some() => pid.clone(),
                    Some(_) => return Routed::Ignore,
                    None => match self.running() {
                        Some(j) => j.prompt_id.clone(),
                        None => return Routed::Ignore,
                    },
                };
                let state = JobState::Running {
                    step: *value,
                    max: (*max).max(1),
                    node: node_id.clone(),
                };
                if self
                    .get(&pid)
                    .is_some_and(|j| matches!(j.state, JobState::Queued | JobState::Running { .. }))
                    && self.set(&pid, state)
                {
                    Routed::Changed { prompt_id: pid }
                } else {
                    Routed::Ignore
                }
            }
            SocketEvent::ExecutionSuccess {
                prompt_id: Some(pid),
            } => match self.get(pid).map(|j| &j.state) {
                // A stopped job that finished anyway still has images worth keeping.
                Some(JobState::Queued | JobState::Running { .. } | JobState::Cancelled) => {
                    self.set(pid, JobState::Done);
                    Routed::Finished {
                        prompt_id: pid.clone(),
                    }
                }
                _ => Routed::Ignore,
            },
            SocketEvent::ExecutionError {
                prompt_id: Some(pid),
                node_id,
                node_type,
                exception_type,
                message,
            } => {
                if !self.get(pid).is_some_and(|j| j.state.is_active()) {
                    return Routed::Ignore;
                }
                let title = node_id.as_deref().and_then(&node_title);
                let failure = friendly_execution_error(
                    title.as_deref().or(node_type.as_deref()),
                    exception_type.as_deref(),
                    message,
                );
                self.set(pid, JobState::Failed(failure));
                Routed::Failed {
                    prompt_id: pid.clone(),
                }
            }
            SocketEvent::ExecutionInterrupted {
                prompt_id: Some(pid),
            } => {
                if !self.get(pid).is_some_and(|j| j.state.is_active()) {
                    return Routed::Ignore;
                }
                self.set(pid, JobState::Cancelled);
                Routed::Cancelled {
                    prompt_id: pid.clone(),
                }
            }
            _ => Routed::Ignore,
        }
    }

    fn start(&mut self, pid: &str) -> Routed {
        match self.get(pid).map(|j| &j.state) {
            Some(JobState::Queued) => {
                // One prompt runs at a time; anything we still thought was running
                // finished without us hearing about it.
                self.set(
                    pid,
                    JobState::Running {
                        step: 0,
                        max: 0,
                        node: None,
                    },
                );
                Routed::Changed {
                    prompt_id: pid.to_string(),
                }
            }
            _ => Routed::Ignore,
        }
    }

    /// After a reconnect: which of our active jobs the server no longer knows.
    /// Their history decides whether they finished or were lost.
    pub fn reconcile(&mut self, server: &ServerQueue) -> Vec<String> {
        let mut gone = Vec::new();
        for job in &mut self.jobs {
            if !job.state.is_active() {
                continue;
            }
            if server.running.iter().any(|p| p == &job.prompt_id) {
                if job.state == JobState::Queued {
                    job.state = JobState::Running {
                        step: 0,
                        max: 0,
                        node: None,
                    };
                }
            } else if server.pending.iter().any(|p| p == &job.prompt_id) {
                job.state = JobState::Queued;
            } else {
                gone.push(job.prompt_id.clone());
            }
        }
        gone
    }
}

/// The prompt ids in `GET /queue`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerQueue {
    pub running: Vec<String>,
    pub pending: Vec<String>,
}

impl ServerQueue {
    /// Each queue entry is `[number, prompt_id, prompt, extra_data, outputs]`.
    pub fn parse(value: &Value) -> Self {
        let ids = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.get(1).and_then(Value::as_str))
                        .map(ToOwned::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        };
        Self {
            running: ids("queue_running"),
            pending: ids("queue_pending"),
        }
    }
}

/// A failure while running, from `execution_error`.
pub fn friendly_execution_error(
    node: Option<&str>,
    exception_type: Option<&str>,
    message: &str,
) -> JobFailure {
    let lower = message.to_ascii_lowercase();
    let exc = exception_type.unwrap_or_default().to_ascii_lowercase();
    let at = node.map(|n| format!(" It failed at {n}.")).unwrap_or_default();
    let (title, hint) = if exc.contains("outofmemory")
        || lower.contains("out of memory")
        || lower.contains("allocation on device")
    {
        (
            "Ran out of GPU memory".to_string(),
            format!("Try Draft quality, a smaller size or fewer images at once.{at}"),
        )
    } else if lower.contains("no such file")
        || lower.contains("not found")
        || lower.contains("does not exist")
        || exc.contains("filenotfound")
    {
        (
            "A file it needs is missing".to_string(),
            format!("Check the model or image named by the workflow is on the server.{at}"),
        )
    } else if lower.contains("expected") && lower.contains("shape")
        || lower.contains("size mismatch")
        || lower.contains("mat1 and mat2")
    {
        (
            "The model and workflow don't fit together".to_string(),
            format!("A model, LoRA or VAE is probably the wrong family for this workflow.{at}"),
        )
    } else {
        let first = first_sentence(message);
        (
            match node {
                Some(n) => format!("{n} failed"),
                None => "The run failed".to_string(),
            },
            if first.is_empty() {
                "ComfyUI gave no reason.".to_string()
            } else {
                first
            },
        )
    };
    JobFailure {
        title,
        hint,
        node: node.map(ToOwned::to_owned),
        raw: message.to_string(),
    }
}

/// The ComfyUI models folder an input like `ckpt_name` reads from. The loader's class
/// settles inputs that share a name: a CLIP vision loader's `clip_name` is an image
/// encoder in `clip_vision`, not a text encoder.
pub fn model_folder(class_type: &str, key: &str) -> &'static str {
    match key {
        "clip_name" if class_type.starts_with("CLIPVision") => "clip_vision",
        "ckpt_name" => "checkpoints",
        "unet_name" if class_type == "UnetLoaderGGUF" => "unet",
        "unet_name" => "diffusion_models",
        "model_name" if class_type == "LatentUpscaleModelLoader" => "latent_upscale_models",
        "vae_name" => "vae",
        "lora_name" => "loras",
        "control_net_name" => "controlnet",
        "model_name" => "upscale_models",
        k if k.starts_with("clip_name") => "text_encoders",
        _ => "models",
    }
}

/// "ckpt_name: 'x.safetensors' not in [...]" as a plain title and what to do.
fn missing_file_failure(
    details: &str,
    class_type: &str,
    node: Option<String>,
    raw: &str,
) -> Option<JobFailure> {
    let (key, rest) = details.split_once(':')?;
    let key = key.trim();
    let rest = rest.trim();
    let file = rest.strip_prefix('\'')?.split('\'').next()?;
    let empty = rest.trim_end().ends_with("[]");
    let folder = model_folder(class_type, key);
    let short = file.rsplit(['/', '\\']).next().unwrap_or(file);
    let (title, hint) = if empty {
        (
            format!("No models in {folder} on the server"),
            format!("This workflow loads {short} from {folder}, which is empty. Pick a model you have, or use a workflow built on it."),
        )
    } else {
        (
            format!("{short} isn't on the server"),
            format!("Pick a model that is in {folder}, or add this one there."),
        )
    };
    Some(JobFailure {
        title,
        hint,
        node,
        raw: raw.to_string(),
    })
}

/// A failure when ComfyUI refuses the prompt (`POST /prompt` with a 400), or the
/// request never reaches it. `raw` is the body text the client returns.
pub fn friendly_submit_error(raw: &str, node_title: impl Fn(&str) -> Option<String>) -> JobFailure {
    let parsed: Option<Value> = serde_json::from_str(raw).ok();
    let Some(body) = parsed else {
        let lower = raw.to_ascii_lowercase();
        let (title, hint) = if lower.contains("timed out") || lower.contains("timeout") {
            ("The server didn't answer in time", "Check ComfyUI is running, then retry.")
        } else if lower.contains("connect") || lower.contains("connection") {
            ("Couldn't reach the server", "Check ComfyUI is running and reachable, then retry.")
        } else {
            ("The server refused the run", "")
        };
        return JobFailure {
            title: title.into(),
            hint: if hint.is_empty() {
                first_sentence(raw)
            } else {
                hint.into()
            },
            node: None,
            raw: raw.to_string(),
        };
    };
    // node_errors: { "<id>": { "errors": [{ "message", "details" }], "class_type" } }
    if let Some((id, entry)) = body
        .get("node_errors")
        .and_then(Value::as_object)
        .and_then(|m| m.iter().next())
    {
        let node = node_title(id).or_else(|| {
            entry
                .get("class_type")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
        });
        let err = entry
            .get("errors")
            .and_then(Value::as_array)
            .and_then(|a| a.first());
        let message = err
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let details = err
            .and_then(|e| e.get("details"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let lower = message.to_ascii_lowercase();
        if lower.contains("value not in list")
            && let Some(f) = missing_file_failure(
                details,
                entry.get("class_type").and_then(Value::as_str).unwrap_or(""),
                node.clone(),
                raw,
            )
        {
            return f;
        }
        let title = if lower.contains("value not in list") {
            match &node {
                Some(n) => format!("{n} names a file the server doesn't have"),
                None => "A file the workflow names isn't on the server".into(),
            }
        } else if lower.contains("required input is missing") {
            match &node {
                Some(n) => format!("{n} is missing an input"),
                None => "A node is missing an input".into(),
            }
        } else {
            match &node {
                Some(n) => format!("{n} rejected the run"),
                None => "The server refused the run".into(),
            }
        };
        let hint = if details.is_empty() {
            first_sentence(message)
        } else {
            first_sentence(details)
        };
        return JobFailure {
            title,
            hint,
            node,
            raw: raw.to_string(),
        };
    }
    let message = body
        .pointer("/error/message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("");
    JobFailure {
        title: "The server refused the run".into(),
        hint: first_sentence(message),
        node: None,
        raw: raw.to_string(),
    }
}

fn first_sentence(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let cut = line
        .char_indices()
        .find(|(i, c)| *c == '.' && line[i + 1..].starts_with(' '))
        .map(|(i, _)| i + 1)
        .unwrap_or(line.len());
    let mut s: String = line[..cut].chars().take(160).collect();
    if s.chars().count() == 160 {
        s.push('…');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn none(_: &str) -> Option<String> {
        None
    }
    fn started(book: &mut JobBook, pid: &str) {
        book.apply(
            &SocketEvent::ExecutionStart {
                prompt_id: pid.into(),
            },
            none,
        );
    }

    #[test]
    fn trailing_executing_with_no_node_never_starts_a_run() {
        let mut book = JobBook::default();
        book.submit("a");
        started(&mut book, "a");
        book.apply(
            &SocketEvent::ExecutionSuccess {
                prompt_id: Some("a".into()),
            },
            none,
        );
        let r = book.apply(
            &SocketEvent::Executing {
                prompt_id: Some("a".into()),
                node_id: None,
            },
            none,
        );
        assert_eq!(r, Routed::Ignore);
        assert_eq!(book.get("a").unwrap().state, JobState::Done);
        assert!(book.running().is_none());
    }

    #[test]
    fn other_clients_prompts_are_ignored() {
        let mut book = JobBook::default();
        book.submit("ours");
        for ev in [
            SocketEvent::ExecutionStart {
                prompt_id: "theirs".into(),
            },
            SocketEvent::Progress {
                value: 3,
                max: 20,
                node_id: None,
                prompt_id: Some("theirs".into()),
            },
            SocketEvent::ExecutionError {
                prompt_id: Some("theirs".into()),
                node_id: None,
                node_type: None,
                exception_type: None,
                message: "boom".into(),
            },
        ] {
            assert_eq!(book.apply(&ev, none), Routed::Ignore);
        }
        assert_eq!(book.get("ours").unwrap().state, JobState::Queued);
    }

    #[test]
    fn progress_without_prompt_id_only_moves_our_running_job() {
        let mut book = JobBook::default();
        book.submit("a");
        let ev = SocketEvent::Progress {
            value: 2,
            max: 8,
            node_id: Some("3".into()),
            prompt_id: None,
        };
        assert_eq!(book.apply(&ev, none), Routed::Ignore, "nothing of ours runs");
        started(&mut book, "a");
        assert_eq!(book.get("a").unwrap().state.label(None), "Loading model");
        assert!(matches!(book.apply(&ev, none), Routed::Changed { .. }));
        assert_eq!(book.get("a").unwrap().state.label(None), "Step 2 of 8");
        assert_eq!(book.get("a").unwrap().state.progress(), Some(0.25));
    }

    #[test]
    fn failure_keeps_the_job_with_a_readable_message() {
        let mut book = JobBook::default();
        book.submit("a");
        started(&mut book, "a");
        let r = book.apply(
            &SocketEvent::ExecutionError {
                prompt_id: Some("a".into()),
                node_id: Some("8".into()),
                node_type: Some("VAEDecode".into()),
                exception_type: Some("torch.OutOfMemoryError".into()),
                message: "CUDA out of memory. Tried to allocate 2.00 GiB".into(),
            },
            |id| (id == "8").then(|| "VAE Decode".to_string()),
        );
        assert_eq!(r, Routed::Failed { prompt_id: "a".into() });
        let JobState::Failed(f) = &book.get("a").unwrap().state else {
            panic!()
        };
        assert_eq!(f.title, "Ran out of GPU memory");
        assert!(f.hint.contains("VAE Decode"), "{}", f.hint);
        assert!(f.raw.contains("2.00 GiB"));
    }

    #[test]
    fn interrupted_is_cancelled_and_a_late_success_still_counts() {
        let mut book = JobBook::default();
        book.submit("a");
        started(&mut book, "a");
        book.set("a", JobState::Cancelled);
        let r = book.apply(
            &SocketEvent::ExecutionSuccess {
                prompt_id: Some("a".into()),
            },
            none,
        );
        assert_eq!(r, Routed::Finished { prompt_id: "a".into() });
    }

    #[test]
    fn queue_positions_count_the_running_job() {
        let mut book = JobBook::default();
        for p in ["a", "b", "c"] {
            book.submit(p);
        }
        started(&mut book, "a");
        assert_eq!(book.queue_position("b"), Some(1));
        assert_eq!(book.queue_position("c"), Some(2));
        assert_eq!(book.get("b").unwrap().state.label(Some(1)), "Up next");
        assert_eq!(book.get("c").unwrap().state.label(Some(2)), "Queued, 1 ahead");
    }

    #[test]
    fn reconcile_finds_jobs_the_server_lost() {
        let mut book = JobBook::default();
        for p in ["a", "b", "c", "d"] {
            book.submit(p);
        }
        book.set("d", JobState::Done);
        let q = ServerQueue::parse(&json!({
            "queue_running": [[1, "b", {}, {}, []]],
            "queue_pending": [[2, "c", {}, {}, []]],
        }));
        assert_eq!(book.reconcile(&q), vec!["a".to_string()]);
        assert!(book.get("b").unwrap().state.is_running());
        assert_eq!(book.get("c").unwrap().state, JobState::Queued);
        assert_eq!(book.get("d").unwrap().state, JobState::Done);
    }

    #[test]
    fn model_folders_follow_the_loader() {
        assert_eq!(model_folder("CLIPVisionLoader", "clip_name"), "clip_vision");
        assert_eq!(model_folder("CLIPLoader", "clip_name"), "text_encoders");
        assert_eq!(model_folder("DualCLIPLoader", "clip_name2"), "text_encoders");
        assert_eq!(model_folder("UNETLoader", "unet_name"), "diffusion_models");
    }

    #[test]
    fn submit_errors_name_the_node_in_plain_words() {
        let raw = json!({
            "error": {"type": "prompt_outputs_failed_validation", "message": "Prompt outputs failed validation"},
            "node_errors": {"4": {"errors": [{
                "type": "value_not_in_list",
                "message": "Value not in list",
                "details": "ckpt_name: 'flux1-dev.safetensors' not in ['sdxl.safetensors']"
            }], "class_type": "CheckpointLoaderSimple"}}
        })
        .to_string();
        let f = friendly_submit_error(&raw, |id| (id == "4").then(|| "Load Checkpoint".into()));
        assert_eq!(f.title, "flux1-dev.safetensors isn't on the server");
        assert!(f.hint.contains("checkpoints"));
        assert_eq!(f.node.as_deref(), Some("Load Checkpoint"));
        let f = friendly_submit_error("error sending request: connection refused", none);
        assert_eq!(f.title, "Couldn't reach the server");
        let f = friendly_submit_error(
            &json!({"error": {"message": "Prompt has no outputs."}}).to_string(),
            none,
        );
        assert_eq!(f.hint, "Prompt has no outputs.");
    }
}
