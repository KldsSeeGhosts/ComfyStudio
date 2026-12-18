use crate::state::StudioApp;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
    time::SystemTime,
};
const LIMIT: u64 = 2 * 1024 * 1024 * 1024;
/// Stills disk cache bound (brief 7): decoded pictures are cheap to refetch online,
/// but a restart or an offline session would show empty wells without them. Only
/// bounded, re-encoded display PNGs (no source metadata) are stored, in a new
/// versioned directory, so raw server bytes never land on disk as pictures.
pub const STILLS_LIMIT: u64 = 512 * 1024 * 1024;
/// One display copy may not exceed this, whatever the source picture was.
pub const MAX_STILL_BYTES: u64 = 64 * 1024 * 1024;
#[derive(Default)]
struct WriteState {
    totals: HashMap<PathBuf, u64>,
    next_ticket: u64,
    pending_stills: HashMap<PathBuf, u64>,
}

/// Serializes disk cache writes, tracks cached per-directory byte totals so
/// normal writes avoid scanning every cached file with `read_dir` + `stat`, and
/// cancels deferred still writes when the still is deleted or evicted.
static WRITES: LazyLock<Mutex<WriteState>> = LazyLock::new(|| Mutex::new(WriteState::default()));

/// Registration for a deferred still PNG write. Deleting or evicting the still
/// clears its entry under `WRITES`, so a persist that runs afterward writes nothing.
pub struct PendingStillWrite {
    path: PathBuf,
    ticket: u64,
    consumed: bool,
}

impl PendingStillWrite {
    fn is_active(&self) -> bool {
        let state = WRITES.lock().unwrap_or_else(|e| e.into_inner());
        state.pending_stills.get(&self.path) == Some(&self.ticket)
    }
}

impl Drop for PendingStillWrite {
    fn drop(&mut self) {
        if !self.consumed {
            let mut state = WRITES.lock().unwrap_or_else(|e| e.into_inner());
            if state.pending_stills.get(&self.path) == Some(&self.ticket) {
                state.pending_stills.remove(&self.path);
            }
        }
    }
}

fn begin_persist_path(path: PathBuf) -> PendingStillWrite {
    let mut state = WRITES.lock().unwrap_or_else(|e| e.into_inner());
    state.next_ticket = state.next_ticket.wrapping_add(1).max(1);
    let ticket = state.next_ticket;
    state.pending_stills.insert(path.clone(), ticket);
    PendingStillWrite {
        path,
        ticket,
        consumed: false,
    }
}

/// Register a pending deferred disk write for a still before publishing
/// `AssetReady`, so a delete or eviction can cancel it before it lands.
pub fn begin_still_persist(key: &str) -> Option<PendingStillWrite> {
    Some(begin_persist_path(still_path(key)?))
}

fn cache_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    #[cfg(target_os = "macos")]
    let dir = PathBuf::from(std::env::var_os("HOME")?).join("Library/Caches");
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let dir = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache")))?;
    Some(dir.join("comfy-studio/media"))
}

pub fn path(id: &str, name: &str) -> Option<PathBuf> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    if !matches!(ext.as_str(), "mp4" | "mov" | "webm" | "mkv") {
        return None;
    }
    Some(
        cache_dir()?
            .join(format!("{:x}.{ext}", Sha256::digest(id.as_bytes()))),
    )
}

/// Disk key for one still: the server and file identity, never a bare filename, so
/// two servers (or an output and a temp file) cannot collide.
pub fn still_key(server: &str, asset: &comfy_core::types::Asset) -> String {
    format!(
        "{:x}",
        Sha256::digest(
            format!(
                "{server}|{}|{}|{}|{}",
                asset.filename,
                asset.subfolder,
                asset.kind,
                asset.revision.as_deref().unwrap_or("")
            )
            .as_bytes()
        )
    )
}

pub fn still_path(key: &str) -> Option<PathBuf> {
    Some(cache_dir()?.join("stills-v2").join(format!("{key}.png")))
}

pub fn load_still_disk(key: &str) -> Option<Vec<u8>> {
    let path = still_path(key)?;
    let bytes = fs::read(&path).ok()?;
    let _ = hit(&path);
    Some(bytes)
}

pub fn store_still_disk(key: &str, bytes: &[u8]) -> io::Result<()> {
    if bytes.len() as u64 > MAX_STILL_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Still exceeds the display cache limit",
        ));
    }
    let path = still_path(key).ok_or_else(|| {
        io::Error::new(io::ErrorKind::NotFound, "No cache directory")
    })?;
    store_with_limit(&path, bytes, STILLS_LIMIT)
}

