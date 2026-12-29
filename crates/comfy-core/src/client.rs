use crate::types::{Asset, ConnectionState, SocketEvent};
use futures_util::{
    SinkExt, StreamExt,
    future::{AbortHandle, AbortRegistration, Abortable},
};
use reqwest::{Client, Method, multipart};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
    time::Duration,
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};
use url::Url;

pub const USER_DIRS: [&str; 2] = ["workflows", "comfy-studio"];
pub const MAX_JSON_REQUEST_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_JSON_RESPONSE_BYTES: usize = 64 * 1024 * 1024;
/// A server with many custom nodes and model folders can send a node list far bigger
/// than any other answer.
pub const MAX_OBJECT_INFO_BYTES: usize = 384 * 1024 * 1024;
pub const MAX_UPLOAD_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_ASSET_BYTES: usize = 128 * 1024 * 1024;
pub const ASSET_TOO_LARGE: &str =
    "This original is too large to display (128 MiB maximum). Use Download original to save it.";
pub const ASSET_CANCELLED: &str = "Asset transfer cancelled.";
pub const TAG_CSV_ROUTE: &str = "/autocomplete-plus/csv/danbooru/tags/base";
pub const HELPER_STATUS_ROUTE: &str = "/comfy-studio/status";
pub const HELPER_DELETE_ROUTE: &str = "/comfy-studio/delete";

const MAX_PENDING_CANCELLATIONS: usize = 1024;

#[derive(Default)]
pub struct AssetTransfers {
    active: HashMap<String, AbortHandle>,
    cancelled: HashSet<String>,
    exhausted: bool,
}

impl AssetTransfers {
    pub fn valid_id(id: &str) -> bool {
        !id.is_empty()
            && id.len() <= 64
            && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    }

