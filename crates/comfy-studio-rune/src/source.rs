use crate::state::{NoticeTone, StudioApp, WorkerMessage};
use comfy_core::{
    capabilities::{SourceBinding, source_value},
    client::{ComfyClient, INPUT_SUBFOLDER},
    types::Asset,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use uuid::Uuid;

const MISSING: &str = "The source image is no longer on the server.";

#[derive(Default)]
pub struct Sources {
    requires_upload: bool,
    revision: u64,
    loading: HashMap<String, tokio::task::JoinHandle<()>>,
    error: Option<String>,
    run_after: bool,
    retries: HashMap<String, Vec<Retry>>,
}
impl Drop for Sources {
    fn drop(&mut self) {
        for (_, task) in self.loading.drain() {
            task.abort();
        }
    }
}

pub struct Retry {
    revision: u64,
    source: String,
    slot: SourceBinding,
    payload: Value,
}

fn filename(id: &str, asset: &Asset) -> Result<(String, &'static str), String> {
    let ext = asset
        .filename
        .rsplit_once('.')
        .map(|(_, s)| s.to_ascii_lowercase())
        .unwrap_or_default();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "avif" => "image/avif",
        _ => return Err("Unsupported source image format.".into()),
    };
    let digest = format!("{:x}", Sha256::digest(id.as_bytes()));
    Ok((format!("cs-{}.{}", &digest[..12], ext), mime))
}

async fn upload(
    client: &ComfyClient,
    server: &str,
    id: &str,
    asset: Asset,
) -> Result<String, String> {
    if asset.kind == "temp" {
        return Err("Temporary images cannot be copied to server inputs. Use a standard LoadImage node.".into());
    }
    source_value(&asset).ok_or("Invalid source filename.")?;
    let (name, mime) = filename(id, &asset)?;
    let bytes = client
        .fetch_asset(server, &asset, &Uuid::new_v4().to_string())
        .await
        .map_err(|e| {
            if e == "Asset not found (404)." {
                MISSING.into()
            } else {
                e
            }
        })?;
    let response = client
        .upload_image(server, name, mime, bytes, Some(INPUT_SUBFOLDER))
        .await?;
    let name = response["name"].as_str().filter(|s| {
        !s.is_empty() && !s.contains(['/', '\\', ':', '\0']) && !matches!(*s, "." | "..")
    });
    match (response["subfolder"].as_str(), name) {
        (Some(INPUT_SUBFOLDER), Some(name)) => Ok(format!("{INPUT_SUBFOLDER}/{name}")),
        _ => Err("Unexpected upload path returned by the server.".into()),
    }
}

type Attempt = (u64, String, SourceBinding);
pub fn submission_failure(
    message: String,
    prompt_id: String,
    attempt: Option<Attempt>,
    payload: Value,
) -> WorkerMessage {
    if let Some((revision, source, slot)) = attempt
        && serde_json::from_str::<Value>(&message)
            .ok()
            .is_some_and(|v| {
                v["status"]
                    .as_u64()
                    .is_some_and(|code| (400..500).contains(&code) && !matches!(code, 401 | 403))
                    && v["node_errors"]
                        .get(&slot.node_id)
                        .is_some_and(Value::is_object)
            })
    {
        return WorkerMessage::SourceRejected(Retry {
            revision,
            source,
            slot,
            payload,
        });
    }
    WorkerMessage::PromptSubmitFailed { prompt_id, message }
}

impl StudioApp {
    pub fn change_source_intent(&mut self) {
        self.sources.revision = self.sources.revision.wrapping_add(1);
        self.sources.error = None;
        self.sources.run_after = false;
        for retry in self.sources.retries.drain().flat_map(|(_, v)| v) {
            self.queue
                .retain(|j| retry.payload["prompt_id"] != j.prompt_id);
        }
    }

    pub fn needs_upload(&self, slot: &SourceBinding) -> bool {
        !self.demo_mode && (!slot.core_loader || self.sources.requires_upload)
    }

    pub fn source_status(&self) -> Option<(&str, bool)> {
        let id = self.source.as_ref()?;
        let missing = self.missing_files.contains(id);
        let needs = self
            .active_workflow()
            .and_then(|w| self.capabilities(w).source_slot)
            .is_some_and(|s| self.needs_upload(&s));
        if missing && self.take(id).is_some_and(|r| r.input_ref.is_some()) {
            None
        } else if needs && self.sources.loading.contains_key(id) {
            Some(("Preparing source", false))
        } else if missing {
            Some((MISSING, false))
        } else {
            self.sources
                .error
                .as_deref()
                .filter(|_| needs)
                .map(|e| (e, true))
        }
    }

