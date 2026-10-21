use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::{
    future::{AbortHandle, AbortRegistration, Abortable},
    SinkExt, StreamExt,
};
use reqwest::{multipart, Client, Method};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use tauri::async_runtime::JoinHandle;
use tauri::{Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tokio_tungstenite::{connect_async, tungstenite::Message, MaybeTlsStream, WebSocketStream};
use url::Url;

struct Bridge {
    client: Client,
    socket: Mutex<Option<(String, JoinHandle<()>)>>,
    transfers: Mutex<AssetTransfers>,
}

const ASSET_CANCELLED: &str = "Asset transfer cancelled.";
const MAX_PENDING_CANCELLATIONS: usize = 1024;

#[derive(Default)]
struct AssetTransfers {
    active: HashMap<String, AbortHandle>,
    cancelled: HashSet<String>,
    exhausted: bool,
}

impl AssetTransfers {
    fn valid_id(id: &str) -> bool {
        !id.is_empty()
            && id.len() <= 64
            && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    }

    fn begin(&mut self, id: &str) -> Result<AbortRegistration, String> {
        if !Self::valid_id(id) {
            return Err("Invalid asset transfer id.".into());
        }
        // A cancellation can overtake the async fetch command in IPC dispatch. Do not start it.
        if self.cancelled.remove(id) {
            return Err(ASSET_CANCELLED.into());
        }
        if self.exhausted {
            return Err(
                "Too many pending asset cancellations. Restart the app to load originals.".into(),
            );
        }
        if self.active.contains_key(id) {
            return Err("This asset transfer is already running.".into());
        }
        let (handle, registration) = AbortHandle::new_pair();
        self.active.insert(id.to_string(), handle);
        Ok(registration)
    }

    fn cancel(&mut self, id: &str) -> Result<(), String> {
        if !Self::valid_id(id) {
            return Err("Invalid asset transfer id.".into());
        }
        if let Some(handle) = self.active.get(id) {
            handle.abort();
        } else if !self.exhausted {
            if self.cancelled.len() >= MAX_PENDING_CANCELLATIONS {
                // Fail closed rather than evict a tombstone and accidentally restart a cancelled
                // transfer. Normal callers always dispatch the matching fetch, which consumes it.
                self.exhausted = true;
            } else {
                self.cancelled.insert(id.to_string());
            }
        }
        Ok(())
    }
}

struct AssetTransferGuard<'a> {
    transfers: &'a Mutex<AssetTransfers>,
    id: &'a str,
}

