//! Stable GitHub release checks, verified downloads, and staged installation.

use std::{
    fs::{self, File, OpenOptions},
    io::Write as _,
    path::{Component, Path, PathBuf},
    process::Command,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

use eframe::egui;
use fs2::FileExt as _;
use semver::Version;
use sha2::{Digest as _, Sha256};

use crate::app::Language;

const RELEASES_LATEST_URL: &str =
    "https://api.github.com/repos/micronyaol/gui_sdr_gps_sim/releases/latest";
const MAX_ARCHIVE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_EXTRACTED_BYTES: u64 = 512 * 1024 * 1024;
const INSTALL_WAIT: Duration = Duration::from_secs(120);

#[derive(Default)]
pub(crate) struct UpdateState {
    pub(crate) status: UpdateStatus,
    receiver: Option<Receiver<UpdateEvent>>,
    exit_lock: Option<File>,
}

#[derive(Clone, Default)]
pub(crate) enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading {
        release: ReleaseInfo,
        downloaded: u64,
        total: Option<u64>,
    },
    Ready(ReadyUpdate),
    Error(String),
}

#[derive(Clone, Debug)]
pub(crate) struct ReleaseInfo {
    pub(crate) tag: String,
    pub(crate) url: String,
    asset: ReleaseAsset,
}

#[derive(Clone, Debug)]
struct ReleaseAsset {
    url: String,
    name: String,
    digest: String,
    size: u64,
}

#[derive(Clone)]
pub(crate) struct ReadyUpdate {
    pub(crate) release: ReleaseInfo,
    stage_dir: PathBuf,
    executable: PathBuf,
    map: Option<PathBuf>,
}

// Also built in debug builds for the status-bar debug triggers (see app/debug_notices.rs).
#[cfg(any(test, debug_assertions))]
impl ReleaseInfo {
    pub(crate) fn for_tests(tag: &str) -> Self {
        Self {
            tag: tag.to_owned(),
            url: format!("https://github.com/micronyaol/gui_sdr_gps_sim/releases/tag/{tag}"),
            asset: ReleaseAsset {
                url: String::new(),
                name: String::new(),
                digest: String::new(),
                size: 1,
            },
        }
    }
}

#[cfg(any(test, debug_assertions))]
impl ReadyUpdate {
    pub(crate) fn for_tests(release: ReleaseInfo) -> Self {
        Self {
            release,
            stage_dir: PathBuf::new(),
            executable: PathBuf::new(),
            map: None,
        }
    }
}

#[cfg(debug_assertions)]
impl UpdateState {
    /// Replaces the status and drops any pending check, so its result cannot overwrite it.
    pub(crate) fn set_debug_status(&mut self, status: UpdateStatus) {
        self.receiver = None;
        self.status = status;
    }
}

enum UpdateEvent {
    Checked(Result<Option<ReleaseInfo>, String>),
    DownloadProgress { downloaded: u64, total: Option<u64> },
    Downloaded(Result<ReadyUpdate, String>),
}

#[derive(serde::Deserialize)]
struct GithubRelease {
    tag_name: String,
    prerelease: bool,
    html_url: String,
    assets: Vec<GithubAsset>,
}

#[derive(serde::Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
    size: u64,
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
const PLATFORM_ASSET_NAME: Option<&str> = Some("gui_sdr_gps_sim-windows-x86_64.zip");
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const PLATFORM_ASSET_NAME: Option<&str> = Some("gui_sdr_gps_sim-linux-x86_64.tar.gz");
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
const PLATFORM_ASSET_NAME: Option<&str> = Some("gui_sdr_gps_sim-macos-x86_64.tar.gz");
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const PLATFORM_ASSET_NAME: Option<&str> = Some("gui_sdr_gps_sim-macos-aarch64.tar.gz");
#[cfg(not(any(
    all(target_os = "windows", target_arch = "x86_64"),
    all(target_os = "linux", target_arch = "x86_64"),
    all(
        target_os = "macos",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
)))]
const PLATFORM_ASSET_NAME: Option<&str> = None;

impl UpdateState {
    pub(crate) fn start_check(&mut self) {
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.status = UpdateStatus::Checking;
        if let Err(error) = spawn_update_task("check-for-updates", move || {
            send_update_event(&sender, UpdateEvent::Checked(check_latest_release()));
        }) {
            self.receiver = None;
            self.status = UpdateStatus::Error(error);
        }
    }

