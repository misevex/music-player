//! Unified playback worker with one bounded status snapshot for the UI.
use crate::{
    model::{EQ_FREQUENCIES, Equalizer},
    mpv::{Core, EndFile},
    video::Video,
};
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread::JoinHandle,
    time::{Duration, Instant},
};

pub enum Command {
    Load {
        id: usize,
        path: PathBuf,
        start: f32,
    },
    Toggle,
    Seek(f32),
    Volume(f32),
    Equalizer(Equalizer),
    Speed(f32),
    Stop,
    Property(String, String),
    Subtitle(PathBuf),
    Screenshot(PathBuf),
    Step(bool),
    Reindex(usize),
    Shutdown,
    Lyrics(PathBuf),
    OnlineLyrics(bool),
    SearchLyrics {
        path: PathBuf,
        title: String,
        artist: String,
    },
    TranslateLyrics(u64),
}

fn apply_equalizer(core: &Core, eq: Equalizer) -> Result<(), String> {
    let active = EQ_FREQUENCIES
        .into_iter()
        .zip(eq.gains)
        .filter(|&(_, gain)| gain != 0)
        .collect::<Vec<_>>();
    if !eq.enabled || active.is_empty() {
        return core.set("af", "");
    }

    // Reserve headroom for positive gains before running the active bands.
    let boost = active.iter().map(|&(_, gain)| gain).max().unwrap_or(0);
    let mut filters = Vec::with_capacity(active.len() + 2);
    if boost > 0 {
        filters.push(format!("volume=-{boost}dB"));
    }
    filters.extend(
        active
            .into_iter()
            .map(|(frequency, gain)| format!("equalizer=f={frequency}:t=o:w=1:g={gain}")),
    );
    if boost > 0 {
        filters.push("alimiter=limit=0.98:level=0:latency=1".into());
    }
    core.set("af", &format!("lavfi=[{}]", filters.join(",")))
}
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct StreamTrack {
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub language: String,
    pub codec: String,
    pub selected: bool,
    pub external: bool,
    pub image: bool,
}
impl StreamTrack {
    pub fn label(&self) -> String {
        let mut parts = vec![format!("#{}", self.id)];
        if !self.title.is_empty() {
            parts.push(self.title.clone());
        }
        if !self.language.is_empty() {
            parts.push(self.language.to_uppercase());
        }
        if !self.codec.is_empty() {
            parts.push(self.codec.to_uppercase());
        }
        parts.join(" · ")
    }
}
#[derive(Default, Clone, Serialize)]
pub struct Status {
    pub id: Option<usize>,
    pub playing: bool,
    pub loading: bool,
    pub position: f32,
    #[serde(skip)]
    pub position_sampled_at: Option<Instant>,
    pub duration: f32,
    pub finished: bool,
    pub error: Option<String>,
    pub error_serial: u64,
    pub ended_serial: u64,
    pub metadata_serial: u64,
    pub has_video: bool,
    pub has_cover: bool,
    pub width: u32,
    pub height: u32,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub tracks: Vec<StreamTrack>,
    pub audio_id: i64,
    pub subtitle_id: i64,
    pub subtitle_delay: f64,
    pub hwdec: String,
    pub fps: f32,
    pub dropped_frames: u64,
    pub decoder_dropped_frames: u64,
    pub av_sync: f64,
    pub display_aspect: f32,
    pub lyrics: Arc<crate::lyrics::Lyrics>,
    pub lyrics_serial: u64,
    pub lyrics_searching: bool,
    pub lyrics_message: String,
    #[serde(skip)]
    pub translation: TranslationView,
    pub audio_output: String,
}

#[derive(Default, Clone)]
pub struct TranslationView {
    lyrics: Option<Arc<crate::lyrics::Lyrics>>,
    pub visible: bool,
    pub running: bool,
    pub message: String,
}

impl Status {
    pub fn display_lyrics(&self) -> &Arc<crate::lyrics::Lyrics> {
        if self.translation.visible
            && let Some(lyrics) = &self.translation.lyrics
        {
            return lyrics;
        }
        &self.lyrics
    }