/// Drop one cached display copy, for a confirmed deletion, a local removal, or a
/// copy that no longer decodes.
pub fn evict_still_disk(key: &str) {
    if let Some(path) = still_path(key) {
        evict_path(&path);
    }
}

fn evict_path(path: &Path) {
    let mut state = WRITES.lock().unwrap_or_else(|e| e.into_inner());
    state.pending_stills.remove(path);
    let old_len = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if fs::remove_file(path).is_ok()
        && let Some(dir) = path.parent()
        && let Some(total) = state.totals.get_mut(dir)
    {
        *total = total.saturating_sub(old_len);
    }
}
pub fn hit(path: &Path) -> bool {
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .and_then(|f| f.set_modified(SystemTime::now()))
        .is_ok()
}
pub fn store(path: &Path, bytes: &[u8]) -> io::Result<()> {
    store_with_limit(path, bytes, LIMIT)
}
fn store_with_limit(path: &Path, bytes: &[u8], limit: u64) -> io::Result<()> {
    store_with_limit_checked(path, bytes, limit, None)
}
fn store_with_limit_checked(
    path: &Path,
    bytes: &[u8],
    limit: u64,
    required_ticket: Option<u64>,
) -> io::Result<()> {
    if bytes.len() as u64 > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Clip exceeds the media cache limit",
        ));
    }
    let mut state = WRITES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(ticket) = required_ticket {
        if state.pending_stills.get(path) != Some(&ticket) {
            return Ok(());
        }
        state.pending_stills.remove(path);
    } else {
        state.pending_stills.remove(path);
    }
    let dir = path.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Cache path has no parent directory",
        )
    })?;
    fs::create_dir_all(dir)?;
    let old_len = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.persist(path)?;
    let new_len = bytes.len() as u64;
    if let Some(cached_total) = state.totals.get_mut(dir) {
        let next = cached_total.saturating_sub(old_len).saturating_add(new_len);
        if next <= limit {
            *cached_total = next;
            return Ok(());
        }
    }
    let mut files = vec![];
    let mut total = 0;
    for entry in fs::read_dir(dir)? {
        let e = entry?;
        let p = e.path();
        if !e.file_type()?.is_file()
            || p.file_stem()
                .and_then(|v| v.to_str())
                .is_none_or(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            continue;
        }
        let m = e.metadata()?;
        total += m.len();
        if p != path {
            files.push((m.modified()?, m.len(), p))
        }
    }
    if total > limit {
        files.sort_unstable_by_key(|e| e.0);
        for (_, size, p) in files {
            if total <= limit {
                break;
            }
            if fs::remove_file(p).is_ok() {
                total -= size
            }
        }
    }
    state.totals.insert(dir.to_path_buf(), total);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hits_preserve_recent_clips_during_eviction() {
        let dir = tempfile::tempdir().unwrap();
        let file = |id: &str| {
            dir.path()
                .join(path(id, "clip.mp4").unwrap().file_name().unwrap())
        };
        let a = file("a");
        let b = file("b");
        let c = file("c");
        for p in [&a, &b] {
            store_with_limit(p, b"abc", 6).unwrap();
            fs::OpenOptions::new()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000000))
                .unwrap();
        }
        assert!(hit(&a));
        store_with_limit(&c, b"def", 6).unwrap();
        assert!(a.exists() && !b.exists());
        assert_eq!(fs::read(c).unwrap(), b"def");
        assert!(path("id", "../clip.exe").is_none());
    }
}
impl StudioApp {
    pub fn release_hidden_player(&mut self, id: &str) {
        if !self.visible_images.contains(id)
            && self.selected_result_id.as_deref() != Some(id)
            && self.source.as_deref() != Some(id)
            && !self.tray().iter().any(|i| i == id)
        {
            self.players.remove(id);
            self.player_order.retain(|p| p != id);
        }
    }
    pub fn toggle_transport(&mut self, ids: &[String]) {
        if self.demo_mode {
            if self.demo_group != ids {
                self.demo_frame = 0;
                self.playing_demo = None;
                self.demo_group = ids.to_vec();
            }
            self.playing_demo = if self.playing_demo.is_some() {
                None
            } else {
                Some(self.clock - self.demo_frame as f64 / 12.)
            };
            return;
        }
        let pause = ids
            .iter()
            .any(|id| self.players.get(id).is_some_and(|p| p.is_playing()));
        for id in ids {
            self.activate_player(id, false);
            if let Some(p) = self.players.get(id) {
                if pause { p.pause() } else { p.play() }
            }
        }
    }
    pub fn transport(&self, ids: Vec<String>, t: &crate::theme::StudioTheme) -> rune::El {
        use crate::{icons, theme::Type, ui};
        let clip = ids
            .iter()
            .find_map(|id| self.results.iter().find(|r| &r.id == id && r.animated));
        let Some(r) = clip else { return rune::el() };
        let p = self.players.get(&r.id);
        let fps = r.frame_rate.unwrap_or(24.).max(1.) as f64;
        let duration = p
            .and_then(|p| p.duration())
            .unwrap_or_else(|| r.frame_count.unwrap_or(0) as f64 / fps);
        let time = p.map_or_else(
            || {
                if self.demo_group.contains(&r.id) {
                    (self.demo_frame as f64 / 12.) % duration.max(1. / fps)
                } else {
                    0.
                }
            },
            |p| p.time(),
        );
        let play = ids.clone();
        let playing = p.is_some_and(|p| p.is_playing()) || self.playing_demo.is_some();
        let fmt = |s: f64| format!("{}:{:02}", s as usize / 60, s as usize % 60);
        rune::row()
            .gap(6.)
            .center_y()
            .child(ui::icon_button(
                if playing { &icons::PAUSE } else { &icons::PLAY },
                if playing { "Pause" } else { "Play" },
                false,
                false,
                t,
                move |s: &mut StudioApp| s.toggle_transport(&play),
            ))
            .child(
                ui::slider(
                    "Clip position",
                    time,
                    0.,
                    duration,
                    1. / fps,
                    t,
                    move |s: &mut StudioApp, v| {
                        for id in &ids {
                            if let Some(p) = s.players.get(id) {
                                p.seek(v)
                            }
                        }
                        if s.demo_mode {
                            s.demo_group = ids.clone();
                            s.demo_frame = (v * 12.) as usize;
                            if s.playing_demo.is_some() {
                                s.playing_demo = Some(s.clock - v)
                            }
                        }
                    },
                )
                .w(220.),
            )
            .child(
                rune::text(format!("{} / {}", fmt(time), fmt(duration)))
                    .font(Type::NUM)
                    .color(t.p.muted),
            )
            .child(
                rune::text(format!(
                    "{} / {}",
                    (time * fps) as usize + 1,
                    r.frame_count.unwrap_or(0)
                ))
                .font(Type::NUM)
                .color(t.p.muted),
            )
    }
    pub fn load_demo_art(&mut self) {
        self.demo_art.clear();
        self.demo_frames.clear();
        for (i, r) in self.results.clone().into_iter().rev().enumerate() {
            self.render_demo_take(&r, i)
        }
    }
    pub fn render_demo_take(&mut self, r: &comfy_core::types::GenerationResult, index: usize) {
        use comfy_core::{demo::DemoArt, types::ActionKind::*};
        let mut art = r
            .parent
            .as_ref()
            .and_then(|id| self.demo_art.get(id))
            .copied()
            .unwrap_or(DemoArt {
                variant: index,
                jitter: 0.,
                frames: 1,
            });
        match r.action {
            Vary => art.jitter = 0.04 + 0.03 * (index % 3) as f32,
            Edit => art.variant += 1,
            Animate => art.frames = 24,
            _ => {}
        }
        self.demo_art.insert(r.id.clone(), art);
        self.render_demo_poster(r, art);
    }
    fn request_demo_pixels(
        &mut self,
        r: &comfy_core::types::GenerationResult,
        art: comfy_core::demo::DemoArt,
        frame: Option<usize>,
    ) -> Option<rune::Image> {
        let cache = self.image_cache.clone()?;
        let d = r.dimensions.unwrap_or(comfy_core::types::Dimensions {
            width: 320,
            height: 320,
        });
        let scale = 320. / d.width.max(d.height).max(1) as f64;
        let w = (d.width as f64 * scale).round().max(1.) as u32;
        let h = (d.height as f64 * scale).round().max(1.) as u32;
        let build = move || {
            cache.rgba(
                w,
                h,
                comfy_core::demo::procedural_frame_rgba(
                    w,
                    h,
                    &art,
                    1.,
                    frame.unwrap_or(0) as f32 / art.frames as f32,
                ),
            )
        };
        if self.persist_settings
            && let (Some(rt), Some(tx), Some(wake)) =
                (&self.tokio_rt, self.tx.clone(), self.waker.clone())
        {
            let id = r.id.clone();
            // Drop intermediate animation requests rather than queueing behind slow renders.
            if self
                .demo_pending
                .iter()
                .any(|(key, n)| key == &id && n.is_some() == frame.is_some())
            {
                return None;
            }
            self.demo_pending.insert((id.clone(), frame));
            let epoch = self.connection_gen;
            rt.spawn_blocking(move || {
                let _ = tx.send(crate::state::WorkerMessage::Scoped(
                    epoch,
                    Box::new(crate::state::WorkerMessage::DemoPixels(id, frame, build())),
                ));
                wake();
            });
            None
        } else {
            Some(build())
        }
    }
    pub fn render_demo_poster(
        &mut self,
        r: &comfy_core::types::GenerationResult,
        art: comfy_core::demo::DemoArt,
    ) {
        if let Some(image) = self.request_demo_pixels(r, art, None) {
            self.cache_image(r.id.clone(), image);
        }
    }
    pub fn update_demo_frames(&mut self) {
        self.demo_frames
            .retain(|id, _| self.demo_group.contains(id));
        for i in 0..self.demo_group.len() {
            let id = &self.demo_group[i];
            let Some(art) = self.demo_art.get(id).copied() else {
                continue;
            };
            let frame = self.demo_frame % art.frames.max(1) as usize;
            if frame == 0 {
                self.demo_frames.remove(id);
                continue;
            }
            if self.demo_frames.get(id).is_some_and(|(n, _)| *n == frame) {
                continue;
            }
            if let Some(r) = self.results.iter().find(|r| &r.id == id).cloned()
                && let Some(image) = self.request_demo_pixels(&r, art, Some(frame))
            {
                self.demo_frames.insert(r.id.clone(), (frame, image));
            }
        }
    }
    pub fn clip_hover(&mut self, id: &str, on: bool, reduced: bool) {
        if self.demo_mode {
            if on && !reduced {
                self.demo_group = vec![id.into()];
                self.demo_frame = 0;
                self.playing_demo = Some(self.clock)
            } else if self.demo_group.iter().any(|active| active == id) {
                self.playing_demo = None;
                self.demo_frame = 0;
                self.demo_group.clear()
            }
        } else if on {
            self.autoplay_clip = (!reduced).then(|| id.into());
            self.activate_player(id, !reduced)
        } else {
            if self.autoplay_clip.as_deref() == Some(id) {
                self.autoplay_clip = None
            }
            if let Some(p) = self.players.get(id) {
                p.pause();
                p.seek(0.)
            }
        }
    }
    pub fn stop_playback(&mut self) {
        self.playing_demo = None;
        self.demo_group.clear();
        self.demo_frame = 0;
        self.autoplay_clip = None;
        for player in self.players.values() {
            player.pause();
            player.seek(0.)
        }
    }
    pub fn activate_player(&mut self, id: &str, play: bool) {
        // A cached path may have been evicted since this session fetched it.
        if !self.players.contains_key(id) && self.clip_paths.get(id).is_some_and(|p| !p.is_file()) {
            self.clip_paths.remove(id);
        }
        let Some(path) = self.clip_paths.get(id).cloned() else {
            self.ensure_result_asset_loaded(id);
            return;
        };
        if play {
            for (other, p) in &self.players {
                if other != id {
                    p.pause();
                    p.seek(0.)
                }
            }
        }
        if !self.players.contains_key(id) {
            if self.players.len() >= 4 {
                let index = self
                    .player_order
                    .iter()
                    .position(|x| self.compare_view.is_none() || !self.tray().contains(x))
                    .unwrap_or(0);
                if let Some(old) = self.player_order.remove(index) {
                    self.players.remove(&old);
                }
            }
            let p = rune::Player::file(path);
            p.set_looping(true);
            if let Some(w) = &self.waker {
                p.set_waker(w.clone())
            }
            self.players.insert(id.into(), p);
        }
        self.player_order.retain(|x| x != id);
        self.player_order.push_back(id.into());
        if play {
            self.players[id].play()
        }
    }
}