    pub fn source_run_blocker(&self) -> Option<&'static str> {
        self.source_status()
            .map(|(message, retry)| match (message, retry) {
                (_, true) => "Try again",
                (MISSING, _) => MISSING,
                _ => "Preparing source",
            })
    }

    pub fn prepare_source(&mut self, run_after: bool) {
        let Some(id) = self.source.clone() else {
            return;
        };
        if !self.action.needs_source()
            || !self
                .active_workflow()
                .is_some_and(|w| self.allowed_actions(w).contains(&self.action))
            || !self.take(&id).is_some_and(|r| self.eligible_source(r))
        {
            return;
        }
        self.sources.run_after |= run_after;
        let needs = self
            .active_workflow()
            .and_then(|w| self.capabilities(w).source_slot)
            .is_some_and(|s| self.needs_upload(&s));
        let Some(r) = self.take(&id) else { return };
        if needs && r.input_ref.is_none() {
            if !self.missing_files.contains(&id) {
                self.start_upload(id, r.asset.clone());
            }
        } else if std::mem::take(&mut self.sources.run_after) {
            self.generate(self.clock);
        }
    }

    fn start_upload(&mut self, id: String, asset: Asset) {
        if self.sources.loading.contains_key(&id) {
            return;
        }
        self.sources.error = None;
        let (Some(rt), Some(client), Some(tx), Some(wake)) = (
            &self.tokio_rt,
            self.client.clone(),
            self.tx.clone(),
            self.waker.clone(),
        ) else {
            self.source_prepared(id, Err("No server connection.".into()));
            return;
        };
        let server = self.profile.url.clone();
        let epoch = self.connection_gen;
        let key = id.clone();
        let task = rt.spawn(async move {
            let result = upload(&client, &server, &id, asset).await;
            let _ = tx.send(WorkerMessage::Scoped(
                epoch,
                Box::new(WorkerMessage::SourcePrepared(id, result)),
            ));
            wake();
        });
        self.sources.loading.insert(key, task);
    }

    pub fn retry_context(&self, source: Option<&str>, payload: &Value) -> Option<Attempt> {
        let source = source?;
        let r = self.take(source).filter(|r| r.server == self.profile.url)?;
        // Inspect the submitted graph, including for a rerun of an older take.
        let job = self
            .queue
            .iter()
            .find(|j| payload["prompt_id"] == j.prompt_id)?;
        let slot = comfy_core::capabilities::classify(&job.prompt).source_slot?;
        if !slot.core_loader
            || payload["prompt"][&slot.node_id]["inputs"][&slot.key].as_str()
                != Some(source_value(&r.asset)?.as_str())
        {
            return None;
        }
        Some((self.sources.revision, source.into(), slot))
    }

    pub fn source_rejected(&mut self, retry: Retry) {
        self.sources.requires_upload = true;
        let id = retry.source.clone();
        if retry.revision != self.sources.revision
            || !self
                .queue
                .iter()
                .any(|j| retry.payload["prompt_id"] == j.prompt_id)
        {
            self.queue
                .retain(|j| retry.payload["prompt_id"] != j.prompt_id);
            if self.source.is_some() {
                self.prepare_source(false);
            }
            return;
        }
        let Some(r) = self.results.iter().find(|r| r.id == id) else {
            self.queue
                .retain(|j| retry.payload["prompt_id"] != j.prompt_id);
            return;
        };
        if let Some(value) = r.input_ref.clone() {
            self.submit_retry(retry, &value);
        } else {
            let asset = r.asset.clone();
            self.sources
                .retries
                .entry(id.clone())
                .or_default()
                .push(retry);
            self.start_upload(id, asset);
        }
    }

    fn submit_retry(&mut self, mut retry: Retry, value: &str) {
        let Some(job) = self
            .queue
            .iter_mut()
            .find(|j| retry.payload["prompt_id"] == j.prompt_id)
        else {
            return;
        };
        let slot = retry.slot;
        retry.payload["prompt"][&slot.node_id]["inputs"][&slot.key] = value.into();
        if let Some(n) = job.prompt.get_mut(&slot.node_id) {
            n.inputs.insert(slot.key, value.into());
        }
        let (Some(rt), Some(client), Some(tx), Some(wake)) = (
            &self.tokio_rt,
            self.client.clone(),
            self.tx.clone(),
            self.waker.clone(),
        ) else {
            return;
        };
        let server = self.profile.url.clone();
        let epoch = self.connection_gen;
        let prompt_id = job.prompt_id.clone();
        rt.spawn(async move {
            if let Err(message) = client
                .request_json(&server, "/prompt", "POST", Some(&retry.payload))
                .await
            {
                let _ = tx.send(WorkerMessage::Scoped(
                    epoch,
                    Box::new(WorkerMessage::PromptSubmitFailed { prompt_id, message }),
                ));
                wake();
            }
        });
    }

    pub fn source_prepared(&mut self, id: String, result: Result<String, String>) {
        self.sources.loading.remove(&id);
        let active = self.source.as_ref() == Some(&id);
        let retries = self.sources.retries.remove(&id).unwrap_or_default();
        match result {
            Ok(value) => {
                let Some(r) = self.results.iter_mut().find(|r| r.id == id) else {
                    return;
                };
                std::sync::Arc::make_mut(r).input_ref = Some(value.clone());
                self.mark_projects_changed();
                for retry in retries {
                    self.submit_retry(retry, &value);
                }
                if active && std::mem::take(&mut self.sources.run_after) {
                    self.generate(self.clock);
                }
            }
            Err(error) => {
                if active && error != MISSING && !retries.is_empty() {
                    self.sources.retries.insert(id.clone(), retries);
                } else {
                    for retry in retries {
                        self.queue
                            .retain(|j| retry.payload["prompt_id"] != j.prompt_id);
                    }
                }
                let message = if error == MISSING {
                    self.missing_files.insert(id);
                    MISSING.into()
                } else {
                    format!("Could not prepare the source: {error}")
                };
                if active {
                    self.sources.error = Some(message.clone());
                }
                self.push_toast(NoticeTone::Error, message, None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use comfy_core::types::{ActionKind, ConnectionState};
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        sync::{Arc, mpsc},
        time::Duration,
    };

    const UPLOADED: &str = r#"{"subfolder":"comfy-studio","name":"cs-ba7816bf8f01 (1).png"}"#;
    const REJECT: &str = r#"{"node_errors":{"1":{"errors":[{"type":"invalid_input"}]}}}"#;

    // Real HTTP, including the multipart encoder, with no external endpoint.
    fn fixture(
        loader: &str,
        script: Vec<(u16, &'static str)>,
    ) -> (StudioApp, mpsc::Receiver<(String, String)>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        let (seen, requests) = mpsc::channel();
        std::thread::spawn(move || {
            for (status, response) in script {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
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
                    if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        size = n.trim().parse().unwrap();
                    }
                }
                let mut bytes = vec![0; size];
                reader.read_exact(&mut bytes).unwrap();
                write!(stream,"HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).unwrap();
                seen.send((request, String::from_utf8(bytes).unwrap()))
                    .unwrap();
            }
        });
        let mut s = StudioApp::init();
        s.demo_mode = false;
        s.last_demo_mode = false;
        s.connection = ConnectionState::Connected;
        s.profile.url = server.clone();
        s.definitions.clear();
        let mut w = comfy_core::workflows::starter_workflow();
        w.prompt = serde_json::from_value(json!({
            "1":{"class_type":loader,"inputs":{"image":""}},
            "2":{"class_type":"SaveImage","inputs":{"images":["1",0]}}
        }))
        .unwrap();
        s.workflows = vec![w];
        let mut r = (*s.results[0]).clone();
        r.id = "abc".into();
        r.server = server;
        r.media = comfy_core::types::MediaKind::Image;
        r.animated = false;
        r.asset.filename = "Take.PNG".into();
        r.input_ref = None;
        s.results = vec![Arc::new(r)];
        s.invalidate_takes();
        // Simulate an already visible take, so thumbnail fetches are independent.
        s.image_cache = Some(Arc::new(rune::ImageCache::new(Arc::new(|| {}))));
        s.result_images.insert(
            "abc".into(),
            s.image_cache.as_ref().unwrap().rgba(1, 1, vec![0; 4]),
        );
        s.vary_count = 1;
        s.tokio_rt = Some(Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap(),
        ));
        s.client = Some(Arc::new(ComfyClient::new().unwrap()));
        let (tx, rx) = mpsc::channel();
        s.tx = Some(tx);
        s.rx = Some(rx);
        s.waker = Some(Arc::new(|| {}));
        (s, requests)
    }
    fn message(s: &mut StudioApp) {
        let msg =
            s.rx.as_ref()
                .unwrap()
                .recv_timeout(Duration::from_secs(3))
                .unwrap();
        s.tx.as_ref().unwrap().send(msg).unwrap();
        s.poll(1., &mut rune::Tx::default());
    }
    fn request(rx: &mpsc::Receiver<(String, String)>, method: &str) -> String {
        let (path, body) = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(path.starts_with(method), "{path}");
        body
    }
    #[test]
    fn noncore_prepare_retry_autorun_and_reuse() {
        let (mut s, rx) = fixture(
            "LoadImageOutput",
            vec![
                (503, "busy"),
                (200, "pixels"),
                (200, UPLOADED),
                (200, "{}"),
                (200, "{}"),
            ],
        );
        assert!(
            s.allowed_actions(&s.workflows[0])
                .contains(&ActionKind::Vary)
        );
        s.arm_action(ActionKind::Vary, "abc", true);
        assert_eq!(s.source_status(), Some(("Preparing source", false)));
        assert_eq!(s.run_disabled(), Some("Preparing source"));
        request(&rx, "GET /view?");
        message(&mut s);
        let (error, retry) = s.source_status().unwrap();
        assert!(retry && error.starts_with("Could not prepare the source:"));
        assert_eq!(s.run_disabled(), Some("Try again"));
        let mut ui = rune::Runtime::new(s, crate::view, (1440., 900.), rune::Env::new(true, 1.));
        ui.frame(0.);
        let (x, y) = ui
            .find("source-retry")
            .expect("the source bar must offer Try again");
        ui.pointer_move(x, y);
        ui.pointer_down(x, y);
        ui.pointer_up(x, y);
        ui.frame(0.016);
        assert!(ui.find("source-retry").is_none());
        let s = &mut ui.state;
        request(&rx, "GET /view?");
        let form = request(&rx, "POST /upload/image ");
        for fragment in [
            "filename=\"cs-ba7816bf8f01.png\"",
            "name=\"subfolder\"\r\n\r\ncomfy-studio",
            "pixels",
        ] {
            assert!(form.contains(fragment), "{form}");
        }
        assert!(!form.contains("overwrite"));
        message(s);
        let p: Value = serde_json::from_str(&request(&rx, "POST /prompt ")).unwrap();
        assert_eq!(
            p["prompt"]["1"]["inputs"]["image"],
            "comfy-studio/cs-ba7816bf8f01 (1).png"
        );
        assert_eq!(
            p["prompt"]["1"]["inputs"]["image"].as_str(),
            s.results[0].input_ref.as_deref()
        );
        s.arm_action(ActionKind::Vary, "abc", true);
        request(&rx, "POST /prompt ");
    }
    #[test]
    fn a_dropped_image_is_uploaded_once_and_becomes_an_editable_take() {
        let (mut s, requests) = fixture(
            "LoadImage",
            vec![(200, r#"{"subfolder":"comfy-studio","name":"cs-from-server.webp"}"#)],
        );
        // An all-ASCII WebP header (16 x 12), so the test server can read the body as text.
        let mut webp = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0".to_vec();
        webp.extend_from_slice(&[0x0f, 0, 0, 0x0b, 0, 0]);
        let (expected, _) = crate::imports::upload_name(&webp, "webp");
        s.import_images(
            vec![crate::imports::ImportSource::Bytes(webp, "Sketch".into())],
            Some(ActionKind::Vary),
        );
        assert_eq!(s.imports_pending, 1);
        let body = request(&requests, "POST /upload/image");
        assert!(body.contains(&format!("filename=\"{expected}\"")), "{body}");
        assert!(body.contains("comfy-studio"), "{body}");
        message(&mut s);
        assert_eq!(s.imports_pending, 0);
        let take = s.results.iter().find(|r| r.title == "Sketch").expect("take added");
        assert_eq!(take.input_ref.as_deref(), Some("comfy-studio/cs-from-server.webp"));
        assert_eq!(take.dimensions.map(|d| (d.width, d.height)), Some((16, 12)));
        assert_eq!(s.selected_result_id.as_deref(), Some(take.id.as_str()));
        // Vary is armed with it as the source, nothing runs yet, and no second upload
        // is needed when it does.
        assert_eq!(s.action, ActionKind::Vary);
        assert!(s.queue.is_empty());
        assert_eq!(s.source.as_deref(), Some(take.id.as_str()));
    }

    #[test]
    fn annotated_rejection_retries_same_payload_once() {
        let (mut s, rx) = fixture(
            "LoadImage",
            vec![
                (400, REJECT),
                (200, "image"),
                (200, UPLOADED),
                (400, REJECT),
                (200, "{}"),
            ],
        );
        s.arm_action(ActionKind::Vary, "abc", true);
        let mut first: Value = serde_json::from_str(&request(&rx, "POST /prompt ")).unwrap();
        assert!(
            first["prompt"]["1"]["inputs"]["image"]
                .as_str()
                .unwrap()
                .contains(" [")
        );
        message(&mut s);
        assert_eq!(s.run_disabled(), Some("Preparing source"));
        request(&rx, "GET /view?");
        request(&rx, "POST /upload/image ");
        message(&mut s);
        let retry: Value = serde_json::from_str(&request(&rx, "POST /prompt ")).unwrap();
        first["prompt"]["1"]["inputs"]["image"] = "comfy-studio/cs-ba7816bf8f01 (1).png".into();
        assert_eq!(first, retry);
        message(&mut s);
        assert!(s.queue.is_empty() && s.sources.requires_upload);
        s.generate(2.);
        let later: Value = serde_json::from_str(&request(&rx, "POST /prompt ")).unwrap();
        assert_eq!(later["prompt"], retry["prompt"]);
    }
    #[test]
    fn unrelated_node_error_never_uploads_or_marks_the_connection() {
        let (mut s, rx) = fixture(
            "LoadImage",
            vec![(400, r#"{"node_errors":{"2":{"errors":[]}}}"#)],
        );
        s.arm_action(ActionKind::Vary, "abc", true);
        request(&rx, "POST /prompt ");
        message(&mut s);
        assert!(!s.sources.requires_upload && s.sources.loading.is_empty() && s.queue.is_empty());
    }
    #[test]
    fn batch_rejections_share_one_upload_and_keep_both_prompt_ids() {
        let (mut s, rx) = fixture(
            "LoadImage",
            vec![
                (400, REJECT),
                (400, REJECT),
                (200, "image"),
                (200, UPLOADED),
                (200, "{}"),
                (200, "{}"),
            ],
        );
        s.vary_count = 2;
        s.arm_action(ActionKind::Vary, "abc", true);
        let ids = || {
            let mut ids: Vec<String> = (0..2)
                .map(|_| {
                    let p: Value = serde_json::from_str(&request(&rx, "POST /prompt ")).unwrap();
                    p["prompt_id"].as_str().unwrap().to_owned()
                })
                .collect();
            ids.sort();
            ids
        };
        let original = ids();
        while s.queue.iter().any(|j| {
            j.prompt["1"].inputs["image"]
                .as_str()
                .unwrap()
                .contains(" [")
        }) {
            message(&mut s);
        }
        request(&rx, "GET /view?");
        request(&rx, "POST /upload/image ");
        assert_eq!(original, ids());
    }
    #[test]
    fn uploaded_reference_survives_project_writer_reload() {
        let (mut s, rx) = fixture("CustomLoadImage", vec![(200, "image"), (200, UPLOADED)]);
        let dir = tempfile::tempdir().unwrap();
        s.projects = vec![crate::projects::main_project(&s.profile.url)];
        s.projects_loaded = true;
        s.persist_settings = true;
        s.settings_path_override = Some(dir.path().join("settings.json"));
        s.project_writer = Some(crate::projects::writer(
            dir.path().join("projects"),
            s.tx.clone().unwrap(),
            s.waker.clone().unwrap(),
        ));
        s.arm_action(ActionKind::Vary, "abc", false);
        request(&rx, "GET /view?");
        request(&rx, "POST /upload/image ");
        message(&mut s);
        let projects = s
            .project_writer
            .as_ref()
            .unwrap()
            .reload(s.profile.url.clone())
            .blocking_recv()
            .unwrap()
            .unwrap();
        assert_eq!(
            projects[0].takes[0].input_ref.as_deref(),
            Some("comfy-studio/cs-ba7816bf8f01 (1).png")
        );
        assert!(s.queue.is_empty());
    }
    #[test]
    fn missing_detached_and_stale_sources_never_run() {
        let (mut missing, rx) = fixture("CustomLoadImage", vec![(404, "gone")]);
        missing.arm_action(ActionKind::Vary, "abc", true);
        request(&rx, "GET /view?");
        message(&mut missing);
        assert_eq!(missing.source_status(), Some((MISSING, false)));
        assert_eq!(missing.results.len(), 1);
        assert!(missing.queue.is_empty());
        for stale in [false, true] {
            let (mut s, rx) = fixture("CustomLoadImage", vec![(200, "image"), (200, UPLOADED)]);
            s.arm_action(ActionKind::Vary, "abc", true);
            if stale {
                s.connection_gen += 1;
            } else {
                s.detach_source();
            }
            request(&rx, "GET /view?");
            request(&rx, "POST /upload/image ");
            message(&mut s);
            assert!(s.queue.is_empty());
            assert_eq!(s.results[0].input_ref.is_none(), stale);
        }
    }
}