    pub(crate) fn start_download(&mut self) {
        let UpdateStatus::Available(release) = &self.status else {
            return;
        };
        let release = release.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.status = UpdateStatus::Downloading {
            release: release.clone(),
            downloaded: 0,
            total: Some(release.asset.size),
        };
        if let Err(error) = spawn_update_task("download-update", move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| format!("Could not start update download runtime: {error}"))
                .and_then(|runtime| runtime.block_on(download_and_stage(release, &sender)));
            send_update_event(&sender, UpdateEvent::Downloaded(result));
        }) {
            self.receiver = None;
            self.status = UpdateStatus::Error(error);
        }
    }

    pub(crate) fn poll(&mut self) {
        let Some(receiver) = &self.receiver else {
            return;
        };
        let mut events = Vec::new();
        let mut disconnected = false;
        loop {
            match receiver.try_recv() {
                Ok(event) => events.push(event),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        for event in events {
            match event {
                UpdateEvent::Checked(Ok(Some(release))) => {
                    self.status = UpdateStatus::Available(release);
                    self.receiver = None;
                }
                UpdateEvent::Checked(Ok(None)) => {
                    self.status = UpdateStatus::UpToDate;
                    self.receiver = None;
                }
                UpdateEvent::DownloadProgress { downloaded, total } => {
                    if let UpdateStatus::Downloading {
                        downloaded: current,
                        total: current_total,
                        ..
                    } = &mut self.status
                    {
                        *current = downloaded;
                        *current_total = total;
                    }
                }
                UpdateEvent::Downloaded(Ok(update)) => {
                    self.status = UpdateStatus::Ready(update);
                    self.receiver = None;
                }
                UpdateEvent::Checked(Err(error)) | UpdateEvent::Downloaded(Err(error)) => {
                    self.status = UpdateStatus::Error(error);
                    self.receiver = None;
                }
            }
        }
        if disconnected && self.receiver.is_some() {
            self.receiver = None;
            self.status = UpdateStatus::Error("Update task stopped unexpectedly.".to_owned());
        }
    }

    pub(crate) fn is_busy(&self) -> bool {
        matches!(
            &self.status,
            UpdateStatus::Checking | UpdateStatus::Downloading { .. }
        )
    }

    pub(crate) fn launch_installer(&mut self, language: Language) -> Result<(), String> {
        let UpdateStatus::Ready(update) = &self.status else {
            return Err("No downloaded update is ready to install.".to_owned());
        };
        let executable = std::env::current_exe().map_err(|error| error.to_string())?;
        let lock_path = update.stage_dir.join("application-exit.lock");
        let exit_lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&lock_path)
            .map_err(|error| format!("Could not prepare update handoff: {error}"))?;
        exit_lock
            .lock_exclusive()
            .map_err(|error| format!("Could not lock update handoff: {error}"))?;
        let mut command = Command::new(&update.executable);
        command
            .arg("--apply-update")
            .arg(executable)
            .arg(&update.executable)
            .arg(update.map.as_deref().unwrap_or_else(|| Path::new("-")))
            .arg(&lock_path)
            .arg(language.text("en", "ru"));
        command
            .spawn()
            .map_err(|error| format!("Could not start the update installer: {error}"))?;
        self.exit_lock = Some(exit_lock);
        Ok(())
    }
}

fn spawn_update_task(name: &str, task: impl FnOnce() + Send + 'static) -> Result<(), String> {
    thread::Builder::new()
        .name(name.to_owned())
        .spawn(task)
        .map(|_| ())
        .map_err(|error| format!("Could not start update task: {error}"))
}

fn send_update_event(sender: &Sender<UpdateEvent>, event: UpdateEvent) {
    if sender.send(event).is_err() {
        log::debug!("Update result receiver was dropped");
    }
}

fn check_latest_release() -> Result<Option<ReleaseInfo>, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("Could not start update network runtime: {error}"))?;
    runtime.block_on(async {
        let client = reqwest::Client::builder()
            .user_agent(concat!(
                env!("CARGO_PKG_NAME"),
                "/",
                env!("CARGO_PKG_VERSION")
            ))
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|error| format!("Could not configure update requests: {error}"))?;
        let latest: GithubRelease = client
            .get(RELEASES_LATEST_URL)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|error| format!("Could not check GitHub Releases: {error}"))?
            .json()
            .await
            .map_err(|error| format!("Could not read the latest GitHub release: {error}"))?;
        if latest.prerelease {
            return Err("GitHub returned a prerelease for the stable update channel.".to_owned());
        }
        let version = release_version(&latest.tag_name)?;
        let installed = Version::parse(env!("CARGO_PKG_VERSION"))
            .map_err(|error| format!("Invalid installed application version: {error}"))?;
        if version.cmp_precedence(&installed) != std::cmp::Ordering::Greater {
            return Ok(None);
        }
        let asset_name = PLATFORM_ASSET_NAME.ok_or_else(|| {
            format!(
                "Automatic updates are not available for {}-{}.",
                std::env::consts::OS,
                std::env::consts::ARCH
            )
        })?;
        let asset = latest
            .assets
            .into_iter()
            .find(|asset| asset.name == asset_name)
            .ok_or_else(|| format!("Release {} has no {asset_name} asset.", latest.tag_name))?;
        let digest = asset
            .digest
            .ok_or_else(|| format!("Release asset {} has no SHA-256 digest.", asset.name))?;
        if !digest.starts_with("sha256:") || digest.len() != "sha256:".len() + 64 {
            return Err(format!(
                "Release asset {} has an invalid SHA-256 digest.",
                asset.name
            ));
        }
        if !asset
            .browser_download_url
            .starts_with("https://github.com/")
        {
            return Err(format!(
                "Release asset {} has an unexpected download URL.",
                asset.name
            ));
        }
        Ok(Some(ReleaseInfo {
            tag: latest.tag_name,
            url: latest.html_url,
            asset: ReleaseAsset {
                url: asset.browser_download_url,
                name: asset.name,
                digest,
                size: asset.size,
            },
        }))
    })
}

