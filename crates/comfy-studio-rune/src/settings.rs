use crate::theme::AppearanceMode;
use comfy_core::types::{OutputMode, PreviewMethod, SeedMode};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub const DEFAULT_SERVER_URL: &str = "http://127.0.0.1:8188";

pub fn default_ssh() -> String {
    #[cfg(windows)]
    {
        "local".into()
    }
    #[cfg(not(windows))]
    {
        String::new()
    }
}

pub fn default_service() -> String {
    #[cfg(windows)]
    {
        String::new()
    }
    #[cfg(not(windows))]
    {
        "comfyui.service".into()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedProfile {
    pub name: String,
    pub url: String,
    pub ssh: String,
    pub service: String,
}

impl Default for SavedProfile {
    fn default() -> Self {
        Self {
            name: "ComfyUI server".into(),
            url: DEFAULT_SERVER_URL.into(),
            ssh: default_ssh(),
            service: default_service(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerProfile {
    pub name: String,
    pub url: String,
    pub ssh_host: String,
    pub service: String,
}

impl Default for ServerProfile {
    fn default() -> Self {
        Self {
            name: "ComfyUI server".into(),
            url: DEFAULT_SERVER_URL.into(),
            ssh_host: default_ssh(),
            service: default_service(),
        }
    }
}

fn default_tag_style() -> String {
    "danbooru".into()
}

fn default_gallery_filter() -> String {
    "all".into()
}

fn default_image_count() -> u32 {
    1
}

fn default_batch_mode() -> String {
    "queue".into()
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub active_project: String,
    pub action_workflows: std::collections::BTreeMap<comfy_core::types::ActionKind, String>,
    pub workflow_actions: comfy_core::capabilities::Overrides,
    pub run_on_press: bool,
    pub vary_count: u32,
    pub profile: SavedProfile,
    pub demo_mode: bool,
    #[serde(
        serialize_with = "serialize_appearance",
        deserialize_with = "deserialize_appearance"
    )]
    pub appearance: AppearanceMode,
    pub seed_mode: SeedMode,
    pub output_mode: OutputMode,
    pub preview_method: PreviewMethod,
    pub live_preview: bool,
    pub favorites: BTreeSet<String>,
    pub sidebar_open: bool,
    pub inspector_open: bool,
    #[serde(default = "default_tag_style")]
    pub tag_style: String,
    #[serde(default = "default_gallery_filter")]
    pub gallery_filter: String,
    #[serde(default = "default_image_count")]
    pub image_count: u32,
    #[serde(default = "default_batch_mode")]
    pub batch_mode: String,
    pub show_negative: bool,
    pub viewer_info_open: bool,
    /// Create shows one picture at a time, following each new one, instead of the feed.
    pub single_view: bool,
    pub server_profiles: Vec<ServerProfile>,
    pub active_profile: usize,
    pub prompt_history: Vec<String>,
    /// Draft runs fast for exploring; Final runs the workflow as saved.
    pub quality: comfy_core::models::Quality,
    /// Cover overrides by workflow id: a take id, "latest" or "bundled".
    /// An unlisted workflow prefers the server's comparison picture.
    pub workflow_covers: std::collections::BTreeMap<String, String>,
    /// How each workflow's Create runs end (upscaled or not), by workflow id.
    pub finishes: std::collections::BTreeMap<String, comfy_core::finish::Finish>,
    /// Unix seconds of the last desktop update check that reached the release feed. Files
    /// from builds with a release folder setting load with it dropped: updates come from
    /// GitHub releases only.
    pub update_last_checked: Option<i64>,
    // Create panel visibility per host (brief 3.3), appended so older files parse.
    #[serde(default = "default_true")]
    pub panel_single: bool,
    pub illustration_fields: bool,
    pub illustration_library: Option<PathBuf>,
    pub illustration_layouts: crate::illustration::Layouts,
    #[serde(default)]
    pub panel_feed: bool,
    #[serde(default = "default_true")]
    pub panel_viewer: bool,
    #[serde(default)]
    pub panel_controls_open: bool,
    /// The quick switcher's pinned workflows, by id, in the order they show.
    #[serde(default)]
    pub quick_pins: Vec<String>,
    /// Workflows picked lately, most recent first; they fill the quick switcher's free slots.
    #[serde(default)]
    pub quick_recent: Vec<String>,
    /// The person's own part of a two-part prompt, kept across workflows and launches.
    #[serde(default)]
    pub your_prompt: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            profile: SavedProfile::default(),
            active_project: "default".into(),
            action_workflows: Default::default(),
            workflow_actions: Default::default(),
            run_on_press: true,
            vary_count: 2,
            demo_mode: false,
            // A Mac app follows the system's light or dark setting until told otherwise.
            appearance: if cfg!(target_os = "macos") { AppearanceMode::System } else { AppearanceMode::Dark },
            seed_mode: SeedMode::Random,
            output_mode: OutputMode::Preview,
            preview_method: PreviewMethod::Auto,
            live_preview: true,
            favorites: BTreeSet::new(),
            sidebar_open: false,
            inspector_open: true,
            tag_style: default_tag_style(),
            gallery_filter: default_gallery_filter(),
            image_count: default_image_count(),
            batch_mode: default_batch_mode(),
            show_negative: false,
            viewer_info_open: true,
            single_view: true,
            server_profiles: Vec::new(),
            active_profile: 0,
            prompt_history: Vec::new(),
            quality: Default::default(),
            workflow_covers: Default::default(),
            finishes: Default::default(),
            update_last_checked: None,
            panel_single: false,
            illustration_fields: true,
            illustration_library: None,
            illustration_layouts: Default::default(),
            panel_feed: false,
            panel_viewer: true,
            panel_controls_open: false,
            quick_pins: Vec::new(),
            quick_recent: Vec::new(),
            your_prompt: None,
        }
    }
}

fn serialize_appearance<S>(mode: &AppearanceMode, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    let s = match mode {
        AppearanceMode::System => "system",
        AppearanceMode::Dark => "dark",
        AppearanceMode::Light => "light",
    };
    serializer.serialize_str(s)
}

fn deserialize_appearance<'de, D>(deserializer: D) -> Result<AppearanceMode, D::Error>
where
    D: Deserializer<'de>,
{
    let s = String::deserialize(deserializer)?;
    Ok(match s.trim().to_ascii_lowercase().as_str() {
        "system" => AppearanceMode::System,
        "light" => AppearanceMode::Light,
        _ => AppearanceMode::Dark,
    })
}

pub fn settings_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return Some(
                PathBuf::from(appdata)
                    .join("Comfy Studio")
                    .join("settings.json"),
            );
        }
        std::env::var_os("USERPROFILE").map(|home| {
            PathBuf::from(home)
                .join(".config")
                .join("Comfy Studio")
                .join("settings.json")
        })
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("Comfy Studio")
                .join("settings.json")
        })
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            return Some(
                PathBuf::from(xdg)
                    .join("Comfy Studio")
                    .join("settings.json"),
            );
        }
        std::env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join(".config")
                .join("Comfy Studio")
                .join("settings.json")
        })
    }
}

