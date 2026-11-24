//! Images brought in from outside the app: dropped on the Studio, pasted, or picked
//! with the file dialog. Each one becomes a take in the current project, uploaded once
//! to the server's input folder as `comfy-studio/cs-<sha256-12>.<ext>` (AGENTS.md), so
//! Edit, Vary and Animate can use it as their source like any generated image.
use crate::state::{NoticeTone, StudioApp, WorkerMessage};
use comfy_core::client::INPUT_SUBFOLDER;
use comfy_core::types::{ActionKind, Asset, Dimensions, GenerationResult, MediaKind};
use rune::{Tx, file_dialog::FileDialogOptions};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

pub const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp"];
const MAX_IMPORT_BYTES: usize = 64 * 1024 * 1024;
/// Most files one drop or paste brings in.
const MAX_PER_DROP: usize = 8;

/// What a drop or paste carries, before anything is read.
pub enum ImportSource {
    File(PathBuf),
    /// Encoded bytes and a label (a pasted screenshot has no file name).
    Bytes(Vec<u8>, String),
}

pub struct Imported {
    pub take: GenerationResult,
    pub image: Option<rune::Image>,
}

/// The format of `bytes` from its magic number: extension and MIME type.
pub fn sniff(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("png", "image/png"))
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(("jpg", "image/jpeg"))
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(("webp", "image/webp"))
    } else {
        None
    }
}

/// Width and height from the file header alone, without decoding.
pub fn header_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let be32 = |i: usize| bytes.get(i..i + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    let le16 = |i: usize| bytes.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as u32);
    let le24 = |i: usize| {
        bytes
            .get(i..i + 3)
            .map(|b| b[0] as u32 | (b[1] as u32) << 8 | (b[2] as u32) << 16)
    };
    match sniff(bytes)?.0 {
        "png" => Some((be32(16)?, be32(20)?)),
        "jpg" => {
            let mut i = 2;
            while i + 9 < bytes.len() {
                if bytes[i] != 0xff {
                    i += 1;
                    continue;
                }
                let marker = bytes[i + 1];
                let len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
                // Start-of-frame markers, except DHT (c4), JPG (c8) and DAC (cc).
                if (0xc0..=0xcf).contains(&marker) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
                    let h = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                    let w = u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]) as u32;
                    return Some((w, h));
                }
                i += 2 + len;
            }
            None
        }
        "webp" => match bytes.get(12..16)? {
            b"VP8X" => Some((le24(24)? + 1, le24(27)? + 1)),
            b"VP8 " => Some((le16(26)? & 0x3fff, le16(28)? & 0x3fff)),
            b"VP8L" => {
                let b = bytes.get(21..25)?;
                let bits = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
            }
            _ => None,
        },
        _ => None,
    }
}

/// The server-side name for these bytes: the same image always gets the same name, so
/// importing it twice reuses one file.
pub fn upload_name(bytes: &[u8], ext: &str) -> (String, String) {
    let digest = format!("{:x}", Sha256::digest(bytes));
    let short = digest[..12].to_string();
    (format!("cs-{short}.{ext}"), short)
}

fn read(source: ImportSource) -> Result<(Vec<u8>, String), String> {
    match source {
        ImportSource::Bytes(bytes, label) => Ok((bytes, label)),
        ImportSource::File(path) => {
            let label = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Image")
                .to_string();
            let size = std::fs::metadata(&path)
                .map_err(|e| format!("Couldn't open {label}: {e}"))?
                .len();
            if size as usize > MAX_IMPORT_BYTES {
                return Err(format!("{label} is over 64 MB, too large to use."));
            }
            let bytes = std::fs::read(&path).map_err(|e| format!("Couldn't read {label}: {e}"))?;
            Ok((bytes, label))
        }
    }
}

/// Build the take for an imported image. `uploaded` is the server's own name for it.
fn imported_take(
    short: &str,
    uploaded: &str,
    label: String,
    size: Option<(u32, u32)>,
    server: String,
    project: Option<String>,
) -> GenerationResult {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    GenerationResult {
        id: format!("import-{short}"),
        prompt_id: format!("import-{short}"),
        node_id: String::new(),
        asset: Asset {
            filename: uploaded.to_string(),
            subfolder: INPUT_SUBFOLDER.to_string(),
            kind: "input".into(),
            revision: None,
        },
        prompt: Default::default(),
        title: label,
        workflow: "Imported".into(),
        created: now,
        duration_secs: None,
        dimensions: size.map(|(width, height)| Dimensions { width, height }),
        media: MediaKind::Image,
        server,
        by_studio: true,
        action: ActionKind::Create,
        parent: None,
        project,
        animated: false,
        frame_rate: None,
        frame_count: None,
        input_ref: Some(format!("{INPUT_SUBFOLDER}/{uploaded}")),
    }
}