fn release_version(tag: &str) -> Result<Version, String> {
    Version::parse(tag.strip_prefix('v').unwrap_or(tag))
        .map_err(|error| format!("Invalid GitHub release tag {tag:?}: {error}"))
}

async fn download_and_stage(
    release: ReleaseInfo,
    sender: &Sender<UpdateEvent>,
) -> Result<ReadyUpdate, String> {
    let temporary = tempfile::Builder::new()
        .prefix("gui-sdr-gps-sim-update-")
        .tempdir()
        .map_err(|error| format!("Could not create update staging directory: {error}"))?;
    let archive_path = temporary.path().join(&release.asset.name);
    let client = reqwest::Client::builder()
        .user_agent(concat!(
            env!("CARGO_PKG_NAME"),
            "/",
            env!("CARGO_PKG_VERSION")
        ))
        .timeout(Duration::from_secs(15 * 60))
        .build()
        .map_err(|error| format!("Could not configure update download: {error}"))?;
    let mut response = client
        .get(&release.asset.url)
        .header(reqwest::header::ACCEPT, "application/octet-stream")
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| format!("Could not download update {}: {error}", release.tag))?;
    let total = response.content_length().or(Some(release.asset.size));
    if total.is_some_and(|size| size > MAX_ARCHIVE_BYTES) {
        return Err("Update archive exceeds the 256 MiB safety limit.".to_owned());
    }
    let mut file = File::create(&archive_path)
        .map_err(|error| format!("Could not create update archive: {error}"))?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0_u64;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| format!("Update download failed: {error}"))?
    {
        downloaded = downloaded
            .checked_add(chunk.len() as u64)
            .ok_or_else(|| "Update download size overflowed.".to_owned())?;
        if downloaded > MAX_ARCHIVE_BYTES {
            return Err("Update archive exceeds the 256 MiB safety limit.".to_owned());
        }
        file.write_all(&chunk)
            .map_err(|error| format!("Could not write update archive: {error}"))?;
        hasher.update(&chunk);
        if sender
            .send(UpdateEvent::DownloadProgress { downloaded, total })
            .is_err()
        {
            return Err("Update download was canceled because the app closed.".to_owned());
        }
    }
    file.sync_all()
        .map_err(|error| format!("Could not flush update archive: {error}"))?;
    if downloaded != release.asset.size {
        return Err(format!(
            "Downloaded update size mismatch (expected {}, received {downloaded} bytes).",
            release.asset.size
        ));
    }
    let actual_digest = format!("{:x}", hasher.finalize());
    let expected_digest = release
        .asset
        .digest
        .strip_prefix("sha256:")
        .ok_or_else(|| "Release asset digest is not SHA-256.".to_owned())?;
    if !actual_digest.eq_ignore_ascii_case(expected_digest) {
        return Err("Update archive SHA-256 verification failed.".to_owned());
    }

    let extracted_dir = temporary.path().join("extracted");
    fs::create_dir(&extracted_dir)
        .map_err(|error| format!("Could not create update extraction directory: {error}"))?;
    let extracted = extract_archive(&archive_path, &extracted_dir)?;
    let stage_dir = temporary.keep();
    Ok(ReadyUpdate {
        release,
        stage_dir: stage_dir.clone(),
        executable: stage_dir.join("extracted").join(extracted.executable),
        map: extracted
            .map
            .map(|path| stage_dir.join("extracted").join(path)),
    })
}

struct ExtractedFiles {
    executable: PathBuf,
    map: Option<PathBuf>,
}

fn extract_archive(archive: &Path, destination: &Path) -> Result<ExtractedFiles, String> {
    #[cfg(windows)]
    {
        extract_zip_archive(archive, destination)
    }
    #[cfg(not(windows))]
    {
        extract_tar_archive(archive, destination)
    }
}

fn accepted_archive_path(name: &str, executable_name: &str) -> Result<PathBuf, String> {
    if name.contains('\\') {
        return Err(format!("Unsafe update archive path: {name:?}"));
    }
    let trimmed = name.trim_end_matches('/');
    let path = Path::new(trimmed);
    if path
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(format!("Unsafe update archive path: {name:?}"));
    }
    if trimmed == executable_name || trimmed == "map" || trimmed.starts_with("map/") {
        Ok(path.to_path_buf())
    } else {
        Err(format!("Unexpected file in update archive: {name:?}"))
    }
}