impl Drop for AssetTransferGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut transfers) = self.transfers.lock() {
            transfers.active.remove(self.id);
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ServerEvent {
    server_url: String,
    subscription_id: String,
    event: Value,
}

#[derive(Deserialize)]
struct Asset {
    filename: String,
    #[serde(default)]
    subfolder: String,
    #[serde(default = "output_type", rename = "type")]
    kind: String,
}

fn output_type() -> String {
    "output".into()
}

fn server_url(value: &str) -> Result<Url, String> {
    let mut url =
        Url::parse(value.trim()).map_err(|_| "Enter a complete http:// or https:// server URL.")?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("The server must use HTTP or HTTPS.".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Do not put credentials in the server URL.".into());
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("The server URL must not contain a query or fragment.".into());
    }
    url.set_path(&format!("{}/", url.path().trim_end_matches('/')));
    Ok(url)
}

/// Folders in the server's user data that the studio may read and, when asked, write.
/// `workflows` holds ComfyUI's own files. `comfy-studio` holds recipes and backups.
const USER_DIRS: [&str; 2] = ["workflows", "comfy-studio"];
const MAX_JSON_REQUEST_BYTES: usize = 8 * 1024 * 1024;
const MAX_JSON_RESPONSE_BYTES: usize = 64 * 1024 * 1024;
const MAX_UPLOAD_BYTES: usize = 64 * 1024 * 1024;
const MAX_ASSET_BYTES: usize = 128 * 1024 * 1024;
const ASSET_TOO_LARGE: &str =
    "This original is too large to display (128 MiB maximum). Use Download original to save it.";
/// The Danbooru tag list served by the Autocomplete-Plus node on the server. Read-only.
const TAG_CSV_ROUTE: &str = "/autocomplete-plus/csv/danbooru/tags/base";
/// The optional Comfy Studio helper node on the server. ComfyUI cannot delete files, so the helper
/// deletes media files the studio generated, from the output and temp folders only.
const HELPER_STATUS_ROUTE: &str = "/comfy-studio/status";
const HELPER_DELETE_ROUTE: &str = "/comfy-studio/delete";

fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            out.push(u8::from_str_radix(value.get(index + 1..index + 3)?, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn safe_segment(segment: &str) -> bool {
    !segment.is_empty()
        && !segment.starts_with('.')
        && !segment.contains('\\')
        && !segment.chars().any(char::is_control)
}

/// The decoded `folder/name.json` path of a `/userdata/<encoded path>` route, if it is allowed.
fn user_file(route: &str) -> Option<String> {
    let encoded = route.strip_prefix("/userdata/")?;
    if !encoded
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_.~%()!*'".contains(c))
    {
        return None;
    }
    let decoded = percent_decode(encoded)?;
    let mut parts = decoded.split('/');
    let first = parts.next()?;
    let rest: Vec<&str> = parts.collect();
    (decoded.len() <= 240
        && decoded.ends_with(".json")
        && USER_DIRS.contains(&first)
        && !rest.is_empty()
        && rest.iter().all(|part| safe_segment(part)))
    .then_some(decoded)
}

fn query_pairs(path: &str) -> Vec<(String, String)> {
    path.split_once('?')
        .map(|(_, query)| {
            url::form_urlencoded::parse(query.as_bytes())
                .map(|(key, value)| (key.into_owned(), value.into_owned()))
                .collect()
        })
        .unwrap_or_default()
}

/// `/userdata?dir=...` may list only the studio folders.
fn user_directory_listing(path: &str) -> bool {
    let mut directory = None;
    let mut keys = HashSet::new();
    for (key, value) in query_pairs(path) {
        if !keys.insert(key.clone()) {
            return false;
        }
        match key.as_str() {
            "dir" => directory = Some(value),
            "recurse" | "full_info" | "split" if matches!(value.as_str(), "true" | "false") => {}
            _ => return false,
        }
    }
    directory.is_some_and(|directory| {
        let mut parts = directory.split('/');
        USER_DIRS.contains(&parts.next().unwrap_or("")) && parts.all(safe_segment)
    })
}

/// Writes accept only the two ComfyUI flags that matter: overwrite and full_info.
fn user_write_query(path: &str) -> bool {
    let mut keys = HashSet::new();
    query_pairs(path).iter().all(|(key, value)| {
        keys.insert(key.clone())
            && matches!(key.as_str(), "overwrite" | "full_info")
            && matches!(value.as_str(), "true" | "false")
    })
}

/// A helper delete names one output or temp file. The server checks the path again; this keeps the
/// studio from ever sending anything else.
fn helper_delete_body(body: Option<&Value>) -> bool {
    let Some(map) = body.and_then(Value::as_object) else {
        return false;
    };
    let subfolder = match map.get("subfolder") {
        None => "",
        Some(Value::String(value)) => value.as_str(),
        Some(_) => return false,
    };
    map.keys().all(|key| {
        matches!(
            key.as_str(),
            "filename" | "subfolder" | "type" | "prompt_id"
        )
    }) && matches!(
        map.get("type").and_then(Value::as_str),
        Some("output" | "temp")
    ) && map
        .get("filename")
        .and_then(Value::as_str)
        .is_some_and(|name| !name.contains('/') && safe_segment(name))
        && !subfolder.starts_with('/')
        && subfolder
            .split('/')
            .filter(|part| !part.is_empty())
            .all(safe_segment)
        && map.get("prompt_id").is_some_and(|id| {
            id.as_str().is_some_and(|id| {
                !id.is_empty()
                    && id.len() <= 64
                    && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            })
        })
}

fn endpoint(base: &str, path: &str, method: &str) -> Result<Url, String> {
    let base = server_url(base)?;
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains('\\')
        || path.contains('#')
        || path.chars().any(char::is_control)
    {
        return Err("Invalid ComfyUI endpoint.".into());
    }
    let route = path.split('?').next().unwrap_or("");
    let allowed = match method {
        "GET" => {
            matches!(
                route,
                "/system_stats"
                    | "/object_info"
                    | "/history"
                    | "/queue"
                    | "/models"
                    | "/view"
                    | TAG_CSV_ROUTE
            ) || path == HELPER_STATUS_ROUTE
                || (route == "/userdata" && user_directory_listing(path))
                || user_file(route).is_some()
                || route.strip_prefix("/models/").is_some_and(|name| {
                    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                })
                || route.strip_prefix("/history/").is_some_and(|id| {
                    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                })
        }
        "POST" => {
            matches!(route, "/prompt" | "/queue" | "/interrupt" | "/upload/image")
                || path == HELPER_DELETE_ROUTE
                || (user_file(route).is_some() && user_write_query(path))
        }
        _ => false,
    };
    if !allowed {
        return Err("This operation is not supported by the studio.".into());
    }
    base.join(path.trim_start_matches('/'))
        .map_err(|e| e.to_string())
}

async fn limited_response_bytes(
    response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, String> {
    response_bytes(
        response,
        limit,
        "ComfyUI returned a response that is too large.",
    )
    .await
}

async fn response_bytes(
    mut response: reqwest::Response,
    limit: usize,
    too_large: &str,
) -> Result<Vec<u8>, String> {
    if response
        .content_length()
        .is_some_and(|length| length > limit as u64)
    {
        return Err(too_large.into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| error.to_string())? {
        if chunk.len() > limit.saturating_sub(bytes.len()) {
            return Err(too_large.into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn json_response(response: reqwest::Response) -> Result<Value, String> {
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(format!(
            "Authentication denied ({status}). Check your server's access policy; the studio will not retry."
        ));
    }
    let bytes = limited_response_bytes(response, MAX_JSON_RESPONSE_BYTES).await?;
    let text = String::from_utf8_lossy(&bytes);
    let mut value =
        serde_json::from_str::<Value>(&text).unwrap_or_else(|_| json!({ "message": text }));
    if !status.is_success() {
        if let Value::Object(map) = &mut value {
            map.insert("status".into(), json!(status.as_u16()));
        }
        return Err(
            serde_json::to_string(&value).unwrap_or_else(|_| format!("ComfyUI returned {status}"))
        );
    }
    Ok(value)
}

#[tauri::command]
async fn comfy_request(
    bridge: State<'_, Bridge>,
    server: String,
    path: String,
    method: String,
    body: Option<Value>,
) -> Result<Value, String> {
    let url = endpoint(&server, &path, &method)?;
    if method == "POST" && path == HELPER_DELETE_ROUTE && !helper_delete_body(body.as_ref()) {
        return Err("The studio can only delete one output or temp file at a time.".into());
    }
    let bytes = body
        .as_ref()
        .map(serde_json::to_vec)
        .transpose()
        .map_err(|error| error.to_string())?;
    if bytes
        .as_ref()
        .is_some_and(|bytes| bytes.len() > MAX_JSON_REQUEST_BYTES)
    {
        return Err("This JSON request is too large to send to the server (8 MiB maximum).".into());
    }
    let mut request = bridge.client.request(
        Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?,
        url,
    );
    if let Some(bytes) = bytes {
        request = request
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(bytes);
    }
    let response = request.send().await.map_err(|_| {
        "Cannot reach ComfyUI. Check that the server is running and this device is connected to Tailscale."
            .to_string()
    })?;
    json_response(response).await
}

#[tauri::command]
async fn upload_image(
    bridge: State<'_, Bridge>,
    server: String,
    filename: String,
    mime: String,
    bytes: Vec<u8>,
) -> Result<Value, String> {
    if bytes.len() > MAX_UPLOAD_BYTES {
        return Err("This reference image is too large to upload (64 MiB maximum).".into());
    }
    let part = multipart::Part::bytes(bytes)
        .file_name(filename)
        .mime_str(&mime)
        .map_err(|e| e.to_string())?;
    let form = multipart::Form::new()
        .part("image", part)
        .text("type", "input");
    let response = bridge
        .client
        .post(endpoint(&server, "/upload/image", "POST")?)
        .multipart(form)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    json_response(response).await
}

fn asset_url(server: &str, asset: &Asset) -> Result<Url, String> {
    let mut url = endpoint(server, "/view", "GET")?;
    url.query_pairs_mut()
        .append_pair("filename", &asset.filename)
        .append_pair("subfolder", &asset.subfolder)
        .append_pair("type", &asset.kind);
    Ok(url)
}

async fn asset_response(
    client: &Client,
    server: &str,
    asset: &Asset,
) -> Result<reqwest::Response, String> {
    client
        .get(asset_url(server, asset)?)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())
}

async fn asset_bytes(client: &Client, server: &str, asset: &Asset) -> Result<Vec<u8>, String> {
    response_bytes(
        asset_response(client, server, asset).await?,
        MAX_ASSET_BYTES,
        ASSET_TOO_LARGE,
    )
    .await
}

#[tauri::command]
async fn fetch_asset(
    bridge: State<'_, Bridge>,
    server: String,
    asset: Asset,
    transfer_id: String,
) -> Result<tauri::ipc::Response, String> {
    let registration = bridge
        .transfers
        .lock()
        .map_err(|error| error.to_string())?
        .begin(&transfer_id)?;
    let _transfer = AssetTransferGuard {
        transfers: &bridge.transfers,
        id: &transfer_id,
    };
    let bytes = Abortable::new(asset_bytes(&bridge.client, &server, &asset), registration)
        .await
        .map_err(|_| ASSET_CANCELLED.to_string())??;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
fn cancel_asset(bridge: State<'_, Bridge>, transfer_id: String) -> Result<(), String> {
    bridge
        .transfers
        .lock()
        .map_err(|error| error.to_string())?
        .cancel(&transfer_id)
}

async fn staged_file_for(
    path: &Path,
) -> Result<(tempfile::NamedTempFile, tokio::fs::File), String> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let (staged, writer) = tokio::task::spawn_blocking(move || {
        let staged = tempfile::Builder::new()
            .prefix(".comfy-studio-")
            .suffix(".part")
            .tempfile_in(parent)
            .map_err(|error| error.to_string())?;
        let writer = staged
            .as_file()
            .try_clone()
            .map_err(|error| error.to_string())?;
        Ok::<_, String>((staged, writer))
    })
    .await
    .map_err(|error| error.to_string())??;
    Ok((staged, tokio::fs::File::from_std(writer)))
}

async fn stream_response_to_path(
    mut response: reqwest::Response,
    path: PathBuf,
) -> Result<(), String> {
    use tokio::io::AsyncWriteExt;
    let (staged, mut writer) = staged_file_for(&path).await?;
    while let Some(chunk) = response.chunk().await.map_err(|error| error.to_string())? {
        writer
            .write_all(&chunk)
            .await
            .map_err(|error| error.to_string())?;
    }
    writer.sync_all().await.map_err(|error| error.to_string())?;
    drop(writer);
    // Persist only after the complete body arrived. The same-directory rename atomically replaces
    // the selected file, so HTTP failures never truncate an existing original.
    persist_staged_file(staged, path).await
}

async fn persist_staged_file(staged: tempfile::NamedTempFile, path: PathBuf) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        staged
            .persist(path)
            .map(|_| ())
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

async fn save_blob_to_path(bytes: &[u8], path: PathBuf) -> Result<(), String> {
    use tokio::io::AsyncWriteExt;
    let (staged, mut writer) = staged_file_for(&path).await?;
    // Keep disk writes bounded without converting the IPC body to a second owned buffer.
    for chunk in bytes.chunks(64 * 1024) {
        writer
            .write_all(chunk)
            .await
            .map_err(|error| error.to_string())?;
    }
    writer.sync_all().await.map_err(|error| error.to_string())?;
    drop(writer);
    persist_staged_file(staged, path).await
}

#[tauri::command]
async fn download_asset(
    app: tauri::AppHandle,
    bridge: State<'_, Bridge>,
    server: String,
    asset: Asset,
) -> Result<bool, String> {
    let filename = std::path::Path::new(&asset.filename)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("comfy-output.png")
        .to_string();
    let selected = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_file_name(filename)
            .blocking_save_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(selected) = selected else {
        return Ok(false);
    };
    let path = selected.into_path().map_err(|e| e.to_string())?;
    let response = bridge
        .client
        .get(asset_url(&server, &asset)?)
        .timeout(Duration::from_secs(15 * 60))
        .send()
        .await
        .map_err(|error| error.to_string())?
        .error_for_status()
        .map_err(|error| error.to_string())?;
    stream_response_to_path(response, path).await?;
    Ok(true)
}

fn preview_event(bytes: &[u8]) -> Option<Value> {
    if bytes.len() < 8 {
        return None;
    }
    let event = u32::from_be_bytes(bytes[..4].try_into().ok()?);
    let (mime, offset) = if event == 1 {
        let format = u32::from_be_bytes(bytes[4..8].try_into().ok()?);
        (
            match format {
                1 => "image/jpeg",
                2 => "image/png",
                _ => return None,
            }
            .to_string(),
            8,
        )
    } else if event == 4 {
        let length = u32::from_be_bytes(bytes[4..8].try_into().ok()?) as usize;
        if length > bytes.len() - 8 {
            return None;
        }
        let metadata = serde_json::from_slice::<Value>(&bytes[8..8 + length]).ok()?;
        let mime = metadata.get("image_type")?.as_str()?;
        if !matches!(mime, "image/png" | "image/jpeg" | "image/webp") {
            return None;
        }
        (mime.to_string(), 8 + length)
    } else {
        return None;
    };
    Some(json!({
        "type": "preview",
        "data": { "url": format!("data:{mime};base64,{}", STANDARD.encode(&bytes[offset..])) }
    }))
}

#[tauri::command]
async fn check_port(server: String) -> Result<bool, String> {
    let url = server_url(&server)?;
    let host = url.host_str().ok_or("Missing server hostname.")?;
    let port = url.port_or_known_default().ok_or("Missing server port.")?;
    Ok(matches!(
        tokio::time::timeout(
            Duration::from_secs(5),
            tokio::net::TcpStream::connect((host, port))
        )
        .await,
        Ok(Ok(_))
    ))
}

/// An SSH destination from the user's own SSH setup: `host` or `user@host`. It cannot start with
/// `-`, so it is never read as an ssh option.
fn ssh_target(value: &str) -> Option<&str> {
    let value = value.trim();
    let part = |part: &str| {
        !part.is_empty()
            && !part.starts_with('-')
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    };
    let valid = match value.split_once('@') {
        Some((user, host)) => part(user) && part(host),
        None => part(value),
    };
    (valid && value.len() <= 253).then_some(value)
}

/// A systemd unit name. Only these characters reach the remote shell, so nothing in it is special there.
fn service_unit(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty()
        && value.len() <= 128
        && value
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "@._:-".contains(c)))
    .then_some(value)
}

/// The remote command for a service action. The studio runs nothing else over SSH.
fn service_command(action: &str, unit: &str) -> Option<String> {
    match action {
        "status" => Some(format!("systemctl --user is-active {unit}")),
        "start" | "stop" | "restart" => Some(format!("systemctl --user {action} {unit}")),
        _ => None,
    }
}

fn service_ssh_args<'a>(target: &'a str, command: &'a str) -> [&'a str; 8] {
    [
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        "ConnectTimeout=8",
        target,
        command,
    ]
}

/// Starts, stops or checks ComfyUI's systemd user service on the server over SSH. ComfyUI cannot
/// start itself, so this uses the user's own SSH keys and config. BatchMode prevents prompts and
/// StrictHostKeyChecking refuses unknown or changed host keys even if the user's config is looser.
#[tauri::command]
async fn server_service(ssh: String, service: String, action: String) -> Result<String, String> {
    if ssh.trim().eq_ignore_ascii_case("local") {
        return local_service(service, action).await;
    }
    let target = ssh_target(&ssh).ok_or("Enter an SSH host such as myserver or user@myserver.")?;
    let unit =
        service_unit(&service).ok_or("Enter a systemd service name such as comfyui.service.")?;
    let command = service_command(&action, unit).ok_or("This service action is not supported.")?;
    let mut child = tokio::process::Command::new("ssh");
    child
        .args(service_ssh_args(target, &command))
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(120), child.output())
        .await
        .map_err(|_| "The server did not answer in time.".to_string())?
        .map_err(|_| "Could not run ssh on this Mac.".to_string())?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if output.status.code() == Some(255) {
        return Err(if stderr.contains("Host key verification failed") {
            format!("SSH could not verify {target}'s host key. Connect once with ssh {target} in Terminal and check the key. The studio will not bypass it.")
        } else if stderr.contains("Permission denied") {
            format!("SSH login to {target} was refused. The studio uses your SSH keys and will not retry. Check that ssh {target} works in Terminal without a password.")
        } else {
            format!("Cannot reach {target} over SSH. {stderr}")
                .trim()
                .to_string()
        });
    }
    // `is-active` exits non-zero for a stopped service and still prints its state.
    if action == "status" && !stdout.is_empty() {
        return Ok(stdout.lines().next().unwrap_or("unknown").to_string());
    }
    if !output.status.success() {
        return Err(if stderr.is_empty() {
            format!("systemctl {action} failed.")
        } else {
            stderr
        });
    }
    Ok(action)
}

/// The launcher for a ComfyUI on this same Windows PC: an existing `.bat` or `.cmd` file the user
/// typed into the Service field. Nothing else from the field reaches a command line.
#[cfg(windows)]
fn local_launcher(value: &str) -> Option<std::path::PathBuf> {
    let path = std::path::PathBuf::from(value.trim().trim_matches('"'));
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let quote_free = !path.to_string_lossy().contains(['"', '%', '^', '&', '|', '<', '>']);
    (path.is_absolute() && matches!(ext.as_str(), "bat" | "cmd") && quote_free && path.is_file())
        .then_some(path)
}

/// Lists the ComfyUI processes that run from the launcher's folder (its venv's python running
/// main.py), and optionally stops them with their children.
#[cfg(windows)]
async fn local_comfy_pids(dir: &std::path::Path, kill: bool) -> Result<usize, String> {
    const SCRIPT: &str = "$d = $env:COMFY_STUDIO_DIR.TrimEnd('\\') + '\\'; \
        $p = @(Get-CimInstance Win32_Process -Filter \"Name='python.exe'\" | Where-Object { \
        $_.CommandLine -like '*main.py*' -and $_.ExecutablePath -and \
        $_.ExecutablePath.StartsWith($d, [StringComparison]::OrdinalIgnoreCase) }); \
        if ($env:COMFY_STUDIO_KILL -eq '1') { $p | ForEach-Object { taskkill /PID $_.ProcessId /T /F | Out-Null } }; \
        $p.Count";
    let mut cmd = tokio::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("COMFY_STUDIO_DIR", dir)
        .env("COMFY_STUDIO_KILL", if kill { "1" } else { "0" })
        .stdin(std::process::Stdio::null())
        .creation_flags(0x0800_0000)
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(30), cmd.output())
        .await
        .map_err(|_| "Windows did not answer in time.".to_string())?
        .map_err(|_| "Could not run PowerShell.".to_string())?;
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .lines()
        .last()
        .and_then(|line| line.trim().parse().ok())
        .ok_or_else(|| "Could not read the ComfyUI process list.".to_string())
}

/// Starts, stops or checks a ComfyUI on this Windows PC. The Service field holds the full path of
/// its launcher `.bat`; ComfyUI is found by its venv python running main.py from that folder.
#[cfg(windows)]
async fn local_service(service: String, action: String) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    let launcher = local_launcher(&service)
        .ok_or("Enter the full path of your ComfyUI launcher, such as D:\\AiStack\\ComfyUI\\run_comfyui.bat.")?;
    let dir = launcher.parent().ok_or("The launcher has no folder.")?.to_path_buf();
    let running = local_comfy_pids(&dir, false).await? > 0;
    match action.as_str() {
        "status" => Ok(if running { "active" } else { "inactive" }.to_string()),
        "start" | "restart" => {
            if running && action == "start" {
                return Ok(action);
            }
            if running {
                local_comfy_pids(&dir, true).await?;
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            let log = dir.join("comfyui-studio.log");
            let mut cmd = std::process::Command::new("cmd");
            cmd.raw_arg(format!(
                "/d /c \"\"{}\" >> \"{}\" 2>&1\"",
                launcher.display(),
                log.display()
            ))
            .current_dir(&dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP, so ComfyUI keeps running if the studio closes.
            .creation_flags(0x0800_0000 | 0x0000_0200);
            cmd.spawn().map_err(|e| format!("Could not start the launcher: {e}"))?;
            Ok(action)
        }
        "stop" => {
            local_comfy_pids(&dir, true).await?;
            Ok(action)
        }
        _ => Err("This service action is not supported.".into()),
    }
}

#[cfg(not(windows))]
async fn local_service(_service: String, _action: String) -> Result<String, String> {
    Err("A local service is only supported on Windows. Use an SSH host instead.".into())
}

fn save_blob_input<'a>(
    body: &'a tauri::ipc::InvokeBody,
    filename_header: Option<&str>,
    limit: usize,
) -> Result<(&'a [u8], String), String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = body else {
        return Err("Save original requires a binary payload.".into());
    };
    if bytes.len() > limit {
        return Err("This cached original is too large to save (128 MiB maximum). Use Download original from the server.".into());
    }
    let encoded = filename_header.unwrap_or("comfy-output.png");
    if encoded.len() > 3072 {
        return Err("The save filename is too long.".into());
    }
    let decoded = percent_decode(encoded).ok_or("The save filename is invalid.")?;
    let mut filename: String = decoded
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .chars()
        .filter(|character| !character.is_control() && !r#"<>:"|?*"#.contains(*character))
        .collect();
    filename = filename.trim_matches([' ', '.']).to_string();
    while filename.len() > 240 {
        filename.pop();
    }
    if filename.is_empty() {
        filename = "comfy-output.png".into();
    }
    Ok((bytes, filename))
}

/// Save an already-cached original without expanding it to a JSON array of numbers over IPC.
#[tauri::command]
async fn save_blob(
    app: tauri::AppHandle,
    request: tauri::ipc::Request<'_>,
) -> Result<bool, String> {
    let header = request
        .headers()
        .get("x-comfy-filename")
        .map(|header| header.to_str().map_err(|_| "The save filename is invalid."))
        .transpose()?;
    let (bytes, filename) = save_blob_input(request.body(), header, MAX_ASSET_BYTES)?;
    let selected = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_file_name(filename)
            .blocking_save_file()
    })
    .await
    .map_err(|error| error.to_string())?;
    let Some(selected) = selected else {
        return Ok(false);
    };
    save_blob_to_path(
        bytes,
        selected.into_path().map_err(|error| error.to_string())?,
    )
    .await?;
    Ok(true)
}

