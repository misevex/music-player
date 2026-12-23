use crate::{
    audio::{Audio, Command},
    catalog::ArtworkRequest,
    devices::DeviceMonitor,
    model::{EXTENSIONS, Library, Repeat, SUBTITLES, is_subtitle, timestamp},
    theme,
};
use eframe::egui::{self, *};
use rand::Rng;
use std::{path::PathBuf, sync::mpsc, time::Duration};

fn fg() -> Color32 {
    theme::colors().text
}
fn muted() -> Color32 {
    theme::colors().muted
}
fn accent() -> Color32 {
    theme::colors().text
}
fn line() -> Color32 {
    theme::colors().line
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Home,
    Listen,
    Library,
    Favorites,
    Settings,
}
#[derive(Clone, Copy)]
enum FullscreenTransition {
    Unmaximize { ready_at: f64, deadline: f64 },
    Enter { deadline: f64 },
    Exit { ready_at: f64, deadline: f64 },
}
#[derive(Clone, Copy)]
enum DialogKind {
    Media,
    Subtitle,
    Screenshot,
    Folder,
    DeviceImage,
}
enum DialogResult {
    Media(Vec<PathBuf>),
    Subtitle(PathBuf),
    Screenshot(PathBuf),
    DeviceImage(String, PathBuf),
}

struct LyricSearchForm {
    path: PathBuf,
    title: String,
    artist: String,
    opened_at: f64,
}

pub struct Luma {
    library: Library,
    catalog: crate::catalog::Catalog,
    library_scan_save: Option<f64>,
    album_view: bool,
    selected_album: Option<(String, String)>,
    pending_media: Option<usize>,
    #[cfg(windows)]
    media_session: Option<Option<crate::media_session::Session>>,
    #[cfg(windows)]
    launch_requests: mpsc::Receiver<Vec<PathBuf>>,
    #[cfg(all(windows, target_arch = "x86_64"))]
    updates: crate::updates::Updates,
    audio: Audio,
    page: Page,
    search: String,
    files: Option<mpsc::Receiver<Option<DialogResult>>>,
    error: Option<String>,
    recognition_prompt: Option<PathBuf>,
    recognition_token: String,
    recognition_job: Option<mpsc::Receiver<crate::recognition::JobResult>>,
    speed: f32,
    muted: bool,
    backdrop_set: bool,
    history: Vec<usize>,
    queue_open: bool,
    fullscreen: bool,
    fullscreen_transition: Option<FullscreenTransition>,
    maximize_after_fullscreen: bool,
    viewport_refresh_until: f64,
    seek_preview: Option<f32>,
    last_page: Page,
    page_changed_at: f64,
    video_texture: Option<TextureId>,
    options_open: bool,
    metadata_serial: u64,
    previous_video: bool,
    last_media_id: Option<usize>,
    cover_changed_at: f64,
    loop_a: Option<f32>,
    loop_b: Option<f32>,
    subtitle_visible: bool,
    aspect: usize,
    last_pointer: Option<Pos2>,
    interaction_at: f64,
    enlarged_cover: bool,
    devices: DeviceMonitor,
    devices_open: bool,
    device_texture: Option<TextureHandle>,
    device_image_key: String,
    output_choice: String,
    lyrics_scroll: f32,
    lyrics_follow: bool,
    lyrics_serial: u64,
    lyric_search_form: Option<LyricSearchForm>,
    word_wall: crate::word_wall::WordWall,
    focus_labels: Option<(String, String)>,
    focus_title: String,
    focus_artist: String,
    backdrop_colors: Option<([Color32; 4], [Color32; 4], f64)>,
}