impl AppSettings {
    pub fn load() -> Self {
        let Some(path) = settings_path() else {
            return Self::default();
        };
        Self::load_from_path(&path)
    }

    /// Reads settings, falling back to the last good copy (`settings.json.bak`).
    /// A file that will not parse is moved aside to `settings.json.unreadable`
    /// rather than left in place, so the next save can never write defaults over
    /// the only copy of someone's real settings.
    pub fn load_from_path(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::read_backup(path).unwrap_or_default();
        };
        match serde_json::from_str(&raw) {
            Ok(settings) => settings,
            Err(_) => {
                let _ = std::fs::rename(path, sibling(path, "unreadable"));
                Self::read_backup(path).unwrap_or_default()
            }
        }
    }

    fn read_backup(path: &Path) -> Option<Self> {
        let raw = std::fs::read_to_string(sibling(path, "bak")).ok()?;
        serde_json::from_str(&raw).ok()
    }

    #[cfg_attr(test, allow(dead_code))]
    pub fn save(&self) -> Result<(), String> {
        let Some(path) = settings_path() else {
            return Err("Could not determine OS config directory.".into());
        };
        self.save_to_path(&path)
    }

    /// Writes to a temp file and renames it into place, so a crash or a full disk
    /// mid-write leaves the previous file intact. The previous file is kept as
    /// `.bak` when it still parses.
    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        write_atomic(path, json.as_bytes())?;
        Ok(())
    }
}

fn sibling(path: &Path, ext: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(ext);
    path.with_file_name(name)
}