/// The most pixels a picture is kept at for showing. MiniMax H3-Image renders near
/// 16 MP, and a grid of those at full size would fill the GPU; 8 MP still covers a 4K
/// screen.
pub const SHOWN_PIXELS: u64 = 8 * 1024 * 1024;

/// Decodes a still for the screen. One over `SHOWN_PIXELS` is scaled down first, and
/// its own size comes back beside it so the take still records what was made.
pub fn load_still(
    cache: &rune::ImageCache,
    bytes: Vec<u8>,
) -> Result<(rune::Image, Option<[u32; 2]>), String> {
    match shrink(&bytes) {
        Some((w, h, rgba, full)) => {
            let image = cache.rgba(w, h, rgba);
            image.wait().map_err(|e| e.0.clone())?;
            Ok((image, Some(full)))
        }
        None => {
            let image = cache.load(bytes);
            image.wait().map_err(|e| e.0.clone())?;
            Ok((image, None))
        }
    }
}

/// Payload retained so the bounded, metadata-free disk cache PNG can be written
/// after `AssetReady` has already delivered the decoded image to the UI.
pub enum DiskCopy {
    Rgba { w: u32, h: u32, rgba: Arc<[u8]> },
    Encoded(Arc<[u8]>),
    None,
}

fn image_reader(bytes: &[u8]) -> Option<image::ImageReader<io::Cursor<&[u8]>>> {
    let mut r = image::ImageReader::new(io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(1024 * 1024 * 1024);
    r.limits(limits);
    Some(r)
}

fn image_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    image_reader(bytes)?.into_dimensions().ok()
}