impl Luma {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        library: Library,
        core: crate::mpv::Core,
        paths: Vec<PathBuf>,
        #[cfg(windows)] launch_requests: mpsc::Receiver<Vec<PathBuf>>,
    ) -> Result<Self, String> {
        let catalog = crate::catalog::Catalog::new(cc.egui_ctx.clone(), &library.tracks);
        install_fonts(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx, library.theme);
        let devices = DeviceMonitor::new(cc.egui_ctx.clone(), library.device_images.clone());
        let audio = Audio::new(cc, core, library.online_lyrics)?;
        if library.equalizer.enabled {
            audio.send(Command::Equalizer(library.equalizer));
        }
        audio.send(Command::Property(
            "sub-scale".into(),
            library.subtitle_scale.to_string(),
        ));
        let mut app = Self {
            library,
            catalog,
            library_scan_save: None,
            album_view: false,
            selected_album: None,
            pending_media: None,
            #[cfg(windows)]
            media_session: None,
            #[cfg(windows)]
            launch_requests,
            #[cfg(all(windows, target_arch = "x86_64"))]
            updates: crate::updates::Updates::default(),
            audio,
            page: Page::Home,
            search: String::new(),
            files: None,
            error: None,
            recognition_prompt: None,
            recognition_token: std::env::var("XDIA_AUDD_TOKEN").unwrap_or_default(),
            recognition_job: None,
            speed: 1.0,
            muted: false,
            backdrop_set: false,
            history: vec![],
            queue_open: false,
            fullscreen: false,
            fullscreen_transition: None,
            maximize_after_fullscreen: false,
            viewport_refresh_until: 0.0,
            seek_preview: None,
            last_page: Page::Home,
            page_changed_at: -1.0,
            video_texture: None,
            options_open: false,
            metadata_serial: 0,
            previous_video: false,
            last_media_id: None,
            cover_changed_at: -1.0,
            loop_a: None,
            loop_b: None,
            subtitle_visible: true,
            aspect: 0,
            last_pointer: None,
            interaction_at: 0.0,
            enlarged_cover: false,
            devices,
            devices_open: false,
            device_texture: None,
            device_image_key: String::new(),
            output_choice: "auto".into(),
            lyrics_scroll: 0.0,
            lyrics_follow: true,
            lyrics_serial: 0,
            lyric_search_form: None,
            word_wall: crate::word_wall::WordWall::default(),
            focus_labels: None,
            focus_title: String::new(),
            focus_artist: String::new(),
            backdrop_colors: None,
        };
        if !paths.is_empty() {
            app.import_media(paths, true);
        }
        Ok(app)
    }

    fn save(&mut self) {
        self.remember_position();
        if let Err(error) = self.library.save() {
            self.error = Some(format!("Could not save library: {error}"));
        }
    }

    fn recognition_ui(&mut self, ctx: &Context) {
        if let Some(job) = &self.recognition_job {
            let result = match job.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some((PathBuf::new(), Err("Recognition stopped.".into())))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some((path, result)) = result {
                self.recognition_job = None;
                let message = match result {
                    Ok(Some(result)) => {
                        let added = result.cover.as_deref().is_some_and(|bytes| {
                            self.library
                                .tracks
                                .iter()
                                .find(|track| track.path == path)
                                .is_some_and(|track| {
                                    self.catalog.apply_recognized_cover(ctx, track, bytes)
                                })
                        });
                        let status = if added {
                            "cover added"
                        } else {
                            "no verified cover for this version"
                        };
                        format!("{} · {} ({status})", result.title, result.artist)
                    }
                    Ok(None) => "AudD found no matching song in the sample.".into(),
                    Err(error) => error,
                };
                crate::online_artwork::cover_diagnostic(&message);
                self.error = Some(message);
            }
        }
        let Some(path) = self.recognition_prompt.clone() else {
            return;
        };
        let Some(track) = self.library.tracks.iter().find(|track| track.path == path) else {
            self.recognition_prompt = None;
            return;
        };
        let title = track.display_title();
        let mut open = true;
        let mut identify = false;
        let mut cancel = false;
        Window::new("Identify by sound")
            .open(&mut open)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_width(390.0);
                ui.label(RichText::new(title).strong());
                ui.label("The player sends up to eight seconds of this file to AudD to identify the recording and look up its cover.");
                if self.recognition_token.trim().is_empty() {
                    ui.hyperlink_to("Get an AudD API token", "https://dashboard.audd.io/");
                }
                ui.add(TextEdit::singleline(&mut self.recognition_token)
                    .password(true)
                    .hint_text("AudD API token")
                    .desired_width(355.0));
                ui.horizontal(|ui| {
                    identify = ui.add_enabled(!self.recognition_token.trim().is_empty() && self.recognition_job.is_none(), Button::new("Identify and find cover")).clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
        if identify {
            let track = track.clone();
            let token = self.recognition_token.clone();
            let (send, receive) = mpsc::channel();
            let ctx = ctx.clone();
            match std::thread::Builder::new()
                .name("music-recognition".into())
                .spawn(move || {
                    let result = crate::recognition::identify(&track, &token);
                    let _ = send.send((track.path, result));
                    ctx.request_repaint();
                }) {
                Ok(_) => {
                    self.error = Some("Identifying the audio sample…".into());
                    self.recognition_job = Some(receive);
                }
                Err(_) => self.error = Some("Could not start audio recognition.".into()),
            }
        }
        if identify || cancel || !open {
            self.recognition_prompt = None;
        }
    }

    fn set_fullscreen(&mut self, ctx: &Context, enabled: bool) {
        if self.fullscreen_transition.is_some() {
            return;
        }
        let now = ctx.input(|i| i.time);
        self.viewport_refresh_until = now + 0.45;
        self.backdrop_set = false;
        self.interaction_at = now;
        self.last_pointer = None;
        if enabled {
            self.maximize_after_fullscreen = ctx.input(|i| i.viewport().maximized == Some(true));
            if self.maximize_after_fullscreen {
                // Windows can retain the maximized work-area clip when directly entering fullscreen.
                ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
                self.fullscreen_transition = Some(FullscreenTransition::Unmaximize {
                    ready_at: now + 0.07,
                    deadline: now + 1.0,
                });
            } else {
                self.enter_fullscreen(ctx, now);
            }
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            self.fullscreen_transition = Some(FullscreenTransition::Exit {
                ready_at: now + 0.07,
                deadline: now + 1.0,
            });
        }
        ctx.request_repaint();
        ctx.request_repaint_after(Duration::from_millis(32));
    }

    fn enter_fullscreen(&mut self, ctx: &Context, now: f64) {
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
        self.fullscreen_transition = Some(FullscreenTransition::Enter {
            deadline: now + 1.0,
        });
    }

    fn sync_fullscreen(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let Some(actual) = ctx.input(|i| i.viewport().fullscreen) else {
            return;
        };
        let now = ctx.input(|i| i.time);
        if now < self.viewport_refresh_until {
            ctx.request_repaint_after(Duration::from_millis(32));
        }
        if let Some(transition) = self.fullscreen_transition {
            ctx.request_repaint_after(Duration::from_millis(32));
            match transition {
                FullscreenTransition::Unmaximize { ready_at, deadline } => {
                    let maximized = ctx.input(|i| i.viewport().maximized == Some(true));
                    if (now >= ready_at && !maximized) || now >= deadline {
                        self.enter_fullscreen(ctx, now);
                    }
                    return;
                }
                FullscreenTransition::Enter { deadline } => {
                    if now < deadline && (!actual || !fullscreen_client_is_fitted(frame)) {
                        return;
                    }
                }
                FullscreenTransition::Exit { ready_at, deadline } => {
                    if now < deadline && (actual || now < ready_at) {
                        return;
                    }
                    if !actual && self.maximize_after_fullscreen {
                        ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
                    }
                    self.maximize_after_fullscreen = false;
                }
            }
            self.viewport_refresh_until = now + 0.25;
        }
        self.backdrop_set &= self.fullscreen == actual;
        self.fullscreen_transition = None;
        self.fullscreen = actual;
    }

    fn import(&mut self, paths: Vec<PathBuf>) {
        self.import_media(paths, false);
    }

    fn import_media(&mut self, paths: Vec<PathBuf>, play_requested: bool) {
        let (lyrics, paths): (Vec<_>, Vec<_>) = paths
            .into_iter()
            .partition(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lrc")));
        let (subs, mut paths): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| is_subtitle(p));
        if play_requested {
            paths.retain(|path| crate::model::supported(path) && path.is_file());
        }
        let requested = paths.first().filter(|_| play_requested).cloned();
        let first = self.library.tracks.len();
        let added = self.library.add(paths);
        if added > 0 {
            self.catalog.scan(&self.library.tracks[first..]);
            self.save();
        }
        if let Some(path) = requested
            && let Some(index) = self
                .library
                .tracks
                .iter()
                .position(|track| track.path == path)
        {
            self.lyric_search_form = None;
            self.enlarged_cover = false;
            self.error = None;
            self.play(index);
        } else if added > 0 && self.audio.status.id.is_none() {
            self.play(first);
        } else if added == 0 && subs.is_empty() && lyrics.is_empty() {
            self.error = Some("No new media files. Open a video, song, or subtitle file.".into());
        }
        for path in lyrics {
            self.audio.send(Command::Lyrics(path));
        }
        for path in subs {
            self.audio.send(Command::Subtitle(path));
        }
    }

    fn open(&mut self, ctx: &Context) {
        self.dialog(ctx, DialogKind::Media);
    }
    fn dialog(&mut self, ctx: &Context, kind: DialogKind) {
        if self.files.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let device_id = self.devices.state.current.id.clone();
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new();
            let result = match kind {
                DialogKind::DeviceImage => dialog
                    .set_title("Choose device image")
                    .add_filter("Image", &["png", "jpg", "jpeg", "bmp"])
                    .pick_file()
                    .map(|path| DialogResult::DeviceImage(device_id, path)),
                DialogKind::Media => dialog
                    .set_title("Open media")
                    .add_filter("Video & audio", EXTENSIONS)
                    .pick_files()
                    .map(DialogResult::Media),
                DialogKind::Subtitle => dialog
                    .set_title("Open subtitles")
                    .add_filter("Subtitles", SUBTITLES)
                    .pick_file()
                    .map(DialogResult::Subtitle),
                DialogKind::Screenshot => dialog
                    .set_title("Save video frame")
                    .set_file_name("Luma frame.png")
                    .add_filter("PNG", &["png"])
                    .save_file()
                    .map(DialogResult::Screenshot),
                DialogKind::Folder => {
                    dialog
                        .set_title("Add media folder")
                        .pick_folder()
                        .map(|path| {
                            let mut paths = Vec::new();
                            scan_folder(&path, 0, &mut paths);
                            DialogResult::Media(paths)
                        })
                }
            };
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.files = Some(rx);
    }

    fn play(&mut self, index: usize) {
        self.remember_position();
        if let Some(track) = self.library.tracks.get(index) {
            if crate::model::is_video(&track.path)
                && let Err(error) = self.audio.prepare_video()
            {
                self.error = Some(error);
                return;
            }
            self.pending_media = Some(index);
            self.catalog.get(track, ArtworkRequest::Playing);
            if let Some(current) = self.audio.status.id
                && current != index
            {
                self.history.push(current);
            }
            self.audio.send(Command::Load {
                id: index,
                path: track.path.clone(),
                start: if self.library.resume_video {
                    *self.library.positions.get(&track.path).unwrap_or(&0.0)
                } else {
                    0.0
                },
            });
            self.loop_a = None;
            self.loop_b = None;
            self.audio
                .send(Command::Property("ab-loop-a".into(), "no".into()));
            self.audio
                .send(Command::Property("ab-loop-b".into(), "no".into()));
            self.page = Page::Listen;
        }
    }

    fn current_artwork(&mut self) -> Option<&crate::catalog::Artwork> {
        let track = self
            .library
            .tracks
            .get(self.pending_media.or(self.audio.status.id)?)?;
        self.catalog.get(track, ArtworkRequest::Playing)
    }

    #[cfg(windows)]
    fn update_media_session(&mut self, ctx: &Context, frame: &eframe::Frame) {
        use crate::media_session::{Action, Item, Session};
        if self.media_session.is_none()
            && self.pending_media.or(self.audio.status.id).is_some()
            && let Some(hwnd) = native_hwnd(frame)
        {
            self.media_session =
                Some(Session::new(windows::Win32::Foundation::HWND(hwnd), ctx.clone()).ok());
        }
        let Some(Some(session)) = &self.media_session else {
            return;
        };
        let input: Vec<_> = session.receive().collect();
        for action in input {
            match action {
                Action::Play => self
                    .audio
                    .send(Command::Property("pause".into(), "no".into())),
                Action::Pause => self
                    .audio
                    .send(Command::Property("pause".into(), "yes".into())),
                Action::Stop => self.stop(),
                Action::Previous => self.previous(),
                Action::Next => self.next(false),
            }
        }
        let id = self.pending_media.or(self.audio.status.id);
        let item = id.and_then(|id| {
            let track = self.library.tracks.get(id)?;
            let picture = self
                .catalog
                .get(track, ArtworkRequest::Playing)
                .map(|art| art.jpeg.clone());
            Some(Item {
                title: track.display_title(),
                artist: track.artist.clone(),
                album: track.album.clone(),
                path: track.path.clone(),
                picture,
                video: crate::model::is_video(&track.path),
            })
        });
        if let Some(Some(session)) = &mut self.media_session {
            let _ = session.publish(
                item,
                self.pending_media.is_none() && self.audio.status.playing,
            );
        }
    }

    fn next(&mut self, automatic: bool) {
        let count = self.library.tracks.len();
        if count == 0 {
            return;
        }
        let current = self.audio.status.id.unwrap_or(0);
        let index = if automatic && self.library.repeat == Repeat::One {
            current
        } else if self.library.shuffle && count > 1 {
            let pick = rand::rng().random_range(0..count - 1);
            if pick >= current { pick + 1 } else { pick }
        } else if current + 1 < count {
            current + 1
        } else if !automatic || self.library.repeat == Repeat::All {
            0
        } else {
            return;
        };
        self.play(index);
    }

    fn previous(&mut self) {
        if self.audio.status.position > 3.0 {
            self.audio.send(Command::Seek(0.0));
            return;
        }
        if let Some(index) = self.history.pop() {
            if let Some(track) = self.library.tracks.get(index) {
                self.audio.send(Command::Load {
                    id: index,
                    path: track.path.clone(),
                    start: 0.0,
                });
            }
        } else if let Some(index) = self.audio.status.id {
            self.play(index.saturating_sub(1));
        }
    }

    fn toggle(&mut self) {
        if self.audio.status.id.is_none() {
            if !self.library.tracks.is_empty() {
                self.play(0);
            }
        } else if self.audio.status.finished {
            if let Some(id) = self.audio.status.id {
                self.play(id);
            }
        } else {
            self.audio.send(Command::Toggle);
        }
    }

    fn shortcuts(&mut self, ctx: &Context) {
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::O)) {
            self.open(ctx);
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::L)) {
            self.dialog(ctx, DialogKind::Subtitle);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::S)) {
            self.dialog(ctx, DialogKind::Screenshot);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::J)) {
            self.audio.send(Command::Property(
                "sub-delay".into(),
                (self.audio.status.subtitle_delay - 0.1).to_string(),
            ));
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::K)) {
            self.audio.send(Command::Property(
                "sub-delay".into(),
                (self.audio.status.subtitle_delay + 0.1).to_string(),
            ));
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Comma)) {
            self.audio.send(Command::Step(true));
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Period)) {
            self.audio.send(Command::Step(false));
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::M)) {
            self.muted ^= true;
            self.audio.send(Command::Volume(if self.muted {
                0.0
            } else {
                self.library.volume
            }));
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::V)) {
            self.subtitle_visible ^= true;
            self.audio.send(Command::Property(
                "sub-visibility".into(),
                if self.subtitle_visible { "yes" } else { "no" }.into(),
            ));
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space)) {
            if self.library.tracks.is_empty() {
                self.open(ctx);
            } else {
                self.toggle();
            }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowRight)) {
            self.audio
                .send(Command::Seek((self.audio.status.position + 5.0).min(
                    self.audio.status.duration.max(self.audio.status.position),
                )));
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowLeft)) {
            self.audio
                .send(Command::Seek((self.audio.status.position - 5.0).max(0.0)));
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::ArrowRight)) {
            self.next(false);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::ArrowLeft)) {
            self.previous();
        }
    }
    fn remember_position(&mut self) {
        if self.audio.status.has_video
            && let Some(track) = self
                .audio
                .status
                .id
                .and_then(|id| self.library.tracks.get(id))
        {
            if self.audio.status.finished
                || self.audio.status.position >= self.audio.status.duration - 5.0
            {
                self.library.positions.remove(&track.path);
            } else if self.audio.status.position > 5.0 {
                self.library
                    .positions
                    .insert(track.path.clone(), self.audio.status.position);
            }
        }
    }
    fn remove_track(&mut self, index: usize) {
        let current = self.pending_media.or(self.audio.status.id);
        if current == Some(index) {
            self.stop();
        }
        self.library.tracks.remove(index);
        self.history.clear();
        if let Some(current) = current
            && current > index
        {
            if self.pending_media.is_some() {
                self.pending_media = Some(current - 1);
            }
            self.audio.send(Command::Reindex(current - 1));
        }
        self.save();
    }

    fn stop(&mut self) {
        self.pending_media = None;
        self.audio.send(Command::Stop);
    }
}

fn scan_folder(path: &std::path::Path, depth: usize, output: &mut Vec<PathBuf>) {
    if depth > 5 || output.len() >= 10_000 {
        return;
    }
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            if let Ok(kind) = entry.file_type() {
                if kind.is_symlink() {
                    continue;
                }
                let path = entry.path();
                if kind.is_dir() {
                    scan_folder(&path, depth + 1, output);
                } else if crate::model::supported(&path) {
                    output.push(path);
                }
                if output.len() >= 10_000 {
                    break;
                }
            }
        }
    }
}

include!("design.rs");
include!("surface.rs");
include!("experience.rs");

include!("focus.rs");
include!("home.rs");
