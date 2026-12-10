use crate::state::{StudioApp, WorkerMessage};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use comfy_core::client::{GithubReleaseClient, github_repo};
use rune::{Tx, file_dialog::FileDialogOptions};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BUILD: &str = env!("COMFY_STUDIO_BUILD_NUMBER");
/// The public GitHub repository whose releases feed updates, fixed at build time.
pub const UPDATE_REPO: &str = env!("COMFY_STUDIO_UPDATE_REPO");
/// Base64 Ed25519 public key for release manifests. Empty when the build has none.
pub const UPDATE_PUBLIC_KEY: &str = env!("COMFY_STUDIO_UPDATE_PUBLIC_KEY");
const SCHEMA: u32 = 1;
const MAX_MANIFEST_BYTES: u64 = 4096;
const MAX_SIGNATURE_BYTES: u64 = 256;

/// Where desktop updates come from. The release folder stays as the offline fallback.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateSource {
    #[default]
    Github,
    Folder,
}

impl UpdateSource {
    /// Settings saved before the GitHub source existed keep using their chosen folder.
    pub fn resolve(saved: Option<Self>, has_folder: bool) -> Self {
        saved.unwrap_or(if has_folder {
            Self::Folder
        } else {
            Self::Github
        })
    }
}

/// True when this build can check GitHub: a valid repository and a signing key.
pub fn github_ready() -> bool {
    github_repo(UPDATE_REPO).is_some() && !UPDATE_PUBLIC_KEY.is_empty()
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
    pub fn identity(&self) -> String {
        format!("{} (build {})", self.version, self.build)
    }

    pub fn newer_than(&self, installed: u32) -> bool {
        self.build > installed
    }
}

pub fn installed_build() -> u32 {
    BUILD.parse().expect("build.rs validates the build number")
}

#[derive(Default)]
pub(crate) enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    Checked(Release),
    Opening(Release),
    Opened(Release),
    Failed {
        message: String,
        release: Option<Release>,
    },
}

impl UpdateStatus {
    pub fn busy(&self) -> bool {
        matches!(self, Self::Checking | Self::Opening(_))
    }

    pub fn release(&self) -> Option<&Release> {
        match self {
            Self::Checked(release) | Self::Opening(release) | Self::Opened(release) => {
                Some(release)
            }
            Self::Failed { release, .. } => release.as_ref(),
            _ => None,
        }
    }

    pub fn finish(&mut self, result: Result<Self, String>) {
        *self = result.unwrap_or_else(|message| Self::Failed {
            message,
            release: self.release().cloned(),
        });
    }

    pub fn message(&self, source: UpdateSource, has_folder: bool) -> &str {
        match self {
            Self::Failed { message, .. } => message,
            Self::Idle if installed_build() == 0 => {
                "Install a numbered release to use this updater."
            }
            Self::Idle => match source {
                UpdateSource::Github if !github_ready() => {
                    "This build cannot verify GitHub releases. Use a release folder."
                }
                UpdateSource::Github => "Ready to check GitHub releases.",
                UpdateSource::Folder if !has_folder => "Choose a release folder you trust.",
                UpdateSource::Folder => "Ready to check the release folder.",
            },
            Self::Checking => "Checking for updates…",
            Self::Checked(release) if release.newer_than(installed_build()) => {
                "Update available. Quit Comfy Studio before completing the install."
            }
            Self::Checked(release) if release.build < installed_build() => {
                "This source offers an older build."
            }
            Self::Checked(_) => "You already have this build.",
            Self::Opening(release) if release.download.is_some() => {
                "Downloading and verifying the installer…"
            }
            Self::Opening(_) => "Copying and verifying the installer…",
            Self::Opened(_) => "Installer opened. Quit Comfy Studio before completing the install.",
        }
    }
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

/// Only direct, regular files in the selected folder are eligible.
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
        return Err("This build cannot verify GitHub releases. Use a release folder.".into());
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

fn open_installer(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let output = std::process::Command::new("/usr/bin/open")
            .arg(path)
            .output()
            .map_err(|e| format!("Could not open the installer. {e}"))?;
        if !output.status.success() {
            let error = String::from_utf8_lossy(&output.stderr);
            return Err(format!("Could not open the installer. {}", error.trim()));
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        let mut command = std::process::Command::new(path);
        if let Some(dir) = path.parent() {
            command.current_dir(dir);
        }
        command
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Could not start the installer. {e}"))
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = path;
        Err("Desktop updates are unavailable on this platform.".into())
    }
}

impl StudioApp {
    pub fn update_check_ready(&self) -> bool {
        Platform::current().is_some()
            && installed_build() != 0
            && match self.update_source {
                UpdateSource::Github => github_ready(),
                UpdateSource::Folder => self.update_folder.is_some(),
            }
    }