/// Separable fixed-point bilinear (Triangle) downscaler for RGBA8 buffers.
/// Keeps only two horizontally-resampled scratch rows in L1 cache (~23 KiB at 2896 px)
/// instead of allocating a full-height intermediate image, and uses 8-bit fixed-point
/// weights so LLVM auto-vectorizes the vertical blend cleanly.
fn downscale_rgba_bilinear(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 {
        return Vec::new();
    }
    let sw_u = sw as usize;
    let sh_u = sh as usize;
    let dw_u = dw as usize;
    let dh_u = dh as usize;
    let stride = sw_u * 4;
    let out_stride = dw_u * 4;

    let x_scale = sw as f64 / dw as f64;
    let max_x = (sw_u - 1) as f64;
    let x_lut: Vec<(usize, usize, u32, u32)> = (0..dw_u)
        .map(|x| {
            let fx = ((x as f64 + 0.5) * x_scale - 0.5).clamp(0.0, max_x);
            let x0 = fx.floor() as usize;
            let x1 = (x0 + 1).min(sw_u - 1);
            let w1 = ((fx - x0 as f64) * 256.0 + 0.5) as u32;
            let w0 = 256 - w1;
            (x0 * 4, x1 * 4, w0, w1)
        })
        .collect();

    let resample_row = |sy: usize, dst: &mut [u16]| {
        let row = &src[sy * stride..(sy + 1) * stride];
        for (dst_px, &(i0, i1, w0, w1)) in dst.chunks_exact_mut(4).zip(&x_lut) {
            dst_px[0] = (u32::from(row[i0]) * w0 + u32::from(row[i1]) * w1) as u16;
            dst_px[1] = (u32::from(row[i0 + 1]) * w0 + u32::from(row[i1 + 1]) * w1) as u16;
            dst_px[2] = (u32::from(row[i0 + 2]) * w0 + u32::from(row[i1 + 2]) * w1) as u16;
            dst_px[3] = (u32::from(row[i0 + 3]) * w0 + u32::from(row[i1 + 3]) * w1) as u16;
        }
    };

    let mut out = vec![0u8; dh_u * out_stride];
    let mut cache_a = vec![0u16; out_stride];
    let mut cache_b = vec![0u16; out_stride];
    let mut cached_ya: Option<usize> = None;
    let mut cached_yb: Option<usize> = None;

    let y_scale = sh as f64 / dh as f64;
    let max_y = (sh_u - 1) as f64;
    for y in 0..dh_u {
        let fy = ((y as f64 + 0.5) * y_scale - 0.5).clamp(0.0, max_y);
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(sh_u - 1);
        let wy1 = ((fy - y0 as f64) * 256.0 + 0.5) as u32;
        let wy0 = 256 - wy1;

        if cached_ya != Some(y0) {
            if cached_yb == Some(y0) {
                std::mem::swap(&mut cache_a, &mut cache_b);
                std::mem::swap(&mut cached_ya, &mut cached_yb);
            } else {
                resample_row(y0, &mut cache_a);
                cached_ya = Some(y0);
            }
        }
        let dst_row = &mut out[y * out_stride..(y + 1) * out_stride];
        if y0 == y1 || wy1 == 0 {
            for (d, &a) in dst_row.iter_mut().zip(&cache_a) {
                *d = ((u32::from(a) + 128) >> 8) as u8;
            }
        } else {
            if cached_yb != Some(y1) {
                resample_row(y1, &mut cache_b);
                cached_yb = Some(y1);
            }
            for ((d, &a), &b) in dst_row.iter_mut().zip(&cache_a).zip(&cache_b) {
                *d = ((u32::from(a) * wy0 + u32::from(b) * wy1 + 32_768) >> 16) as u8;
            }
        }
    }
    out
}

