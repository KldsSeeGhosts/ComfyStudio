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
pub struct AppSettings {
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
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            profile: SavedProfile::default(),
            demo_mode: false,
            appearance: AppearanceMode::Dark,
            seed_mode: SeedMode::Random,
            output_mode: OutputMode::Workflow,
            preview_method: PreviewMethod::Auto,
            live_preview: true,
            favorites: BTreeSet::new(),
            sidebar_open: true,
            inspector_open: true,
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
            return Some(PathBuf::from(appdata).join("Comfy Studio").join("settings.json"));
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
            return Some(PathBuf::from(xdg).join("Comfy Studio").join("settings.json"));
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

    pub fn load_from_path(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(path) = settings_path() else {
            return Err("Could not determine OS config directory.".into());
        };
        self.save_to_path(&path)
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| e.to_string())
    }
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
        assert!(s.sidebar_open);
        assert!(s.inspector_open);
        assert!(s.favorites.is_empty());
    }

    #[test]
    fn settings_round_trip_and_partial_fallback() {
        let dir = std::env::temp_dir().join(format!("comfy-studio-settings-{}", uuid::Uuid::new_v4()));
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
        s.favorites.insert("http://127.0.0.1:8188|abc|7|/out.png".into());
        s.profile.name = "Workstation".into();
        s.profile.url = "http://10.0.0.2:8188".into();
        s.profile.ssh = "gpu-box".into();
        s.profile.service = "comfyui.service".into();

        s.save_to_path(&path).expect("save settings");
        let loaded = AppSettings::load_from_path(&path);
        assert_eq!(loaded, s);

        // Partial JSON falls back to defaults for omitted fields
        std::fs::write(&path, r#"{"demo_mode":true,"appearance":"system"}"#).unwrap();
        let partial = AppSettings::load_from_path(&path);
        assert!(partial.demo_mode);
        assert_eq!(partial.appearance, AppearanceMode::System);
        assert_eq!(partial.profile.url, DEFAULT_SERVER_URL);

        // Corrupt JSON falls back cleanly to default
        std::fs::write(&path, "{not json").unwrap();
        let corrupt = AppSettings::load_from_path(&path);
        assert_eq!(corrupt, AppSettings::default());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
