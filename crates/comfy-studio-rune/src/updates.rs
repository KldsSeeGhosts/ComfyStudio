use crate::state::{StudioApp, WorkerMessage};
use rune::{Tx, file_dialog::FileDialogOptions};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BUILD: &str = env!("COMFY_STUDIO_BUILD_NUMBER");
const SCHEMA: u32 = 1;
const MAX_MANIFEST_BYTES: u64 = 4096;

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

    pub fn message(&self, has_folder: bool) -> &str {
        match self {
            Self::Failed { message, .. } => message,
            Self::Idle if installed_build() == 0 => {
                "Install a numbered release to use this updater."
            }
            Self::Idle if !has_folder => "Choose a release folder you trust.",
            Self::Idle => "Ready to check the release folder.",
            Self::Checking => "Checking the release folder…",
            Self::Checked(release) if release.newer_than(installed_build()) => {
                "Update available. Quit Comfy Studio before completing the install."
            }
            Self::Checked(release) if release.build < installed_build() => {
                "This folder offers an older build."
            }
            Self::Checked(_) => "You already have this build.",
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
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("The release manifest is too large.".into());
    }
    let release: Release = serde_json::from_slice(&bytes)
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
        let (Some(platform), Some(folder)) = (Platform::current(), self.update_folder.clone())
        else {
            return;
        };
        if installed_build() != 0 {
            self.run_update(UpdateStatus::Checking, move || {
                check(&folder, platform).map(UpdateStatus::Checked)
            });
        }
    }

    pub fn open_update(&mut self) {
        let (Some(platform), Some(folder), UpdateStatus::Checked(release)) = (
            Platform::current(),
            self.update_folder.clone(),
            &self.update_status,
        ) else {
            return;
        };
        let installed = installed_build();
        if installed == 0 || !release.newer_than(installed) {
            return;
        }
        let release = release.clone();
        self.run_update(UpdateStatus::Opening(release.clone()), move || {
            let dir = stage(&folder, platform, installed, &release)?;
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
                    .message(true)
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
