use eframe::egui::{self, Context};
use serde::Deserialize;
use std::{
    io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

const REPOSITORY: &str = "misevex/music-player";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const MAX_ZIP_SIZE: u64 = 256 * 1024 * 1024;
const SCRIPT: &str = include_str!("../scripts/update-windows.ps1");

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    body: Option<String>,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    digest: Option<String>,
    size: u64,
    state: String,
}

#[derive(Clone)]
struct Available {
    version: String,
    notes: String,
    url: String,
    digest: String,
    size: u64,
}

fn version(value: &str) -> Option<[u32; 3]> {
    let parts: [&str; 3] = value.split('.').collect::<Vec<_>>().try_into().ok()?;
    let mut result = [0; 3];
    for (number, part) in result.iter_mut().zip(parts) {
        if !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        *number = part.parse().ok()?;
        if number.to_string() != part {
            return None;
        }
    }
    Some(result)
}

fn parse_release(bytes: &[u8], current: &str) -> Result<Option<Available>, String> {
    let release: Release = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    let Some(tag) = release.tag_name.strip_prefix('v') else {
        return Ok(None);
    };
    let Some(incoming) = version(tag) else {
        return Ok(None);
    };
    let installed = version(current).ok_or("The installed version number is invalid.")?;
    if release.draft || release.prerelease || incoming <= installed {
        return Ok(None);
    }
    let name = format!("Music-Player-{tag}-Windows-x64.zip");
    let Some(asset) = release
        .assets
        .into_iter()
        .find(|asset| asset.name == name && asset.state == "uploaded")
    else {
        return Err("The latest release has no Windows x64 package yet.".into());
    };
    let digest = asset
        .digest
        .as_deref()
        .and_then(|value| value.strip_prefix("sha256:"))
        .filter(|value| value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or("GitHub did not provide a valid SHA-256 digest for this update.")?;
    if asset.size == 0 || asset.size > MAX_ZIP_SIZE {
        return Err("The update package size is invalid.".into());
    }
    Ok(Some(Available {
        version: tag.into(),
        notes: release
            .body
            .unwrap_or_default()
            .chars()
            .take(24_000)
            .collect(),
        url: format!("https://github.com/{REPOSITORY}/releases/download/v{tag}/{name}"),
        digest: digest.into(),
        size: asset.size,
    }))
}

fn check() -> Result<Option<Available>, String> {
    let path = format!("/repos/{REPOSITORY}/releases/latest");
    let response = crate::online_lyrics::LyricsClient::new("api.github.com")
        .get(&path, &|| false)
        .map_err(|error| format!("Could not check GitHub for updates. {error}"))?;
    match response {
        Some(bytes) => parse_release(&bytes, CURRENT),
        None => Ok(None),
    }
}

struct Stage(PathBuf);

impl Drop for Stage {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

fn powershell(phase: &str, exe: &Path) -> io::Result<Command> {
    let root =
        std::env::var_os("SystemRoot").ok_or_else(|| io::Error::other("Windows path missing"))?;
    let mut command =
        Command::new(PathBuf::from(root).join("System32/WindowsPowerShell/v1.0/powershell.exe"));
    command
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            SCRIPT,
        ])
        .env("MUSIC_PLAYER_UPDATE_PHASE", phase)
        .env("MUSIC_PLAYER_UPDATE_EXE", exe)
        .creation_flags(0x0800_0000);
    Ok(command)
}

fn stage(exe: &Path, release: &Available) -> Result<Stage, String> {
    let parent = exe
        .parent()
        .ok_or("Music Player has no installation directory.")?;
    let folder = parent.join(format!(
        ".music-player-update-{:016x}",
        rand::random::<u64>()
    ));
    std::fs::create_dir(&folder)
        .map_err(|error| format!("Could not write to the Music Player folder. {error}"))?;
    let stage = Stage(folder);
    let output = powershell("stage", exe)
        .and_then(|mut command| {
            command
                .env("MUSIC_PLAYER_UPDATE_FOLDER", &stage.0)
                .env("MUSIC_PLAYER_UPDATE_URL", &release.url)
                .env("MUSIC_PLAYER_UPDATE_DIGEST", &release.digest)
                .env("MUSIC_PLAYER_UPDATE_SIZE", release.size.to_string())
                .env("MUSIC_PLAYER_UPDATE_VERSION", &release.version)
                .output()
        })
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "Download or verification failed. {}",
            message.trim()
        ));
    }
    Ok(stage)
}

impl Stage {
    fn into_path(mut self) -> PathBuf {
        std::mem::take(&mut self.0)
    }

    fn install(self, exe: &Path) -> io::Result<()> {
        powershell("install", exe)?
            .env("MUSIC_PLAYER_UPDATE_FOLDER", &self.0)
            .env("MUSIC_PLAYER_UPDATE_PARENT", std::process::id().to_string())
            .spawn()?;
        let _ = self.into_path();
        Ok(())
    }
}

pub struct Updates {
    next_check: Instant,
    check: Option<Receiver<Result<Option<Available>, String>>>,
    download: Option<Receiver<Result<Stage, String>>>,
    available: Option<Available>,
    details: bool,
    status: String,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            next_check: Instant::now() + Duration::from_secs(4),
            check: None,
            download: None,
            available: None,
            details: false,
            status: String::new(),
        }
    }
}