#[cfg_attr(
    all(not(test), not(windows)),
    expect(
        dead_code,
        reason = "ZIP archives are only used by Windows release builds"
    )
)]
fn extract_zip_archive(archive: &Path, destination: &Path) -> Result<ExtractedFiles, String> {
    let file = File::open(archive).map_err(|error| error.to_string())?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|error| format!("Could not read update ZIP: {error}"))?;
    let mut executable = None;
    let mut map = false;
    let mut total = 0_u64;
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|error| format!("Could not read update ZIP entry: {error}"))?;
        let relative = accepted_archive_path(entry.name(), "gui_sdr_gps_sim.exe")?;
        if entry.is_dir() {
            fs::create_dir_all(destination.join(&relative))
                .map_err(|error| format!("Could not create map directory: {error}"))?;
            if relative == Path::new("map") {
                map = true;
            }
            continue;
        }
        total = total
            .checked_add(entry.size())
            .filter(|size| *size <= MAX_EXTRACTED_BYTES)
            .ok_or_else(|| "Expanded update exceeds the 512 MiB safety limit.".to_owned())?;
        let output = destination.join(&relative);
        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("Could not create update directory: {error}"))?;
        }
        let mut output_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&output)
            .map_err(|error| format!("Could not create extracted update file: {error}"))?;
        let copied = std::io::copy(&mut entry, &mut output_file)
            .map_err(|error| format!("Could not extract update file: {error}"))?;
        if copied != entry.size() {
            return Err(format!(
                "Truncated update archive entry: {:?}",
                entry.name()
            ));
        }
        if relative == Path::new("gui_sdr_gps_sim.exe") {
            executable = Some(relative);
        } else {
            map = true;
        }
    }
    finish_extraction(executable, map)
}

#[cfg_attr(
    all(not(test), windows),
    expect(
        dead_code,
        reason = "TAR archives are only used by Unix release builds"
    )
)]
fn extract_tar_archive(archive: &Path, destination: &Path) -> Result<ExtractedFiles, String> {
    let file = File::open(archive).map_err(|error| error.to_string())?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut tar = tar::Archive::new(decoder);
    let entries = tar
        .entries()
        .map_err(|error| format!("Could not read update TAR: {error}"))?;
    let mut executable = None;
    let mut map = false;
    let mut total = 0_u64;
    for entry in entries {
        let mut entry =
            entry.map_err(|error| format!("Could not read update TAR entry: {error}"))?;
        let relative = entry
            .path()
            .map_err(|error| format!("Invalid update TAR path: {error}"))?
            .to_path_buf();
        let name = relative
            .to_str()
            .ok_or_else(|| "Update archive contains a non-UTF-8 path.".to_owned())?;
        let relative = accepted_archive_path(name, "gui_sdr_gps_sim")?;
        if entry.header().entry_type().is_dir() {
            fs::create_dir_all(destination.join(&relative))
                .map_err(|error| format!("Could not create map directory: {error}"))?;
            if relative == Path::new("map") {
                map = true;
            }
            continue;
        }
        if !entry.header().entry_type().is_file() {
            return Err(format!("Unsupported file type in update archive: {name:?}"));
        }
        total = total
            .checked_add(entry.size())
            .filter(|size| *size <= MAX_EXTRACTED_BYTES)
            .ok_or_else(|| "Expanded update exceeds the 512 MiB safety limit.".to_owned())?;
        let output = destination.join(&relative);
        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("Could not create update directory: {error}"))?;
        }
        let mut output_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&output)
            .map_err(|error| format!("Could not create extracted update file: {error}"))?;
        let copied = std::io::copy(&mut entry, &mut output_file)
            .map_err(|error| format!("Could not extract update file: {error}"))?;
        if copied != entry.size() {
            return Err(format!("Truncated update archive entry: {name:?}"));
        }
        if relative == Path::new("gui_sdr_gps_sim") {
            executable = Some(relative);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                fs::set_permissions(&output, fs::Permissions::from_mode(0o755))
                    .map_err(|error| format!("Could not set executable permissions: {error}"))?;
            }
        } else {
            map = true;
        }
    }
    finish_extraction(executable, map)
}

fn finish_extraction(executable: Option<PathBuf>, map: bool) -> Result<ExtractedFiles, String> {
    let executable = executable
        .ok_or_else(|| "Update archive does not contain the application executable.".to_owned())?;
    Ok(ExtractedFiles {
        executable,
        map: map.then(|| PathBuf::from("map")),
    })
}

pub(crate) fn apply_staged_update(
    executable: &Path,
    staged_executable: &Path,
    staged_map: Option<&Path>,
    exit_lock: &Path,
) -> Result<(), String> {
    let running_installer = std::env::current_exe()
        .map_err(|error| format!("Could not locate update installer: {error}"))?;
    validate_update_paths(
        executable,
        staged_executable,
        staged_map,
        exit_lock,
        &running_installer,
    )?;
    let _exit_lock = wait_for_parent_exit(exit_lock)?;
    if let Some(map) = staged_map {
        let destination = executable
            .parent()
            .ok_or_else(|| "Application executable has no parent directory.".to_owned())?
            .join("map");
        copy_map_tree(map, &destination)?;
    }
    replace_executable(staged_executable, executable)?;
    Command::new(executable)
        .spawn()
        .map_err(|error| format!("Update installed but could not restart the app: {error}"))?;
    Ok(())
}

