//! The sheet is a structured editor for the normal positive prompt. Workflow
//! saves, graph edits, split prompts and history all keep using that prompt.
use crate::state::{NoticeTone, StudioApp};
use comfy_core::types::{ActionKind, SeedMode, WorkflowSource};
use comfy_core::workflows::{import_workflow, primary_prompt_target};
use rand::seq::IteratorRandom;
use rune::{TextEdit, Tx, file_dialog::FileDialogOptions};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

pub const KEYS: [&str; 10] = [
    "character",
    "outfit",
    "pose",
    "position",
    "expression",
    "composition",
    "action",
    "location",
    "background",
    "lighting",
];
pub const LABELS: [&str; KEYS.len()] = [
    "Character",
    "Outfit",
    "Pose",
    "Position",
    "Expression",
    "Composition",
    "Action",
    "Location",
    "Background",
    "Lighting",
];
pub const HINTS: [&str; KEYS.len()] = [
    "Who’s in the scene?",
    "What are they wearing?",
    "Posture or gesture",
    "How are they positioned?",
    "Face and mood",
    "Framing and camera angle",
    "What’s happening?",
    "Where are they?",
    "What’s behind them?",
    "Light and atmosphere",
];
pub const BASE: usize = KEYS.len();
const STARTERS: &str = include_str!("../assets/illustration.json");
type Assets = BTreeMap<String, String>;
type Library = BTreeMap<String, Assets>;

// Store only field lengths alongside the existing prompt history. A field
// itself may contain commas, weighted groups, newlines and non-ASCII tags.
pub type Layouts = BTreeMap<String, BTreeMap<String, usize>>;

fn history_key(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.trim().as_bytes()))
}

fn tags(edit: &TextEdit) -> &str {
    edit.text.trim().trim_matches(',').trim()
}

fn parse_library(json: &str) -> Result<Library, String> {
    let library: Library = serde_json::from_str(json).map_err(|e| e.to_string())?;
    if !library.values().any(|items| !items.is_empty()) {
        return Err("Add at least one asset to the library.".into());
    }
    for (category, items) in &library {
        if !KEYS.contains(&category.as_str()) {
            return Err(format!(
                "Unknown field “{category}”. Use the names in the starter library."
            ));
        }
        if items
            .iter()
            .any(|(name, tags)| name.trim().is_empty() || tags.trim().is_empty())
        {
            return Err(format!("Every {category} needs a name and tags."));
        }
    }
    Ok(library)
}

pub struct Sheet {
    pub enabled: bool,
    pub full: bool,
    pub edits: [TextEdit; BASE + 1],
    pub random: [bool; BASE],
    pub picker: Option<usize>,
    pub search: TextEdit,
    pub path: Option<PathBuf>,
    pub library_revision: u64,
    pub library_limit: usize,
    library: Library,
    pub layouts: Layouts,
    combined: String,
}

impl Sheet {
    pub fn new(enabled: bool, prompt: &str, layouts: Layouts) -> Self {
        let mut sheet = Self {
            enabled,
            full: false,
            edits: std::array::from_fn(|_| TextEdit::new("")),
            layouts,
            random: [false; BASE],
            picker: None,
            search: TextEdit::new(""),
            path: None,
            library_revision: 0,
            library_limit: 100,
            library: parse_library(STARTERS).expect("bundled library"),
            combined: String::new(),
        };
        sheet.reconcile(prompt);
        sheet
    }

    pub fn record_layout(&mut self, prompt: &str) {
        if self.combined.trim() != prompt || !self.enabled {
            return;
        }
        let lengths: BTreeMap<_, _> = KEYS
            .iter()
            .zip(&self.edits)
            .filter(|(_, edit)| !tags(edit).is_empty())
            .map(|(name, edit)| (name.to_string(), tags(edit).len()))
            .collect();
        if !lengths.is_empty() {
            self.layouts.insert(history_key(prompt), lengths);
        }
    }

    pub fn forget_layout(&mut self, prompt: &str) {
        self.layouts.remove(&history_key(prompt));
    }

    fn recalled(&self, prompt: &str) -> Option<[TextEdit; BASE + 1]> {
        if self.layouts.is_empty() {
            return None;
        }
        let lengths = self.layouts.get(&history_key(prompt))?;
        let mut rest = prompt.trim_end();
        let mut edits = std::array::from_fn(|_| TextEdit::new(""));
        for (i, key) in KEYS.iter().enumerate().rev() {
            if let Some(&len) = lengths.get(*key) {
                let start = rest.len().checked_sub(len)?;
                edits[i] = TextEdit::new(rest.get(start..)?);
                rest = if start == 0 {
                    ""
                } else {
                    rest[..start].strip_suffix(", ")?
                };
            }
        }
        edits[BASE] = TextEdit::new(rest);
        Some(edits)
    }