impl Updates {
    fn start_check(&mut self, ctx: &Context) {
        if self.check.is_none() && self.download.is_none() {
            self.next_check = Instant::now() + CHECK_INTERVAL;
            self.status.clear();
            self.check = Some(background(ctx, check));
        }
    }

    pub fn poll(&mut self, ctx: &Context) {
        let delay = self.next_check.saturating_duration_since(Instant::now());
        if delay.is_zero() {
            if self.download.is_none() {
                self.start_check(ctx);
            }
        } else {
            ctx.request_repaint_after(delay);
        }
        if let Some(result) = poll(&mut self.check) {
            match result {
                Ok(release) => {
                    if release.is_none() {
                        self.status = "Music Player is up to date.".into();
                    }
                    self.available = release;
                }
                Err(error) => self.status = error,
            }
        }
        if let Some(result) = poll(&mut self.download) {
            match result.and_then(|stage| {
                std::env::current_exe()
                    .and_then(|exe| stage.install(&exe))
                    .map_err(|error| error.to_string())
            }) {
                Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Err(error) => {
                    self.details = true;
                    self.status = error;
                }
            }
        }
    }

    pub fn available(&self) -> bool {
        self.available.is_some()
    }

    pub fn show_details(&mut self) {
        self.details = true;
    }

    pub fn settings(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(format!("Version {CURRENT}"));
            if ui.button("Check for updates").clicked() {
                self.show_details();
                self.start_check(ui.ctx());
            }
            if self.available() && ui.button("What's new").clicked() {
                self.show_details();
            }
        });
    }

    pub fn dialog_open(&self) -> bool {
        self.details
    }

    pub fn dialog(&mut self, ctx: &Context) {
        if !self.details {
            return;
        }
        let modal = egui::Modal::new(egui::Id::new("music-player-update")).show(ctx, |ui| {
            ui.set_width(440.0);
            if let Some(release) = &self.available {
                ui.heading(format!("Music Player {} is available", release.version));
                ui.label(format!(
                    "Installed version {CURRENT} · {:.1} MB",
                    release.size as f64 / 1e6
                ));
                ui.add_space(10.0);
                egui::ScrollArea::vertical()
                    .max_height(280.0)
                    .show(ui, |ui| {
                        if release.notes.trim().is_empty() {
                            ui.label("Release notes are available on GitHub.");
                        } else {
                            ui.add(egui::Label::new(&release.notes).wrap());
                        }
                    });
                ui.hyperlink_to(
                    "View release on GitHub",
                    format!(
                        "https://github.com/{REPOSITORY}/releases/tag/v{}",
                        release.version
                    ),
                );
            } else {
                ui.heading("Music Player updates");
            }
            if self.check.is_some() || self.download.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(if self.download.is_some() {
                        "Downloading and verifying the update…"
                    } else {
                        "Checking GitHub…"
                    });
                });
            }
            if !self.status.is_empty() {
                ui.label(&self.status);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Close").clicked() {
                    self.details = false;
                }
                if let Some(release) = &self.available
                    && ui
                        .add_enabled(
                            self.download.is_none() && self.check.is_none(),
                            egui::Button::new("Update and restart"),
                        )
                        .clicked()
                {
                    let release = release.clone();
                    self.status.clear();
                    self.download = Some(background(ctx, move || {
                        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
                        stage(&exe, &release)
                    }));
                }
            });
        });
        if modal.should_close() {
            self.details = false;
        }
    }
}

fn background<T: Send + 'static>(
    ctx: &Context,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Receiver<Result<T, String>> {
    let (sender, receiver) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = sender.send(work());
        ctx.request_repaint();
    });
    receiver
}

fn poll<T>(receiver: &mut Option<Receiver<Result<T, String>>>) -> Option<Result<T, String>> {
    let result = match receiver.as_ref()?.try_recv() {
        Ok(result) => result,
        Err(mpsc::TryRecvError::Disconnected) => {
            Err("The update task stopped unexpectedly.".into())
        }
        Err(mpsc::TryRecvError::Empty) => return None,
    };
    *receiver = None;
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, digest: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "tag_name": tag,
            "body": "Improved lyrics playback",
            "draft": false,
            "prerelease": false,
            "assets": [{
                "name": format!("Music-Player-{}-Windows-x64.zip", &tag[1..]),
                "state": "uploaded",
                "size": 1024,
                "digest": digest
            }]
        }))
        .unwrap()
    }

    #[test]
    fn requires_a_newer_stable_version_with_a_verified_package() {
        let digest = format!("sha256:{}", "a".repeat(64));
        let new = parse_release(&release("v1.10.0", &digest), "1.9.9")
            .unwrap()
            .unwrap();
        assert_eq!(new.version, "1.10.0");
        assert_eq!(new.notes, "Improved lyrics playback");
        assert!(
            new.url
                .starts_with("https://github.com/misevex/music-player/")
        );
        for tag in ["v1.9.9", "v1.9.0", "v2.0.0-rc.1", "v02.0.0"] {
            assert!(
                parse_release(&release(tag, &digest), "1.9.9")
                    .unwrap()
                    .is_none()
            );
        }
        assert!(parse_release(&release("v2.0.0", "sha256:bad"), "1.9.9").is_err());
    }
}