/// Decode a picture to the RGBA copy shown on screen: over `SHOWN_PIXELS` it is
/// scaled down first. Width, height, RGBA and the picture's own size.
fn decode_display_rgba_with_size(
    bytes: &[u8],
    dims: Option<(u32, u32)>,
) -> Option<(u32, u32, Vec<u8>, [u32; 2])> {
    let reader = image_reader(bytes)?;
    let (w, h) = match dims {
        Some(d) => d,
        None => reader.into_dimensions().ok()?,
    };
    let picture = image_reader(bytes)?.decode().ok()?.into_rgba8();
    let full = [w, h];
    match shown_size(w, h) {
        Some((nw, nh)) => {
            let small = downscale_rgba_bilinear(picture.as_raw(), picture.width(), picture.height(), nw, nh);
            Some((nw, nh, small, full))
        }
        None => Some((w, h, picture.into_raw(), full)),
    }
}

fn decode_display_rgba(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>, [u32; 2])> {
    decode_display_rgba_with_size(bytes, None)
}

/// The smaller copy of a picture over `SHOWN_PIXELS`, as width, height, RGBA and its
/// own size. `None` for one that fits (header-checked without decoding), or one this
/// can't read (the cache says why).
fn shrink(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>, [u32; 2])> {
    let (w, h) = image_dimensions(bytes)?;
    shown_size(w, h)?;
    decode_display_rgba_with_size(bytes, Some((w, h)))
}