    pub fn assets(&self, i: usize) -> impl Iterator<Item = (&String, &String)> {
        self.library.get(KEYS[i]).into_iter().flatten()
    }

    pub fn browse(&mut self, i: usize) {
        self.picker = Some(i);
        self.library_limit = 100;
        self.search = TextEdit::new("");
    }

    fn subject(&self) -> String {
        self.edits[..BASE]
            .iter()
            .map(tags)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn compose(&mut self) -> &str {
        let base = &self.edits[BASE].text;
        let subject = self.subject();
        self.combined = if subject.is_empty() {
            base.clone()
        } else {
            let prefix = base.trim_end_matches(|c: char| c.is_whitespace() || c == ',');
            if prefix.is_empty() {
                subject
            } else {
                format!("{prefix}, {subject}")
            }
        };
        &self.combined
    }

    // A workflow or LoRA switch can change the leading tags and keep the
    // entire subject. Never guess boundaries after a free-form replacement.
    pub fn reconcile(&mut self, prompt: &str) -> bool {
        if prompt == self.combined {
            return false;
        }
        if let Some(edits) = self.recalled(prompt) {
            self.edits = edits;
            self.random.fill(false);
            self.picker = None;
            self.combined = prompt.to_owned();
            return true;
        }
        let subject = self.subject();
        let base = if !subject.is_empty() && prompt == subject {
            ""
        } else if !subject.is_empty()
            && let Some(prefix) = prompt
                .strip_suffix(&subject)
                .and_then(|p| p.strip_suffix(", "))
        {
            prefix
        } else {
            for edit in &mut self.edits[..BASE] {
                *edit = TextEdit::new("");
            }
            self.random.fill(false);
            self.picker = None;
            prompt
        };
        self.edits[BASE].replace_text(base);
        self.combined = prompt.to_owned();
        true
    }

    fn roll(&mut self, i: usize) {
        let current = &self.edits[i].text;
        let mut rng = rand::rng();
        let next = self
            .assets(i)
            .filter(|(_, tags)| *tags != current)
            .choose(&mut rng)
            .map(|(_, tags)| tags.clone());
        if let Some(next) = next {
            self.edits[i].replace_text(&next);
        }
    }

    pub fn load(&mut self, path: Option<PathBuf>) -> Result<(), String> {
        let mut json = String::new();
        if let Some(file) = &path {
            const MAX: u64 = 4 * 1024 * 1024;
            std::fs::File::open(file)
                .and_then(|f| f.take(MAX + 1).read_to_string(&mut json))
                .map_err(|e| e.to_string())?;
            if json.len() as u64 > MAX {
                return Err("Choose a library under 4 MB.".into());
            }
        } else {
            json.push_str(STARTERS);
        }
        self.library = parse_library(&json)?;
        self.path = path;
        self.library_revision += 1;
        self.library_limit = 100;
        for i in 0..BASE {
            if self.assets(i).next().is_none() {
                self.random[i] = false;
            }
        }
        Ok(())
    }
}

impl StudioApp {
    pub fn sheet_active(&self) -> bool {
        self.sheet.enabled
            && self.action == ActionKind::Create
            && !self.viewer_fullscreen
            && !self.inspect
    }

    pub fn show_sheet(&mut self, enabled: bool) {
        self.sheet.enabled = enabled;
        self.sheet.full = false;
        if !enabled {
            if self.single_view {
                self.panel_single = false;
            } else {
                self.panel_feed = false;
            }
        }
        self.sheet.picker = None;
        self.panel_details = false;
        self.open_chip = None;
        self.tune_drawer_open = false;
        self.sheet.reconcile(&self.prompt_edit.text);
        self.save_settings();
    }

    pub fn edit_field(&mut self, i: usize) {
        if i != BASE {
            self.sheet.random[i] = false;
        }
        self.prompt_edit.replace_text(self.sheet.compose());
        crate::composer::tags_follow_typing(self);
    }

    pub fn choose_asset(&mut self, i: usize, tags: String) {
        self.open_chip = None;
        self.sheet.edits[i].replace_text_recorded(tags);
        if self.sheet.picker.take().is_some() {
            self.reveal_key = Some(format!("sheet-cell-{i}"));
        }
        self.edit_field(i);
    }

    pub fn toggle_random(&mut self, i: usize) {
        self.sheet.random[i] = !self.sheet.random[i];
        if self.sheet.random[i] {
            self.sheet.roll(i);
        }
        self.apply_fields();
        self.last_draft_edit_at = self.clock;
    }

