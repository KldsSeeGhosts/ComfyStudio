use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::{SinkExt, StreamExt};
use reqwest::{multipart, Client, Method};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{sync::Mutex, time::Duration};
use tauri::async_runtime::JoinHandle;
use tauri::{Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tokio_tungstenite::{connect_async, tungstenite::Message};
use url::Url;

struct Bridge {
    client: Client,
    socket: Mutex<Option<(String, JoinHandle<()>)>>,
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
const MAX_USERDATA_BYTES: usize = 8 * 1024 * 1024;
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
    for (key, value) in query_pairs(path) {
        match key.as_str() {
            "dir" => directory = Some(value),
            "recurse" | "full_info" | "split" => {}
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
    query_pairs(path).iter().all(|(key, value)| {
        matches!(key.as_str(), "overwrite" | "full_info")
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
        && map.get("prompt_id").is_none_or(|id| {
            id.as_str().is_some_and(|id| {
                !id.is_empty()
                    && id.len() <= 64
                    && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            })
        })
}

fn endpoint(base: &str, path: &str, method: &str) -> Result<Url, String> {
    let base = server_url(base)?;
    if !path.starts_with('/') || path.starts_with("//") || path.contains('\\') || path.contains('#')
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

async fn json_response(response: reqwest::Response) -> Result<Value, String> {
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(format!(
            "Authentication denied ({status}). Check your server's access policy; the studio will not retry."
        ));
    }
    let text = response.text().await.map_err(|e| e.to_string())?;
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
    if method == "POST" && path.starts_with("/userdata/") {
        let size = serde_json::to_vec(body.as_ref().unwrap_or(&Value::Null))
            .map_or(usize::MAX, |bytes| bytes.len());
        if size > MAX_USERDATA_BYTES {
            return Err("This workflow is too large to save to the server.".into());
        }
    }
    let mut request = bridge.client.request(
        Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?,
        url,
    );
    if let Some(body) = body {
        request = request.json(&body);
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

async fn asset_bytes(client: &Client, server: &str, asset: &Asset) -> Result<Vec<u8>, String> {
    let response = client
        .get(asset_url(server, asset)?)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    Ok(response.bytes().await.map_err(|e| e.to_string())?.to_vec())
}

#[tauri::command]
async fn fetch_asset(
    bridge: State<'_, Bridge>,
    server: String,
    asset: Asset,
) -> Result<tauri::ipc::Response, String> {
    let bytes = asset_bytes(&bridge.client, &server, &asset).await?;
    Ok(tauri::ipc::Response::new(bytes))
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
    let bytes = asset_bytes(&bridge.client, &server, &asset).await?;
    let path = selected.into_path().map_err(|e| e.to_string())?;
    tokio::fs::write(path, bytes)
        .await
        .map_err(|e| e.to_string())?;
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

/// Starts, stops or checks ComfyUI's systemd user service on the server over SSH. ComfyUI cannot
/// start itself, so this uses the user's own SSH keys and config. BatchMode means SSH never prompts
/// and never accepts an unknown host key.
#[tauri::command]
async fn server_service(ssh: String, service: String, action: String) -> Result<String, String> {
    let target = ssh_target(&ssh).ok_or("Enter an SSH host such as myserver or user@myserver.")?;
    let unit =
        service_unit(&service).ok_or("Enter a systemd service name such as comfyui.service.")?;
    let command = service_command(&action, unit).ok_or("This service action is not supported.")?;
    let mut child = tokio::process::Command::new("ssh");
    child
        .args([
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=8",
            target,
            &command,
        ])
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

#[tauri::command]
async fn save_bytes(
    app: tauri::AppHandle,
    filename: String,
    bytes: Vec<u8>,
) -> Result<bool, String> {
    let filename = std::path::Path::new(&filename)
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
    .map_err(|error| error.to_string())?;
    let Some(selected) = selected else {
        return Ok(false);
    };
    tokio::fs::write(
        selected.into_path().map_err(|error| error.to_string())?,
        bytes,
    )
    .await
    .map_err(|error| error.to_string())?;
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
                match connect_async(url.as_str()).await {
                    Ok((mut stream, _)) => {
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
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            comfy_request,
            upload_image,
            fetch_asset,
            download_asset,
            connect_socket,
            disconnect_socket,
            check_port,
            server_service,
            save_bytes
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
        assert!(ok(json!({ "filename": "a.png", "type": "temp" })));
        assert!(ok(
            json!({ "filename": "a.png", "subfolder": "", "type": "temp" })
        ));
        for body in [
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
}