fn validate_update_paths(
    executable: &Path,
    staged_executable: &Path,
    staged_map: Option<&Path>,
    exit_lock: &Path,
    running_installer: &Path,
) -> Result<(), String> {
    let running_installer = fs::canonicalize(running_installer)
        .map_err(|error| format!("Could not resolve update installer path: {error}"))?;
    let staged_executable = fs::canonicalize(staged_executable)
        .map_err(|error| format!("Could not resolve staged executable path: {error}"))?;
    if !executable.is_absolute()
        || executable.file_name() != running_installer.file_name()
        || running_installer != staged_executable
        || !executable.is_file()
    {
        return Err("Update installer received an invalid executable path.".to_owned());
    }
    let target = fs::canonicalize(executable)
        .map_err(|error| format!("Could not resolve application executable path: {error}"))?;
    if target == staged_executable {
        return Err("Update installer cannot replace the staged executable.".to_owned());
    }
    let staged_parent = staged_executable.parent();
    let stage_root = staged_parent.and_then(Path::parent);
    if !exit_lock.is_absolute() {
        return Err("Update installer received an invalid handoff lock path.".to_owned());
    }
    let exit_lock = fs::canonicalize(exit_lock)
        .map_err(|error| format!("Could not resolve update handoff lock path: {error}"))?;
    if !exit_lock.ends_with("application-exit.lock") || exit_lock.parent() != stage_root {
        return Err("Update installer received an invalid handoff lock path.".to_owned());
    }
    if let Some(map) = staged_map {
        if !map.is_absolute() {
            return Err("Update installer received an invalid map path.".to_owned());
        }
        let map = fs::canonicalize(map)
            .map_err(|error| format!("Could not resolve staged map path: {error}"))?;
        if map.file_name() != Some(std::ffi::OsStr::new("map"))
            || map.parent() != staged_parent
            || !map.is_dir()
        {
            return Err("Update installer received an invalid map path.".to_owned());
        }
    }
    Ok(())
}

fn wait_for_parent_exit(exit_lock: &Path) -> Result<File, String> {
    let deadline = Instant::now() + INSTALL_WAIT;
    let lock_file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(exit_lock)
        .map_err(|error| format!("Could not open update handoff lock: {error}"))?;
    loop {
        match lock_file.try_lock_exclusive() {
            Ok(()) => return Ok(lock_file),
            Err(error) if is_lock_held(&error) => {}
            Err(error) => {
                return Err(format!("Could not wait for the app to exit: {error}"));
            }
        }
        if Instant::now() >= deadline {
            return Err("Timed out waiting for the application to close.".to_owned());
        }
        thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(windows)]
fn is_lock_held(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::WouldBlock || matches!(error.raw_os_error(), Some(32 | 33))
}

#[cfg(not(windows))]
fn is_lock_held(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::WouldBlock
}

fn copy_map_tree(source: &Path, destination: &Path) -> Result<(), String> {
    fs::create_dir_all(destination)
        .map_err(|error| format!("Could not prepare bundled map directory: {error}"))?;
    for item in
        fs::read_dir(source).map_err(|error| format!("Could not read staged map: {error}"))?
    {
        let item = item.map_err(|error| format!("Could not read staged map entry: {error}"))?;
        let source_path = item.path();
        let destination_path = destination.join(item.file_name());
        let file_type = item
            .file_type()
            .map_err(|error| format!("Could not inspect staged map entry: {error}"))?;
        if file_type.is_dir() {
            copy_map_tree(&source_path, &destination_path)?;
        } else if file_type.is_file() {
            fs::copy(&source_path, &destination_path)
                .map_err(|error| format!("Could not install bundled map tile: {error}"))?;
        } else {
            return Err("Staged map contains an unsupported file type.".to_owned());
        }
    }
    Ok(())
}

fn replace_executable(staged: &Path, target: &Path) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| "Application executable has no parent directory.".to_owned())?;
    let file_name = target
        .file_name()
        .ok_or_else(|| "Application executable has no file name.".to_owned())?
        .to_string_lossy();
    let replacement = parent.join(format!(".{file_name}.update-{}", std::process::id()));
    let mut replacement_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&replacement)
        .map_err(|error| format!("Could not stage replacement executable: {error}"))?;
    let mut staged_file =
        File::open(staged).map_err(|error| format!("Could not read staged executable: {error}"))?;
    std::io::copy(&mut staged_file, &mut replacement_file)
        .map_err(|error| format!("Could not copy replacement executable: {error}"))?;
    replacement_file
        .sync_all()
        .map_err(|error| format!("Could not flush replacement executable: {error}"))?;
    drop(replacement_file);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&replacement, fs::Permissions::from_mode(0o755))
            .map_err(|error| format!("Could not set executable permissions: {error}"))?;
    }

    #[cfg(windows)]
    {
        let backup = parent.join(format!(".{file_name}.backup-{}", std::process::id()));
        fs::rename(target, &backup)
            .map_err(|error| format!("Could not move the old executable aside: {error}"))?;
        if let Err(error) = fs::rename(&replacement, target) {
            if let Err(restore_error) = fs::rename(&backup, target) {
                return Err(format!(
                    "Could not install update ({error}) or restore the previous executable ({restore_error})."
                ));
            }
            return Err(format!("Could not install replacement executable: {error}"));
        }
        // The update is already installed; a backup still locked by AV or the exiting
        // process must not fail it, so retry briefly and then leave it behind.
        for _ in 0..20 {
            if fs::remove_file(&backup).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    }
    #[cfg(not(windows))]
    fs::rename(&replacement, target)
        .map_err(|error| format!("Could not install replacement executable: {error}"))?;

    Ok(())
}