#[tauri::command]
fn disconnect_socket(bridge: State<'_, Bridge>, subscription_id: String) -> Result<(), String> {
    let mut socket = bridge.socket.lock().map_err(|e| e.to_string())?;
    if socket
        .as_ref()
        .is_some_and(|(id, _)| id == &subscription_id)
    {
        if let Some((_, task)) = socket.take() {
            task.abort();
        }
    }
    Ok(())
}

async fn open_socket(
    url: &str,
    timeout: Duration,
) -> Result<
    WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
    tokio_tungstenite::tungstenite::Error,
> {
    tokio::time::timeout(timeout, connect_async(url))
        .await
        .map_err(|_| {
            tokio_tungstenite::tungstenite::Error::Io(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "ComfyUI WebSocket handshake timed out.",
            ))
        })?
        .map(|(stream, _)| stream)
}

#[tauri::command]
fn connect_socket(
    app: tauri::AppHandle,
    bridge: State<'_, Bridge>,
    server: String,
    client_id: String,
    subscription_id: String,
) -> Result<(), String> {
    let mut url = server_url(&server)?.join("ws").map_err(|e| e.to_string())?;
    let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
    url.set_scheme(scheme)
        .map_err(|_| "Invalid WebSocket URL.")?;
    url.query_pairs_mut().append_pair("clientId", &client_id);
    let mut socket = bridge.socket.lock().map_err(|e| e.to_string())?;
    if let Some((_, task)) = socket.take() {
        task.abort();
    }
    let stream_id = subscription_id.clone();
    *socket = Some((
        subscription_id,
        tauri::async_runtime::spawn(async move {
            let emit = |event: Value| {
                let _ = app.emit(
                    "comfy-event",
                    ServerEvent {
                        server_url: server.clone(),
                        subscription_id: stream_id.clone(),
                        event,
                    },
                );
            };
            let mut delay = 1u64;
            loop {
                match open_socket(url.as_str(), Duration::from_secs(5)).await {
                    Ok(mut stream) => {
                        delay = 1;
                        emit(json!({ "type": "connection", "data": { "state": "connected" } }));
                        while let Some(message) = stream.next().await {
                            match message {
                                Ok(Message::Text(text)) => {
                                    if let Ok(event) = serde_json::from_str::<Value>(&text) {
                                        emit(event);
                                    }
                                }
                                Ok(Message::Binary(bytes)) => {
                                    if let Some(event) = preview_event(&bytes) {
                                        emit(event);
                                    }
                                }
                                Ok(Message::Ping(data)) => {
                                    if stream.send(Message::Pong(data)).await.is_err() {
                                        break;
                                    }
                                }
                                Ok(Message::Close(_)) | Err(_) => break,
                                _ => {}
                            }
                        }
                    }
                    Err(tokio_tungstenite::tungstenite::Error::Http(response))
                        if response.status() == 401 || response.status() == 403 =>
                    {
                        emit(json!({
                            "type": "connection",
                            "data": { "state": "denied", "message": "Authentication denied. Check the server access policy." }
                        }));
                        break;
                    }
                    Err(_) => {}
                }
                emit(json!({ "type": "connection", "data": { "state": "reconnecting" } }));
                tokio::time::sleep(Duration::from_secs(delay)).await;
                delay = (delay * 2).min(15);
            }
        }),
    ));
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            app.manage(Bridge {
                client: Client::builder()
                    .connect_timeout(Duration::from_secs(5))
                    .timeout(Duration::from_secs(60))
                    .redirect(reqwest::redirect::Policy::none())
                    .build()?,
                socket: Mutex::new(None),
                transfers: Mutex::new(AssetTransfers::default()),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            comfy_request,
            upload_image,
            fetch_asset,
            cancel_asset,
            download_asset,
            connect_socket,
            disconnect_socket,
            check_port,
            server_service,
            save_blob
        ])
        .run(tauri::generate_context!())
        .expect("could not start Comfy Studio");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_preserve_reverse_proxy_prefix() {
        assert_eq!(
            endpoint(
                "https://desktop.example/comfy",
                "/history?max_items=50",
                "GET"
            )
            .unwrap()
            .as_str(),
            "https://desktop.example/comfy/history?max_items=50"
        );
    }

    #[test]
    fn bridge_rejects_credentials_and_unrelated_routes() {
        assert!(server_url("https://user:secret@example.com").is_err());
        assert!(server_url("file:///tmp/server").is_err());
        assert!(endpoint("http://localhost:8188", "//evil.example", "GET").is_err());
        assert!(endpoint("http://localhost:8188", "/../admin", "GET").is_err());
        assert!(endpoint("http://localhost:8188", "/free", "POST").is_err());
        assert!(endpoint(
            "http://localhost:8188",
            "/userdata/workflows%2FAnima.json",
            "GET"
        )
        .is_ok());
        assert!(endpoint(
            "http://localhost:8188",
            "/userdata/workflows%2F..%2Fsecret.json",
            "GET"
        )
        .is_err());
        assert!(endpoint("http://localhost:8188", "/userdata/private.json", "GET").is_err());
    }

    #[test]
    fn user_data_is_limited_to_the_studio_folders() {
        let base = "http://localhost:8188";
        // Listing
        assert!(endpoint(base, "/userdata?dir=workflows&recurse=true", "GET").is_ok());
        assert!(endpoint(
            base,
            "/userdata?dir=comfy-studio%2Frecipes&recurse=true",
            "GET"
        )
        .is_ok());
        assert!(endpoint(base, "/userdata?dir=models", "GET").is_err());
        assert!(endpoint(base, "/userdata?dir=workflows%2F..%2F..", "GET").is_err());
        assert!(endpoint(base, "/userdata", "GET").is_err());
        // Reading and writing a recipe, with spaces and parentheses in the name
        let recipe = "/userdata/comfy-studio%2Frecipes%2FMy%20recipe%20(2).json";
        assert!(endpoint(base, recipe, "GET").is_ok());
        assert!(endpoint(base, &format!("{recipe}?overwrite=false"), "POST").is_ok());
        assert!(endpoint(
            base,
            "/userdata/workflows%2FSDXL.json?overwrite=true&full_info=true",
            "POST"
        )
        .is_ok());
        assert!(endpoint(
            base,
            "/userdata/comfy-studio%2Fbackups%2FSDXL-20261014.json",
            "POST"
        )
        .is_ok());
    }

    #[test]
    fn user_data_writes_reject_escapes_and_other_targets() {
        let base = "http://localhost:8188";
        for path in [
            "/userdata/workflows%2F..%2Fsettings.json",
            "/userdata/workflows%2F%2E%2E%2Fsettings.json",
            "/userdata/workflows%2F.hidden.json",
            "/userdata/workflows%2Fa%5Cb.json",
            "/userdata/workflows%2Fa.txt",
            "/userdata/workflows.json",
            "/userdata/workflows%2F",
            "/userdata/comfy.settings.json",
            "/userdata/other%2Ffile.json",
            "/userdata/workflows%2Fa&b.json",
            "/userdata/workflows%2Fa+b.json",
            "/userdata/workflows%2Fx.json%00",
        ] {
            assert!(endpoint(base, path, "POST").is_err(), "{path}");
            assert!(endpoint(base, path, "GET").is_err(), "{path}");
        }
        assert!(endpoint(base, "/userdata/workflows%2Fa.json?overwrite=maybe", "POST").is_err());
        assert!(endpoint(base, "/userdata/workflows%2Fa.json?dir=x", "POST").is_err());
        assert!(endpoint(base, "/userdata/workflows%2Fa.json", "DELETE").is_err());
        assert!(endpoint(base, "/userdata/workflows%2Fa.json/move/b.json", "POST").is_err());
    }

    #[test]
    fn user_data_rejects_ambiguous_queries_and_unsupported_methods() {
        let base = "http://localhost:8188";
        for path in [
            "/userdata?dir=private&dir=workflows",
            "/userdata?dir=workflows&dir=private",
            "/userdata?dir=workflows&recurse=true&recurse=false",
            "/userdata?dir=workflows&recurse=maybe",
            "/userdata?dir=workflows?ignored",
        ] {
            assert!(endpoint(base, path, "GET").is_err(), "{path}");
        }
        assert!(endpoint(
            base,
            "/userdata/workflows%2Fa.json?overwrite=false&overwrite=true",
            "POST"
        )
        .is_err());
        for method in ["DELETE", "PUT", "PATCH", "HEAD"] {
            assert!(endpoint(base, "/userdata/workflows%2Fa.json", method).is_err());
        }
        for path in ["/queue?x=#fragment", "/queue?x=\nvalue"] {
            assert!(endpoint(base, path, "GET").is_err(), "{path}");
        }
    }

    #[test]
    fn tag_list_is_read_only_and_exact() {
        let base = "http://localhost:8188";
        let route = "/autocomplete-plus/csv/danbooru/tags/base";
        assert!(endpoint(base, route, "GET").is_ok());
        assert!(endpoint(base, route, "POST").is_err());
        // The related-tags file is 100 MB and the studio does not use it.
        assert!(endpoint(
            base,
            "/autocomplete-plus/csv/danbooru/tags_cooccurrence/base",
            "GET"
        )
        .is_err());
        assert!(endpoint(base, "/autocomplete-plus/csv/force-check-updates", "POST").is_err());
        assert!(endpoint(base, "/autocomplete-plus/csv/e621/tags/base", "GET").is_err());
        assert!(endpoint(base, "/autocomplete-plus/csv", "GET").is_err());
    }

    #[test]
    fn helper_routes_are_exact_and_only_delete_generated_files() {
        let base = "http://localhost:8188";
        assert!(endpoint(base, "/comfy-studio/status", "GET").is_ok());
        assert!(endpoint(base, "/comfy-studio/delete", "POST").is_ok());
        // The delete route is write-only and neither route takes a query or a sibling path.
        assert!(endpoint(base, "/comfy-studio/delete", "GET").is_err());
        assert!(endpoint(base, "/comfy-studio/status", "POST").is_err());
        assert!(endpoint(base, "/comfy-studio/delete", "DELETE").is_err());
        assert!(endpoint(base, "/comfy-studio/delete?filename=a.png", "POST").is_err());
        assert!(endpoint(base, "/comfy-studio/status?x=1", "GET").is_err());
        assert!(endpoint(base, "/comfy-studio/delete/", "POST").is_err());
        assert!(endpoint(base, "/comfy-studio/other", "GET").is_err());
        assert!(endpoint(base, "/comfy-studio", "GET").is_err());
    }

    #[test]
    fn helper_delete_bodies_name_one_output_or_temp_file() {
        let ok = |body: Value| helper_delete_body(Some(&body));
        assert!(ok(
            json!({ "filename": "a_00001_.png", "subfolder": "ComfyStudio/Anima2", "type": "output", "prompt_id": "5b3c-9f" })
        ));
        assert!(ok(
            json!({ "filename": "a.png", "type": "temp", "prompt_id": "test-run" })
        ));
        assert!(ok(
            json!({ "filename": "a.png", "subfolder": "", "type": "temp", "prompt_id": "test-run" })
        ));
        assert!(!ok(json!({ "filename": "a.png", "type": "output" })));
        for mut body in [
            json!({ "filename": "a.png", "type": "input" }),
            json!({ "filename": "a.png", "type": "models" }),
            json!({ "filename": "a.png" }),
            json!({ "type": "output" }),
            json!({ "filename": "../a.png", "type": "output" }),
            json!({ "filename": "sub/a.png", "type": "output" }),
            json!({ "filename": ".hidden.png", "type": "output" }),
            json!({ "filename": "a\\b.png", "type": "output" }),
            json!({ "filename": "a.png", "subfolder": "..", "type": "output" }),
            json!({ "filename": "a.png", "subfolder": "a/../b", "type": "output" }),
            json!({ "filename": "a.png", "subfolder": "/etc", "type": "output" }),
            json!({ "filename": "a.png", "subfolder": 7, "type": "output" }),
            json!({ "filename": "a.png", "type": "output", "prompt_id": "x/../y" }),
            json!({ "filename": "a.png", "type": "output", "prompt_id": 3 }),
            json!({ "filename": "a.png", "type": "output", "extra": true }),
            json!(["a.png"]),
            Value::Null,
        ] {
            if let Some(map) = body.as_object_mut() {
                map.entry("prompt_id").or_insert(json!("test-run"));
            }
            assert!(!helper_delete_body(Some(&body)), "{body}");
        }
        assert!(!helper_delete_body(None));
    }

    #[test]
    fn service_control_runs_only_fixed_systemctl_commands() {
        assert_eq!(ssh_target(" kidsseeghosts "), Some("kidsseeghosts"));
        assert_eq!(
            ssh_target("me@gpu-box.tail.ts.net"),
            Some("me@gpu-box.tail.ts.net")
        );
        for target in [
            "",
            "-oProxyCommand=x",
            "me@-oProxyCommand=x",
            "a b",
            "a;b",
            "a@b@c",
            "a$(x)",
            "host:22",
            "a/b",
            "@host",
            "me@",
        ] {
            assert!(ssh_target(target).is_none(), "{target}");
        }
        assert_eq!(service_unit("comfyui.service"), Some("comfyui.service"));
        assert_eq!(
            service_unit("comfy@gpu0.service"),
            Some("comfy@gpu0.service")
        );
        for unit in [
            "", "-x", "a b", "a;b", "a|b", "a$x", "a`x`", "a\nb", "../a", "a&&b",
        ] {
            assert!(service_unit(unit).is_none(), "{unit:?}");
        }
        assert_eq!(
            service_command("status", "comfyui.service").unwrap(),
            "systemctl --user is-active comfyui.service"
        );
        assert_eq!(
            service_command("restart", "comfyui.service").unwrap(),
            "systemctl --user restart comfyui.service"
        );
        assert_eq!(
            service_ssh_args("gpu", "systemctl --user start comfyui.service"),
            [
                "-o",
                "BatchMode=yes",
                "-o",
                "StrictHostKeyChecking=yes",
                "-o",
                "ConnectTimeout=8",
                "gpu",
                "systemctl --user start comfyui.service",
            ]
        );
        for action in ["enable", "disable", "kill", "mask", "start; rm", ""] {
            assert!(
                service_command(action, "comfyui.service").is_none(),
                "{action}"
            );
        }
    }

    #[test]
    fn preview_decodes_protocol_header() {
        let data = [0, 0, 0, 1, 0, 0, 0, 2, 1, 2, 3];
        let event = preview_event(&data).unwrap();
        assert_eq!(event["data"]["url"], "data:image/png;base64,AQID");
        assert!(preview_event(&[0, 0, 0, 4, 0, 0, 0, 2]).is_none());
    }

    #[test]
    fn preview_decodes_metadata_without_trusting_its_mime_or_length() {
        let metadata = br#"{"image_type":"image/png","prompt_id":"test"}"#;
        let mut frame = 4u32.to_be_bytes().to_vec();
        frame.extend((metadata.len() as u32).to_be_bytes());
        frame.extend(metadata);
        frame.extend([1, 2, 3]);
        assert_eq!(
            preview_event(&frame).unwrap()["data"]["url"],
            "data:image/png;base64,AQID"
        );
        assert!(preview_event(&[0, 0, 0, 4, 255, 255, 255, 255]).is_none());
        let metadata = br#"{"image_type":"text/html"}"#;
        let mut frame = 4u32.to_be_bytes().to_vec();
        frame.extend((metadata.len() as u32).to_be_bytes());
        frame.extend(metadata);
        assert!(preview_event(&frame).is_none());
    }

    #[tokio::test]
    async fn websocket_handshake_has_a_deadline() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let connection =
            open_socket(&format!("ws://{address}/ws"), Duration::from_millis(30)).await;
        assert!(matches!(
            connection,
            Err(tokio_tungstenite::tungstenite::Error::Io(error))
                if error.kind() == std::io::ErrorKind::TimedOut
        ));
    }

    async fn test_response(raw: &'static [u8]) -> reqwest::Response {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            stream.write_all(raw).await.unwrap();
        });
        Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(format!("http://{address}/"))
            .send()
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn response_limits_check_declared_and_chunked_lengths() {
        let response = test_response(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello").await;
        assert!(limited_response_bytes(response, 4).await.is_err());
        let response = test_response(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nhel\r\n2\r\nlo\r\n0\r\n\r\n",
        ).await;
        assert!(limited_response_bytes(response, 4).await.is_err());
        let response = test_response(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello").await;
        assert_eq!(limited_response_bytes(response, 5).await.unwrap(), b"hello");
    }

    #[test]
    fn asset_cancellation_is_safe_before_registration_and_cleans_active_entries() {
        let transfers = Mutex::new(AssetTransfers::default());
        transfers.lock().unwrap().cancel("before-start").unwrap();
        assert!(
            matches!(transfers.lock().unwrap().begin("before-start"), Err(error) if error == ASSET_CANCELLED)
        );
        assert!(transfers.lock().unwrap().cancelled.is_empty());
        {
            let _registration = transfers.lock().unwrap().begin("active").unwrap();
            let _guard = AssetTransferGuard {
                transfers: &transfers,
                id: "active",
            };
            assert!(transfers.lock().unwrap().active.contains_key("active"));
        }
        assert!(transfers.lock().unwrap().active.is_empty());
    }

    #[tokio::test]
    async fn cancelling_an_active_asset_aborts_its_future() {
        let mut transfers = AssetTransfers::default();
        let registration = transfers.begin("active").unwrap();
        transfers.cancel("active").unwrap();
        assert!(Abortable::new(std::future::pending::<()>(), registration)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn cancelling_an_asset_drops_the_upstream_http_body() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (started, received) = tokio::sync::oneshot::channel();
        let upstream = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut bytes = [0u8; 1024];
            while !request.windows(4).any(|end| end == b"\r\n\r\n") {
                let size = socket.read(&mut bytes).await.unwrap();
                assert_ne!(size, 0);
                request.extend_from_slice(&bytes[..size]);
            }
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nx")
                .await
                .unwrap();
            started.send(()).unwrap();
            socket.read(&mut bytes).await
        });
        let client = Client::builder().no_proxy().build().unwrap();
        let asset = Asset {
            filename: "test.png".into(),
            subfolder: String::new(),
            kind: "output".into(),
        };
        let mut transfers = AssetTransfers::default();
        let registration = transfers.begin("network-transfer").unwrap();
        let server = format!("http://{address}");
        {
            let transfer = Abortable::new(asset_bytes(&client, &server, &asset), registration);
            tokio::pin!(transfer);
            tokio::select! {
                _ = received => {}
                _ = &mut transfer => panic!("The incomplete transfer should still be pending"),
            }
            transfers.cancel("network-transfer").unwrap();
            assert!(transfer.await.is_err());
        }
        let closed = tokio::time::timeout(Duration::from_secs(1), upstream)
            .await
            .unwrap()
            .unwrap();
        assert!(match closed {
            Ok(bytes) => bytes == 0,
            Err(error) => matches!(
                error.kind(),
                std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
            ),
        });
    }

    #[test]
    fn cancellation_tombstones_are_bounded_and_fail_closed_without_eviction() {
        let mut transfers = AssetTransfers::default();
        for id in 0..=MAX_PENDING_CANCELLATIONS {
            transfers.cancel(&format!("transfer-{id}")).unwrap();
        }
        assert_eq!(transfers.cancelled.len(), MAX_PENDING_CANCELLATIONS);
        assert!(transfers.exhausted);
        assert!(transfers.begin("new-transfer").is_err());
        assert!(matches!(transfers.begin("transfer-0"), Err(error) if error == ASSET_CANCELLED));
    }

    #[tokio::test]
    async fn media_limits_report_download_guidance_for_declared_and_chunked_responses() {
        let response = test_response(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello").await;
        assert_eq!(
            response_bytes(response, 4, ASSET_TOO_LARGE)
                .await
                .unwrap_err(),
            ASSET_TOO_LARGE
        );
        let response = test_response(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nhel\r\n2\r\nlo\r\n0\r\n\r\n",
        ).await;
        assert_eq!(
            response_bytes(response, 4, ASSET_TOO_LARGE)
                .await
                .unwrap_err(),
            ASSET_TOO_LARGE
        );
    }

    #[tokio::test]
    async fn downloads_replace_selected_files_only_after_complete_response() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("original.png");
        tokio::fs::write(&path, b"keep existing").await.unwrap();
        let incomplete = test_response(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nshort").await;
        assert!(stream_response_to_path(incomplete, path.clone())
            .await
            .is_err());
        assert_eq!(tokio::fs::read(&path).await.unwrap(), b"keep existing");
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
        let complete = test_response(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello").await;
        stream_response_to_path(complete, path.clone())
            .await
            .unwrap();
        assert_eq!(tokio::fs::read(&path).await.unwrap(), b"hello");
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn raw_cached_save_accepts_binary_only_and_caps_body_size_before_picker() {
        let body = tauri::ipc::InvokeBody::Raw(vec![1, 2, 3, 4]);
        let (bytes, filename) = save_blob_input(&body, None, 4).unwrap();
        assert_eq!(bytes, &[1, 2, 3, 4]);
        assert_eq!(filename, "comfy-output.png");
        assert!(save_blob_input(&body, None, 3)
            .unwrap_err()
            .contains("too large"));
        assert!(save_blob_input(&tauri::ipc::InvokeBody::Json(json!([1, 2, 3])), None, 4).is_err());
    }

    #[test]
    fn raw_cached_save_sanitizes_percent_encoded_filename_headers() {
        let body = tauri::ipc::InvokeBody::Raw(vec![1]);
        for (header, expected) in [
            ("..%2F..%2Fevil%0D%0A%22name.png", "evilname.png"),
            ("C%3A%5Csecret%5Creference.png", "reference.png"),
            ("%E7%8C%AB%20image.png", "猫 image.png"),
            ("..", "comfy-output.png"),
        ] {
            assert_eq!(save_blob_input(&body, Some(header), 4).unwrap().1, expected);
        }
        for header in ["bad%", "%FF"] {
            assert!(save_blob_input(&body, Some(header), 4).is_err());
        }
        assert!(save_blob_input(&body, Some(&"x".repeat(3073)), 4).is_err());
    }

    #[tokio::test]
    async fn raw_cached_save_stages_then_replaces_and_cleans_failed_persist() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("cached.png");
        tokio::fs::write(&path, b"existing").await.unwrap();
        save_blob_to_path(b"replacement", path.clone())
            .await
            .unwrap();
        assert_eq!(tokio::fs::read(&path).await.unwrap(), b"replacement");
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
        let invalid_target = directory.path().join("folder.png");
        tokio::fs::create_dir(&invalid_target).await.unwrap();
        assert!(
            save_blob_to_path(b"do not replace a directory", invalid_target.clone())
                .await
                .is_err()
        );
        assert!(invalid_target.is_dir());
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 2);
    }
}