    fn apply_fields(&mut self) {
        self.prompt_edit.replace_text(self.sheet.compose());
        self.draft_revision = self.draft_revision.wrapping_add(1);
    }

    pub fn roll_fields(&mut self) -> bool {
        if !self.sheet.enabled || self.action != ActionKind::Create {
            return false;
        }
        self.sheet.reconcile(&self.prompt_edit.text);
        if !self.sheet.random.contains(&true) {
            return false;
        }
        for i in 0..BASE {
            if self.sheet.random[i] {
                self.sheet.roll(i);
            }
        }
        self.apply_fields();
        true
    }

    pub fn load_library(&mut self, path: Option<PathBuf>) {
        match self.sheet.load(path) {
            Ok(()) => self.save_settings(),
            Err(e) => self.push_toast(
                NoticeTone::Error,
                format!("Could not load the library. {e}"),
                None,
            ),
        }
    }

    pub fn pick_library(tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Open an illustration library".into(),
            ..Default::default()
        }
        .filter("Library", &["json"]);
        tx.open_file(options, |s: &mut StudioApp, result, _| match result {
            Ok(Some(path)) => s.load_library(Some(path)),
            Err(e) => s.push_toast(NoticeTone::Error, e.to_string(), None),
            Ok(None) => {}
        });
    }

    pub fn export_library(tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Save an editable library copy".into(),
            file_name: Some("illustration.json".into()),
            ..Default::default()
        }
        .filter("Library", &["json"]);
        tx.save_file(options, |s: &mut StudioApp, result, _| match result {
            Ok(Some(path)) => {
                let json = serde_json::to_vec_pretty(&s.sheet.library).expect("string map");
                match crate::settings::write_atomic(&path, &json) {
                    Ok(()) => s.load_library(Some(path)),
                    Err(e) => s.push_toast(NoticeTone::Error, e, None),
                }
            }
            Err(e) => s.push_toast(NoticeTone::Error, e.to_string(), None),
            Ok(None) => {}
        });
    }

    pub fn pick_png_settings(tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Restore ComfyUI settings from PNG".into(),
            ..Default::default()
        }
        .filter("PNG", &["png"]);
        tx.open_file(options, |s: &mut StudioApp, result, _| match result {
            Ok(Some(path)) => {
                if let Err(e) = s.restore_png(&path) {
                    s.push_toast(NoticeTone::Error, e, None);
                }
            }
            Err(e) => s.push_toast(NoticeTone::Error, e.to_string(), None),
            Ok(None) => {}
        });
    }

    fn restore_png(&mut self, path: &Path) -> Result<(), String> {
        let raw = png_prompt(path)?;
        let name = path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("PNG settings");
        let wf = import_workflow(
            &raw,
            name,
            &self.definitions,
            WorkflowSource::Imported,
            None,
        )?;
        if primary_prompt_target(&wf.prompt).is_none() || !wf.issues.is_empty() {
            return Err("This PNG has no usable ComfyUI generation prompt.".into());
        }
        // Import into a fresh local tab. A running loop must never submit
        // metadata from a file on the user's behalf.
        self.set_generate_forever(false, self.clock);
        self.sync_prompt_edits_to_workflow();
        self.stash_outgoing_draft();
        self.capture_baseline(&wf);
        let id = wf.id.clone();
        self.workflows.push(wf);
        self.select_workflow_as_is(&id);
        self.seed_mode = SeedMode::Fixed;
        self.batch_runs = 1;
        self.panel_details = false;
        self.sheet.picker = None;
        self.sheet.random.fill(false);
        self.sheet.reconcile(&self.prompt_edit.text);
        self.push_toast(
            NoticeTone::Success,
            format!("Restored settings from {name}."),
            None,
        );
        Ok(())
    }
}