pub(crate) fn show_update_controls(app: &mut crate::app::MyApp, ui: &mut egui::Ui) {
    use crate::ui::language::tr_format;

    ui.horizontal(|ui| {
        ui.label(tr_format!(
            ui,
            "Version {}",
            "Версия {}",
            env!("CARGO_PKG_VERSION")
        ));
        show_update_check_action(app, ui);
    });
    show_update_status(app, ui);
}

fn show_update_check_action(app: &mut crate::app::MyApp, ui: &mut egui::Ui) {
    use crate::ui::language::{tr, tr_format};

    match app.update_state.status.clone() {
        UpdateStatus::Available(release) => {
            if ui
                .button(tr(ui, "Download update", "Скачать обновление"))
                .clicked()
            {
                app.update_state.start_download();
            }
            ui.label(tr_format!(
                ui,
                "{} available",
                "Доступна версия {}",
                release.tag.as_str()
            ));
            ui.hyperlink_to(
                tr(ui, "Release notes", "Описание выпуска"),
                release.url.as_str(),
            );
        }
        status => {
            show_update_check_button(app, ui);
            match status {
                UpdateStatus::Checking => {
                    ui.label(tr(ui, "Checking for updates…", "Проверка обновлений…"));
                }
                UpdateStatus::UpToDate => {
                    ui.label(tr(ui, "Up to date", "Актуальная версия"));
                }
                _ => {}
            }
        }
    }
}

fn show_update_status(app: &mut crate::app::MyApp, ui: &mut egui::Ui) {
    use crate::ui::language::{diagnostic_text, tr};

    match app.update_state.status.clone() {
        UpdateStatus::Idle => {
            ui.label(tr(
                ui,
                "Checking for updates at startup.",
                "Проверка обновлений при запуске.",
            ));
        }
        UpdateStatus::Checking | UpdateStatus::UpToDate | UpdateStatus::Available(_) => {}
        UpdateStatus::Downloading {
            release,
            downloaded,
            total,
        } => show_download_progress(&release, downloaded, total, ui),
        UpdateStatus::Ready(update) => {
            show_ready_update(&mut app.update_state, &update, ui);
        }
        UpdateStatus::Error(error) => {
            ui.colored_label(
                egui::Color32::RED,
                diagnostic_text(ui, &error, "Ошибка обновления").as_ref(),
            );
        }
    }
}

fn show_download_progress(
    release: &ReleaseInfo,
    downloaded: u64,
    total: Option<u64>,
    ui: &mut egui::Ui,
) {
    use crate::ui::language::tr_format;

    let text = total.map_or_else(
        || {
            tr_format!(
                ui,
                "Downloading {}: {} bytes",
                "Загрузка {}: {} байт",
                release.tag.as_str(),
                downloaded
            )
        },
        |total| {
            tr_format!(
                ui,
                "Downloading {}: {:.0}%",
                "Загрузка {}: {:.0}%",
                release.tag.as_str(),
                (downloaded as f64 / total.max(1) as f64 * 100.0).clamp(0.0, 100.0)
            )
        },
    );
    ui.label(text);
    if let Some(total) = total {
        ui.add(egui::ProgressBar::new(
            downloaded as f32 / total.max(1) as f32,
        ));
    }
}

fn show_ready_update(state: &mut UpdateState, update: &ReadyUpdate, ui: &mut egui::Ui) {
    use crate::ui::language::{tr, tr_format};

    ui.label(tr_format!(
        ui,
        "Update {} is downloaded and verified.",
        "Обновление {} загружено и проверено.",
        update.release.tag.as_str()
    ));
    ui.label(tr(
        ui,
        "The app and bundled map will be updated; your routes and settings will be kept.",
        "Программа и встроенная карта будут обновлены; маршруты и настройки сохранятся.",
    ));
    if ui
        .button(tr(ui, "Restart to install", "Перезапустить и установить"))
        .clicked()
    {
        match state.launch_installer(crate::ui::language::language(ui)) {
            Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
            Err(error) => state.status = UpdateStatus::Error(error),
        }
    }
}