impl StudioApp {
    /// Offer the native Open dialog for images, then import what's picked.
    pub fn pick_images(tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Add an image".into(),
            ..Default::default()
        }
        .filter("Images", IMAGE_EXTENSIONS);
        tx.open_file(options, |s: &mut StudioApp, result, _| match result {
            Ok(Some(path)) => {
                let role = s.default_image_role();
                s.import_images(vec![ImportSource::File(path)], role)
            }
            Ok(None) => {}
            Err(e) => s.push_toast(
                NoticeTone::Error,
                format!("The file picker didn't open: {e}"),
                None,
            ),
        });
    }

    /// A paste that carries an image, or image files: import them and take the paste.
    /// Text alone is left to whatever field has focus.
    pub fn paste_images(&mut self, content: &rune::ClipboardContent) -> bool {
        // An image given to the prompt bar is meant to be worked on, not just filed:
        // it becomes the source of the first thing a workflow here can do with it.
        let role = self.default_image_role();
        if let Some(image) = content.image() {
            let label = "Pasted image".to_string();
            self.import_images(vec![ImportSource::Bytes(image.png().to_vec(), label)], role);
            return true;
        }
        let files: Vec<PathBuf> = content
            .files()
            .iter()
            .filter(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| IMAGE_EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
            })
            .cloned()
            .collect();
        if files.is_empty() {
            return false;
        }
        self.import_paths(&files, role);
        true
    }

    /// What an image added from the prompt bar is for: Edit when a workflow here can
    /// edit, else Vary, else Animate. None leaves it in the feed as a plain take.
    pub fn default_image_role(&self) -> Option<ActionKind> {
        let available = self.available_actions();
        [ActionKind::Edit, ActionKind::Vary, ActionKind::Animate]
            .into_iter()
            .find(|a| available[*a as usize])
    }

    /// Files dropped or pasted: keep the images, say what was left out.
    pub fn import_paths(&mut self, paths: &[PathBuf], role: Option<ActionKind>) {
        let (images, other): (Vec<_>, Vec<_>) = paths.iter().partition(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| IMAGE_EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
        });
        if !other.is_empty() {
            self.push_toast(
                NoticeTone::Error,
                if other.len() == 1 {
                    "That file isn't a PNG, JPEG or WebP image.".to_string()
                } else {
                    format!("{} files aren't PNG, JPEG or WebP images.", other.len())
                },
                None,
            );
        }
        let sources = images
            .into_iter()
            .map(|p| ImportSource::File(p.clone()))
            .collect();
        self.import_images(sources, role);
    }

    /// Read, upload and add each image as a take. With `role`, the first one is then
    /// armed as the source of that action (Edit, Vary or Animate).
    pub fn import_images(&mut self, sources: Vec<ImportSource>, role: Option<ActionKind>) {
        if sources.is_empty() {
            return;
        }
        if sources.len() > MAX_PER_DROP {
            self.push_toast(
                NoticeTone::Info,
                format!("Added the first {MAX_PER_DROP} images."),
                None,
            );
        }
        let server = self.project_server().to_string();
        let project = Some(self.active_project.clone());
        let demo = self.demo_mode;
        let live = (!demo).then(|| (self.client.clone(), self.profile.url.clone()));
        let (Some(rt), Some(tx), Some(wake)) =
            (self.tokio_rt.clone(), self.tx.clone(), self.waker.clone())
        else {
            return;
        };
        let cache = self.image_cache.clone();
        let epoch = self.connection_gen;
        self.imports_pending += sources.len().min(MAX_PER_DROP);
        for (n, source) in sources.into_iter().take(MAX_PER_DROP).enumerate() {
            let role = if n == 0 { role } else { None };
            let (server, project, live, tx, wake, cache) = (
                server.clone(),
                project.clone(),
                live.clone(),
                tx.clone(),
                wake.clone(),
                cache.clone(),
            );
            rt.spawn(async move {
                let result = async {
                    let (bytes, label) = tokio::task::spawn_blocking(move || read(source))
                        .await
                        .map_err(|e| e.to_string())??;
                    if bytes.len() > MAX_IMPORT_BYTES {
                        return Err(format!("{label} is over 64 MB, too large to use."));
                    }
                    let (ext, mime) = sniff(&bytes)
                        .ok_or_else(|| format!("{label} isn't a PNG, JPEG or WebP image."))?;
                    let size = header_size(&bytes);
                    let (name, short) = upload_name(&bytes, ext);
                    let uploaded = match live {
                        Some((Some(client), url)) => {
                            let response = client
                                .upload_image(&url, name, mime, bytes.clone(), Some(INPUT_SUBFOLDER))
                                .await
                                .map_err(|e| format!("Couldn't upload {label}: {e}"))?;
                            let name = response["name"].as_str().filter(|s| {
                                !s.is_empty()
                                    && !s.contains(['/', '\\', ':', '\0'])
                                    && !matches!(*s, "." | "..")
                            });
                            match (response["subfolder"].as_str(), name) {
                                (Some(INPUT_SUBFOLDER), Some(name)) => name.to_string(),
                                _ => {
                                    return Err(
                                        "The server stored the image somewhere unexpected.".into()
                                    );
                                }
                            }
                        }
                        Some((None, _)) => return Err("No server connection.".into()),
                        None => name,
                    };
                    let image = match cache {
                        Some(cache) => tokio::task::spawn_blocking(move || {
                            let image = cache.load(bytes);
                            image.wait().ok().map(|_| image)
                        })
                        .await
                        .ok()
                        .flatten(),
                        None => None,
                    };
                    Ok(Imported {
                        take: imported_take(&short, &uploaded, label, size, server, project),
                        image,
                    })
                }
                .await;
                let _ = tx.send(WorkerMessage::Scoped(
                    epoch,
                    Box::new(WorkerMessage::ImageImported(Box::new(result), role)),
                ));
                wake();
            });
        }
    }

    pub(crate) fn image_imported(
        &mut self,
        result: Result<Imported, String>,
        role: Option<ActionKind>,
    ) {
        self.imports_pending = self.imports_pending.saturating_sub(1);
        match result {
            Ok(Imported { take, image }) => {
                let id = take.id.clone();
                let title = take.title.clone();
                // Imported again after a removal: bring it back.
                for p in &mut self.projects {
                    p.removed.retain(|r| r != &id);
                }
                self.apply_history_results(vec![take]);
                if let Some(image) = image {
                    self.cache_image(id.clone(), image);
                }
                self.select_result(&id);
                match role {
                    Some(action)
                        if self.available_actions()[action as usize]
                            && self.take(&id).is_some_and(|r| self.eligible_source(r)) =>
                    {
                        // Armed, not run: the person writes the prompt first.
                        self.arm_action(action, &id, false);
                    }
                    Some(action) => self.push_toast(
                        NoticeTone::Info,
                        format!("No workflow here can {} yet", action.label().to_lowercase()),
                        None,
                    ),
                    None => self.push_toast(NoticeTone::Success, format!("Added {title}"), None),
                }
            }
            Err(e) => self.push_toast(NoticeTone::Error, e, None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        b.extend_from_slice(&w.to_be_bytes());
        b.extend_from_slice(&h.to_be_bytes());
        b.extend_from_slice(&[8, 6, 0, 0, 0]);
        b
    }

    #[test]
    fn formats_are_told_by_their_bytes_not_their_names() {
        assert_eq!(sniff(&png(3, 2)), Some(("png", "image/png")));
        assert_eq!(header_size(&png(1216, 832)), Some((1216, 832)));
        assert_eq!(sniff(b"GIF89a......"), None);
        let jpeg = [
            0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 11, 8, 0x03, 0x40, 0x04, 0xc0, 3,
            0, 0, 0,
        ];
        assert_eq!(header_size(&jpeg), Some((1216, 832)));
        let mut webp = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0".to_vec();
        webp.extend_from_slice(&[0xbf, 0x04, 0x00, 0x3f, 0x03, 0x00]);
        assert_eq!(header_size(&webp), Some((1216, 832)));
    }

    #[test]
    fn the_same_image_always_gets_the_same_server_name() {
        let (a, short) = upload_name(&png(4, 4), "png");
        assert_eq!(a, upload_name(&png(4, 4), "png").0);
        assert!(a.starts_with("cs-") && a.ends_with(".png") && a.len() == "cs-.png".len() + 12);
        assert_ne!(a, upload_name(&png(4, 5), "png").0);
        let take = imported_take(&short, &a, "Photo".into(), Some((4, 4)), "s".into(), None);
        assert_eq!(take.input_ref.as_deref(), Some(format!("comfy-studio/{a}").as_str()));
        assert_eq!(
            comfy_core::capabilities::source_value(&take.asset).as_deref(),
            Some(format!("comfy-studio/{a} [input]").as_str())
        );
    }
}
