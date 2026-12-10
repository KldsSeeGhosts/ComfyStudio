//! Desktop updates from signed `build-N` GitHub releases.
//!
//! The app checks a few seconds after launch and then every few hours, downloads and verifies
//! a newer build in the background, and offers one "Restart to update" prompt. Installing
//! swaps the app bundle in place on macOS and runs the installer silently on Windows.
//! `docs/github-updates.md` covers the feed, signing and rollback.

use crate::state::{NoticeTone, StudioApp, WorkerMessage};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use comfy_core::client::{GithubReleaseClient, github_repo};
use rune::Tx;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BUILD: &str = env!("COMFY_STUDIO_BUILD_NUMBER");
/// The public GitHub repository whose releases feed updates, fixed at build time.
pub const UPDATE_REPO: &str = env!("COMFY_STUDIO_UPDATE_REPO");
/// Base64 Ed25519 public key for release manifests. Empty when the build has none.
pub const UPDATE_PUBLIC_KEY: &str = env!("COMFY_STUDIO_UPDATE_PUBLIC_KEY");
/// Points the updater at a local release folder instead of GitHub, for testing a build
/// before it is published. Nothing in the UI sets or shows it.
pub const FOLDER_ENV: &str = "COMFY_STUDIO_UPDATE_FOLDER";
/// The first background check waits this long after launch, so startup comes first.
pub const FIRST_CHECK_DELAY: f64 = 8.0;
/// Background checks repeat this often while the app runs.
pub const CHECK_INTERVAL: f64 = 4.0 * 3600.0;
const SCHEMA: u32 = 1;
const MAX_MANIFEST_BYTES: u64 = 4096;
const MAX_SIGNATURE_BYTES: u64 = 256;
const STAGE_PREFIX: &str = "comfy-studio-update-";

/// True when this build can check GitHub: a valid repository and a signing key.
pub fn github_ready() -> bool {
    github_repo(UPDATE_REPO).is_some() && !UPDATE_PUBLIC_KEY.is_empty()
}

/// Where updates come from. Only the environment picks a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
enum FeedSource {
    Github,
    Folder(PathBuf),
}

fn feed_source() -> Option<FeedSource> {
    feed_source_from(std::env::var_os(FOLDER_ENV), github_ready())
}

fn feed_source_from(folder: Option<OsString>, github: bool) -> Option<FeedSource> {
    match folder.filter(|folder| !folder.is_empty()) {
        Some(folder) => Some(FeedSource::Folder(folder.into())),
        None => github.then_some(FeedSource::Github),
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Platform {
    MacosArm64,
    WindowsX64,
}

impl Platform {
    pub fn current() -> Option<Self> {
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            Some(Self::MacosArm64)
        } else if cfg!(all(windows, target_arch = "x86_64")) {
            Some(Self::WindowsX64)
        } else {
            None
        }
    }

    fn manifest(self) -> &'static str {
        match self {
            Self::MacosArm64 => "update-macos-arm64.json",
            Self::WindowsX64 => "update-windows-x64.json",
        }
    }

    fn signature(self) -> String {
        format!("{}.sig", self.manifest())
    }

    fn asset(self, build: u32) -> String {
        match self {
            Self::MacosArm64 => format!("Comfy-Studio-macOS-arm64-build-{build}.dmg"),
            Self::WindowsX64 => format!("Comfy-Studio-Windows-x64-build-{build}-setup.exe"),
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Release {
    schema: u32,
    platform: Platform,
    version: String,
    build: u32,
    asset: String,
    size: u64,
    sha256: String,
    /// Set for a GitHub offer: the release tag and the installer's download URL.
    #[serde(skip)]
    download: Option<GithubAsset>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GithubAsset {
    tag: String,
    url: String,
}

impl Release {
    pub fn build(&self) -> u32 {
        self.build
    }

    pub fn newer_than(&self, installed: u32) -> bool {
        self.build > installed
    }
}

pub fn installed_build() -> u32 {
    BUILD.parse().expect("build.rs validates the build number")
}

/// A downloaded installer that passed the signature, size and SHA-256 checks. Dropping it
/// deletes the file.
pub(crate) struct Staged {
    release: Release,
    dir: tempfile::TempDir,
}

impl Staged {
    fn installer(&self) -> PathBuf {
        self.dir.path().join(&self.release.asset)
    }
}

/// Where the updater is. Background work moves it forward through [`UpdateEvent`]s:
/// Checking, then UpToDate or Downloading, then Ready, then Installing on the user's click.
/// Any step can end in Failed, which allows the next check.
#[derive(Default)]
pub(crate) enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Downloading(Release),
    Ready(Staged),
    Installing(Release),
    Failed(String),
}

/// What a background update worker reports.
pub(crate) enum UpdateEvent {
    UpToDate,
    Downloading(Release),
    Ready(Staged),
    /// A newer build exists but cannot install where this copy runs, such as a translocated
    /// or read-only app on macOS.
    Blocked(String),
    Failed(String),
    /// The new build is in place, or its installer runs: quit, and start again when asked.
    Installed {
        relaunch: bool,
    },
}

/// What the app does after an event changes the status.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    /// A check reached the feed: record the time.
    Checked,
    /// A check reached the feed and found a build this copy cannot install. Explain once.
    Explain(String),
    /// The user's install click failed; the current app keeps running.
    InstallFailed(String),
    Relaunch,
    Quit,
}

impl Effect {
    pub fn checked(&self) -> bool {
        matches!(self, Self::Checked | Self::Explain(_))
    }
}

impl UpdateStatus {
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn busy(&self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Downloading(_) | Self::Installing(_)
        )
    }

    /// A check may start: nothing runs and no update waits for a restart.
    pub fn can_check(&self) -> bool {
        matches!(self, Self::Idle | Self::UpToDate | Self::Failed(_))
    }

    pub fn begin_check(&mut self) -> bool {
        let start = self.can_check();
        if start {
            *self = Self::Checking;
        }
        start
    }

    /// Takes the verified installer for the install worker.
    pub fn begin_install(&mut self) -> Option<Staged> {
        if !matches!(self, Self::Ready(_)) {
            return None;
        }
        let Self::Ready(staged) = std::mem::take(self) else {
            unreachable!()
        };
        *self = Self::Installing(staged.release.clone());
        Some(staged)
    }

    /// The build waiting for a restart.
    pub fn ready(&self) -> Option<&Release> {
        match self {
            Self::Ready(staged) => Some(&staged.release),
            _ => None,
        }
    }

    pub fn installing(&self) -> Option<&Release> {
        match self {
            Self::Installing(release) => Some(release),
            _ => None,
        }
    }

    /// Applies a worker's report. Reports that no longer fit the status are dropped.
    pub fn apply(&mut self, event: UpdateEvent) -> Effect {
        use UpdateEvent as E;
        match (&*self, event) {
            (Self::Checking, E::UpToDate) => {
                *self = Self::UpToDate;
                Effect::Checked
            }
            (Self::Checking, E::Downloading(release)) => {
                *self = Self::Downloading(release);
                Effect::Checked
            }
            (Self::Checking | Self::Downloading(_), E::Ready(staged)) => {
                *self = Self::Ready(staged);
                Effect::None
            }
            (Self::Checking, E::Blocked(message)) => {
                *self = Self::Failed(message.clone());
                Effect::Explain(message)
            }
            (Self::Checking | Self::Downloading(_), E::Failed(message)) => {
                *self = Self::Failed(message);
                Effect::None
            }
            (Self::Installing(_), E::Failed(message)) => {
                *self = Self::Failed(message.clone());
                Effect::InstallFailed(message)
            }
            (Self::Installing(_), E::Installed { relaunch }) => {
                if relaunch {
                    Effect::Relaunch
                } else {
                    Effect::Quit
                }
            }
            _ => Effect::None,
        }
    }

    /// The one-line status Settings shows.
    pub fn message(&self) -> String {
        match self {
            Self::Idle => "Not checked yet".into(),
            Self::Checking => "Checking for updates…".into(),
            Self::UpToDate => "Up to date".into(),
            Self::Downloading(release) => format!("Downloading build {}…", release.build),
            Self::Ready(staged) => format!("Build {} is ready", staged.release.build),
            Self::Installing(release) => format!("Installing build {}…", release.build),
            Self::Failed(message) => message.clone(),
        }
    }

    /// A ready status with a stand-in installer, for headless scenes.
    pub fn scene_ready(build: u32) -> Self {
        let platform = Platform::current().unwrap_or(Platform::MacosArm64);
        let dir = tempfile::Builder::new()
            .prefix(STAGE_PREFIX)
            .tempdir()
            .expect("temporary folder for the scene");
        Self::Ready(Staged {
            release: Release {
                schema: SCHEMA,
                platform,
                version: VERSION.into(),
                build,
                asset: platform.asset(build),
                size: 1,
                sha256: "0".repeat(64),
                download: None,
            },
            dir,
        })
    }
}

/// When background checks run: [`FIRST_CHECK_DELAY`] after the first poll, then every
/// [`CHECK_INTERVAL`]. Times are the app clock in seconds.
#[derive(Debug, Default)]
pub(crate) struct AutoCheck {
    next: Option<f64>,
}

impl AutoCheck {
    /// True when a check is due at `now`; schedules the one after it.
    pub fn due(&mut self, now: f64) -> bool {
        match self.next {
            None => {
                self.next = Some(now + FIRST_CHECK_DELAY);
                false
            }
            Some(at) if now >= at => {
                self.next = Some(now + CHECK_INTERVAL);
                true
            }
            Some(_) => false,
        }
    }

    /// A manual check counts as the next background one.
    pub fn postpone(&mut self, now: f64) {
        self.next = Some(now + CHECK_INTERVAL);
    }

    pub fn until_next(&self, now: f64) -> Option<Duration> {
        self.next
            .map(|at| Duration::from_secs_f64((at - now).max(0.05)))
    }
}

/// "Last checked 3:42 PM" today, or with the date before today, in `now`'s time zone.
pub fn last_checked_label<Tz: chrono::TimeZone>(
    checked: Option<i64>,
    now: &chrono::DateTime<Tz>,
) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let Some(at) = checked.and_then(|secs| chrono::DateTime::from_timestamp(secs, 0)) else {
        return "Not checked yet".into();
    };
    let at = at.with_timezone(&now.timezone());
    if at.date_naive() == now.date_naive() {
        format!("Last checked {}", at.format("%-I:%M %p"))
    } else {
        format!("Last checked {}", at.format("%b %-d, %-I:%M %p"))
    }
}

pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn canonical_folder(folder: &Path) -> Result<PathBuf, String> {
    if !folder.is_absolute() {
        return Err("Choose an absolute release folder path.".into());
    }
    let folder = folder
        .canonicalize()
        .map_err(|e| format!("Could not find the release folder. Check that it is mounted. {e}"))?;
    if !folder.is_dir() {
        return Err("The release folder is no longer a directory.".into());
    }
    Ok(folder)
}

/// Only direct, regular files in the release folder are eligible.
fn open_feed_file(folder: &Path, name: &str) -> Result<File, String> {
    let path = folder.join(name);
    let open = || -> io::Result<File> {
        if !fs::symlink_metadata(&path)?.is_file() || path.canonicalize()?.parent() != Some(folder)
        {
            return Err(io::Error::other(
                "Expected a regular file inside the release folder",
            ));
        }
        let file = File::open(&path)?;
        if !file.metadata()?.is_file() || path.canonicalize()?.parent() != Some(folder) {
            return Err(io::Error::other("The file changed while it was opening"));
        }
        Ok(file)
    };
    open().map_err(|e| format!("Could not read {name}. {e}"))
}

fn read_release(folder: &Path, platform: Platform) -> Result<Release, String> {
    let mut bytes = Vec::new();
    open_feed_file(folder, platform.manifest())?
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Could not read the release manifest. {e}"))?;
    parse_release(&bytes, platform)
}

fn parse_release(bytes: &[u8], platform: Platform) -> Result<Release, String> {
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("The release manifest is too large.".into());
    }
    let release: Release = serde_json::from_slice(bytes)
        .map_err(|e| format!("The release manifest is invalid. {e}"))?;
    if release.schema != SCHEMA {
        return Err("The release manifest uses an unsupported schema.".into());
    }
    if release.platform != platform {
        return Err("The release manifest is for a different platform.".into());
    }
    if release.build == 0
        || release.version.len() > 64
        || !release.version.starts_with(|c: char| c.is_ascii_digit())
        || !release
            .version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".+-".contains(&b))
        || release.asset != platform.asset(release.build)
        || release.size == 0
        || release.size == u64::MAX
        || release.sha256.len() != 64
        || !release
            .sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("The release manifest contains invalid installer metadata.".into());
    }
    Ok(release)
}

fn open_asset(folder: &Path, release: &Release) -> Result<File, String> {
    let file = open_feed_file(folder, &release.asset)?;
    let size = file
        .metadata()
        .map_err(|e| format!("Could not read the installer size. {e}"))?
        .len();
    if size != release.size {
        return Err("The installer size differs from the release manifest. Check again.".into());
    }
    Ok(file)
}

fn check(folder: &Path, platform: Platform) -> Result<Release, String> {
    let folder = canonical_folder(folder)?;
    let release = read_release(&folder, platform)?;
    open_asset(&folder, &release)?;
    Ok(release)
}

/// Copies the checked installer from a release folder ([`FOLDER_ENV`]) and verifies it.
fn stage(
    folder: &Path,
    platform: Platform,
    installed: u32,
    offered: &Release,
) -> Result<tempfile::TempDir, String> {
    const CHANGED: &str = "The release changed after you checked. Check for updates again.";
    let folder = canonical_folder(folder)?;
    let release = read_release(&folder, platform)?;
    if &release != offered {
        return Err(CHANGED.into());
    }
    if installed == 0 || !release.newer_than(installed) {
        return Err("This installer does not update the installed build.".into());
    }

    let source = open_asset(&folder, &release)?;
    let dir = tempfile::Builder::new()
        .prefix("comfy-studio-update-")
        .tempdir()
        .map_err(|e| format!("Could not create a local installer folder. {e}"))?;
    let path = dir.path().join(&release.asset);
    let copy_and_verify = || -> io::Result<()> {
        let mut copy = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        io::copy(&mut source.take(release.size + 1), &mut copy)?;
        copy.sync_all()?;
        drop(copy);
        let mut hash = Sha256::new();
        let size = io::copy(&mut File::open(&path)?, &mut hash)?;
        if size != release.size || format!("{:x}", hash.finalize()) != release.sha256 {
            return Err(io::Error::other("Size or SHA-256 mismatch"));
        }
        Ok(())
    };
    copy_and_verify().map_err(|e| format!("Could not verify the local installer. {e}"))?;
    if read_release(&folder, platform)? != release {
        return Err(CHANGED.into());
    }
    Ok(dir)
}

/// Checks an Ed25519 signature (base64 text) over the exact manifest bytes.
fn verify_signature(public_key: &str, manifest: &[u8], signature: &[u8]) -> Result<(), String> {
    let key = B64
        .decode(public_key.trim())
        .ok()
        .filter(|key| key.len() == 32)
        .ok_or("This build has an invalid update signing key.")?;
    let signature = std::str::from_utf8(signature)
        .ok()
        .and_then(|text| B64.decode(text.trim()).ok())
        .filter(|signature| signature.len() == 64)
        .ok_or("The release manifest signature is malformed.")?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(manifest, &signature)
        .map_err(|_| "The release manifest signature does not match this build's key.".into())
}

/// Network access for the GitHub source, behind a trait so tests run offline.
pub(crate) trait ReleaseFeed {
    /// The latest published release as GitHub's API returns it.
    fn latest(&self) -> Result<serde_json::Value, String>;
    /// Writes one release asset, failing past `limit` bytes. Returns the byte count.
    fn download(
        &self,
        tag: &str,
        asset: &str,
        url: &str,
        limit: u64,
        out: &mut dyn Write,
    ) -> Result<u64, String>;
}

struct GithubFeed {
    client: GithubReleaseClient,
    runtime: tokio::runtime::Runtime,
}

impl GithubFeed {
    fn new() -> Result<Self, String> {
        Ok(Self {
            client: GithubReleaseClient::new()?,
            runtime: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| format!("Could not start the update worker. {e}"))?,
        })
    }
}

impl ReleaseFeed for GithubFeed {
    fn latest(&self) -> Result<serde_json::Value, String> {
        self.runtime
            .block_on(self.client.latest_release(UPDATE_REPO))
    }