/// Atomic replace: write `path.tmp`, fsync, keep a parseable old file as `.bak`,
/// then rename over `path`.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let tmp = sibling(path, "tmp");
    {
        let mut file = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        file.write_all(bytes).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
    }
    if let Ok(old) = std::fs::read(path) {
        if serde_json::from_slice::<serde_json::Value>(&old).is_ok() {
            let _ = std::fs::write(sibling(path, "bak"), old);
        }
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_live_contract() {
        let s = AppSettings::default();
        assert!(!s.demo_mode);
        assert_eq!(s.profile.url, "http://127.0.0.1:8188");
        #[cfg(windows)]
        {
            assert_eq!(s.profile.ssh, "local");
            assert_eq!(s.profile.service, "");
        }
        #[cfg(not(windows))]
        {
            assert_eq!(s.profile.ssh, "");
            assert_eq!(s.profile.service, "comfyui.service");
        }
        assert!(s.live_preview);
        assert!(!s.sidebar_open);
        assert!(s.inspector_open);
        assert!(s.favorites.is_empty());
    }

    #[test]
    fn settings_round_trip_and_partial_fallback() {
        let dir =
            std::env::temp_dir().join(format!("comfy-studio-settings-{}", uuid::Uuid::new_v4()));
        let path = dir.join("settings.json");

        let mut s = AppSettings::default();
        s.demo_mode = true;
        s.appearance = AppearanceMode::Light;
        s.seed_mode = SeedMode::Increment;
        s.output_mode = OutputMode::Save;
        s.preview_method = PreviewMethod::Taesd;
        s.live_preview = false;
        s.sidebar_open = false;
        s.inspector_open = false;
        s.favorites
            .insert("http://127.0.0.1:8188|abc|7|/out.png".into());
        s.profile.name = "Workstation".into();
        s.profile.url = "http://10.0.0.2:8188".into();
        s.profile.ssh = "gpu-box".into();
        s.profile.service = "comfyui.service".into();
        s.update_last_checked = Some(1_797_000_000);

        s.save_to_path(&path).expect("save settings");
        let loaded = AppSettings::load_from_path(&path);
        assert_eq!(loaded, s);

        // Partial JSON falls back to defaults for omitted fields
        std::fs::write(&path, r#"{"demo_mode":true,"appearance":"system"}"#).unwrap();
        let partial = AppSettings::load_from_path(&path);
        assert!(partial.demo_mode);
        assert_eq!(partial.appearance, AppearanceMode::System);
        assert_eq!(partial.profile.url, DEFAULT_SERVER_URL);
        assert_eq!(partial.update_last_checked, None);

        // Corrupt JSON falls back to the last good copy and is moved aside, so a
        // save can't overwrite it.
        s.save_to_path(&path).unwrap();
        s.save_to_path(&path).expect("second save keeps the first as .bak");
        std::fs::write(&path, "{not json").unwrap();
        let corrupt = AppSettings::load_from_path(&path);
        assert_eq!(corrupt.profile.name, "Workstation");
        assert_eq!(
            std::fs::read_to_string(sibling(&path, "unreadable")).unwrap(),
            "{not json"
        );
        corrupt.save_to_path(&path).unwrap();
        assert!(!sibling(&path, "tmp").exists());

        // With no backup either, defaults come back but the bad file survives.
        let _ = std::fs::remove_file(sibling(&path, "bak"));
        std::fs::write(&path, "{still not json").unwrap();
        assert_eq!(AppSettings::load_from_path(&path), AppSettings::default());
        assert!(std::fs::read_to_string(sibling(&path, "unreadable"))
            .unwrap()
            .contains("still"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_fields_round_trip_and_default() {
        let mut s = AppSettings::default();
        assert_eq!(s.tag_style, "danbooru");
        assert_eq!(s.gallery_filter, "all");
        assert_eq!(s.image_count, 1);
        assert_eq!(s.batch_mode, "queue");
        assert!(!s.show_negative);
        assert!(s.server_profiles.is_empty());
        assert_eq!(s.active_profile, 0);
        assert!(s.prompt_history.is_empty());

        s.tag_style = "underscores".into();
        s.gallery_filter = "favorites".into();
        s.image_count = 4;
        s.batch_mode = "latent".into();
        s.show_negative = true;
        s.active_profile = 1;
        s.server_profiles = vec![
            ServerProfile {
                name: "Local".into(),
                url: "http://127.0.0.1:8188".into(),
                ssh_host: "local".into(),
                service: String::new(),
            },
            ServerProfile {
                name: "Remote".into(),
                url: "http://gpu-host:8188".into(),
                ssh_host: "gpu-host".into(),
                service: "comfyui.service".into(),
            },
        ];
        s.prompt_history = vec!["first prompt".into(), "second prompt".into()];

        let json = serde_json::to_string(&s).unwrap();
        let loaded: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded, s);

        // Older files without the new keys deserialize with the documented defaults.
        let legacy: AppSettings = serde_json::from_str(r#"{"demo_mode":true}"#).unwrap();
        assert_eq!(legacy.tag_style, "danbooru");
        assert_eq!(legacy.gallery_filter, "all");
        assert_eq!(legacy.image_count, 1);
        assert_eq!(legacy.batch_mode, "queue");
        assert!(!legacy.show_negative);
        assert!(legacy.server_profiles.is_empty());
        assert_eq!(legacy.active_profile, 0);
        assert!(legacy.prompt_history.is_empty());
    }

    #[test]
    fn settings_with_a_release_folder_move_to_github_updates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        // Builds up to 43 saved the folder and the chosen source.
        std::fs::write(
            &path,
            r#"{"demo_mode":true,"update_folder":"/Volumes/Share/Comfy releases","update_source":"folder"}"#,
        )
        .unwrap();
        let loaded = AppSettings::load_from_path(&path);
        assert!(loaded.demo_mode, "the rest of the file still loads");
        assert_eq!(loaded.update_last_checked, None);
        loaded.save_to_path(&path).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(!saved.contains("update_folder") && !saved.contains("update_source"));
        assert!(saved.contains("update_last_checked"));
    }
}