    pub fn begin(&mut self, id: &str) -> Result<AbortRegistration, String> {
        if !Self::valid_id(id) {
            return Err("Invalid asset transfer id.".into());
        }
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

    pub fn cancel(&mut self, id: &str) -> Result<(), String> {
        if !Self::valid_id(id) {
            return Err("Invalid asset transfer id.".into());
        }
        if let Some(handle) = self.active.get(id) {
            handle.abort();
        } else if !self.exhausted {
            if self.cancelled.len() >= MAX_PENDING_CANCELLATIONS {
                self.exhausted = true;
            } else {
                self.cancelled.insert(id.to_string());
            }
        }
        Ok(())
    }

    pub fn finish(&mut self, id: &str) {
        self.active.remove(id);
    }
}

pub fn server_url(value: &str) -> Result<Url, String> {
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

pub fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = value.get(index + 1..index + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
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

pub fn user_file(route: &str) -> Option<String> {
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

fn user_write_query(path: &str) -> bool {
    let mut keys = HashSet::new();
    query_pairs(path).iter().all(|(key, value)| {
        keys.insert(key.clone())
            && matches!(key.as_str(), "overwrite" | "full_info")
            && matches!(value.as_str(), "true" | "false")
    })
}

pub fn helper_delete_body(body: Option<&Value>) -> bool {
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

/// Strictly allowlisted ComfyUI endpoint builder (`AGENTS.md` network rules).
pub fn endpoint(base: &str, path: &str, method: &str) -> Result<Url, String> {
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

pub fn decode_preview_frame(bytes: &[u8]) -> Option<(String, Vec<u8>)> {
    if bytes.len() < 8 {
        return None;
    }
    let event = u32::from_be_bytes(bytes[..4].try_into().ok()?);
    if event == 1 {
        let format = u32::from_be_bytes(bytes[4..8].try_into().ok()?);
        let mime = match format {
            1 => "image/jpeg",
            2 => "image/png",
            _ => return None,
        };
        Some((mime.to_string(), bytes[8..].to_vec()))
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
        Some((mime.to_string(), bytes[8 + length..].to_vec()))
    } else {
        None
    }
}

pub fn ssh_target(value: &str) -> Option<&str> {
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

pub fn service_unit(value: &str) -> Option<&str> {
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

pub fn service_command(action: &str, unit: &str) -> Option<String> {
    match action {
        "status" => Some(format!("systemctl --user is-active {unit}")),
        "start" | "stop" | "restart" => Some(format!("systemctl --user {action} {unit}")),
        _ => None,
    }
}

pub fn service_ssh_args<'a>(target: &'a str, command: &'a str) -> [&'a str; 8] {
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

pub const WINDOWS_COMFYUI_SERVICE: &str = "windows-comfyui";
const WINDOWS_CONTROLLER: &str = r"C:\ProgramData\ComfyStudio\comfyui-control.cmd";
const WINDOWS_SERVICE_PROTOCOL: &str = "comfy-studio-windows-v1 ";

pub fn is_managed_windows_service(service: &str) -> bool {
    service.trim().eq_ignore_ascii_case(WINDOWS_COMFYUI_SERVICE)
}

fn windows_service_args(action: &str) -> Option<[&str; 4]> {
    match action {
        "status" | "start" | "stop" | "restart" => Some(["/d", "/c", WINDOWS_CONTROLLER, action]),
        _ => None,
    }
}

fn windows_service_state(success: bool, stdout: &str, stderr: &str) -> Result<String, String> {
    if success {
        if let Some(state) = stdout.trim().strip_prefix(WINDOWS_SERVICE_PROTOCOL)
            && matches!(state, "active" | "inactive" | "activating")
        {
            return Ok(state.into());
        }
        return Err("The Windows ComfyUI controller returned an unexpected response.".into());
    }
    if let Some(message) = stderr
        .lines()
        .find_map(|line| line.strip_prefix(WINDOWS_SERVICE_PROTOCOL))
    {
        return Err(message.into());
    }
    let detail = if stderr.is_empty() { stdout } else { stderr };
    Err(format!(
        "Could not run the Windows ComfyUI controller at {WINDOWS_CONTROLLER}. {detail}"
    )
    .trim_end()
    .to_owned())
}

pub enum ServiceOutcome {
    State(String),
    Launched(LocalLaunch),
}

pub struct LocalLaunch {
    child: tokio::process::Child,
    log: std::path::PathBuf,
}

impl LocalLaunch {
    /// Launchers can hand off to another process and exit successfully. Only a nonzero
    /// exit is a startup failure; the caller still checks whether the server is ready.
    pub async fn startup_error(mut self, window: Duration) -> Option<String> {
        let exit = tokio::time::timeout(window, self.child.wait()).await.ok()?;
        let problem = match exit {
            Ok(status) if status.success() => return None,
            Ok(status) => format!("The ComfyUI launcher exited with {status}."),
            Err(err) => format!("Could not read the ComfyUI launcher exit status: {err}."),
        };
        Some(format!("{problem} See {}.", self.log.display()))
    }
}

pub async fn server_service(
    server: &str,
    ssh: &str,
    service: &str,
    action: &str,
) -> Result<ServiceOutcome, String> {
    let local = ssh.trim().eq_ignore_ascii_case("local");
    let windows = is_managed_windows_service(service);
    if local && !windows {
        let port = server_url(server)?
            .port_or_known_default()
            .ok_or("Missing server port.")?;
        return local_service(service, port, action).await;
    }
    let target = ssh_target(ssh).ok_or("Enter an SSH host such as myserver or user@myserver.")?;
    let (mut child, program) = if windows {
        let args = windows_service_args(action).ok_or("This service action is not supported.")?;
        if local {
            if !cfg!(windows) {
                return Err(
                    "Local Windows ComfyUI control requires Windows. Enter an SSH host.".into(),
                );
            }
            let mut cmd = tokio::process::Command::new("cmd.exe");
            cmd.args(args);
            #[cfg(windows)]
            cmd.creation_flags(0x0800_0000);
            (cmd, "cmd.exe")
        } else {
            let command = format!("cmd.exe {}", args.join(" "));
            let mut cmd = tokio::process::Command::new("ssh");
            cmd.args(service_ssh_args(target, &command));
            (cmd, "ssh")
        }
    } else {
        let unit =
            service_unit(service).ok_or("Enter a systemd service name such as comfyui.service.")?;
        let command = service_command(action, unit).ok_or("This service action is not supported.")?;
        let mut cmd = tokio::process::Command::new("ssh");
        cmd.args(service_ssh_args(target, &command));
        (cmd, "ssh")
    };
    child
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(120), child.output())
        .await
        .map_err(|_| "The server did not answer in time.".to_string())?
        .map_err(|_| format!("Could not run {program} on this machine."))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !local && output.status.code() == Some(255) {
        return Err(if stderr.contains("Host key verification failed") {
            format!(
                "SSH could not verify {target}'s host key. Connect once with ssh {target} in Terminal and check the key. The studio will not bypass it."
            )
        } else if stderr.contains("Permission denied") {
            format!(
                "SSH login to {target} was refused. The studio uses your SSH keys and will not retry."
            )
        } else {
            format!("Cannot reach {target} over SSH. {stderr}")
                .trim()
                .to_string()
        });
    }
    if windows {
        return windows_service_state(output.status.success(), &stdout, &stderr)
            .map(ServiceOutcome::State);
    }
    if action == "status" && !stdout.is_empty() {
        return Ok(ServiceOutcome::State(
            stdout.lines().next().unwrap_or("unknown").to_string(),
        ));
    }
    if !output.status.success() {
        return Err(if stderr.is_empty() {
            format!("systemctl {action} failed.")
        } else {
            stderr
        });
    }
    Ok(ServiceOutcome::State(action.to_string()))
}

#[cfg(windows)]
fn local_launcher(value: &str) -> Option<std::path::PathBuf> {
    let path = std::path::PathBuf::from(value.trim().trim_matches('"'));
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let quote_free = !path
        .to_string_lossy()
        .contains(['"', '%', '^', '&', '|', '<', '>']);
    (path.is_absolute() && matches!(ext.as_str(), "bat" | "cmd") && quote_free && path.is_file())
        .then_some(path)
}

#[cfg(windows)]
async fn check_or_stop_local_comfy(
    dir: &std::path::Path,
    port: u16,
    stop: bool,
) -> Result<String, String> {
    const SCRIPT: &str = include_str!("local_comfy.ps1");
    let mut cmd = tokio::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("COMFY_STUDIO_DIR", dir)
        .env("COMFY_STUDIO_PORT", port.to_string())
        .env("COMFY_STUDIO_KILL", if stop { "1" } else { "0" })
        .stdin(std::process::Stdio::null())
        .creation_flags(0x0800_0000)
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(30), cmd.output())
        .await
        .map_err(|_| "Windows did not answer in time.".to_string())?
        .map_err(|_| "Could not run PowerShell.".to_string())?;
    if !output.status.success() {
        return Err(format!(
            "Could not check ComfyUI on port {port}. {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    match String::from_utf8_lossy(&output.stdout).trim() {
        state @ ("active" | "activating" | "inactive") => Ok(state.into()),
        _ => Err("Could not read the ComfyUI process list.".into()),
    }
}

#[cfg(windows)]
fn spawn_local_launcher(
    launcher: &std::path::Path,
    dir: &std::path::Path,
) -> Result<LocalLaunch, String> {
    use std::os::windows::process::CommandExt;
    let log = dir.join("comfyui-studio.log");
    // cmd's >> redirection locks out other launchers in the same folder.
    let stdout = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)
        .map_err(|e| format!("Could not open {}: {e}", log.display()))?;
    let stderr = stdout
        .try_clone()
        .map_err(|e| format!("Could not share {}: {e}", log.display()))?;
    let mut cmd = std::process::Command::new("cmd");
    cmd.raw_arg(format!("/d /c \"\"{}\"\"", launcher.display()))
        .current_dir(dir)
        // Redirected Python output otherwise uses the Windows ANSI code page.
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(std::process::Stdio::null())
        .stdout(stdout)
        .stderr(stderr)
        .creation_flags(0x0800_0000 | 0x0000_0200);
    // Dropping the wait handle must not stop the server.
    let child = tokio::process::Command::from(cmd)
        .spawn()
        .map_err(|e| format!("Could not start the launcher: {e}"))?;
    Ok(LocalLaunch { child, log })
}

#[cfg(windows)]
async fn local_service(service: &str, port: u16, action: &str) -> Result<ServiceOutcome, String> {
    let launcher = local_launcher(service).ok_or(
        "Enter the full path of your ComfyUI launcher, such as D:\\AiStack\\ComfyUI\\run_comfyui.bat.",
    )?;
    let dir = launcher.parent().ok_or("The launcher has no folder.")?;
    let stop = matches!(action, "stop" | "restart");
    let state = check_or_stop_local_comfy(dir, port, stop).await?;
    match action {
        "status" => Ok(ServiceOutcome::State(state)),
        "start" if state != "inactive" => Ok(ServiceOutcome::State(state)),
        "start" | "restart" => {
            if state == "active" {
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            spawn_local_launcher(&launcher, dir).map(ServiceOutcome::Launched)
        }
        "stop" => Ok(ServiceOutcome::State(action.to_string())),
        _ => Err("This service action is not supported.".into()),
    }
}

#[cfg(not(windows))]
async fn local_service(
    _service: &str,
    _port: u16,
    _action: &str,
) -> Result<ServiceOutcome, String> {
    Err("A local service is only supported on Windows. Use an SSH host instead.".into())
}

pub async fn check_port(server: &str) -> Result<bool, String> {
    let url = server_url(server)?;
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
    let initial_cap = response
        .content_length()
        .map_or(0, |length| (length as usize).min(limit));
    let mut bytes = Vec::with_capacity(initial_cap);
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if chunk.len() > limit.saturating_sub(bytes.len()) {
            return Err(too_large.into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn json_response(response: reqwest::Response, limit: usize) -> Result<Value, String> {
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(format!(
            "Authentication denied ({status}). Check your server's access policy; the studio will not retry."
        ));
    }
    let bytes = response_bytes(
        response,
        limit,
        "ComfyUI returned a response that is too large.",
    )
    .await?;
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

pub struct ComfyClient {
    http: Client,
    transfers: Mutex<AssetTransfers>,
}

impl ComfyClient {
    pub fn new() -> Result<Self, String> {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            http,
            transfers: Mutex::new(AssetTransfers::default()),
        })
    }

    pub async fn request_json(
        &self,
        server: &str,
        path: &str,
        method: &str,
        body: Option<&Value>,
    ) -> Result<Value, String> {
        let url = endpoint(server, path, method)?;
        if method == "POST" && path == HELPER_DELETE_ROUTE && !helper_delete_body(body) {
            return Err("The studio can only delete one output or temp file at a time.".into());
        }
        let bytes = body
            .map(serde_json::to_vec)
            .transpose()
            .map_err(|e| e.to_string())?;
        if bytes
            .as_ref()
            .is_some_and(|b| b.len() > MAX_JSON_REQUEST_BYTES)
        {
            return Err(
                "This JSON request is too large to send to the server (8 MiB maximum).".into(),
            );
        }
        let mut req = self.http.request(
            Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?,
            url,
        );
        if let Some(bytes) = bytes {
            req = req
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(bytes);
        }
        if path == "/object_info" {
            req = req.timeout(Duration::from_secs(180));
        }
        let resp = req.send().await.map_err(|_| {
            "Cannot reach ComfyUI. Check that the server is running and reachable.".to_string()
        })?;
        let limit = if path == "/object_info" {
            MAX_OBJECT_INFO_BYTES
        } else {
            MAX_JSON_RESPONSE_BYTES
        };
        json_response(resp, limit).await
    }

    pub async fn fetch_text(&self, server: &str, path: &str) -> Result<Option<String>, String> {
        let url = endpoint(server, path, "GET")?;
        let resp = self.http.get(url).send().await.map_err(|e| e.to_string())?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !resp.status().is_success() {
            return Err(format!("Server returned {}", resp.status()));
        }
        let bytes = response_bytes(resp, MAX_JSON_RESPONSE_BYTES, "Tag CSV is too large.").await?;
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }

    pub async fn upload_image(
        &self,
        server: &str,
        filename: String,
        mime: &str,
        bytes: Vec<u8>,
        subfolder: Option<&str>,
    ) -> Result<Value, String> {
        if subfolder.is_some_and(|s| s != INPUT_SUBFOLDER) {
            return Err("Invalid input subfolder.".into());
        }
        if bytes.len() > MAX_UPLOAD_BYTES {
            return Err("This reference image is too large to upload (64 MiB maximum).".into());
        }
        let part = multipart::Part::bytes(bytes)
            .file_name(filename)
            .mime_str(mime)
            .map_err(|e| e.to_string())?;
        let form = multipart::Form::new()
            .part("image", part)
            .text("type", "input");
        let form = if subfolder.is_some() {
            form.text("subfolder", INPUT_SUBFOLDER)
        } else {
            form
        };
        let resp = self
            .http
            .post(endpoint(server, "/upload/image", "POST")?)
            .multipart(form)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        json_response(resp, MAX_JSON_RESPONSE_BYTES).await
    }

    pub fn asset_url(server: &str, asset: &Asset) -> Result<Url, String> {
        let mut url = endpoint(server, "/view", "GET")?;
        url.query_pairs_mut()
            .append_pair("filename", &asset.filename)
            .append_pair("subfolder", &asset.subfolder)
            .append_pair("type", &asset.kind);
        Ok(url)
    }

    pub async fn fetch_asset(
        &self,
        server: &str,
        asset: &Asset,
        transfer_id: &str,
    ) -> Result<Vec<u8>, String> {
        let registration = self
            .transfers
            .lock()
            .map_err(|e| e.to_string())?
            .begin(transfer_id)?;
        let url = Self::asset_url(server, asset)?;
        let fut = async {
            let resp = self
                .http
                .get(url)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if resp.status() == reqwest::StatusCode::NOT_FOUND {
                return Err("Asset not found (404).".into());
            }
            let resp = resp
                .error_for_status()
                .map_err(|e| e.to_string())?;
            response_bytes(resp, MAX_ASSET_BYTES, ASSET_TOO_LARGE).await
        };
        let res = Abortable::new(fut, registration).await;
        if let Ok(mut guard) = self.transfers.lock() {
            guard.finish(transfer_id);
        }
        res.map_err(|_| ASSET_CANCELLED.to_string())?
    }

    pub fn cancel_asset(&self, transfer_id: &str) -> Result<(), String> {
        self.transfers
            .lock()
            .map_err(|e| e.to_string())?
            .cancel(transfer_id)
    }

    /// Removes queued runs that have not started yet. `prompt_ids` are sent as
    /// `{"delete": [...]}` to `/queue`, which is already allowlisted.
    pub async fn delete_queue_items(
        &self,
        server: &str,
        prompt_ids: &[String],
    ) -> Result<(), String> {
        self.request_json(
            server,
            "/queue",
            "POST",
            Some(&json!({ "delete": prompt_ids })),
        )
        .await
        .map(|_| ())
    }
}

/// The log a local Windows launcher writes next to its `.bat`/`.cmd` file
/// (`<launcher dir>/comfyui-studio.log`, matching `spawn_local_launcher`).
/// Returns `None` for SSH units or paths that are not local launchers.
#[cfg(windows)]
pub fn local_launcher_log_path(service: &str) -> Option<std::path::PathBuf> {
    local_launcher(service).map(|launcher| {
        launcher
            .parent()
            .map(|dir| dir.join("comfyui-studio.log"))
            .unwrap_or_else(|| std::path::PathBuf::from("comfyui-studio.log"))
    })
}

#[cfg(not(windows))]
pub fn local_launcher_log_path(_service: &str) -> Option<std::path::PathBuf> {
    None
}

/// The last `max_lines` lines of the local launcher log, for the Server page Logs
/// panel. Errors explain what went wrong in plain language.
pub fn read_local_launcher_log_tail(
    service: &str,
    max_lines: usize,
) -> Result<Vec<String>, String> {
    use std::io::BufRead;
    let Some(path) = local_launcher_log_path(service) else {
        return Err("No local ComfyUI launcher is configured.".into());
    };
    let file = std::fs::File::open(&path)
        .map_err(|e| format!("Could not read the launcher log at {}: {e}", path.display()))?;
    let keep = max_lines.max(1);
    let mut tail = std::collections::VecDeque::with_capacity(keep);
    for line in std::io::BufReader::new(file).lines() {
        let line = line
            .map_err(|e| format!("Could not read the launcher log at {}: {e}", path.display()))?;
        if tail.len() == keep {
            tail.pop_front();
        }
        tail.push_back(line.trim_end_matches('\r').to_string());
    }
    Ok(tail.into_iter().collect())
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

fn parse_text_socket_event(raw: &str) -> Option<SocketEvent> {
    let val: Value = serde_json::from_str(raw).ok()?;
    let kind = val.get("type")?.as_str()?;
    let data = val.get("data");
    match kind {
        "execution_start" => {
            let prompt_id = data?.get("prompt_id")?.as_str()?.to_string();
            Some(SocketEvent::ExecutionStart { prompt_id })
        }
        "executing" => {
            let prompt_id = data
                .and_then(|d| d.get("prompt_id"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let node_id = data
                .and_then(|d| d.get("node"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            Some(SocketEvent::Executing { prompt_id, node_id })
        }
        "progress" => {
            let value = data?.get("value")?.as_u64()? as u32;
            let max = data?.get("max")?.as_u64()? as u32;
            let node_id = data
                .and_then(|d| d.get("node"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let prompt_id = data
                .and_then(|d| d.get("prompt_id"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            Some(SocketEvent::Progress {
                value,
                max,
                node_id,
                prompt_id,
            })
        }
        "execution_success" => {
            let prompt_id = data
                .and_then(|d| d.get("prompt_id"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            Some(SocketEvent::ExecutionSuccess { prompt_id })
        }
        "execution_error" => {
            let prompt_id = data
                .and_then(|d| d.get("prompt_id"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let node_id = data
                .and_then(|d| d.get("node_id"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let text = |key: &str| {
                data.and_then(|d| d.get(key))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
            };
            let message = text("exception_message")
                .unwrap_or_else(|| "ComfyUI gave no reason.".to_string());
            Some(SocketEvent::ExecutionError {
                prompt_id,
                node_id,
                node_type: text("node_type"),
                exception_type: text("exception_type"),
                message,
            })
        }
        "execution_interrupted" => {
            let prompt_id = data
                .and_then(|d| d.get("prompt_id"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            Some(SocketEvent::ExecutionInterrupted { prompt_id })
        }
        "status" => match data.and_then(|d| d["sid"].as_str()) {
            Some(sid) if !sid.is_empty() => Some(SocketEvent::Session(sid.to_owned())),
            _ => Some(SocketEvent::StatusChanged),
        },
        "executed" => Some(SocketEvent::StatusChanged),
        _ => None,
    }
}

const SOCKET_PING_EVERY: Duration = Duration::from_secs(15);
const SOCKET_SILENCE_LIMIT: Duration = Duration::from_secs(45);

pub fn spawn_socket_listener(
    runtime: &tokio::runtime::Handle,
    server: &str,
    client_id: &str,
    mut on_event: impl FnMut(SocketEvent) + Send + 'static,
) -> Result<tokio::task::JoinHandle<()>, String> {
    let mut url = server_url(server)?.join("ws").map_err(|e| e.to_string())?;
    let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
    url.set_scheme(scheme)
        .map_err(|_| "Invalid WebSocket URL.")?;
    url.query_pairs_mut().append_pair("clientId", client_id);

    Ok(runtime.spawn(async move {
        let mut delay = 1u64;
        let mut was_connected = false;
        let mut reported_connecting = false;
        loop {
            match open_socket(url.as_str(), Duration::from_secs(5)).await {
                Ok(mut stream) => {
                    delay = 1;
                    was_connected = true;
                    reported_connecting = false;
                    on_event(SocketEvent::Connection {
                        state: ConnectionState::Connected,
                        message: None,
                    });
                    // A socket that silently dies (sleep, Wi-Fi change, a proxy dropping
                    // idle connections) never yields an error, so ping every 15 s and
                    // treat 45 s with nothing at all as a lost connection.
                    let mut ping = tokio::time::interval(SOCKET_PING_EVERY);
                    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                    ping.tick().await;
                    let mut last_heard = tokio::time::Instant::now();
                    loop {
                        let message = tokio::select! {
                            message = stream.next() => message,
                            _ = ping.tick() => {
                                if last_heard.elapsed() >= SOCKET_SILENCE_LIMIT
                                    || stream.send(Message::Ping(Vec::new().into())).await.is_err()
                                {
                                    break;
                                }
                                continue;
                            }
                        };
                        let Some(message) = message else { break };
                        last_heard = tokio::time::Instant::now();
                        match message {
                            Ok(Message::Text(text)) => {
                                if let Some(ev) = parse_text_socket_event(&text) {
                                    on_event(ev);
                                }
                            }
                            Ok(Message::Binary(bytes)) => {
                                if let Some((mime, img_bytes)) = decode_preview_frame(&bytes) {
                                    on_event(SocketEvent::Preview {
                                        mime,
                                        bytes: img_bytes,
                                    });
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
                    on_event(SocketEvent::Connection {
                        state: ConnectionState::Denied,
                        message: Some(
                            "Authentication denied. Check the server access policy.".into(),
                        ),
                    });
                    break;
                }
                Err(_) => {}
            }
            if was_connected || !reported_connecting {
                was_connected = false;
                reported_connecting = true;
                on_event(SocketEvent::Connection {
                    state: ConnectionState::Connecting,
                    message: None,
                });
            }
            tokio::time::sleep(Duration::from_secs(delay)).await;
            delay = (delay * 2).min(15);
        }
    }))
}

// Desktop update feed on GitHub Releases. Read-only, unauthenticated and HTTPS only: the
// app sends no token, so the release repository must be public.
pub const GITHUB_API_HOST: &str = "api.github.com";
pub const GITHUB_HOST: &str = "github.com";
/// Hosts GitHub redirects release downloads to. Nothing else is followed.
pub const GITHUB_ASSET_HOSTS: [&str; 2] = [
    "release-assets.githubusercontent.com",
    "objects.githubusercontent.com",
];
pub const MAX_RELEASE_JSON_BYTES: usize = 1024 * 1024;
const GITHUB_USER_AGENT: &str = "comfy-studio-updater";
const MAX_ASSET_REDIRECTS: usize = 3;

fn github_part(value: &str, max: usize, extra: &[u8]) -> bool {
    !value.is_empty()
        && value.len() <= max
        && !value.starts_with('.')
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || extra.contains(&b))
}

/// Validates an `owner/name` repository slug.
pub fn github_repo(slug: &str) -> Option<(&str, &str)> {
    let (owner, name) = slug.split_once('/')?;
    (github_part(owner, 39, b"") && github_part(name, 100, b"_.")).then_some((owner, name))
}

/// Release tags and asset names the updater may request.
pub fn github_release_name(value: &str) -> bool {
    github_part(value, 128, b"_.+")
}

pub fn github_latest_release_url(repo: &str) -> Result<Url, String> {
    let (owner, name) = github_repo(repo).ok_or("The update repository name is invalid.")?;
    Url::parse(&format!(
        "https://{GITHUB_API_HOST}/repos/{owner}/{name}/releases/latest"
    ))
    .map_err(|e| e.to_string())
}

/// The only asset URL the updater downloads: the release's own `browser_download_url`,
/// which must match this exact shape for the configured repository.
pub fn github_asset_url(repo: &str, tag: &str, asset: &str, offered: &str) -> Result<Url, String> {
    let (owner, name) = github_repo(repo).ok_or("The update repository name is invalid.")?;
    if !github_release_name(tag) || !github_release_name(asset) {
        return Err("The release lists an invalid asset name.".into());
    }
    let expected = format!("https://{GITHUB_HOST}/{owner}/{name}/releases/download/{tag}/{asset}");
    if offered != expected {
        return Err("The release lists an asset outside the update repository.".into());
    }
    Url::parse(&expected).map_err(|e| e.to_string())
}

/// Redirect targets for a release download: GitHub's asset storage over HTTPS only.
pub fn github_redirect_allowed(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url
            .host_str()
            .is_some_and(|host| GITHUB_ASSET_HOSTS.contains(&host))
}

fn github_status_error(status: reqwest::StatusCode) -> String {
    match status.as_u16() {
        404 => "No public release was found. The repository may be private or have no releases."
            .into(),
        403 | 429 => "GitHub is limiting requests. Try again later.".into(),
        _ => format!("GitHub returned {status}."),
    }
}

pub struct GithubReleaseClient {
    api: Client,
    assets: Client,
}

impl GithubReleaseClient {
    pub fn new() -> Result<Self, String> {
        let api = Client::builder()
            .user_agent(GITHUB_USER_AGENT)
            .https_only(true)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| e.to_string())?;
        let assets = Client::builder()
            .user_agent(GITHUB_USER_AGENT)
            .https_only(true)
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() <= MAX_ASSET_REDIRECTS
                    && github_redirect_allowed(attempt.url())
                {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self { api, assets })
    }

    /// `GET /repos/{repo}/releases/latest`: the newest published, non-prerelease release.
    pub async fn latest_release(&self, repo: &str) -> Result<Value, String> {
        let url = github_latest_release_url(repo)?;
        let response = self
            .api
            .get(url)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
            .map_err(|_| "Cannot reach GitHub. Check your internet connection.".to_string())?;
        if !response.status().is_success() {
            return Err(github_status_error(response.status()));
        }
        let bytes = response_bytes(
            response,
            MAX_RELEASE_JSON_BYTES,
            "GitHub returned a release that is too large.",
        )
        .await?;
        serde_json::from_slice(&bytes).map_err(|_| "GitHub returned an invalid release.".into())
    }

    /// Streams one release asset into `out`, refusing more than `limit` bytes.
    pub async fn download_asset<W: std::io::Write + ?Sized>(
        &self,
        repo: &str,
        tag: &str,
        asset: &str,
        offered: &str,
        limit: u64,
        out: &mut W,
    ) -> Result<u64, String> {
        let url = github_asset_url(repo, tag, asset, offered)?;
        let too_large = || format!("{asset} is larger than the release says.");
        let mut response = self
            .assets
            .get(url)
            .header(reqwest::header::ACCEPT, "application/octet-stream")
            .send()
            .await
            .map_err(|_| "Cannot reach GitHub. Check your internet connection.".to_string())?;
        if response.status().is_redirection() {
            return Err("GitHub redirected the download to an unexpected host.".into());
        }
        if !response.status().is_success() {
            return Err(github_status_error(response.status()));
        }
        if response.content_length().is_some_and(|len| len > limit) {
            return Err(too_large());
        }
        let mut written = 0u64;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| format!("The download stopped. {e}"))?
        {
            written += chunk.len() as u64;
            if written > limit {
                return Err(too_large());
            }
            out.write_all(&chunk)
                .map_err(|e| format!("Could not write {asset}. {e}"))?;
        }
        Ok(written)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn socket_status_distinguishes_assigned_session_from_queue_broadcasts() {
        assert!(matches!(
            parse_text_socket_event(r#"{"type":"status","data":{"sid":"assigned"}}"#),
            Some(SocketEvent::Session(id)) if id == "assigned"
        ));
        assert!(matches!(
            parse_text_socket_event(r#"{"type":"status","data":{"status":{}}}"#),
            Some(SocketEvent::StatusChanged)
        ));
    }

    #[tokio::test]
    async fn upload_subfolder_rejected_before_request() {
        let c = super::ComfyClient::new().unwrap();
        assert_eq!(
            c.upload_image(
                "invalid",
                "x.png".into(),
                "image/png",
                vec![],
                Some("../output")
            )
            .await
            .unwrap_err(),
            "Invalid input subfolder."
        );
    }
    use super::*;

    #[test]
    fn windows_lifecycle_uses_fixed_commands_and_reports_controller_errors() {
        assert!(is_managed_windows_service(" Windows-ComfyUI "));
        assert!(!is_managed_windows_service("comfyui.service"));
        for action in ["status", "start", "stop", "restart"] {
            assert_eq!(
                windows_service_args(action).unwrap(),
                [
                    "/d",
                    "/c",
                    r"C:\ProgramData\ComfyStudio\comfyui-control.cmd",
                    action,
                ],
            );
        }
        assert!(windows_service_args("stop & whoami").is_none());
        assert_eq!(
            windows_service_state(true, "comfy-studio-windows-v1 active\r\n", "").unwrap(),
            "active"
        );
        assert!(windows_service_state(true, "active", "").is_err());
        let message = "Stop refused: ComfyUI has 0 running and 1 queued jobs.";
        assert_eq!(
            windows_service_state(false, "", &format!("{WINDOWS_SERVICE_PROTOCOL}{message}"))
                .unwrap_err(),
            message
        );
        assert!(
            windows_service_state(false, "", "The system cannot find the path specified.")
                .unwrap_err()
                .contains(WINDOWS_CONTROLLER)
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_launcher_isolates_servers_sharing_a_venv() {
        let fixture = r#"
            function Get-CimInstance {
                foreach ($id in 10, 20) {
                    $port = if ($id -eq 10) { 8189 } else { 8188 }
                    $line = "python main.py --port $port"
                    [pscustomobject]@{ProcessId=$id; ExecutablePath='C:\UI\venv\python.exe'; CommandLine=$line}
                    [pscustomobject]@{ProcessId=($id+1); ParentProcessId=$id; ExecutablePath='C:\Python\python.exe'; CommandLine=$line}
                    if (!$both) { break }
                }
            }
            function Get-NetTCPConnection {
                [pscustomobject]@{LocalPort=8189; OwningProcess=11}
                if ($ready) { [pscustomobject]@{LocalPort=8188; OwningProcess=21} }
            }
            function taskkill {
                if ($args[1] -ne 21) { throw "Wrong process: $args" }
                $global:LASTEXITCODE = 0
                $global:stopped = $true
            }
        "#;
        let script = include_str!("local_comfy.ps1");
        let checks = r#"
            & $check
            $both = $true
            & $check
            $ready = $true
            $env:COMFY_STUDIO_KILL = '1'
            & $check
            if (!$stopped) { throw 'Expected to stop the listener on 8188' }
        "#;
        let output = tokio::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!("{fixture}\n$check = {{\n{script}\n}}\n{checks}"))
            .env("COMFY_STUDIO_DIR", r"C:\UI")
            .env("COMFY_STUDIO_PORT", "8188")
            .env("COMFY_STUDIO_KILL", "0")
            .output()
            .await
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .collect::<Vec<_>>(),
            ["inactive", "activating", "active"]
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_launcher_sets_utf8_and_reports_unsuccessful_exit() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("Comfy UI");
        std::fs::create_dir(&dir).unwrap();
        let launcher = dir.join("run comfy.cmd");
        let window = Duration::from_secs(10);
        let log = dir.join("comfyui-studio.log");
        // Another local server may still have this log open.
        let _other_writer = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
            .unwrap();

        std::fs::write(
            &launcher,
            "@echo off\r\necho python encoding: %PYTHONIOENCODING%\r\nexit /b 7\r\n",
        )
        .unwrap();
        let error = spawn_local_launcher(&launcher, &dir)
            .unwrap()
            .startup_error(window)
            .await
            .unwrap();
        assert!(error.contains("exit code: 7"), "{error}");
        assert!(error.contains(&*log.to_string_lossy()), "{error}");
        assert_eq!(
            std::fs::read_to_string(log).unwrap().trim(),
            "python encoding: utf-8"
        );

        std::fs::write(&launcher, "@echo off\r\nexit /b 0\r\n").unwrap();
        assert!(
            spawn_local_launcher(&launcher, &dir)
                .unwrap()
                .startup_error(window)
                .await
                .is_none()
        );
    }

    #[test]
    fn allowlist_matches_comfy_studio_contract() {
        let base = "http://localhost:8188";
        assert!(endpoint(base, "/system_stats", "GET").is_ok());
        assert!(endpoint(base, "/userdata?dir=workflows&recurse=true", "GET").is_ok());
        assert!(
            endpoint(
                base,
                "/userdata/workflows%2FSDXL.json?overwrite=true",
                "POST"
            )
            .is_ok()
        );
        assert!(endpoint(base, "/userdata/workflows%2F..%2Fsecret.json", "GET").is_err());
        assert!(endpoint(base, "/free", "POST").is_err());
        assert!(endpoint(base, "/queue", "POST").is_ok());
        assert!(endpoint(base, "/upload/image", "POST").is_ok());
        assert!(endpoint(base, TAG_CSV_ROUTE, "GET").is_ok());
        assert!(endpoint(base, TAG_CSV_ROUTE, "POST").is_err());
        assert!(endpoint(base, HELPER_STATUS_ROUTE, "GET").is_ok());
        assert!(endpoint(base, HELPER_DELETE_ROUTE, "POST").is_ok());
        assert!(server_url("https://user:pass@example.com").is_err());
    }

    #[test]
    fn github_update_feed_allowlist_is_exact() {
        let repo = "KldsSeeGhosts/ComfyStudio";
        assert_eq!(
            github_latest_release_url(repo).unwrap().as_str(),
            "https://api.github.com/repos/KldsSeeGhosts/ComfyStudio/releases/latest"
        );
        for bad in [
            "",
            "owner",
            "owner/",
            "/name",
            "a/b/c",
            "../name",
            "owner/..",
            "owner/.hidden",
            "own er/name",
            "owner/name?x=1",
            "owner/name#x",
            "user:pass@owner/name",
        ] {
            assert!(github_latest_release_url(bad).is_err(), "{bad}");
        }

        let asset = "update-macos-arm64.json";
        let url = format!("https://github.com/{repo}/releases/download/build-7/{asset}");
        assert_eq!(
            github_asset_url(repo, "build-7", asset, &url).unwrap().as_str(),
            url
        );
        for offered in [
            format!("http://github.com/{repo}/releases/download/build-7/{asset}"),
            format!("https://github.com/Other/ComfyStudio/releases/download/build-7/{asset}"),
            format!("https://github.com/{repo}/releases/download/build-8/{asset}"),
            format!("https://github.com/{repo}/releases/download/build-7/{asset}?x=1"),
            format!("https://evil.example/{repo}/releases/download/build-7/{asset}"),
            format!("https://user@github.com/{repo}/releases/download/build-7/{asset}"),
        ] {
            assert!(github_asset_url(repo, "build-7", asset, &offered).is_err(), "{offered}");
        }
        for (tag, name) in [("../build-7", asset), ("build-7", "../x.dmg"), ("build-7", "a/b")] {
            let offered = format!("https://github.com/{repo}/releases/download/{tag}/{name}");
            assert!(github_asset_url(repo, tag, name, &offered).is_err());
        }

        let allowed = |u: &str| github_redirect_allowed(&Url::parse(u).unwrap());
        assert!(allowed("https://release-assets.githubusercontent.com/github-production-release-asset/1?sig=x"));
        assert!(allowed("https://objects.githubusercontent.com/x"));
        assert!(!allowed("http://release-assets.githubusercontent.com/x"));
        assert!(!allowed("https://release-assets.githubusercontent.com:8443/x"));
        assert!(!allowed("https://user@objects.githubusercontent.com/x"));
        assert!(!allowed("https://evil.githubusercontent.com/x"));
        assert!(!allowed("https://github.com/x"));
        assert!(!allowed("https://api.github.com/x"));

        // The ComfyUI allowlist never reaches GitHub routes.
        assert!(endpoint("https://github.com", "/KldsSeeGhosts/ComfyStudio/releases", "GET").is_err());
    }

    /// Live check of the GitHub flow against a public repository with release assets.
    #[tokio::test]
    #[ignore = "reaches api.github.com"]
    async fn github_release_download_follows_only_asset_redirects() {
        let repo = std::env::var("COMFY_STUDIO_LIVE_GITHUB_REPO")
            .unwrap_or_else(|_| "BurntSushi/ripgrep".into());
        let client = GithubReleaseClient::new().unwrap();
        let release = client.latest_release(&repo).await.unwrap();
        let tag = release["tag_name"].as_str().unwrap();
        let asset = release["assets"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| a["size"].as_u64().is_some_and(|size| size > 0))
            .min_by_key(|a| a["size"].as_u64())
            .unwrap();
        let (name, size) = (
            asset["name"].as_str().unwrap(),
            asset["size"].as_u64().unwrap(),
        );
        let url = asset["browser_download_url"].as_str().unwrap();
        let mut bytes = Vec::new();
        let written = client
            .download_asset(&repo, tag, name, url, size, &mut bytes)
            .await
            .unwrap();
        assert_eq!((written, bytes.len() as u64), (size, size));
        let mut short = Vec::new();
        assert!(
            client
                .download_asset(&repo, tag, name, url, size - 1, &mut short)
                .await
                .unwrap_err()
                .contains("larger than")
        );
        assert!(
            client
                .latest_release("KldsSeeGhosts/no-such-repo-for-updates")
                .await
                .unwrap_err()
                .contains("No public release")
        );
    }

    #[test]
    fn local_launcher_log_path_sits_beside_the_launcher() {
        // SSH unit names and missing files never resolve to a log path.
        assert!(local_launcher_log_path("comfyui.service").is_none());
        assert!(local_launcher_log_path("not-a-launcher").is_none());

        #[cfg(windows)]
        {
            let temp = tempfile::tempdir().unwrap();
            let launcher = temp.path().join("run_comfyui.bat");
            std::fs::write(&launcher, "@echo off\r\n").unwrap();
            let path = local_launcher_log_path(launcher.to_str().unwrap()).unwrap();
            assert_eq!(path, temp.path().join("comfyui-studio.log"));

            std::fs::write(&path, "first\nsecond\nthird\n").unwrap();
            let tail = read_local_launcher_log_tail(launcher.to_str().unwrap(), 2).unwrap();
            assert_eq!(tail, vec!["second".to_string(), "third".to_string()]);
        }

        #[cfg(not(windows))]
        {
            assert!(read_local_launcher_log_tail("anything", 5).is_err());
        }
    }

    #[test]
    fn binary_preview_decodes_both_protocol_tags() {
        let raw = [0, 0, 0, 1, 0, 0, 0, 2, 9, 8, 7];
        let (mime, payload) = decode_preview_frame(&raw).unwrap();
        assert_eq!(mime, "image/png");
        assert_eq!(payload, vec![9, 8, 7]);
    }

    #[tokio::test]
    async fn offline_socket_backoff_emits_connecting_once() {
        // Bind and immediately drop a port so TCP connect fails fast with connection refused.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);

        let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = std::sync::Arc::clone(&count);
        let handle = spawn_socket_listener(
            &tokio::runtime::Handle::current(),
            &format!("http://{addr}"),
            "test-client",
            move |ev| {
                if matches!(
                    ev,
                    SocketEvent::Connection {
                        state: ConnectionState::Connecting,
                        ..
                    }
                ) {
                    seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
            },
        )
        .unwrap();

        // Connecting fires after the first failed attempt. A refused connect returns at once on macOS and
        // Linux but takes about 2 s on Windows, so wait for the first report instead of a fixed time, then
        // stay through at least one more failed retry (backoff plus a slow refusal) and check it stays at one.
        let started = tokio::time::Instant::now();
        while count.load(std::sync::atomic::Ordering::SeqCst) == 0 {
            assert!(started.elapsed() < Duration::from_secs(10), "no Connecting event within 10 s");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tokio::time::sleep(Duration::from_millis(4000)).await;
        handle.abort();
        assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
}
pub const INPUT_SUBFOLDER: &str = "comfy-studio";