fn encode_display_png(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    use image::{
        ExtendedColorType, ImageEncoder,
        codecs::png::{CompressionType, FilterType, PngEncoder},
    };
    let expected = usize::try_from(w).ok()?.checked_mul(usize::try_from(h).ok()?)?.checked_mul(4)?;
    if rgba.len() != expected {
        return None;
    }
    let mut out = Vec::new();
    let encoder = PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Sub);
    encoder
        .write_image(rgba, w, h, ExtendedColorType::Rgba8)
        .ok()?;
    (out.len() as u64 <= MAX_STILL_BYTES).then_some(out)
}

/// The bounded display PNG for a picture: decoded, shown at most at
/// `SHOWN_PIXELS`, and re-encoded, so no source metadata survives. `None` when
/// the picture cannot be read or the copy would pass the size bound.
pub fn display_png(bytes: &[u8]) -> Option<Vec<u8>> {
    let (w, h, rgba, _full) = decode_display_rgba(bytes)?;
    encode_display_png(w, h, &rgba)
}

/// Decode a still for the screen immediately and hand back a `DiskCopy` so the
/// caller can persist the metadata-free display PNG off the UI critical path.
pub fn load_for_screen(
    cache: &rune::ImageCache,
    bytes: Vec<u8>,
) -> Result<(rune::Image, Option<[u32; 2]>, DiskCopy), String> {
    match image_dimensions(&bytes) {
        Some((w, h)) if shown_size(w, h).is_none() => {
            let shared: Arc<[u8]> = bytes.into();
            let image = cache.load(shared.clone());
            image.wait().map_err(|e| e.0.clone())?;
            Ok((image, Some([w, h]), DiskCopy::Encoded(shared)))
        }
        Some((w, h)) => {
            let (w, h, rgba, full) = decode_display_rgba_with_size(&bytes, Some((w, h)))
                .ok_or_else(|| "Not a picture".to_string())?;
            let shared: Arc<[u8]> = rgba.into();
            let image = cache.rgba(w, h, shared.clone());
            image.wait().map_err(|e| e.0.clone())?;
            Ok((image, Some(full), DiskCopy::Rgba { w, h, rgba: shared }))
        }
        None => {
            let (image, full) = load_still(cache, bytes)?;
            Ok((image, full, DiskCopy::None))
        }
    }
}