    fn download(
        &self,
        tag: &str,
        asset: &str,
        url: &str,
        limit: u64,
        out: &mut dyn Write,
    ) -> Result<u64, String> {
        self.runtime.block_on(
            self.client
                .download_asset(UPDATE_REPO, tag, asset, url, limit, out),
        )
    }
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    assets: Vec<GithubReleaseAsset>,
}

#[derive(Deserialize)]
struct GithubReleaseAsset {
    name: String,
    size: u64,
    browser_download_url: String,
}

fn check_github(
    feed: &dyn ReleaseFeed,
    platform: Platform,
    public_key: &str,
) -> Result<Release, String> {
    if public_key.is_empty() {
        return Err("This build cannot verify GitHub releases.".into());
    }
    let latest: GithubRelease = serde_json::from_value(feed.latest()?)
        .map_err(|_| "GitHub returned an invalid release.".to_string())?;
    let tag = latest.tag_name.as_str();
    let tag_build = tag
        .strip_prefix("build-")
        .and_then(|n| n.parse::<u32>().ok())
        .filter(|n| *n > 0 && format!("build-{n}") == tag);
    let Some(tag_build) = tag_build.filter(|_| !latest.draft && !latest.prerelease) else {
        return Err("The latest GitHub release is not a numbered build.".into());
    };
    let find = |name: &str| latest.assets.iter().find(|asset| asset.name == name);
    let fetch = |asset: &GithubReleaseAsset, limit: u64| -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        feed.download(
            tag,
            &asset.name,
            &asset.browser_download_url,
            limit,
            &mut bytes,
        )?;
        Ok(bytes)
    };

    let manifest = find(&platform.manifest())
        .ok_or("The latest release has no installer for this computer.")?;
    let signature = find(&platform.signature()).ok_or("The latest release is not signed.")?;
    let manifest = fetch(manifest, MAX_MANIFEST_BYTES)?;
    verify_signature(
        public_key,
        &manifest,
        &fetch(signature, MAX_SIGNATURE_BYTES)?,
    )?;
    let mut release = parse_release(&manifest, platform)?;
    if release.build != tag_build {
        return Err("The release manifest does not match its release tag.".into());
    }
    let installer = find(&release.asset)
        .filter(|asset| asset.size == release.size)
        .ok_or("The release installer is missing or has the wrong size.")?;
    release.download = Some(GithubAsset {
        tag: tag.into(),
        url: installer.browser_download_url.clone(),
    });
    Ok(release)
}

struct HashingWriter<'a> {
    file: &'a mut File,
    hash: Sha256,
}

impl Write for HashingWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.file.write(bytes)?;
        self.hash.update(&bytes[..written]);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// Downloads the checked GitHub installer to a new local folder and verifies it against
/// the signed manifest before anything opens it.
fn stage_github(
    feed: &dyn ReleaseFeed,
    installed: u32,
    offered: &Release,
) -> Result<tempfile::TempDir, String> {
    let Some(source) = &offered.download else {
        return Err("Check for updates again.".into());
    };
    if installed == 0 || !offered.newer_than(installed) {
        return Err("This installer does not update the installed build.".into());
    }
    let dir = tempfile::Builder::new()
        .prefix("comfy-studio-update-")
        .tempdir()
        .map_err(|e| format!("Could not create a local installer folder. {e}"))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.path().join(&offered.asset))
        .map_err(|e| format!("Could not create the local installer. {e}"))?;
    let mut writer = HashingWriter {
        file: &mut file,
        hash: Sha256::new(),
    };
    let size = feed.download(
        &source.tag,
        &offered.asset,
        &source.url,
        offered.size,
        &mut writer,
    )?;
    let hash = format!("{:x}", writer.hash.finalize());
    file.sync_all()
        .map_err(|e| format!("Could not save the local installer. {e}"))?;
    if size != offered.size || hash != offered.sha256 {
        return Err("Could not verify the downloaded installer. Size or SHA-256 mismatch".into());
    }
    Ok(dir)
}

/// One background check: find the newest release, and when it is newer than this build,
/// download and verify it. `send` reports the download starting.
fn fetch_update(
    installed: u32,
    check: impl FnOnce() -> Result<Release, String>,
    blocker: impl FnOnce() -> Option<String>,
    download: impl FnOnce(&Release) -> Result<tempfile::TempDir, String>,
    send: &dyn Fn(UpdateEvent),
) -> UpdateEvent {
    let release = match check() {
        Ok(release) => release,
        Err(message) => {
            return UpdateEvent::Failed(message);
        }
    };
    if installed == 0 || !release.newer_than(installed) {
        return UpdateEvent::UpToDate;
    }
    if let Some(message) = blocker() {
        return UpdateEvent::Blocked(message);
    }
    send(UpdateEvent::Downloading(release.clone()));
    match download(&release) {
        Ok(dir) => UpdateEvent::Ready(Staged { release, dir }),
        Err(message) => UpdateEvent::Failed(message),
    }
}

/// What an update replaces: the running app bundle on macOS, the install folder on Windows.
fn install_target() -> Result<PathBuf, String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Could not find the running app. {e}"))?;
    if cfg!(target_os = "macos") {
        bundle_of(&exe).ok_or_else(|| "Install Comfy Studio from a release to get updates.".into())
    } else {
        exe.parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| "Could not find the install folder.".into())
    }
}

/// `X.app` for `X.app/Contents/MacOS/<binary>`.
fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    (macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension()? == "app")
        .then(|| bundle.to_path_buf())
}

/// Why an update cannot install into `target`, in words that say what to do.
fn install_blocker(target: Result<&Path, &str>) -> Option<String> {
    const MOVE: &str = "To get updates, move Comfy Studio to Applications and open it again.";
    let target = match target {
        Ok(target) => target,
        Err(message) => return Some(message.into()),
    };
    if cfg!(target_os = "macos") && target.to_string_lossy().contains("/AppTranslocation/") {
        return Some(MOVE.into());
    }
    let folder = if cfg!(target_os = "macos") {
        target.parent()?
    } else {
        target
    };
    match tempfile::Builder::new()
        .prefix(".comfy-studio-write-check")
        .tempfile_in(folder)
    {
        Ok(_) => None,
        Err(_) if cfg!(target_os = "macos") => Some(MOVE.into()),
        Err(_) => Some("Comfy Studio cannot update this folder. Reinstall it from the latest release.".into()),
    }
}

/// `.X.app.<tag>` beside the bundle: the staged copy and the previous app's backup live on
/// the same volume, so the swap is a rename.
fn sibling(bundle: &Path, tag: &str) -> PathBuf {
    let name = bundle
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    bundle.with_file_name(format!(".{name}.{tag}"))
}

/// Removes what an earlier update left: the previous app bundle, now that this one has
/// launched, and installers older than a day.
fn clean_up_after_update(target: Option<&Path>) {
    if cfg!(target_os = "macos")
        && let Some(bundle) = target
    {
        for tag in ["previous", "incoming"] {
            let _ = fs::remove_dir_all(sibling(bundle, tag));
        }
    }
    let Ok(entries) = fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    let day = Duration::from_secs(24 * 3600);
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|at| at.elapsed().ok())
            .is_some_and(|age| age > day);
        if old && entry.file_name().to_string_lossy().starts_with(STAGE_PREFIX) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Puts `incoming` where `bundle` is and keeps the old bundle as `.X.app.previous` until the
/// new one launches. On failure `bundle` is unchanged.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[cfg(unix)]
fn swap_into_place(incoming: &Path, bundle: &Path) -> Result<PathBuf, String> {
    let backup = sibling(bundle, "previous");
    if backup.exists() {
        fs::remove_dir_all(&backup)
            .map_err(|e| format!("Could not remove the previous backup. {e}"))?;
    }
    exchange(incoming, bundle).map_err(|e| format!("Could not replace the app. {e}"))?;
    // `incoming` now holds the old app. If the rename fails, launch cleanup still finds it.
    Ok(match fs::rename(incoming, &backup) {
        Ok(()) => backup,
        Err(_) => incoming.to_path_buf(),
    })
}