fn show_update_check_button(app: &mut crate::app::MyApp, ui: &mut egui::Ui) {
    use crate::ui::language::tr;

    let can_check = matches!(
        &app.update_state.status,
        UpdateStatus::Idle | UpdateStatus::UpToDate | UpdateStatus::Error(_)
    );
    if ui
        .add_enabled(
            can_check,
            egui::Button::new(tr(ui, "Check for updates", "Проверить обновления")),
        )
        .clicked()
    {
        app.update_state.start_check();
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Version, accepted_archive_path, release_version, show_update_controls, wait_for_parent_exit,
    };
    use crate::ui::fonts::run_test_ui;
    use fs2::FileExt as _;
    use std::{fs::OpenOptions, path::Path, thread, time::Duration};

    #[test]
    fn release_tags_compare_without_cargo_build_metadata() {
        let release = release_version("v1.2.8").expect("valid release tag");
        let installed = Version::parse("1.2.7+63").expect("valid app version");
        let same_version = Version::parse("1.2.8+1").expect("valid app version");
        assert!(release > installed);
        assert_eq!(
            release.cmp_precedence(&same_version),
            std::cmp::Ordering::Equal
        );
    }

    #[test]
    fn update_check_is_rendered_inline_without_an_updates_section() {
        let context = crate::ui::fonts::test_context();
        let mut app = crate::MyApp::default();
        app.update_state.status = super::UpdateStatus::Checking;
        let output = run_test_ui(&context, egui::RawInput::default(), |root_ui| {
            egui::CentralPanel::default().show(root_ui, |ui| {
                show_update_controls(&mut app, ui);
            });
        });
        let labels: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        assert!(labels.iter().any(|label| label == "Check for updates"));
        assert!(labels.iter().any(|label| label == "Checking for updates…"));
        assert!(
            !labels
                .iter()
                .any(|label| label == "You have the latest stable release.")
        );

        app.update_state.status = super::UpdateStatus::UpToDate;
        let output = run_test_ui(&context, egui::RawInput::default(), |root_ui| {
            egui::CentralPanel::default().show(root_ui, |ui| {
                show_update_controls(&mut app, ui);
            });
        });
        assert!(output.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == "Up to date")
        }));

        app.update_state.status = super::UpdateStatus::Available(super::ReleaseInfo {
            tag: "v1.2.8".to_owned(),
            url: "https://github.com/micronyaol/gui_sdr_gps_sim/releases/tag/v1.2.8".to_owned(),
            asset: super::ReleaseAsset {
                url: "https://github.com/micronyaol/gui_sdr_gps_sim/releases/download/v1.2.8/archive.zip".to_owned(),
                name: "gui_sdr_gps_sim-windows-x86_64.zip".to_owned(),
                digest: format!("sha256:{}", "0".repeat(64)),
                size: 1,
            },
        });
        let output = run_test_ui(&context, egui::RawInput::default(), |root_ui| {
            egui::CentralPanel::default().show(root_ui, |ui| {
                show_update_controls(&mut app, ui);
            });
        });
        let available_labels: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        assert!(
            available_labels
                .iter()
                .any(|label| label == "v1.2.8 available")
        );
        assert!(
            available_labels
                .iter()
                .any(|label| label == "Release notes")
        );
        assert!(
            available_labels
                .iter()
                .any(|label| label == "Download update")
        );
        assert!(
            !available_labels
                .iter()
                .any(|label| label == "Check for updates")
        );
        assert!(
            !available_labels
                .iter()
                .any(|label| label == "Application Updates")
        );
    }

    #[test]
    fn updater_rejects_unsafe_or_unexpected_archive_paths() {
        assert!(accepted_archive_path("../app.exe", "app.exe").is_err());
        assert!(accepted_archive_path("map/../../app.exe", "app.exe").is_err());
        assert!(accepted_archive_path("map\\tile.pbf", "app.exe").is_err());
        assert!(accepted_archive_path("other.txt", "app.exe").is_err());
    }

    #[test]
    fn updater_accepts_only_the_binary_and_map_tree() {
        assert_eq!(
            accepted_archive_path("gui_sdr_gps_sim.exe", "gui_sdr_gps_sim.exe")
                .expect("safe binary path"),
            Path::new("gui_sdr_gps_sim.exe")
        );
        assert_eq!(
            accepted_archive_path("map/0/0/0.pbf", "gui_sdr_gps_sim.exe").expect("safe map path"),
            Path::new("map/0/0/0.pbf")
        );
    }

    #[test]
    fn update_zip_extracts_the_executable_and_map_files() {
        use super::extract_zip_archive;
        use std::{fs, fs::File, io::Write as _};
        use zip::write::SimpleFileOptions;

        let temporary = tempfile::tempdir().expect("create test directory");
        let archive_path = temporary.path().join("update.zip");
        let mut archive = zip::ZipWriter::new(File::create(&archive_path).expect("create ZIP"));
        let options = SimpleFileOptions::default();
        archive
            .start_file("gui_sdr_gps_sim.exe", options)
            .expect("start binary entry");
        archive.write_all(b"binary").expect("write binary");
        archive
            .start_file("map/0/0/0.pbf", options)
            .expect("start map entry");
        archive.write_all(b"tile").expect("write tile");
        archive.finish().expect("finish ZIP");

        let destination = temporary.path().join("extracted");
        fs::create_dir(&destination).expect("create extraction directory");
        let extracted = extract_zip_archive(&archive_path, &destination).expect("extract ZIP");
        assert_eq!(
            fs::read(destination.join(extracted.executable)).expect("read binary"),
            b"binary"
        );
        assert_eq!(
            fs::read(
                destination
                    .join(extracted.map.expect("map directory"))
                    .join("0/0/0.pbf")
            )
            .expect("read tile"),
            b"tile"
        );
    }

    #[test]
    fn update_tar_extracts_the_executable_and_map_files() {
        use super::extract_tar_archive;
        use flate2::{Compression, write::GzEncoder};

        fn append_file(
            archive: &mut tar::Builder<GzEncoder<std::fs::File>>,
            name: &str,
            bytes: &[u8],
            mode: u32,
        ) {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::Regular);
            header.set_size(bytes.len() as u64);
            header.set_mode(mode);
            header.set_cksum();
            archive
                .append_data(&mut header, name, bytes)
                .expect("append TAR entry");
        }

        let temporary = tempfile::tempdir().expect("create test directory");
        let archive_path = temporary.path().join("update.tar.gz");
        let file = std::fs::File::create(&archive_path).expect("create TAR");
        let encoder = GzEncoder::new(file, Compression::default());
        let mut archive = tar::Builder::new(encoder);
        append_file(&mut archive, "gui_sdr_gps_sim", b"binary", 0o755);
        append_file(&mut archive, "map/0/0/0.pbf", b"tile", 0o644);
        archive
            .into_inner()
            .expect("finish TAR")
            .finish()
            .expect("finish gzip");

        let destination = temporary.path().join("extracted");
        std::fs::create_dir(&destination).expect("create extraction directory");
        let extracted = extract_tar_archive(&archive_path, &destination).expect("extract TAR");
        assert_eq!(
            std::fs::read(destination.join(extracted.executable)).expect("read binary"),
            b"binary"
        );
        assert_eq!(
            std::fs::read(
                destination
                    .join(extracted.map.expect("map directory"))
                    .join("0/0/0.pbf")
            )
            .expect("read tile"),
            b"tile"
        );
    }

    #[test]
    fn installer_validates_paths_from_the_staged_update() {
        use super::validate_update_paths;
        use std::fs;

        let temporary = tempfile::tempdir().expect("create test directory");
        let stage = temporary.path().join("staged update");
        let extracted = stage.join("extracted");
        let map = extracted.join("map");
        fs::create_dir_all(&map).expect("create staged map directory");
        let executable = temporary.path().join("app.exe");
        let staged_executable = extracted.join("app.exe");
        let exit_lock = stage.join("application-exit.lock");
        fs::write(&executable, b"old app").expect("write installed executable");
        fs::write(&staged_executable, b"new app").expect("write staged executable");
        fs::write(&exit_lock, []).expect("create handoff lock");
        let running_installer = fs::canonicalize(&staged_executable).expect("resolve installer");

        for staged_map in [Some(map.as_path()), None] {
            validate_update_paths(
                &executable,
                &staged_executable,
                staged_map,
                &exit_lock,
                &running_installer,
            )
            .expect("accept absolute paths as passed by the app");
        }

        let other_lock = temporary.path().join("application-exit.lock");
        fs::write(&other_lock, []).expect("create lock outside staging directory");
        assert_eq!(
            validate_update_paths(
                &executable,
                &staged_executable,
                Some(&map),
                &other_lock,
                &running_installer,
            )
            .expect_err("reject lock outside staging directory"),
            "Update installer received an invalid handoff lock path."
        );

        let other_map = stage.join("map");
        fs::create_dir(&other_map).expect("create map outside extracted directory");
        assert_eq!(
            validate_update_paths(
                &executable,
                &staged_executable,
                Some(&other_map),
                &exit_lock,
                &running_installer,
            )
            .expect_err("reject map outside extracted directory"),
            "Update installer received an invalid map path."
        );
    }

    #[test]
    fn installer_waits_until_the_running_app_releases_its_lock() {
        let temporary = tempfile::tempdir().expect("create test directory");
        let lock_path = temporary.path().join("application-exit.lock");
        let held_lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&lock_path)
            .expect("create lock file");
        held_lock.lock_exclusive().expect("lock file for app");

        let release_lock = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            fs2::FileExt::unlock(&held_lock).expect("release app lock");
        });
        let acquired_lock = wait_for_parent_exit(&lock_path).expect("wait for app lock");
        release_lock.join().expect("join lock releaser");
        fs2::FileExt::unlock(&acquired_lock).expect("release installer lock");
    }
}