    pub fn set_update_source(&mut self, source: UpdateSource) {
        if self.update_status.busy() || self.update_source == source {
            return;
        }
        let previous = std::mem::replace(&mut self.update_source, source);
        self.update_status = UpdateStatus::Idle;
        if let Err(e) = self.try_save_settings() {
            self.update_source = previous;
            self.update_status
                .finish(Err(format!("Could not save the update source. {e}")));
        }
    }

    pub fn pick_update_folder(&mut self, tx: &mut Tx) {
        if self.update_status.busy() {
            return;
        }
        tx.open_folder(
            FileDialogOptions {
                title: "Choose a trusted release folder".into(),
                ..Default::default()
            },
            |s: &mut Self, result, _| match result {
                Ok(Some(path)) if path.to_str().is_some() => s.set_update_folder(Some(path)),
                Ok(Some(_)) => s
                    .update_status
                    .finish(Err("This folder name cannot be saved.".into())),
                Ok(None) => {}
                Err(e) => s
                    .update_status
                    .finish(Err(format!("Could not open the folder picker. {e}"))),
            },
        );
    }

    pub fn set_update_folder(&mut self, folder: Option<PathBuf>) {
        if self.update_status.busy() {
            return;
        }
        let previous = std::mem::replace(&mut self.update_folder, folder);
        self.update_status = UpdateStatus::Idle;
        if let Err(e) = self.try_save_settings() {
            self.update_folder = previous;
            self.update_status
                .finish(Err(format!("Could not save the release folder. {e}")));
        }
    }

    pub fn check_for_updates(&mut self) {
        let Some(platform) = Platform::current() else {
            return;
        };
        if !self.update_check_ready() {
            return;
        }
        match (self.update_source, self.update_folder.clone()) {
            (UpdateSource::Github, _) => self.run_update(UpdateStatus::Checking, move || {
                check_github(&GithubFeed::new()?, platform, UPDATE_PUBLIC_KEY)
                    .map(UpdateStatus::Checked)
            }),
            (UpdateSource::Folder, Some(folder)) => self
                .run_update(UpdateStatus::Checking, move || {
                    check(&folder, platform).map(UpdateStatus::Checked)
                }),
            (UpdateSource::Folder, None) => {}
        }
    }

    pub fn open_update(&mut self) {
        let (Some(platform), UpdateStatus::Checked(release)) =
            (Platform::current(), &self.update_status)
        else {
            return;
        };
        let installed = installed_build();
        if installed == 0 || !release.newer_than(installed) {
            return;
        }
        let release = release.clone();
        let folder = self.update_folder.clone();
        self.run_update(UpdateStatus::Opening(release.clone()), move || {
            let dir = match (&release.download, folder) {
                (Some(_), _) => stage_github(&GithubFeed::new()?, installed, &release)?,
                (None, Some(folder)) => stage(&folder, platform, installed, &release)?,
                (None, None) => return Err("Choose a release folder you trust.".into()),
            };
            open_installer(&dir.path().join(&release.asset))?;
            // Finder or Setup may still need the copy after Comfy Studio exits.
            let _ = dir.keep();
            Ok(UpdateStatus::Opened(release))
        });
    }