/// Swaps two paths. APFS does it in one step; elsewhere two renames that undo on failure.
#[cfg(unix)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn exchange(a: &Path, b: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        unsafe extern "C" {
            fn renamex_np(
                from: *const std::ffi::c_char,
                to: *const std::ffi::c_char,
                flags: std::ffi::c_uint,
            ) -> std::ffi::c_int;
        }
        const RENAME_SWAP: std::ffi::c_uint = 0x2;
        let from = CString::new(a.as_os_str().as_bytes()).map_err(io::Error::other)?;
        let to = CString::new(b.as_os_str().as_bytes()).map_err(io::Error::other)?;
        // SAFETY: both pointers are valid NUL-terminated paths for the call.
        if unsafe { renamex_np(from.as_ptr(), to.as_ptr(), RENAME_SWAP) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(45) {
            // 45 is ENOTSUP: the volume cannot swap, so fall back to two renames.
            return Err(error);
        }
    }
    let aside = b.with_file_name(format!(
        "{}.swap",
        b.file_name().unwrap_or_default().to_string_lossy()
    ));
    fs::rename(b, &aside)?;
    if let Err(error) = fs::rename(a, b) {
        let _ = fs::rename(&aside, b);
        return Err(error);
    }
    fs::rename(&aside, a)
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use std::process::Command;

    fn run(program: &str, args: &[&std::ffi::OsStr], failed: &str) -> Result<String, String> {
        let output = Command::new(program)
            .args(args)
            .output()
            .map_err(|e| format!("{failed}. {e}"))?;
        if !output.status.success() {
            let error = String::from_utf8_lossy(&output.stderr);
            let error = error.lines().next().unwrap_or("").trim();
            return Err(if error.is_empty() {
                format!("{failed}.")
            } else {
                format!("{failed}. {error}")
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    /// Detaches the disk image even when the install fails part way.
    struct Mounted(PathBuf);

    impl Drop for Mounted {
        fn drop(&mut self) {
            let detach = |force: bool| {
                let mut command = Command::new("/usr/bin/hdiutil");
                command.arg("detach").arg(&self.0).arg("-quiet");
                if force {
                    command.arg("-force");
                }
                command.status().is_ok_and(|status| status.success())
            };
            if !detach(false) {
                detach(true);
            }
        }
    }

    /// The one app bundle at the top of the mounted image.
    fn app_in(volume: &Path) -> Result<PathBuf, String> {
        let apps: Vec<PathBuf> = fs::read_dir(volume)
            .map_err(|e| format!("Could not read the update. {e}"))?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension().is_some_and(|ext| ext == "app")
                    && fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
            })
            .collect();
        match apps.as_slice() {
            [app] => Ok(app.clone()),
            _ => Err("The update does not contain one app.".into()),
        }
    }

    /// Mounts the verified image read-only, copies its app beside `bundle`, checks it and
    /// swaps it in.
    pub(super) fn install(dmg: &Path, bundle: &Path, build: u32) -> Result<(), String> {
        let mount = tempfile::Builder::new()
            .prefix("comfy-studio-mount-")
            .tempdir()
            .map_err(|e| format!("Could not prepare the update. {e}"))?;
        run(
            "/usr/bin/hdiutil",
            &[
                "attach".as_ref(),
                "-readonly".as_ref(),
                "-nobrowse".as_ref(),
                "-noautoopen".as_ref(),
                "-mountpoint".as_ref(),
                mount.path().as_os_str(),
                dmg.as_os_str(),
            ],
            "Could not open the update",
        )?;
        let mounted = Mounted(mount.path().to_path_buf());
        let incoming = sibling(bundle, "incoming");
        if incoming.exists() {
            fs::remove_dir_all(&incoming)
                .map_err(|e| format!("Could not clear an earlier update. {e}"))?;
        }
        let copied = app_in(&mounted.0).and_then(|app| {
            run(
                "/usr/bin/ditto",
                &[app.as_os_str(), incoming.as_os_str()],
                "Could not copy the update",
            )
        });
        drop(mounted);
        let result = copied.and_then(|_| {
            let plist = incoming.join("Contents/Info.plist");
            let version = run(
                "/usr/bin/plutil",
                &[
                    "-extract".as_ref(),
                    "CFBundleVersion".as_ref(),
                    "raw".as_ref(),
                    "-o".as_ref(),
                    "-".as_ref(),
                    plist.as_os_str(),
                ],
                "The update is not a Comfy Studio app",
            )?;
            if version != build.to_string() {
                return Err(format!("The update is not build {build}."));
            }
            run(
                "/usr/bin/codesign",
                &[
                    "--verify".as_ref(),
                    "--deep".as_ref(),
                    "--strict".as_ref(),
                    incoming.as_os_str(),
                ],
                "The update's code signature is invalid",
            )?;
            // A copy this app made is not quarantined, but an attribute carried over from the
            // image would make Gatekeeper ask again. Missing attributes are fine.
            let _ = Command::new("/usr/bin/xattr")
                .args(["-dr", "com.apple.quarantine"])
                .arg(&incoming)
                .output();
            swap_into_place(&incoming, bundle).map(drop)
        });
        if result.is_err() {
            let _ = fs::remove_dir_all(&incoming);
        }
        result
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
/// The NSIS command line tail for a silent per-user update into `install_dir` that starts
/// the app again afterwards. NSIS wants `/D=` last and unquoted, even with spaces.
pub(crate) fn windows_installer_args(install_dir: &Path) -> Result<String, String> {
    let dir = install_dir.to_string_lossy();
    if dir.is_empty() || dir.contains(['"', '\n', '\r']) {
        return Err("Could not find the install folder.".into());
    }
    Ok(format!("/S /RELAUNCH /D={dir}"))
}

#[cfg(windows)]
fn run_windows_installer(installer: &Path, install_dir: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let args = windows_installer_args(install_dir)?;
    let command = || {
        let mut command = std::process::Command::new(installer);
        command.raw_arg(&args);
        if let Some(dir) = installer.parent() {
            command.current_dir(dir);
        }
        command
    };
    let flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
    // Outside any job, so the installer outlives this app; a job that refuses still runs it.
    command()
        .creation_flags(flags | CREATE_BREAKAWAY_FROM_JOB)
        .spawn()
        .or_else(|_| command().creation_flags(flags).spawn())
        .map(drop)
        .map_err(|e| format!("Could not start the installer. {e}"))
}

/// Installs a verified update. Ok(true) asks the app to start again (macOS); Ok(false) means
/// the installer starts it once it is done (Windows).
fn install(staged: Staged, target: Result<PathBuf, String>) -> UpdateEvent {
    let result = target.and_then(|target| {
        if let Some(message) = install_blocker(Ok(&target)) {
            return Err(message);
        }
        install_platform(staged, &target)
    });
    match result {
        Ok(relaunch) => UpdateEvent::Installed { relaunch },
        Err(message) => UpdateEvent::Failed(message),
    }
}

#[cfg(target_os = "macos")]
fn install_platform(staged: Staged, bundle: &Path) -> Result<bool, String> {
    macos::install(&staged.installer(), bundle, staged.release.build)?;
    Ok(true)
}

#[cfg(windows)]
fn install_platform(staged: Staged, install_dir: &Path) -> Result<bool, String> {
    let installer = staged.installer();
    // The installer runs after this app quits, so its folder must stay.
    let _ = staged.dir.keep();
    run_windows_installer(&installer, install_dir)?;
    Ok(false)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn install_platform(_: Staged, _: &Path) -> Result<bool, String> {
    Err("Desktop updates are unavailable on this platform.".into())
}

impl StudioApp {
    /// This copy can update itself: a numbered build on a supported computer with a feed.
    pub fn updates_supported(&self) -> bool {
        Platform::current().is_some() && installed_build() != 0 && feed_source().is_some()
    }

    /// Why this copy cannot update itself, for Settings.
    pub fn updates_unavailable_reason(&self) -> Option<&'static str> {
        if Platform::current().is_none() {
            Some("Updates are not available on this computer.")
        } else if installed_build() == 0 {
            Some("Development builds do not update.")
        } else if feed_source().is_none() {
            Some("This build cannot verify releases.")
        } else {
            None
        }
    }

    pub fn check_for_updates(&mut self) {
        let now = self.clock;
        self.update_schedule.postpone(now);
        self.start_update_check();
    }

    fn start_update_check(&mut self) {
        let (Some(platform), Some(source)) = (Platform::current(), feed_source()) else {
            return;
        };
        let installed = installed_build();
        if installed == 0 || !self.update_status.begin_check() {
            return;
        }
        let first = !std::mem::replace(&mut self.update_cleaned_up, true);
        self.spawn_update_worker(move |send| {
            let target = install_target();
            if first {
                clean_up_after_update(target.as_deref().ok());
            }
            let feed = match source {
                FeedSource::Github => match GithubFeed::new() {
                    Ok(feed) => Some(feed),
                    Err(message) => {
                        return UpdateEvent::Failed(message);
                    }
                },
                FeedSource::Folder(_) => None,
            };
            fetch_update(
                installed,
                || match (&source, &feed) {
                    (FeedSource::Folder(folder), _) => check(folder, platform),
                    (FeedSource::Github, Some(feed)) => {
                        check_github(feed, platform, UPDATE_PUBLIC_KEY)
                    }
                    (FeedSource::Github, None) => unreachable!(),
                },
                || install_blocker(target.as_deref().map_err(String::as_str)),
                |release| match (&source, &feed) {
                    (FeedSource::Folder(folder), _) => stage(folder, platform, installed, release),
                    (FeedSource::Github, Some(feed)) => stage_github(feed, installed, release),
                    (FeedSource::Github, None) => unreachable!(),
                },
                send,
            )
        });
    }

    /// "Restart to update": install the ready build, then quit and start again.
    pub fn install_update(&mut self) {
        let Some(staged) = self.update_status.begin_install() else {
            return;
        };
        self.spawn_update_worker(move |_| install(staged, install_target()));
    }

    /// "Later": hide the prompt for this build. Settings still offers the restart.
    pub fn dismiss_update_prompt(&mut self) {
        self.update_prompt_dismissed = self.update_status.ready().map(Release::build);
    }

    /// The build the corner prompt offers, and whether it is installing.
    pub fn update_prompt(&self) -> Option<(u32, bool)> {
        if self.settings_open {
            return None;
        }
        if let Some(release) = self.update_status.installing() {
            return Some((release.build, true));
        }
        let release = self.update_status.ready()?;
        (self.update_prompt_dismissed != Some(release.build)).then_some((release.build, false))
    }

    /// Runs the background schedule from the app's poll.
    pub fn poll_updates(&mut self, now: f64, tx: &mut Tx) {
        if !self.auto_update_checks || !self.updates_supported() {
            return;
        }
        if self.update_schedule.due(now) {
            self.start_update_check();
        }
        if let Some(wait) = self.update_schedule.until_next(now) {
            tx.wake_after(wait);
        }
    }

    pub fn apply_update_event(&mut self, event: UpdateEvent, tx: &mut Tx) {
        let effect = self.update_status.apply(event);
        if effect.checked() {
            self.update_last_checked = Some(unix_now());
            self.save_settings();
        }
        match effect {
            Effect::Explain(message) if !self.update_explained => {
                self.update_explained = true;
                self.push_toast(NoticeTone::Info, message, None);
            }
            Effect::InstallFailed(message) => {
                self.push_toast(NoticeTone::Error, message, None);
            }
            Effect::Relaunch => tx.relaunch(),
            Effect::Quit => tx.quit(),
            _ => {}
        }
    }

    fn spawn_update_worker(
        &mut self,
        work: impl FnOnce(&dyn Fn(UpdateEvent)) -> UpdateEvent + Send + 'static,
    ) {
        let fail = UpdateEvent::Failed;
        let (Some(tx), Some(wake)) = (self.tx.clone(), self.waker.clone()) else {
            self.update_status
                .apply(fail("The update worker is unavailable.".into()));
            return;
        };
        // A stalled download must not hold the UI thread or the app's shutdown.
        let spawned = std::thread::Builder::new()
            .name("desktop-update".into())
            .spawn(move || {
                let send = |event: UpdateEvent| {
                    if tx.send(WorkerMessage::Update(event)).is_ok() {
                        wake();
                    }
                };
                let last = work(&send);
                send(last);
            });
        if let Err(e) = spawned {
            let effect = self
                .update_status
                .apply(fail(format!("Could not start the update worker. {e}")));
            if let Effect::InstallFailed(message) = effect {
                self.push_toast(NoticeTone::Error, message, None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSTALLER: &[u8] = b"fixture installer";

    fn fixture(platform: Platform, build: u32) -> Release {
        Release {
            schema: SCHEMA,
            platform,
            version: VERSION.into(),
            build,
            asset: platform.asset(build),
            size: INSTALLER.len() as u64,
            sha256: format!("{:x}", Sha256::digest(INSTALLER)),
            download: None,
        }
    }

    fn manifest(folder: &Path, platform: Platform, release: &Release) {
        fs::write(
            folder.join(platform.manifest()),
            serde_json::to_vec(release).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn temporary_feed_compares_builds_and_verifies_only_the_checked_offer() {
        for platform in [Platform::MacosArm64, Platform::WindowsX64] {
            let root = tempfile::tempdir().unwrap();
            let folder = root.path();
            let installed = 2;
            for build in [installed - 1, installed, installed + 1] {
                let release = fixture(platform, build);
                manifest(folder, platform, &release);
                fs::write(folder.join(&release.asset), INSTALLER).unwrap();
                let offered = check(folder, platform).unwrap();
                assert_eq!(offered, release);
                assert_eq!(offered.newer_than(installed), build > installed);
                if build <= installed {
                    assert!(stage(folder, platform, installed, &offered).is_err());
                    continue;
                }

                let staged = stage(folder, platform, installed, &offered).unwrap();
                assert_eq!(
                    fs::read(staged.path().join(&offered.asset)).unwrap(),
                    INSTALLER
                );
                assert!(stage(folder, platform, 0, &offered).is_err());
                fs::write(folder.join(&offered.asset), vec![0; INSTALLER.len()]).unwrap();
                assert!(
                    stage(folder, platform, installed, &offered)
                        .unwrap_err()
                        .contains("SHA-256 mismatch")
                );

                fs::write(folder.join(&offered.asset), b"wrong length").unwrap();
                assert!(
                    stage(folder, platform, installed, &offered)
                        .unwrap_err()
                        .contains("installer size")
                );
                manifest(folder, platform, &fixture(platform, build + 1));
                assert!(
                    stage(folder, platform, installed, &offered)
                        .unwrap_err()
                        .contains("changed after you checked")
                );
            }
        }
    }

    #[test]
    fn missing_files_wrong_platform_and_invalid_metadata_are_rejected() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path();
        let platform = Platform::MacosArm64;

        assert!(
            check(folder, platform)
                .unwrap_err()
                .contains(platform.manifest())
        );
        let other = fixture(Platform::WindowsX64, 2);
        manifest(folder, platform, &other);
        assert!(
            check(folder, platform)
                .unwrap_err()
                .contains("different platform")
        );

        let mut release = fixture(platform, 2);
        manifest(folder, platform, &release);
        assert!(
            check(folder, platform)
                .unwrap_err()
                .contains(&release.asset)
        );
        release.asset = format!("../{}", release.asset);
        manifest(folder, platform, &release);
        assert!(
            check(folder, platform)
                .unwrap_err()
                .contains("invalid installer metadata")
        );

        fs::write(folder.join(platform.manifest()), b"{broken").unwrap();
        assert!(
            check(folder, platform)
                .unwrap_err()
                .contains("manifest is invalid")
        );
    }

    #[cfg(unix)]
    #[test]
    fn selected_folder_cannot_redirect_manifest_or_installer_to_another_folder() {
        use std::os::unix::fs::symlink;
        let selected = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let platform = Platform::MacosArm64;
        let release = fixture(platform, 2);
        manifest(other.path(), platform, &release);
        symlink(
            other.path().join(platform.manifest()),
            selected.path().join(platform.manifest()),
        )
        .unwrap();
        assert!(
            check(selected.path(), platform)
                .unwrap_err()
                .contains("regular file")
        );

        fs::remove_file(selected.path().join(platform.manifest())).unwrap();
        manifest(selected.path(), platform, &release);
        let outside = other.path().join(&release.asset);
        fs::write(&outside, INSTALLER).unwrap();
        symlink(outside, selected.path().join(&release.asset)).unwrap();
        assert!(
            check(selected.path(), platform)
                .unwrap_err()
                .contains("regular file")
        );
    }

    /// An offline GitHub release: the API answer plus the assets it lists.
    struct FakeFeed {
        tag: String,
        prerelease: bool,
        assets: Vec<(String, Vec<u8>)>,
        listed_sizes: std::collections::HashMap<String, u64>,
    }

    impl FakeFeed {
        fn url(&self, name: &str) -> String {
            format!(
                "https://github.com/{UPDATE_REPO}/releases/download/{}/{name}",
                self.tag
            )
        }

        fn set(&mut self, name: &str, bytes: Vec<u8>) {
            self.assets.retain(|(n, _)| n != name);
            self.assets.push((name.into(), bytes));
        }
    }

    impl ReleaseFeed for FakeFeed {
        fn latest(&self) -> Result<serde_json::Value, String> {
            let assets: Vec<_> = self
                .assets
                .iter()
                .map(|(name, bytes)| {
                    serde_json::json!({
                        "name": name,
                        "size": self.listed_sizes.get(name).copied().unwrap_or(bytes.len() as u64),
                        "browser_download_url": self.url(name),
                        "state": "uploaded",
                    })
                })
                .collect();
            Ok(serde_json::json!({
                "tag_name": self.tag,
                "draft": false,
                "prerelease": self.prerelease,
                "assets": assets,
            }))
        }

        fn download(
            &self,
            tag: &str,
            asset: &str,
            url: &str,
            limit: u64,
            out: &mut dyn Write,
        ) -> Result<u64, String> {
            assert_eq!(tag, self.tag);
            assert_eq!(url, self.url(asset));
            let (_, bytes) = self
                .assets
                .iter()
                .find(|(name, _)| name == asset)
                .ok_or("missing asset")?;
            if bytes.len() as u64 > limit {
                return Err(format!("{asset} is larger than the release says."));
            }
            out.write_all(bytes).map_err(|e| e.to_string())?;
            Ok(bytes.len() as u64)
        }
    }

    struct Signer(ring::signature::Ed25519KeyPair);

    impl Signer {
        fn new() -> Self {
            let pkcs8 =
                ring::signature::Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new())
                    .unwrap();
            Self(ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap())
        }

        fn public_key(&self) -> String {
            use ring::signature::KeyPair;
            B64.encode(self.0.public_key().as_ref())
        }

        fn sign(&self, bytes: &[u8]) -> Vec<u8> {
            format!("{}\n", B64.encode(self.0.sign(bytes).as_ref())).into_bytes()
        }
    }

    /// A release the publish workflow would produce for one platform and build.
    fn github_release(signer: &Signer, platform: Platform, build: u32) -> FakeFeed {
        let release = fixture(platform, build);
        let manifest = serde_json::to_vec_pretty(&release).unwrap();
        let mut feed = FakeFeed {
            tag: format!("build-{build}"),
            prerelease: false,
            assets: Vec::new(),
            listed_sizes: Default::default(),
        };
        feed.set(&platform.signature(), signer.sign(&manifest));
        feed.set(&platform.manifest(), manifest);
        feed.set(&release.asset, INSTALLER.to_vec());
        feed
    }

    #[test]
    fn github_feed_compares_builds_and_stages_only_a_verified_installer() {
        let signer = Signer::new();
        let key = signer.public_key();
        for platform in [Platform::MacosArm64, Platform::WindowsX64] {
            let installed = 5;
            for build in [installed - 1, installed, installed + 1] {
                let feed = github_release(&signer, platform, build);
                let offered = check_github(&feed, platform, &key).unwrap();
                assert_eq!(offered.build, build);
                assert_eq!(offered.asset, platform.asset(build));
                assert_eq!(offered.newer_than(installed), build > installed);
                assert_eq!(
                    offered.download.as_ref().map(|d| d.url.clone()),
                    Some(feed.url(&platform.asset(build)))
                );
                if build <= installed {
                    assert!(
                        stage_github(&feed, installed, &offered)
                            .unwrap_err()
                            .contains("does not update")
                    );
                    continue;
                }
                let staged = stage_github(&feed, installed, &offered).unwrap();
                assert_eq!(
                    fs::read(staged.path().join(&offered.asset)).unwrap(),
                    INSTALLER
                );
                // An unnumbered install never updates itself.
                assert!(stage_github(&feed, 0, &offered).is_err());
            }
        }
    }

    #[test]
    fn github_feed_rejects_tampered_or_mismatched_releases() {
        let signer = Signer::new();
        let key = signer.public_key();
        let platform = Platform::MacosArm64;
        let build = 7;
        let asset = platform.asset(build);
        let check = |feed: &FakeFeed| check_github(feed, platform, &key).unwrap_err();

        // Same-length installer swapped after the check: the hash catches it.
        let mut feed = github_release(&signer, platform, build);
        let offered = check_github(&feed, platform, &key).unwrap();
        feed.set(&asset, vec![0; INSTALLER.len()]);
        assert!(
            stage_github(&feed, 1, &offered)
                .unwrap_err()
                .contains("SHA-256 mismatch")
        );
        // A longer installer stops at the signed size.
        feed.set(&asset, [INSTALLER, b"extra"].concat());
        assert!(
            stage_github(&feed, 1, &offered)
                .unwrap_err()
                .contains("larger than")
        );
        // A shorter one fails the size check.
        feed.set(&asset, INSTALLER[..4].to_vec());
        assert!(
            stage_github(&feed, 1, &offered)
                .unwrap_err()
                .contains("SHA-256 mismatch")
        );

        // Manifest edited without re-signing.
        let mut feed = github_release(&signer, platform, build);
        let mut forged = fixture(platform, build);
        forged.sha256 = format!("{:x}", Sha256::digest(b"other installer"));
        feed.set(
            &platform.manifest(),
            serde_json::to_vec_pretty(&forged).unwrap(),
        );
        assert!(check(&feed).contains("does not match this build's key"));

        // Signed by another key.
        let feed = github_release(&Signer::new(), platform, build);
        assert!(check(&feed).contains("does not match this build's key"));

        // No signature, or a garbled one.
        let mut feed = github_release(&signer, platform, build);
        feed.assets
            .retain(|(name, _)| *name != platform.signature());
        assert!(check(&feed).contains("not signed"));
        feed.set(&platform.signature(), b"not base64".to_vec());
        assert!(check(&feed).contains("malformed"));

        // A signed manifest replayed under a different release tag.
        let mut feed = github_release(&signer, platform, build);
        feed.tag = format!("build-{}", build + 1);
        assert!(check(&feed).contains("does not match its release tag"));

        // Tags that are not numbered builds, and prereleases.
        for tag in ["main", "build-0", "build-07", "v0.2.0", "build-x"] {
            let mut feed = github_release(&signer, platform, build);
            feed.tag = tag.into();
            assert!(check(&feed).contains("not a numbered build"), "{tag}");
        }
        let mut feed = github_release(&signer, platform, build);
        feed.prerelease = true;
        assert!(check(&feed).contains("not a numbered build"));

        // The installer listed at a size other than the signed one.
        let mut feed = github_release(&signer, platform, build);
        feed.listed_sizes
            .insert(asset.clone(), INSTALLER.len() as u64 + 1);
        assert!(check(&feed).contains("wrong size"));

        // A release with only the other platform's files.
        let feed = github_release(&signer, Platform::WindowsX64, build);
        assert!(check(&feed).contains("no installer for this computer"));

        // A manifest for the wrong platform, even when signed.
        let mut feed = github_release(&signer, platform, build);
        let other = serde_json::to_vec(&fixture(Platform::WindowsX64, build)).unwrap();
        feed.set(&platform.signature(), signer.sign(&other));
        feed.set(&platform.manifest(), other);
        assert!(check(&feed).contains("different platform"));

        // A build without a key never checks GitHub.
        let feed = github_release(&signer, platform, build);
        assert!(
            check_github(&feed, platform, "")
                .unwrap_err()
                .contains("cannot verify")
        );
    }

    #[test]
    fn openssl_ed25519_signatures_verify() {
        // Made with: openssl genpkey -algorithm ed25519; openssl pkeyutl -sign -rawin,
        // the same commands the release workflow runs.
        let key = "bG1YxgYZdB6QYFapI9BGRsrIxmjREUxuUQ24SPfpTL4=";
        let signature = b"zrwSM+XSCnTZ2M2EgGs12gbefUCu9I3+ZtzZrF/k2dE9BCTr78lGaxcYd2EjmHiVAmN4H1oM6F+KJFceT5LzBQ==\n";
        verify_signature(key, b"{\"schema\":1}\n", signature).unwrap();
        assert!(verify_signature(key, b"{\"schema\":2}\n", signature).is_err());
        assert!(verify_signature("short", b"", signature).is_err());
        if !UPDATE_PUBLIC_KEY.is_empty() {
            assert_eq!(B64.decode(UPDATE_PUBLIC_KEY).unwrap().len(), 32);
        }
    }

    #[test]
    fn only_the_environment_points_updates_at_a_folder() {
        assert_eq!(feed_source_from(None, true), Some(FeedSource::Github));
        assert_eq!(feed_source_from(None, false), None);
        assert_eq!(feed_source_from(Some("".into()), true), Some(FeedSource::Github));
        assert_eq!(
            feed_source_from(Some("/Volumes/Share/releases".into()), false),
            Some(FeedSource::Folder("/Volumes/Share/releases".into()))
        );
    }

    #[test]
    fn auto_check_runs_shortly_after_launch_then_every_few_hours() {
        let mut schedule = AutoCheck::default();
        let launch = 0.4;
        // The first poll only arms the schedule.
        assert!(!schedule.due(launch));
        assert_eq!(
            schedule.until_next(launch),
            Some(Duration::from_secs_f64(FIRST_CHECK_DELAY))
        );
        assert!(!schedule.due(launch + FIRST_CHECK_DELAY - 0.1));
        assert!(schedule.due(launch + FIRST_CHECK_DELAY));
        // Once per due time, however many polls follow.
        assert!(!schedule.due(launch + FIRST_CHECK_DELAY + 1.0));
        let second = launch + FIRST_CHECK_DELAY + CHECK_INTERVAL;
        assert!(!schedule.due(second - 1.0));
        assert!(schedule.due(second));
        // A manual check pushes the next background one a full interval out.
        schedule.postpone(second + 60.0);
        assert!(!schedule.due(second + CHECK_INTERVAL));
        assert!(schedule.due(second + 60.0 + CHECK_INTERVAL));
        // A long sleep runs one check, not one per missed interval.
        let late = second + 10.0 * CHECK_INTERVAL;
        assert!(schedule.due(late));
        assert!(!schedule.due(late + 1.0));
    }

    fn staged(build: u32) -> Staged {
        let platform = Platform::MacosArm64;
        let dir = tempfile::tempdir().unwrap();
        let release = fixture(platform, build);
        fs::write(dir.path().join(&release.asset), INSTALLER).unwrap();
        Staged { release, dir }
    }

    #[test]
    fn update_status_moves_from_checking_to_ready_to_installing() {
        let release = fixture(Platform::MacosArm64, 46);
        let mut status = UpdateStatus::default();
        assert!(status.can_check() && !status.busy());

        // Checking, then nothing newer.
        assert!(status.begin_check());
        assert!(!status.begin_check(), "one check at a time");
        assert!(status.busy());
        assert_eq!(status.apply(UpdateEvent::UpToDate), Effect::Checked);
        assert_eq!(status.message(), "Up to date");

        // Checking, downloading, ready.
        assert!(status.begin_check());
        assert_eq!(
            status.apply(UpdateEvent::Downloading(release.clone())),
            Effect::Checked
        );
        assert_eq!(status.message(), "Downloading build 46…");
        assert_eq!(status.apply(UpdateEvent::Ready(staged(46))), Effect::None);
        assert_eq!(status.ready().map(Release::build), Some(46));
        assert_eq!(status.message(), "Build 46 is ready");
        // A waiting update is not replaced by background checks.
        assert!(!status.can_check() && !status.begin_check());
        // Stale reports are dropped.
        assert_eq!(status.apply(UpdateEvent::UpToDate), Effect::None);
        assert!(status.ready().is_some());

        // Installing hands the verified installer to the worker once.
        let taken = status.begin_install().unwrap();
        assert!(taken.installer().is_file());
        assert!(status.begin_install().is_none());
        assert_eq!(status.installing().map(Release::build), Some(46));
        assert!(status.busy());

        // A failed install keeps the app running and allows another check.
        assert_eq!(
            status.apply(UpdateEvent::Failed("Could not replace the app.".into())),
            Effect::InstallFailed("Could not replace the app.".into())
        );
        assert_eq!(status.message(), "Could not replace the app.");
        assert!(status.can_check());

        // A successful install relaunches on macOS and quits for the Windows installer.
        for (relaunch, effect) in [(true, Effect::Relaunch), (false, Effect::Quit)] {
            let mut status = UpdateStatus::Ready(staged(46));
            status.begin_install().unwrap();
            assert_eq!(status.apply(UpdateEvent::Installed { relaunch }), effect);
        }

        // Download failures and blocked installs end the check quietly or explain.
        let mut status = UpdateStatus::default();
        status.begin_check();
        status.apply(UpdateEvent::Downloading(release.clone()));
        assert_eq!(
            status.apply(UpdateEvent::Failed("Offline".into())),
            Effect::None
        );
        assert!(status.can_check());
        status.begin_check();
        let effect = status.apply(UpdateEvent::Blocked("Move it".into()));
        assert!(effect.checked());
        assert_eq!(effect, Effect::Explain("Move it".into()));
        // An install report with no install running does nothing.
        assert_eq!(
            status.apply(UpdateEvent::Installed { relaunch: true }),
            Effect::None
        );
    }

    #[test]
    fn background_check_downloads_only_a_newer_build_it_can_install() {
        let signer = Signer::new();
        let key = signer.public_key();
        let platform = Platform::MacosArm64;
        let feed = github_release(&signer, platform, 9);
        let sent = std::cell::RefCell::new(Vec::new());
        let send = |event: UpdateEvent| {
            if let UpdateEvent::Downloading(release) = event {
                sent.borrow_mut().push(release.build);
            }
        };
        let run = |installed: u32, blocker: Option<&str>| {
            fetch_update(
                installed,
                || check_github(&feed, platform, &key),
                || blocker.map(String::from),
                |release| stage_github(&feed, installed, release),
                &send,
            )
        };

        assert!(matches!(run(9, None), UpdateEvent::UpToDate));
        assert!(matches!(run(10, None), UpdateEvent::UpToDate));
        assert!(matches!(run(0, None), UpdateEvent::UpToDate));
        assert!(sent.borrow().is_empty());
        assert!(matches!(run(8, Some("Move it")), UpdateEvent::Blocked(m) if m == "Move it"));
        assert!(sent.borrow().is_empty(), "nothing downloads when it cannot install");
        match run(8, None) {
            UpdateEvent::Ready(staged) => {
                assert_eq!(fs::read(staged.installer()).unwrap(), INSTALLER);
                assert_eq!(staged.release.build, 9);
            }
            _ => panic!("expected a ready update"),
        }
        assert_eq!(*sent.borrow(), [9]);

        // A tampered installer fails the download without a ready prompt.
        let mut tampered = github_release(&signer, platform, 9);
        tampered.set(&platform.asset(9), vec![0; INSTALLER.len()]);
        let event = fetch_update(
            8,
            || check_github(&tampered, platform, &key),
            || None,
            |release| stage_github(&tampered, 8, release),
            &send,
        );
        assert!(matches!(event, UpdateEvent::Failed(message) if message.contains("SHA-256")));
        // So does an offline or rate-limited check.
        let event = fetch_update(
            8,
            || Err("GitHub rate limit reached.".into()),
            || None,
            |_| unreachable!(),
            &send,
        );
        assert!(matches!(event, UpdateEvent::Failed(_)));
    }

    #[cfg(unix)]
    #[test]
    fn macos_bundle_swap_keeps_the_old_app_until_the_new_one_launches() {
        let root = tempfile::tempdir().unwrap();
        let bundle = root.path().join("Comfy Studio.app");
        let make = |path: &Path, build: &str| {
            fs::create_dir_all(path.join("Contents/MacOS")).unwrap();
            fs::write(path.join("Contents/Info.plist"), build).unwrap();
            fs::write(path.join("Contents/MacOS/comfy-studio"), build).unwrap();
        };
        let build_of = |path: &Path| fs::read_to_string(path.join("Contents/Info.plist")).unwrap();
        make(&bundle, "45");
        let incoming = sibling(&bundle, "incoming");
        assert_eq!(incoming, root.path().join(".Comfy Studio.app.incoming"));

        // A missing staged copy leaves the app as it was.
        assert!(swap_into_place(&incoming, &bundle).is_err());
        assert_eq!(build_of(&bundle), "45");

        make(&incoming, "46");
        let backup = swap_into_place(&incoming, &bundle).unwrap();
        assert_eq!(backup, sibling(&bundle, "previous"));
        assert_eq!(build_of(&bundle), "46");
        assert_eq!(build_of(&backup), "45");
        assert!(!incoming.exists());

        // The next update replaces the older backup.
        make(&incoming, "47");
        swap_into_place(&incoming, &bundle).unwrap();
        assert_eq!(build_of(&bundle), "47");
        assert_eq!(build_of(&backup), "46");

        // The relaunched app removes the backup.
        clean_up_after_update(Some(&bundle));
        if cfg!(target_os = "macos") {
            assert!(!backup.exists());
        }
        assert_eq!(build_of(&bundle), "47");
        let names: Vec<_> = fs::read_dir(root.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".swap"))
            .collect();
        assert!(names.is_empty(), "{names:?}");
    }

    #[test]
    fn bundle_paths_and_blockers() {
        assert_eq!(
            bundle_of(Path::new("/Applications/Comfy Studio.app/Contents/MacOS/comfy-studio")),
            Some(PathBuf::from("/Applications/Comfy Studio.app"))
        );
        assert_eq!(bundle_of(Path::new("/usr/local/bin/comfy-studio")), None);
        assert_eq!(
            install_blocker(Err("Install Comfy Studio from a release to get updates.")),
            Some("Install Comfy Studio from a release to get updates.".into())
        );
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("Comfy Studio.app");
        fs::create_dir(&target).unwrap();
        assert_eq!(install_blocker(Ok(&target)), None);
        if cfg!(target_os = "macos") {
            let translocated = Path::new(
                "/private/var/folders/x/T/AppTranslocation/ABC/d/Comfy Studio.app",
            );
            assert!(install_blocker(Ok(translocated)).unwrap().contains("Applications"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let locked = root.path().join("locked");
            fs::create_dir(&locked).unwrap();
            let app = locked.join("Comfy Studio.app");
            fs::create_dir(&app).unwrap();
            fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
            let folder = if cfg!(target_os = "macos") { &app } else { &locked };
            // Root can write anywhere; the check only means something for a normal user.
            if tempfile::tempfile_in(&locked).is_err() {
                assert!(install_blocker(Ok(folder)).is_some());
            }
            fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[test]
    fn windows_installer_runs_silently_into_the_install_folder_and_relaunches() {
        let dir = Path::new(r"C:\Users\Ada\AppData\Local\Programs\Comfy Studio");
        assert_eq!(
            windows_installer_args(dir).unwrap(),
            r"/S /RELAUNCH /D=C:\Users\Ada\AppData\Local\Programs\Comfy Studio"
        );
        assert!(windows_installer_args(Path::new("")).is_err());
        assert!(windows_installer_args(Path::new("C:\\a\"b")).is_err());
        let nsi = include_str!("../../../packaging/windows/installer.nsi");
        for needle in ["/RELAUNCH", "Exec", "comfy-studio.exe", "RequestExecutionLevel user"] {
            assert!(nsi.contains(needle), "{needle}");
        }
    }

    #[test]
    fn last_checked_shows_local_time() {
        use chrono::{FixedOffset, TimeZone};
        let eastern = FixedOffset::west_opt(5 * 3600).unwrap();
        let now = eastern.with_ymd_and_hms(2026, 12, 10, 16, 5, 0).unwrap();
        let at = |h, m| eastern.with_ymd_and_hms(2026, 12, 10, h, m, 0).unwrap().timestamp();
        assert_eq!(last_checked_label(None, &now), "Not checked yet");
        assert_eq!(last_checked_label(Some(at(15, 42)), &now), "Last checked 3:42 PM");
        assert_eq!(last_checked_label(Some(at(9, 5)), &now), "Last checked 9:05 AM");
        let yesterday = eastern.with_ymd_and_hms(2026, 12, 9, 23, 0, 0).unwrap().timestamp();
        assert_eq!(
            last_checked_label(Some(yesterday), &now),
            "Last checked Dec 9, 11:00 PM"
        );
    }

    #[test]
    fn settings_and_prompt_offer_restart_and_later_without_folder_controls() {
        use rune::{Env, Runtime};
        use std::sync::{Arc, mpsc};
        use std::time::Instant;

        let mut rt = Runtime::new(
            StudioApp::init(),
            crate::view,
            (1280.0, 820.0),
            Env::new(true, 1.0),
        );
        rt.poll = Some(crate::poll);
        let (tx, rx) = mpsc::channel();
        rt.state.tx = Some(tx);
        rt.state.rx = Some(rx);
        rt.state.waker = Some(Arc::new(|| {}));
        let start = Instant::now();
        // The test changes state directly, outside handlers, so each frame re-runs the view.
        let frame = |rt: &mut Runtime<StudioApp>| {
            rt.invalidate();
            rt.settle_all();
            rt.frame(start.elapsed().as_secs_f64());
        };
        let click = |rt: &mut Runtime<StudioApp>, key: &str| {
            frame(rt);
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            frame(rt);
        };

        // Settings has no source picker or folder controls.
        rt.state.settings_open = true;
        frame(&mut rt);
        assert!(rt.find("desktop-updates").is_some());
        assert!(rt.find("updates-version").is_some());
        for gone in [
            "updates-choose-folder",
            "updates-clear-folder",
            "updates-location",
            "segment-Release folder",
            "update-ready",
        ] {
            assert!(rt.find(gone).is_none(), "{gone}");
        }
        assert!(rt.find("updates-restart").is_none());

        // A ready update: Settings offers the restart; the prompt waits until Settings closes.
        rt.state.update_status = UpdateStatus::Ready(staged(46));
        frame(&mut rt);
        assert!(rt.find("updates-restart").is_some());
        assert!(rt.find("update-ready").is_none());
        rt.state.settings_open = false;
        frame(&mut rt);
        assert!(rt.find("update-ready").is_some());

        // Later hides it for this build only.
        click(&mut rt, "update-later");
        assert!(rt.find("update-ready").is_none());
        assert_eq!(rt.state.update_prompt_dismissed, Some(46));
        rt.state.update_status = UpdateStatus::Ready(staged(47));
        frame(&mut rt);
        assert!(rt.find("update-ready").is_some());

        // A test binary is no app bundle, so the install fails, says so and keeps running.
        click(&mut rt, "update-restart");
        let deadline = Instant::now() + Duration::from_secs(5);
        while rt.state.update_status.busy() {
            assert!(Instant::now() < deadline, "Install worker timed out");
            std::thread::sleep(Duration::from_millis(5));
            frame(&mut rt);
        }
        assert!(matches!(rt.state.update_status, UpdateStatus::Failed(_)));
        assert!(rt.state.toasts.iter().any(|t| t.tone == NoticeTone::Error));
        assert!(rt.find("update-ready").is_none());
    }

    #[test]
    #[ignore = "publisher verification requires Python 3"]
    fn publisher_output_stages() {
        let root = tempfile::tempdir().unwrap();
        let script =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/publish-desktop-update.py");
        let real_dmg = std::env::var_os("COMFY_STUDIO_TEST_DMG").map(PathBuf::from);
        for (platform, slug, input_name) in [
            (
                Platform::MacosArm64,
                "macos-arm64",
                "Comfy-Studio-macOS-arm64.dmg",
            ),
            (
                Platform::WindowsX64,
                "windows-x64",
                "Comfy-Studio-Windows-x64-setup.exe",
            ),
        ] {
            let fixture_path = root.path().join(input_name);
            fs::write(&fixture_path, INSTALLER).unwrap();
            let installer = if platform == Platform::MacosArm64 {
                real_dmg.as_ref().unwrap_or(&fixture_path)
            } else {
                &fixture_path
            };
            let folder = root.path().join("Published feed");
            let publish = |build: &str| {
                std::process::Command::new("python3")
                    .arg(&script)
                    .arg(&folder)
                    .arg(slug)
                    .arg(installer)
                    .args(["--version", VERSION])
                    .env("COMFY_STUDIO_BUILD_NUMBER", build)
                    .output()
                    .unwrap()
            };
            let result = publish("2");
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            assert!(!publish("2").status.success());
            assert!(!publish("1").status.success());

            let checked = check(&folder, platform).unwrap();
            assert_eq!(format!("{} (build {})", checked.version, checked.build), format!("{VERSION} (build 2)"));
            let dir = stage(&folder, platform, 1, &checked).unwrap();
            assert_eq!(
                fs::read(dir.path().join(&checked.asset)).unwrap(),
                fs::read(installer).unwrap()
            );
        }
    }
}