/// Encode and store a `DiskCopy` returned by `load_for_screen` into `stills-v2`
/// unless its pending write was cancelled by a delete or eviction.
pub fn persist_disk_copy(mut pending: PendingStillWrite, copy: DiskCopy) {
    if !pending.is_active() {
        pending.consumed = true;
        return;
    }
    let png = match copy {
        DiskCopy::Rgba { w, h, rgba } => encode_display_png(w, h, &rgba),
        DiskCopy::Encoded(bytes) => display_png(&bytes),
        DiskCopy::None => None,
    };
    if let Some(png) = png
        && (png.len() as u64) <= MAX_STILL_BYTES
    {
        let _ = store_with_limit_checked(&pending.path, &png, STILLS_LIMIT, Some(pending.ticket));
        pending.consumed = true;
    }
}

/// Decode a still for the screen and return its bounded display PNG beside it,
/// from the same decode. The PNG is empty when it would pass the size bound.
pub fn load_display(
    cache: &rune::ImageCache,
    bytes: Vec<u8>,
) -> Result<(rune::Image, Option<[u32; 2]>, Vec<u8>), String> {
    let (w, h, rgba, full) =
        decode_display_rgba(&bytes).ok_or_else(|| "Not a picture".to_string())?;
    let png = encode_display_png(w, h, &rgba).unwrap_or_default();
    let image = cache.rgba(w, h, rgba);
    image.wait().map_err(|e| e.0.clone())?;
    Ok((image, Some(full), png))
}

/// Decode a still already stored as a bounded display copy. Reading the
/// cache back needs no second encode: the stored PNG is metadata-free and
/// shown-size by construction, so this checks the header and decodes directly
/// through Rune's cache without hashing raw RGBA.
pub fn load_cached_display(
    cache: &rune::ImageCache,
    bytes: Vec<u8>,
) -> Result<(rune::Image, Option<[u32; 2]>), String> {
    let (w, h) = image_dimensions(&bytes).ok_or_else(|| "Not a picture".to_string())?;
    if shown_size(w, h).is_none() {
        let image = cache.load(bytes);
        image.wait().map_err(|e| e.0.clone())?;
        Ok((image, Some([w, h])))
    } else {
        let (nw, nh, rgba, full) = decode_display_rgba_with_size(&bytes, Some((w, h)))
            .ok_or_else(|| "Not a picture".to_string())?;
        let image = cache.rgba(nw, nh, rgba);
        image.wait().map_err(|e| e.0.clone())?;
        Ok((image, Some(full)))
    }
}

/// The size a `w` by `h` picture is shown at, when it's over `SHOWN_PIXELS`.
pub fn shown_size(w: u32, h: u32) -> Option<(u32, u32)> {
    let pixels = u64::from(w) * u64::from(h);
    if pixels <= SHOWN_PIXELS || w == 0 || h == 0 {
        return None;
    }
    let k = (SHOWN_PIXELS as f64 / pixels as f64).sqrt();
    let side = |v: u32| ((f64::from(v) * k).floor() as u32).max(1);
    Some((side(w), side(h)))
}

#[cfg(test)]
mod still_tests {
    use super::*;

    #[test]
    fn big_pictures_are_shown_from_a_smaller_copy() {
        assert_eq!(shown_size(1024, 1024), None);
        assert_eq!(shown_size(2048, 2048), None, "4 MP stays as it is");
        let (w, h) = shown_size(4096, 4096).unwrap();
        assert!(u64::from(w) * u64::from(h) <= SHOWN_PIXELS);
        assert_eq!(w, h);
        let (w, h) = shown_size(6272, 2688).unwrap();
        assert!((f64::from(w) / f64::from(h) - 6272.0 / 2688.0).abs() < 0.01, "keeps its shape");

        let mut png = Vec::new();
        image::RgbaImage::new(3200, 3200)
            .write_to(&mut io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let (w, h, rgba, full) = shrink(&png).expect("over 8 MP");
        assert_eq!(full, [3200, 3200]);
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        assert!(shrink(b"not a picture").is_none());
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    #[test]
    fn display_png_drops_metadata_and_bounds_the_copy() {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(3200, 3200, image::Rgba([9, 8, 7, 255]))
            .write_to(&mut io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        // A tEXt chunk after IHDR stands in for source metadata.
        let text: &[u8] = b"Comment\0secret prompt words";
        let mut chunk = Vec::new();
        chunk.extend_from_slice(&(text.len() as u32).to_be_bytes());
        chunk.extend_from_slice(b"tEXt");
        chunk.extend_from_slice(text);
        let crc = crc32(&chunk[4..]);
        chunk.extend_from_slice(&crc.to_be_bytes());
        let ihdr_end = 8 + 25;
        png.splice(ihdr_end..ihdr_end, chunk);
        assert!(png.windows(4).any(|w| w == b"tEXt"), "fixture carries metadata");

        let copy = display_png(&png).expect("a bounded display copy");
        assert!((copy.len() as u64) <= MAX_STILL_BYTES);
        assert!(!copy.windows(4).any(|w| w == b"tEXt"), "metadata re-encoded away");
        assert!(!copy.windows(6).any(|w| w == b"secret"), "metadata text gone");
        let (w, h) = image::ImageReader::new(io::Cursor::new(&copy))
            .with_guessed_format()
            .unwrap()
            .into_dimensions()
            .unwrap();
        assert!(u64::from(w) * u64::from(h) <= SHOWN_PIXELS, "copy is shown size");
        assert_eq!((w, h), shown_size(3200, 3200).unwrap());
    }

    #[test]
    fn oversized_stills_are_never_stored() {
        let big = vec![0u8; (MAX_STILL_BYTES + 1) as usize];
        assert!(store_still_disk("anything", &big).is_err());
    }

    #[test]
    fn eviction_removes_the_cached_file_and_stills_use_the_v2_dir() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("stills-v2").join("key.png");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, b"png").unwrap();
        evict_path(&file);
        assert!(!file.exists());
        if let Some(p) = still_path("somekey") {
            assert_eq!(
                p.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()),
                Some("stills-v2".into())
            );
        }
    }