    pub fn translation_available(&self) -> bool {
        self.translation.lyrics.is_some()
    }
}
pub struct Audio {
    core: Arc<Core>,
    commands: mpsc::Sender<Command>,
    snapshot: Arc<Mutex<Status>>,
    worker: Option<JoinHandle<()>>,
    pub status: Status,
    pub video: Option<Arc<Mutex<Video>>>,
    gl: Arc<eframe::glow::Context>,
    context: egui::Context,
    ended_serial: u64,
    error_serial: u64,
}
impl Audio {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        core: Core,
        online_lyrics: bool,
    ) -> Result<Self, String> {
        let core = Arc::new(core);
        core.set("audio-display", "no")?;
        let gl = cc
            .gl
            .clone()
            .ok_or("OpenGL is required for video playback")?;
        let (commands, receiver) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(Status::default()));
        let shared = snapshot.clone();
        let ctx = cc.egui_ctx.clone();
        let engine = core.clone();
        let worker = std::thread::Builder::new()
            .name("luma-playback".into())
            .spawn(move || run(engine, receiver, shared, ctx, online_lyrics))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            core,
            commands,
            snapshot,
            worker: Some(worker),
            status: Status::default(),
            video: None,
            gl,
            context: cc.egui_ctx.clone(),
            ended_serial: 0,
            error_serial: 0,
        })
    }
    pub fn prepare_video(&mut self) -> Result<(), String> {
        if self.video.is_none() {
            self.video = Some(Arc::new(Mutex::new(Video::new(
                self.core.clone(),
                &self.gl,
                self.context.clone(),
            )?)));
        }
        Ok(())
    }
    pub fn send(&self, command: Command) {
        if self.commands.send(command).is_ok() {
            unsafe {
                (self.core.api.wakeup)(self.core.handle);
            }
        }
    }
    pub fn poll(&mut self) -> bool {
        if let Ok(status) = self.snapshot.lock() {
            self.status = status.clone();
        }
        let ended = self.status.ended_serial != self.ended_serial;
        self.ended_serial = self.status.ended_serial;
        if self.status.error_serial == self.error_serial {
            self.status.error = None;
        } else {
            self.error_serial = self.status.error_serial;
        }
        ended
    }
    pub fn shutdown(&mut self, gl: &eframe::glow::Context) {
        if let Some(video) = &self.video
            && let Ok(mut video) = video.lock()
        {
            video.shutdown(gl);
        }
        self.send(Command::Shutdown);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
fn run(
    core: Arc<Core>,
    receiver: mpsc::Receiver<Command>,
    snapshot: Arc<Mutex<Status>>,
    ctx: egui::Context,
    mut online_enabled: bool,
) {
    let weak_core = Arc::downgrade(&core);
    let wake = move || {
        if let Some(core) = weak_core.upgrade() {
            unsafe {
                (core.api.wakeup)(core.handle);
            }
        }
    };
    let lookup = crate::online_lyrics::Lookup::new(wake.clone());
    let mut translator = crate::translation::Translator::new(wake);
    let mut translation_revision = 0;
    let mut searched = false;
    let mut manual_lyrics = false;
    let mut active_lookup = None;
    let mut status = Status::default();
    let mut last_refresh = Instant::now();
    let mut expected_path = None::<PathBuf>;
    let mut resume = 0.0;
    let mut refresh_until = Instant::now();
    let mut pending_subtitles = Vec::new();
    let mut pending_lyrics = None;
    let mut local_lyrics = None::<Arc<crate::lyrics::Lyrics>>;
    let diagnostics = std::env::var_os("LUMA_DIAGNOSTICS").map(PathBuf::from);
    let mut last_log = Instant::now();
    loop {
        let mut changed = false;
        let mut metadata = false;
        for command in receiver.try_iter() {
            changed = true;
            let result = match command {
                Command::Shutdown => return,
                Command::OnlineLyrics(enabled) => {
                    lookup.cancel();
                    active_lookup = None;
                    online_enabled = enabled;
                    searched = false;
                    status.lyrics_searching = false;
                    if !enabled
                        && status.lyrics.lines.is_empty()
                        && let Some(lyrics) = &local_lyrics
                    {
                        status.lyrics = lyrics.clone();
                        status.lyrics_serial += 1;
                    }
                    status.lyrics_message = if enabled {
                        String::new()
                    } else {
                        "Online lyrics are off in Settings".into()
                    };
                    Ok(())
                }
                Command::Lyrics(path) => {
                    lookup.cancel();
                    active_lookup = None;
                    searched = true;
                    manual_lyrics = true;
                    status.lyrics_searching = false;
                    status.lyrics_message.clear();
                    if status.loading {
                        pending_lyrics = Some(path);
                        Ok(())
                    } else {
                        match crate::lyrics::Lyrics::from_file(&path) {
                            Ok(lyrics) => {
                                status.lyrics = Arc::new(lyrics);
                                status.lyrics_serial += 1;
                                Ok(())
                            }
                            Err(error) => Err(error),
                        }
                    }
                }
                Command::SearchLyrics {
                    path,
                    title,
                    artist,
                } => {
                    if expected_path.as_ref() == Some(&path) && !status.loading && !status.has_video
                    {
                        if let Some(query) = crate::online_lyrics::Query::from_manual(
                            &title,
                            &artist,
                            status.duration,
                        ) {
                            searched = true;
                            active_lookup = Some(lookup.request(query, true));
                            status.lyrics_searching = true;
                            status.lyrics_message = "Searching with your title and artist…".into();
                        } else {
                            status.lyrics_message =
                                "Enter a title and artist for the loaded song.".into();
                        }
                    }
                    Ok(())
                }
                Command::TranslateLyrics(revision) => {
                    if revision == status.lyrics_serial && !status.lyrics.lines.is_empty() {
                        if status.translation.lyrics.is_some() {
                            status.translation.visible = !status.translation.visible;
                        } else if !status.translation.running {
                            status.translation.running =
                                translator.request(revision, status.lyrics.clone());
                            status.translation.message = if status.translation.running {
                                "Translating with MyMemory…".into()
                            } else {
                                "Translator is busy. Try again.".into()
                            };
                        }
                    }
                    Ok(())
                }
                Command::Load { id, path, start } => {
                    lookup.cancel();
                    pending_lyrics = None;
                    local_lyrics = None;
                    pending_subtitles.clear();
                    active_lookup = None;
                    searched = false;
                    manual_lyrics = false;
                    // LRC belongs to our lyric view; it must not be burned into album art.
                    let _ = core.set(
                        "sub-auto",
                        if crate::model::is_video(&path) {
                            "fuzzy"
                        } else {
                            "no"
                        },
                    );
                    resume = start;
                    expected_path = Some(path.clone());
                    status = Status {
                        id: Some(id),
                        loading: true,
                        ended_serial: status.ended_serial,
                        error_serial: status.error_serial,
                        metadata_serial: status.metadata_serial,
                        lyrics_serial: status.lyrics_serial + 1,
                        ..Default::default()
                    };
                    let _ = core.set("pause", "no");
                    core.command(&["loadfile", &path.to_string_lossy(), "replace"])
                }
                Command::Toggle => core.command(&["cycle", "pause"]),
                Command::Seek(seconds) => {
                    refresh_until = Instant::now() + Duration::from_millis(450);
                    core.command(&["seek", &seconds.max(0.0).to_string(), "absolute+exact"])
                }
                Command::Volume(value) => {
                    core.set("volume", &(value.clamp(0.0, 1.0) * 100.0).to_string())
                }
                Command::Equalizer(eq) => apply_equalizer(&core, eq),
                Command::Speed(value) => core.set("speed", &value.to_string()),
                Command::Stop => {
                    lookup.cancel();
                    local_lyrics = None;
                    active_lookup = None;
                    searched = false;
                    expected_path = None;
                    status = Status {
                        ended_serial: status.ended_serial,
                        error_serial: status.error_serial,
                        metadata_serial: status.metadata_serial,
                        lyrics_serial: status.lyrics_serial + 1,
                        ..Default::default()
                    };
                    core.command(&["stop"])
                }
                Command::Property(name, value) => {
                    metadata = true;
                    core.set(&name, &value)
                }
                Command::Subtitle(path) => {
                    metadata = true;
                    if status.loading {
                        pending_subtitles.push(path);
                        Ok(())
                    } else {
                        core.command(&["sub-add", &path.to_string_lossy(), "select"])
                    }
                }
                Command::Screenshot(path) => {
                    core.command(&["screenshot-to-file", &path.to_string_lossy(), "subtitles"])
                }
                Command::Step(back) => {
                    refresh_until = Instant::now() + Duration::from_millis(450);
                    core.command(&[if back {
                        "frame-back-step"
                    } else {
                        "frame-step"
                    }])
                }
                Command::Reindex(id) => {
                    status.id = Some(id);
                    Ok(())
                }
            };
            if let Err(error) = result {
                status.error_serial += 1;
                status.error = Some(error);
                status.loading = false;
            }
        }
        let timeout = if changed {
            0.0
        } else if status.playing || status.loading || Instant::now() < refresh_until {
            0.18
        } else {
            -1.0
        };
        let mut event = unsafe { (core.api.wait)(core.handle, timeout) };
        while !event.is_null() {
            let current = unsafe { &*event };
            if current.id == 0 {
                break;
            }
            match current.id {
                1 => return,
                8 => {
                    status.loading = false;
                    metadata = true;
                    changed = true;
                    if resume > 0.0 && core.number("duration") > resume as f64 + 5.0 {
                        let _ = core.command(&["seek", &resume.to_string(), "absolute+exact"]);
                    }
                    resume = 0.0;
                    let lyric_file = pending_lyrics.take().or_else(|| {
                        expected_path
                            .as_ref()
                            .map(|p| p.with_extension("lrc"))
                            .filter(|p| p.is_file())
                    });
                    let detected =
                        lyric_file.and_then(|path| crate::lyrics::Lyrics::from_file(&path).ok());
                    local_lyrics = detected
                        .or_else(|| {
                            let tags = core.node("metadata");
                            let text = tags
                                .as_object()
                                .and_then(|m| {
                                    m.iter()
                                        .find(|(k, _)| k.to_ascii_lowercase().contains("lyrics"))
                                })
                                .and_then(|(_, v)| v.as_str())?;
                            Some(crate::lyrics::Lyrics::parse(text, "Embedded lyrics".into()))
                        })
                        .filter(|lyrics| !lyrics.lines.is_empty())
                        .map(Arc::new);
                    if (manual_lyrics || !online_enabled)
                        && let Some(lyrics) = &local_lyrics
                    {
                        status.lyrics = lyrics.clone();
                        status.lyrics_serial += 1;
                    }
                    for path in pending_subtitles.drain(..) {
                        let _ = core.command(&["sub-add", &path.to_string_lossy(), "select"]);
                    }
                }
                7 => {
                    changed = true;
                    if !current.data.is_null() {
                        let end = unsafe { &*(current.data as *const EndFile) };
                        if end.reason == 4 {
                            status.error_serial += 1;
                            status.error = Some(
                                core.check(end.error)
                                    .err()
                                    .unwrap_or_else(|| "Cannot play this file".into()),
                            );
                            status.loading = false;
                            status.playing = false;
                            status.finished = true;
                        }
                    }
                }
                17 | 18 | 21 | 22 => {
                    changed = true;
                    metadata |= current.id != 21;
                }
                _ => {}
            }
            event = unsafe { (core.api.wait)(core.handle, 0.0) };
        }
        if let Some(reply) = lookup.take()
            && active_lookup == Some(reply.token)
        {
            active_lookup = None;
            changed = true;
            status.lyrics_searching = false;
            status.lyrics_message = reply.message;
            if let Some(lyrics) = choose_lyrics(reply.lyrics, local_lyrics.clone()) {
                status.lyrics = lyrics;
                status.lyrics_serial += 1;
            }
        }
        if translation_revision != status.lyrics_serial {
            translation_revision = status.lyrics_serial;
            translator.cancel();
            status.translation = TranslationView::default();
        }
        while let Some(reply) = translator.take() {
            if reply.revision == status.lyrics_serial && status.translation.running {
                status.translation.running = false;
                status.translation.visible = reply.lyrics.is_some();
                status.translation.lyrics = reply.lyrics;
                status.translation.message = reply.message;
                changed = true;
            }
        }
        if changed || last_refresh.elapsed() >= Duration::from_millis(180) {
            if status.id.is_some() && !status.loading {
                let was_finished = status.finished;
                status.position = core.number("time-pos") as f32;
                status.position_sampled_at = Some(Instant::now());
                status.dropped_frames = core.number("frame-drop-count") as u64;
                status.decoder_dropped_frames = core.number("decoder-frame-drop-count") as u64;
                status.av_sync = core.number("avsync");
                status.duration = core.number("duration") as f32;
                status.finished = core.flag("eof-reached") || core.flag("idle-active");
                status.playing = !core.flag("pause") && !status.finished;
                if status.finished && !was_finished {
                    status.ended_serial += 1;
                }
            }
            if metadata && status.id.is_some() && !status.loading {
                refresh_metadata(&core, &mut status);
            }
            if !searched && !status.loading && status.id.is_some() && !status.has_video {
                searched = true;
                if online_enabled && !manual_lyrics {
                    if let Some(query) = expected_path.as_ref().and_then(|path| {
                        crate::online_lyrics::Query::from_media(
                            &status.title,
                            &status.artist,
                            &status.album,
                            status.duration,
                            path,
                        )
                    }) {
                        active_lookup = Some(lookup.request(query, false));
                        status.lyrics_searching = true;
                        status.lyrics_message = "Searching online for lyrics…".into();
                    } else {
                        if let Some(lyrics) = &local_lyrics {
                            status.lyrics = lyrics.clone();
                            status.lyrics_serial += 1;
                        }
                        status.lyrics_message =
                            "Song title or duration is missing; check the file tags".into();
                    }
                } else if !online_enabled {
                    status.lyrics_message = "Online lyrics are off in Settings".into();
                }
            }
            if let Ok(mut shared) = snapshot.lock() {
                *shared = status.clone();
            }
            if changed || status.playing {
                ctx.request_repaint();
            }
            if let Some(path) = &diagnostics
                && (changed || last_log.elapsed() >= Duration::from_secs(1))
            {
                if let Ok(json) = serde_json::to_vec_pretty(&status) {
                    let _ = std::fs::write(path, json);
                }
                last_log = Instant::now();
            }
            last_refresh = Instant::now();
        }
    }
}

fn choose_lyrics(
    online: Option<Arc<crate::lyrics::Lyrics>>,
    local: Option<Arc<crate::lyrics::Lyrics>>,
) -> Option<Arc<crate::lyrics::Lyrics>> {
    if local.as_ref().is_some_and(|lyrics| lyrics.synced)
        && online.as_ref().is_none_or(|lyrics| !lyrics.synced)
    {
        return local;
    }
    online.filter(|lyrics| !lyrics.lines.is_empty()).or(local)
}

fn refresh_metadata(core: &Core, status: &mut Status) {
    status.audio_output = core.string("audio-device");
    let node = core.node("track-list");
    let tracks = node
        .as_array()
        .map(|a| {
            a.iter()
                .map(|t| StreamTrack {
                    id: t["id"].as_i64().unwrap_or(0),
                    kind: t["type"].as_str().unwrap_or_default().into(),
                    title: t["title"].as_str().unwrap_or_default().into(),
                    language: t["lang"].as_str().unwrap_or_default().into(),
                    codec: t["codec"].as_str().unwrap_or_default().into(),
                    selected: t["selected"].as_bool().unwrap_or(false),
                    external: t["external"].as_bool().unwrap_or(false),
                    image: t["image"].as_bool().unwrap_or(false)
                        || t["albumart"].as_bool().unwrap_or(false),
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    status.has_video = tracks
        .iter()
        .any(|t| t.kind == "video" && t.selected && !t.image);
    status.has_cover = tracks
        .iter()
        .any(|t| t.kind == "video" && t.selected && t.image);
    status.width = core.number("width") as u32;
    status.height = core.number("height") as u32;
    let display_width = core.number("video-out-params/dw");
    let display_height = core.number("video-out-params/dh");
    status.display_aspect = if display_width > 0.0 && display_height > 0.0 {
        (display_width / display_height) as f32
    } else {
        status.width as f32 / status.height.max(1) as f32
    };
    status.fps = core.number("container-fps") as f32;
    status.audio_id = core.number("aid") as i64;
    status.subtitle_id = core.number("sid") as i64;
    status.subtitle_delay = core.number("sub-delay");
    status.hwdec = core.string("hwdec-current");
    let tags = core.node("metadata");
    let tag = |key: &str| {
        tags.as_object()
            .and_then(|m| m.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)))
            .and_then(|(_, v)| v.as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let (title, mut artist, album) = (tag("title"), tag("artist"), tag("album"));
    if artist.trim().is_empty() {
        artist = tag("composer");
    }
    if status.tracks != tracks
        || status.title != title
        || status.artist != artist
        || status.album != album
    {
        status.metadata_serial += 1;
    }
    status.tracks = tracks;
    status.title = title;
    status.artist = artist;
    status.album = album;
}
#[cfg(test)]
mod tests {
    #[test]
    fn resolves_automatic_lyrics_to_one_source() {
        let parse =
            |text, source: &str| Arc::new(crate::lyrics::Lyrics::parse(text, source.into()));
        let local = parse("[00:02.00]Local lyrics", "sidecar");
        let online = parse("[00:02.00]Online lyrics", "Lyrics Land");
        let plain = parse("Plain lyrics", "LRCLIB");
        assert_eq!(
            choose_lyrics(Some(online), Some(local.clone()))
                .unwrap()
                .source,
            "Lyrics Land"
        );
        assert_eq!(
            choose_lyrics(Some(plain), Some(local.clone()))
                .unwrap()
                .source,
            "sidecar"
        );
        assert_eq!(choose_lyrics(None, Some(local)).unwrap().source, "sidecar");
    }
    use super::*;
    #[test]
    fn runtime_loads_and_rejects_nul_commands() {
        let core = Core::new(0.0, true).unwrap();
        assert!(core.set("pause", "yes").is_ok());
        assert!(core.string("mpv-version").starts_with("mpv"));
        assert!(core.command(&["loadfile", "bad\0path"]).is_err());
    }
    #[test]
    fn equalizer_applies_and_removes_filters() {
        let core = Core::new(0.0, true).unwrap();
        let mut eq = Equalizer {
            enabled: true,
            gains: [4, 0, 0, 0, -3, 0, 0, 0],
        };
        apply_equalizer(&core, eq).unwrap();
        let configured = core.string("af");
        assert!(configured.contains("f=63:t=o:w=1:g=4"), "{configured}");
        assert!(configured.contains("f=1000:t=o:w=1:g=-3"), "{configured}");
        eq.enabled = false;
        apply_equalizer(&core, eq).unwrap();
        assert!(!core.string("af").contains("equalizer="));
    }
    #[test]
    fn track_labels_preserve_language_and_codec() {
        let track = StreamTrack {
            id: 2,
            kind: "sub".into(),
            language: "fa".into(),
            codec: "subrip".into(),
            ..Default::default()
        };
        assert!(track.label().contains("FA"));
        assert!(track.label().contains("SUBRIP"));
    }
    #[test]
    #[ignore = "requires scripts/make-fixtures.ps1 and the local mpv runtime"]
    fn video_tracks_persian_subtitles_and_real_cover() {
        let core = Core::new(0.0, true).unwrap();
        core.set("sub-auto", "no").unwrap();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".local/fixtures");
        let load = |path: PathBuf| {
            core.command(&["loadfile", &path.to_string_lossy(), "replace"])
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                assert!(Instant::now() < deadline, "File did not load");
                let event = unsafe { &*(core.api.wait)(core.handle, 0.1) };
                if event.id == 8 {
                    break;
                }
                if event.id == 7 && !event.data.is_null() {
                    let end = unsafe { &*(event.data as *const EndFile) };
                    assert_ne!(end.reason, 4, "mpv could not decode fixture");
                }
            }
        };
        load(root.join("Engine check.mkv"));
        let mut status = Status::default();
        refresh_metadata(&core, &mut status);
        assert!(status.has_video);
        assert_eq!(status.width, 960);
        assert_eq!(status.height, 540);
        assert_eq!(
            status.tracks.iter().filter(|t| t.kind == "audio").count(),
            2
        );
        assert!(
            status
                .tracks
                .iter()
                .any(|t| t.kind == "sub" && t.language == "fas")
        );
        core.set("aid", "2").unwrap();
        assert_eq!(core.number("aid"), 2.0);
        core.set("sid", "1").unwrap();
        assert_eq!(core.number("sid"), 1.0);
        core.set("sub-delay", "0.75").unwrap();
        assert!((core.number("sub-delay") - 0.75).abs() < 0.001);
        core.set("speed", "1.25").unwrap();
        assert!((core.number("speed") - 1.25).abs() < 0.001);
        load(root.join("music/Tagged cover test.mp3"));
        refresh_metadata(&core, &mut status);
        assert!(
            status.has_cover,
            "Embedded image was not selected: {:?}",
            status.tracks
        );
        assert!(!status.has_video);
        assert_eq!(status.title, "Midnight in motion");
        assert_eq!(status.artist, "Luma Test Studio");
    }
}