// Only the ComfyUI text chunks are needed. Skip the pixel stream.
fn png_prompt(path: &Path) -> Result<serde_json::Value, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_limits(png::Limits {
        bytes: 16 * 1024 * 1024,
    });
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    reader.finish().map_err(|e| e.to_string())?;
    let info = reader.info();
    for key in ["prompt", "workflow"] {
        let text = if let Some(c) = info
            .uncompressed_latin1_text
            .iter()
            .find(|c| c.keyword == key)
        {
            c.text.clone()
        } else if let Some(c) = info.utf8_text.iter().find(|c| c.keyword == key) {
            c.get_text().map_err(|e| e.to_string())?
        } else if let Some(c) = info
            .compressed_latin1_text
            .iter()
            .find(|c| c.keyword == key)
        {
            c.get_text().map_err(|e| e.to_string())?
        } else {
            continue;
        };
        return serde_json::from_str(&text).map_err(|e| format!("Invalid PNG {key}. {e}"));
    }
    Err("This PNG has no ComfyUI prompt or workflow metadata.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use comfy_core::workflows::prompt_text;

    #[test]
    fn random_fields_roll_per_job_and_fixed_fields_survive() {
        let mut s = StudioApp::init();
        s.show_sheet(true);
        s.choose_asset(0, "star gazer".into());
        s.choose_asset(1, "blue jacket".into());
        s.toggle_random(2);
        s.toggle_random(4);
        s.batch_runs = 3;
        s.set_generate_forever(true, 1.);
        assert_eq!(s.queue.len(), 3);
        let prompts: Vec<_> = s.queue.iter().map(|j| prompt_text(&j.prompt)).collect();
        assert!(
            prompts
                .iter()
                .all(|p| p.contains("star gazer, blue jacket"))
        );
        assert!(prompts.windows(2).all(|pair| pair[0] != pair[1]));
        assert_eq!(prompts[2], s.prompt_edit.text);
        assert_ne!(
            crate::state::take_seed(&s.queue[0].prompt),
            crate::state::take_seed(&s.queue[1].prompt)
        );
        s.sheet.edits[2].replace_text("turning");
        s.edit_field(2);
        s.roll_fields();
        assert_eq!(s.sheet.edits[2].text, "turning");
        assert_ne!(s.prompt_edit.text, prompts[2]);
        assert_eq!(prompt_text(&s.queue[2].prompt), prompts[2]);
    }

    #[test]
    fn freeform_replacements_win_and_library_errors_keep_the_current_assets() {
        let mut s = StudioApp::init();
        s.show_sheet(true);
        s.choose_asset(0, "violinist".into());
        s.toggle_random(4);
        s.prompt_edit.replace_text("a completely different subject");
        assert!(!s.roll_fields());
        assert_eq!(s.sheet.edits[BASE].text, s.prompt_edit.text);
        assert!(s.sheet.edits[..BASE].iter().all(|e| e.text.is_empty()));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        std::fs::write(&path, r#"{"pose":{"Flying":"in flight"}}"#).unwrap();
        s.sheet.load(Some(path.clone())).unwrap();
        std::fs::write(&path, r#"{"poses":{"Flying":"in flight"}}"#).unwrap();
        assert!(s.sheet.load(Some(path)).is_err());
        s.toggle_random(2);
        assert_eq!(
            s.prompt_edit.text,
            "a completely different subject, in flight"
        );
    }

    #[test]
    fn history_restores_the_scene_and_subject_without_splitting_tags() {
        let mut app = StudioApp::init();
        app.show_sheet(true);
        app.prompt_edit.replace_text("pencil, watercolor");
        app.sheet.reconcile(&app.prompt_edit.text);
        app.choose_asset(0, "violinist, round glasses".into());
        app.choose_asset(5, "(wide angle:1.2)".into());
        app.choose_asset(6, "boarding a train, waving goodbye".into());
        app.choose_asset(7, "東京駅, platform 7".into());
        app.toggle_random(9);
        app.generate(0.);
        let take = app.queue[0].summary.clone();
        let settings = app.settings_snapshot();
        let mut restored = Sheet::new(true, &take, settings.illustration_layouts);
        assert_eq!(restored.edits[BASE].text, "pencil, watercolor");
        assert_eq!(restored.edits[0].text, "violinist, round glasses");
        assert_eq!(restored.edits[6].text, "boarding a train, waving goodbye");
        assert_eq!(restored.edits[7].text, "東京駅, platform 7");
        assert!(!restored.random.contains(&true));
        assert_eq!(restored.compose(), take);
    }

    #[test]
    fn png_settings_open_a_local_draft_and_stop_the_loop() {
        let mut s = StudioApp::init();
        let wf = s.active_workflow().unwrap().clone();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fixture.png");
        {
            let mut encoder = png::Encoder::new(std::fs::File::create(&path).unwrap(), 1, 1);
            encoder
                .add_text_chunk("prompt".into(), serde_json::to_string(&wf.prompt).unwrap())
                .unwrap();
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[0]).unwrap();
        }
        s.auto_queue = true;
        s.restore_png(&path).unwrap();
        let restored = s.active_workflow().unwrap();
        assert_ne!(restored.id, wf.id);
        assert_eq!(restored.prompt, wf.prompt);
        assert_eq!(s.seed_mode, SeedMode::Fixed);
        assert!(!s.auto_queue && s.queue.is_empty());
    }
}