    #[test]
    fn load_for_screen_and_cached_display_round_trip() {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(64, 48, image::Rgba([40, 80, 120, 255]))
            .write_to(&mut io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let (img, full, copy) = load_for_screen(&cache, png).expect("valid png");
        assert_eq!(full, Some([64, 48]));
        assert_eq!(img.size(), Some([64, 48]));
        let stored = match copy {
            DiskCopy::Encoded(bytes) => display_png(&bytes).expect("re-encoded"),
            _ => panic!("small image keeps encoded payload for background re-encode"),
        };
        let (cached_img, cached_full) =
            load_cached_display(&cache, stored).expect("cached display png loads");
        assert_eq!(cached_full, Some([64, 48]));
        assert_eq!(cached_img.size(), Some([64, 48]));
        assert!(load_cached_display(&cache, b"not a png".to_vec()).is_err());
    }

    #[test]
    fn evicting_a_still_cancels_its_pending_deferred_write() {
        let dir = tempfile::tempdir().unwrap();
        let key = "a".repeat(64);
        let file = dir.path().join("stills-v2").join(format!("{key}.png"));
        let rgba: Arc<[u8]> = vec![200u8; 16 * 16 * 4].into();

        // Register before AssetReady, then delete/evict before the deferred persist runs.
        let pending = begin_persist_path(file.clone());
        evict_path(&file);
        persist_disk_copy(
            pending,
            DiskCopy::Rgba {
                w: 16,
                h: 16,
                rgba: rgba.clone(),
            },
        );
        assert!(
            !file.exists(),
            "deferred write after eviction must not recreate the deleted image"
        );

        // Even if the ticket passes the initial check before encoding, an eviction before
        // the locked store cancels the write under WRITES.
        let racing = begin_persist_path(file.clone());
        let png = encode_display_png(16, 16, &rgba).expect("png");
        evict_path(&file);
        store_with_limit_checked(&racing.path, &png, STILLS_LIMIT, Some(racing.ticket)).unwrap();
        assert!(
            !file.exists(),
            "eviction during PNG encoding must prevent the locked store from writing"
        );

        // An uncancelled write still persists normally.
        let fresh = begin_persist_path(file.clone());
        persist_disk_copy(
            fresh,
            DiskCopy::Rgba {
                w: 16,
                h: 16,
                rgba,
            },
        );
        assert!(file.exists(), "active pending write persists the display copy");
    }

    #[test]
    fn downscale_rgba_bilinear_preserves_uniform_colors_and_handles_empty() {
        assert!(downscale_rgba_bilinear(&[], 0, 0, 4, 4).is_empty());
        assert!(downscale_rgba_bilinear(&[0; 16], 2, 2, 0, 2).is_empty());

        let src = vec![42u8, 128, 210, 255].repeat(16 * 16);
        let dst = downscale_rgba_bilinear(&src, 16, 16, 7, 5);
        assert_eq!(dst.len(), 7 * 5 * 4);
        for px in dst.chunks_exact(4) {
            assert_eq!(px, [42, 128, 210, 255]);
        }

        // Parentless paths return an error instead of panicking.
        assert!(store_with_limit(Path::new("/"), b"abc", 16).is_err());
    }
}