    fn run_update(
        &mut self,
        pending: UpdateStatus,
        work: impl FnOnce() -> Result<UpdateStatus, String> + Send + 'static,
    ) {
        if self.update_status.busy() {
            return;
        }
        let (Some(tx), Some(wake)) = (self.tx.clone(), self.waker.clone()) else {
            self.update_status
                .finish(Err("The update worker is unavailable.".into()));
            return;
        };
        self.update_status = pending;
        // A stalled share must not hold the UI thread or the app's shutdown.
        if let Err(e) = std::thread::Builder::new()
            .name("desktop-update".into())
            .spawn(move || {
                if tx.send(WorkerMessage::UpdateFinished(work())).is_ok() {
                    wake();
                }
            })
        {
            self.update_status
                .finish(Err(format!("Could not start the update worker. {e}")));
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
    fn update_source_keeps_existing_folder_users_on_their_folder() {
        assert_eq!(UpdateSource::resolve(None, false), UpdateSource::Github);
        assert_eq!(UpdateSource::resolve(None, true), UpdateSource::Folder);
        assert_eq!(
            UpdateSource::resolve(Some(UpdateSource::Github), true),
            UpdateSource::Github
        );
        assert_eq!(
            UpdateSource::resolve(Some(UpdateSource::Folder), false),
            UpdateSource::Folder
        );
    }

    #[test]
    fn settings_picker_and_update_actions_use_the_worker() {
        use rune::{Env, FileDialogKind, Runtime};
        use std::sync::{Arc, mpsc};
        use std::time::{Duration, Instant};

        let Some(platform) = Platform::current() else {
            return;
        };
        let files = tempfile::tempdir().unwrap();
        let folder = files.path().join("Release share");
        fs::create_dir(&folder).unwrap();
        let settings = files.path().join("settings.json");

        let mut rt = Runtime::new(
            StudioApp::init(),
            crate::view,
            (920.0, 640.0),
            Env::new(true, 1.0),
        );
        rt.poll = Some(crate::poll);
        let (tx, rx) = mpsc::channel();
        rt.state.tx = Some(tx);
        rt.state.rx = Some(rx);
        rt.state.waker = Some(Arc::new(|| {}));
        rt.state.persist_settings = true;
        rt.state.settings_path_override = Some(settings.clone());
        rt.state.settings_open = true;
        let start = Instant::now();
        let click = |rt: &mut Runtime<StudioApp>, key: &str| {
            rt.frame(start.elapsed().as_secs_f64());
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(start.elapsed().as_secs_f64());
        };
        let drain = |rt: &mut Runtime<StudioApp>| {
            let deadline = Instant::now() + Duration::from_secs(3);
            while rt.state.update_status.busy() {
                assert!(Instant::now() < deadline, "Update worker timed out");
                std::thread::sleep(Duration::from_millis(5));
                rt.frame(start.elapsed().as_secs_f64());
            }
        };

        assert_eq!(rt.state.update_source, UpdateSource::Github);
        assert!(rt.find("updates-choose-folder").is_none());
        click(&mut rt, "segment-Release folder");
        assert_eq!(rt.state.update_source, UpdateSource::Folder);
        click(&mut rt, "updates-choose-folder");
        assert_eq!(
            rt.file_dialog().map(|(kind, _)| kind),
            Some(FileDialogKind::Folder)
        );
        rt.resolve_file_dialog(Some(folder.clone())).unwrap();
        rt.frame(start.elapsed().as_secs_f64());
        assert_eq!(rt.state.update_folder.as_ref(), Some(&folder));
        assert_eq!(
            crate::settings::AppSettings::load_from_path(&settings)
                .update_folder
                .as_ref(),
            Some(&folder)
        );
        assert!(!rt.state.update_status.busy());

        let installed = installed_build();
        if installed > 0 && installed < u32::MAX {
            let release = fixture(platform, installed + 1);
            manifest(&folder, platform, &release);
            // A same-size replacement passes the initial check but must never open.
            fs::write(folder.join(&release.asset), vec![0; INSTALLER.len()]).unwrap();
            click(&mut rt, "updates-check");
            drain(&mut rt);
            assert_eq!(rt.state.update_status.release(), Some(&release));

            click(&mut rt, "updates-open");
            drain(&mut rt);
            assert!(
                rt.state
                    .update_status
                    .message(UpdateSource::Folder, true)
                    .contains("SHA-256 mismatch")
            );
            assert!(rt.find("updates-open").is_none());
        }

        click(&mut rt, "updates-clear-folder");
        assert_eq!(rt.state.update_folder, None);
        assert!(matches!(rt.state.update_status, UpdateStatus::Idle));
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
            assert_eq!(checked.identity(), format!("{VERSION} (build 2)"));
            let dir = stage(&folder, platform, 1, &checked).unwrap();
            assert_eq!(
                fs::read(dir.path().join(&checked.asset)).unwrap(),
                fs::read(installer).unwrap()
            );
        }
    }
}
