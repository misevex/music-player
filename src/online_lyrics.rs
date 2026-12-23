//! A single, cancellable, latest-request-only online lyrics worker.
use crate::lyrics::Lyrics;
use crate::model::{
    artist_parts, main_title, normalize_metadata as normalize, without_parentheses,
};
use serde::{Deserialize, Serialize};
use std::{
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const MAX_BYTES: usize = 2_000_000;
const CACHE_VERSION: u32 = 3;
const LYRICS_LAND_HOST: &str = "api.viaxnet.store";
const LRCLIB_HOST: &str = "lrclib.net";

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Query {
    title: String,
    artist: String,
    album: String,
    duration: u32,
}
impl Query {
    pub fn from_manual(title: &str, artist: &str, duration: f32) -> Option<Self> {
        let title = clean(title);
        let artist = clean(artist);
        if normalize(&title).is_empty()
            || normalize(&artist).is_empty()
            || !duration.is_finite()
            || !(1.0..=3600.0).contains(&duration)
        {
            return None;
        }
        Some(Self {
            title,
            artist,
            album: String::new(),
            duration: duration.round() as u32,
        })
    }

    pub fn from_media(
        title: &str,
        artist: &str,
        album: &str,
        duration: f32,
        path: &Path,
    ) -> Option<Self> {
        if !duration.is_finite() || !(1.0..=3600.0).contains(&duration) {
            return None;
        }
        let fallback = crate::model::Track::new(path.to_path_buf());
        let has_tagged_title = !title.trim().is_empty();
        let title = clean(if !has_tagged_title {
            &fallback.title
        } else {
            title
        });
        let artist = clean(
            if artist.trim().is_empty()
                && !has_tagged_title
                && fallback.artist != "Local audio"
                && fallback.artist != "Local video"
            {
                &fallback.artist
            } else {
                artist
            },
        );
        let artist = without_parentheses(&artist);
        let title = song_title(&title, &artist);
        if title.is_empty() {
            return None;
        }
        Some(Self {
            title,
            artist,
            album: without_parentheses(&clean(album)),
            duration: duration.round() as u32,
        })
    }
    fn get_path(&self) -> String {
        format!(
            "/api/get?track_name={}&artist_name={}&album_name={}&duration={}",
            encode(&self.title),
            encode(&self.artist),
            encode(&self.album),
            self.duration
        )
    }
    fn search_path(&self) -> String {
        format!(
            "/api/search?track_name={}&artist_name={}",
            encode(&self.title),
            encode(&self.artist)
        )
    }

    fn lyrics_land_proxy_path(&self) -> String {
        format!(
            "/lrclib?artist={}&title={}&album={}&duration={}",
            encode(&self.artist),
            encode(&self.title),
            encode(&self.album),
            self.duration
        )
    }
}

fn song_title(value: &str, artist: &str) -> String {
    main_title(&without_parentheses(value), artist)
}

fn lyrics_land_keys(query: &Query) -> Vec<String> {
    use regex::Regex;

    static DISTRIBUTOR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)lyrics?\s*land|band\s*music|radio\s*javan|music[\s.-]?fa|musicdel|bia2(?:music)?|nex1(?:music)?|tehran\s*music|persian\s*music|iran\s*music|navahang|melovaz|ahangimo|berize|musictaj|musicviral|musicestan|musicshah|musicpusic|musico\b|navasong|\b\w+musics?\b|\bmusics\b|\bchannel\b|\bofficial\b|\.(?:ir|com|net|org)\b"
    ).unwrap()
    });
    static EXTENSION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\.[a-z0-9]{2,4}$").unwrap());
    static DECORATION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)\[[^\]]*\]|\{[^}]*\}|\((?:feat|ft|featuring|with|prod|produced)\.?[^)]*\)|\s*\((?:live|version|remix|acoustic|remaster\w*|radio edit|extended)[^)]*\)"
    ).unwrap()
    });
    static NOISE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)\b\d{2,3}\s?kbps?\b|\b(?:official|audio|video|lyrics?|hd|hq|teaser|klick\w*|320|128)\b|@[\w.]+|https?://\S+|www\.\S+"
    ).unwrap()
    });
    static NON_KEY_CHAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}]+").unwrap());

    // Lyrics Land's v3 identifiers retain the original script and strip punctuation.
    let compact = |value: &str| {
        NON_KEY_CHAR
            .replace_all(&value.to_lowercase(), "")
            .into_owned()
    };
    let base = EXTENSION.replace(&query.title, "").replace('_', " ");
    let stripped = DECORATION.replace_all(&base, " ");
    let pieces: Vec<_> = stripped
        .split('|')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let segments = pieces
        .iter()
        .copied()
        .filter(|s| !DISTRIBUTOR.is_match(s))
        .collect::<Vec<_>>();
    let title = if segments.is_empty() {
        pieces.first().copied().unwrap_or_default().into()
    } else {
        segments.join(" ")
    };
    let title = DISTRIBUTOR.replace(&title, " ");
    let title = NOISE.replace_all(&title, "");
    let stripped = DISTRIBUTOR.replace(&title, " ");
    let loose = NOISE.replace_all(&base, "");
    let artist = compact(&query.artist);
    let lead = compact(artist_parts(&query.artist).next().unwrap_or_default());
    let mut keys = Vec::new();
    for title in [stripped.as_ref(), loose.as_ref()] {
        let title = compact(title);
        let title = if title.is_empty() {
            compact(&query.title)
        } else {
            title
        };
        if title.is_empty() {
            continue;
        }
        for artist in [&artist, &lead] {
            if artist.is_empty() && !query.artist.is_empty() {
                continue;
            }
            let key = format!("v3:{artist}|{title}");
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    keys
}

fn clean(value: &str) -> String {
    let value = value.trim();
    let value = if value.ends_with(']')
        && let Some(start) = value.rfind('[')
    {
        let suffix = value[start + 1..value.len() - 1].trim().to_lowercase();
        if ["http", "www.", ".ir", ".com", ".net"]
            .iter()
            .any(|s| suffix.contains(s))
        {
            &value[..start]
        } else {
            value
        }
    } else {
        value
    };
    value
        .chars()
        .filter(|c| !c.is_control())
        .take(256)
        .collect::<String>()
        .trim()
        .to_owned()
}
fn artist_matches(a: &str, b: &str) -> bool {
    let normalize_parts = |s: &str| artist_parts(s).map(normalize).collect::<Vec<_>>();
    if normalize(a) == normalize(b) {
        return true;
    }
    let a = normalize_parts(a);
    let b = normalize_parts(b);
    a == b || (a.len() == 1 && a.first() == b.first()) || (b.len() == 1 && b.first() == a.first())
}
pub(crate) fn encode(value: &str) -> String {
    use std::fmt::Write;
    let mut result = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            result.push(byte as char);
        } else {
            let _ = write!(result, "%{byte:02X}");
        }
    }
    result
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Record {
    id: u64,
    track_name: String,
    artist_name: String,
    album_name: String,
    duration: f64,
    instrumental: bool,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
    lyricsfile: Option<String>,
    has_word_sync: bool,
    provider: Provider,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Provider {
    LyricsLand,
    #[default]
    Lrclib,
}

impl Provider {
    fn name(self) -> &'static str {
        match self {
            Self::LyricsLand => "Lyrics Land",
            Self::Lrclib => "LRCLIB",
        }
    }
}

impl Record {
    fn matches(&self, query: &Query) -> bool {
        normalize(&self.track_name) == normalize(&query.title)
            && (query.artist.is_empty() || artist_matches(&self.artist_name, &query.artist))
            && self.duration.is_finite()
            && (self.duration - query.duration as f64).abs() <= 2.5
    }
    fn timed(&self) -> bool {
        self.synced_lyrics
            .as_ref()
            .is_some_and(|s| !s.trim().is_empty())
    }
    fn useful(&self) -> bool {
        self.instrumental
            || self.timed()
            || self
                .lyricsfile
                .as_ref()
                .is_some_and(|s| !s.trim().is_empty())
            || self
                .plain_lyrics
                .as_ref()
                .is_some_and(|s| !s.trim().is_empty())
    }
    fn parsed(&self, cached: bool) -> Lyrics {
        let name = self.provider.name();
        let source = if cached {
            format!("{name} · saved offline")
        } else {
            name.into()
        };
        if let Some(lyrics) = self.structured(&source) {
            return lyrics;
        }
        let timed = self
            .synced_lyrics
            .as_deref()
            .filter(|s| !s.trim().is_empty());
        Lyrics::parse(
            timed.or(self.plain_lyrics.as_deref()).unwrap_or_default(),
            source,
        )
    }

    fn structured(&self, source: &str) -> Option<Lyrics> {
        Lyrics::from_lyricsfile(
            self.lyricsfile.as_deref()?,
            source.into(),
            self.duration.ceil().clamp(1.0, 3600.0) as u32,
        )
    }
}
fn best_match(records: Vec<Record>, query: &Query) -> Option<Record> {
    let mut matches: Vec<_> = records
        .into_iter()
        .filter(|r| r.matches(query) && r.useful())
        .collect();
    // A title alone must not silently choose another artist's song.
    if query.artist.is_empty()
        && matches
            .iter()
            .any(|r| !artist_matches(&r.artist_name, &matches[0].artist_name))
    {
        return None;
    }
    matches.sort_by(|a, b| {
        b.has_word_sync
            .cmp(&a.has_word_sync)
            .then_with(|| b.timed().cmp(&a.timed()))
            .then_with(|| {
                (normalize(&b.album_name) == normalize(&query.album))
                    .cmp(&(normalize(&a.album_name) == normalize(&query.album)))
            })
            .then_with(|| {
                (a.duration - query.duration as f64)
                    .abs()
                    .total_cmp(&(b.duration - query.duration as f64).abs())
            })
    });
    matches.into_iter().next()
}

#[derive(Serialize, Deserialize)]
struct CacheEntry {
    version: u32,
    query: Query,
    fetched: u64,
    record: Option<Record>,
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn cache_path(root: &Path, query: &Query) -> PathBuf {
    // This is a filename bucket, not a security primitive; full query is verified on read.
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    query.hash(&mut hash);
    root.join(format!("{:016x}.json", hash.finish()))
}
fn read_cache(root: &Path, query: &Query) -> Option<Option<Record>> {
    let path = cache_path(root, query);
    if std::fs::metadata(&path).ok()?.len() > MAX_BYTES as u64 {
        return None;
    }
    let entry: CacheEntry = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let ttl = if entry.record.is_some() {
        30 * 86400
    } else {
        6 * 3600
    };
    if entry.version != CACHE_VERSION
        || entry.query != *query
        || entry.fetched > now()
        || now().saturating_sub(entry.fetched) > ttl
        || entry
            .record
            .as_ref()
            .is_some_and(|r| !r.matches(query) || !r.useful())
    {
        return None;
    }
    Some(entry.record)
}
fn write_cache(root: &Path, query: &Query, record: Option<Record>) {
    let entry = CacheEntry {
        version: CACHE_VERSION,
        query: query.clone(),
        fetched: now(),
        record,
    };
    if let Ok(bytes) = serde_json::to_vec(&entry)
        && bytes.len() <= MAX_BYTES
        && std::fs::create_dir_all(root).is_ok()
    {
        let path = cache_path(root, query);
        let pending = path.with_extension("tmp");
        if std::fs::write(&pending, bytes).is_ok() {
            let _ = std::fs::rename(pending, path);
        }
    }
    // Bounded disk cache: 128 records and 32 MiB, oldest fetches first.
    if let Ok(entries) = std::fs::read_dir(root) {
        let mut files: Vec<_> = entries
            .flatten()
            .filter_map(|f| {
                let m = f.metadata().ok()?;
                (m.is_file() && f.path().extension().is_some_and(|e| e == "json")).then_some((
                    m.modified().ok()?,
                    m.len(),
                    f.path(),
                ))
            })
            .collect();
        files.sort_by_key(|f| f.0);
        let mut count = files.len();
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        for (_, size, path) in files {
            if count <= 128 && total <= 32 * 1024 * 1024 {
                break;
            }
            if std::fs::remove_file(path).is_ok() {
                count -= 1;
                total = total.saturating_sub(size);
            }
        }
    }
}

pub struct Reply {
    pub token: u64,
    pub lyrics: Option<Arc<Lyrics>>,
    pub message: String,
}
struct Job {
    token: u64,
    query: Query,
    force: bool,
}
#[derive(Default)]
struct Mailbox {
    job: Option<Job>,
    reply: Option<Reply>,
    stopped: bool,
}
pub struct Lookup {
    shared: Arc<(Mutex<Mailbox>, Condvar)>,
    epoch: Arc<AtomicU64>,
}
impl Lookup {
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let root = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(".local"))
            .join("Luma/lyrics-cache");
        Self::start(root, wake)
    }
    fn start(root: PathBuf, wake: impl Fn() + Send + 'static) -> Self {
        let shared = Arc::new((Mutex::new(Mailbox::default()), Condvar::new()));
        let epoch = Arc::new(AtomicU64::new(0));
        let (worker, generation) = (shared.clone(), epoch.clone());
        std::thread::Builder::new()
            .name("luma-online-lyrics".into())
            .spawn(move || {
                let mut catalog = platform::Client::new(LYRICS_LAND_HOST);
                let mut client = platform::Client::new(LRCLIB_HOST);
                loop {
                    let job = {
                        let (lock, signal) = &*worker;
                        let mut state = lock.lock().unwrap();
                        while state.job.is_none() && !state.stopped {
                            state = signal.wait(state).unwrap();
                        }
                        if state.stopped {
                            return;
                        }
                        state.job.take().unwrap()
                    };
                    let cancelled = || generation.load(Ordering::Acquire) != job.token;
                    let cached = if job.force {
                        None
                    } else {
                        read_cache(&root, &job.query)
                    };
                    let from_cache = cached.is_some();
                    let result = if let Some(record) = cached {
                        Ok(record)
                    } else {
                        fetch(&mut catalog, &mut client, &job.query, &cancelled)
                    };
                    if cancelled() {
                        continue;
                    }
                    let reply = match result {
                        Ok(record) => {
                            if !from_cache {
                                write_cache(&root, &job.query, record.clone());
                            }
                            let lyrics = record
                                .as_ref()
                                .filter(|r| !r.instrumental)
                                .map(|r| Arc::new(r.parsed(from_cache)));
                            let message = if let Some(record) = &record {
                                let provider = record.provider.name();
                                if record.instrumental {
                                    "Instrumental · no sung lyrics".into()
                                } else if lyrics.as_ref().is_some_and(|l| l.synced) {
                                    format!("Synced lyrics from {provider}")
                                } else {
                                    format!("Only unsynced lyrics are available on {provider}")
                                }
                            } else {
                                "No matching lyrics yet".into()
                            };
                            Reply {
                                token: job.token,
                                lyrics,
                                message,
                            }
                        }
                        Err(error) => Reply {
                            token: job.token,
                            lyrics: None,
                            message: error,
                        },
                    };
                    let mut state = worker.0.lock().unwrap();
                    if !state.stopped && !cancelled() {
                        state.reply = Some(reply);
                        drop(state);
                        wake();
                    }
                }
            })
            .expect("online lyrics worker");
        Self { shared, epoch }
    }
    pub fn cancel(&self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut state) = self.shared.0.lock() {
            state.job = None;
            state.reply = None;
        }
        self.shared.1.notify_one();
    }
    pub fn request(&self, query: Query, force: bool) -> u64 {
        let token = self.epoch.fetch_add(1, Ordering::AcqRel) + 1;
        if let Ok(mut state) = self.shared.0.lock() {
            state.job = Some(Job {
                token,
                query,
                force,
            });
            state.reply = None;
        }
        self.shared.1.notify_one();
        token
    }
    pub fn take(&self) -> Option<Reply> {
        self.shared.0.lock().ok()?.reply.take()
    }
}
impl Drop for Lookup {
    fn drop(&mut self) {
        self.cancel();
        if let Ok(mut state) = self.shared.0.lock() {
            state.stopped = true;
        }
        self.shared.1.notify_one();
    }
}
fn fetch(
    catalog: &mut platform::Client,
    client: &mut platform::Client,
    query: &Query,
    cancelled: &impl Fn() -> bool,
) -> Result<Option<Record>, String> {
    match fetch_lyrics_land(query, |path| catalog.get(path, cancelled), cancelled) {
        Ok(record) => Ok(record),
        Err(_) if !cancelled() => fetch_lrclib(client, query, cancelled),
        Err(error) => Err(error),
    }
}

#[derive(Deserialize)]
struct LyricsLandReply {
    status: Option<String>,
    lrc: Option<String>,
    duration: Option<f64>,
}

impl LyricsLandReply {
    fn into_record(self, query: &Query, provider: Provider) -> Option<Record> {
        let lrc = self.lrc?;
        if !Lyrics::parse(&lrc, provider.name().into()).synced {
            return None;
        }
        Some(Record {
            track_name: query.title.clone(),
            artist_name: query.artist.clone(),
            album_name: query.album.clone(),
            duration: f64::from(query.duration),
            synced_lyrics: Some(lrc),
            provider,
            ..Default::default()
        })
    }
}

fn fetch_lyrics_land(
    query: &Query,
    mut get: impl FnMut(&str) -> Result<Option<Vec<u8>>, String>,
    cancelled: &impl Fn() -> bool,
) -> Result<Option<Record>, String> {
    for key in lyrics_land_keys(query) {
        if cancelled() {
            return Err("Lyrics search cancelled".into());
        }
        let path = format!("/lyrics?key={}", encode(&key));
        if let Ok(Some(body)) = get(&path)
            && let Ok(reply) = serde_json::from_slice::<LyricsLandReply>(&body)
            && reply.duration.is_none_or(|duration| {
                duration <= 0.0 || (duration - f64::from(query.duration)).abs() <= 8.0
            })
            && let Some(record) = reply.into_record(query, Provider::LyricsLand)
        {
            return Ok(Some(record));
        }
    }
    if cancelled() {
        return Err("Lyrics search cancelled".into());
    }
    let reply: LyricsLandReply = get(&query.lyrics_land_proxy_path())?
        .and_then(|body| serde_json::from_slice(&body).ok())
        .ok_or("Lyrics Land returned an invalid response")?;
    match reply.status.as_deref() {
        Some("found") => Ok(reply.into_record(query, Provider::Lrclib)),
        Some("not_found") => Ok(None),
        _ => Err("Lyrics Land could not complete its LRCLIB lookup".into()),
    }
}

fn fetch_lrclib(
    client: &mut platform::Client,
    query: &Query,
    cancelled: &impl Fn() -> bool,
) -> Result<Option<Record>, String> {
    let mut exact = None;
    if !query.artist.is_empty()
        && let Some(body) = client.get(&query.get_path(), cancelled)?
    {
        let record: Record =
            serde_json::from_slice(&body).map_err(|_| "Lyrics service returned invalid data")?;
        if record.matches(query) && record.useful() {
            if record.instrumental || record.structured("LRCLIB").is_some() {
                return Ok(Some(record));
            }
            if record.timed() {
                let better = fetch_word_match(client, query, cancelled);
                return Ok(better.or(Some(record)));
            }
            exact = Some(record);
        }
    }
    let searched = client
        .get(&query.search_path(), cancelled)
        .and_then(|body| {
            let records =
                serde_json::from_slice::<Vec<Record>>(&body.unwrap_or_else(|| b"[]".to_vec()))
                    .map_err(|_| "Lyrics service returned invalid data".to_owned())?;
            Ok(best_match(records, query))
        });
    match searched {
        Ok(record) => {
            let record = record.or(exact);
            let needs_word_sync = record
                .as_ref()
                .is_none_or(|record| !record.instrumental && record.structured("LRCLIB").is_none());
            let stronger = if needs_word_sync && !query.artist.is_empty() {
                fetch_word_match(client, query, cancelled)
            } else {
                None
            };
            Ok(stronger.or(record))
        }
        Err(_) if exact.is_some() => Ok(exact),
        Err(error) => Err(error),
    }
}

fn fetch_word_match(
    client: &mut platform::Client,
    query: &Query,
    cancelled: &impl Fn() -> bool,
) -> Option<Record> {
    let path = query
        .search_path()
        .replacen("/api/search", "/api/v2/search", 1);
    let body = client.get(&path, cancelled).ok()??;
    let mut candidates: Vec<Record> = serde_json::from_slice(&body).ok()?;
    // Word cues must belong to the same recording, not another artist or mix.
    candidates.retain(|record| {
        record.has_word_sync
            && !record.instrumental
            && record.id > 0
            && record.matches(query)
            && normalize(&record.artist_name) == normalize(&query.artist)
            && (query.album.is_empty()
                || record.album_name.is_empty()
                || normalize(&record.album_name) == normalize(&query.album))
    });
    candidates.sort_by(|a, b| {
        (normalize(&b.album_name) == normalize(&query.album))
            .cmp(&(normalize(&a.album_name) == normalize(&query.album)))
            .then_with(|| {
                (a.duration - f64::from(query.duration))
                    .abs()
                    .total_cmp(&(b.duration - f64::from(query.duration)).abs())
            })
    });
    for candidate in candidates.into_iter().take(2) {
        if cancelled() {
            return None;
        }
        if let Ok(Some(body)) = client.get(&format!("/api/get/{}", candidate.id), cancelled)
            && let Ok(record) = serde_json::from_slice::<Record>(&body)
            && record.id == candidate.id
            && record.matches(query)
            && record.structured("LRCLIB").is_some()
        {
            return Some(record);
        }
    }
    None
}

pub(crate) use platform::Client as LyricsClient;

pub(crate) enum ArtworkHttpResponse {
    Bytes(Vec<u8>),
    Redirect(String),
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::{ffi::c_void, ptr};
    use windows_sys::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        Networking::WinHttp::*,
        System::Time::SystemTimeToFileTime,
    };
    struct Handle(*mut c_void);
    impl Handle {
        fn new(value: *mut c_void) -> Result<Self, String> {
            if value.is_null() {
                Err(network_error())
            } else {
                Ok(Self(value))
            }
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
    pub struct Client {
        host: String,
        connection: Option<Handle>,
        session: Option<Handle>,
        next: Option<Instant>,
        blocked: bool,
    }
    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(Some(0)).collect()
    }
    fn network_error() -> String {
        format!(
            "Could not reach the online service. Check your connection and retry. ({})",
            std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
        )
    }
    fn check(value: i32) -> Result<(), String> {
        if value == 0 {
            Err(network_error())
        } else {
            Ok(())
        }
    }
    unsafe fn header(request: *mut c_void, kind: u32) -> String {
        let mut buffer = [0_u16; 1024];
        let mut length = std::mem::size_of_val(&buffer) as u32;
        if unsafe {
            WinHttpQueryHeaders(
                request,
                kind,
                ptr::null(),
                buffer.as_mut_ptr().cast(),
                &mut length,
                ptr::null_mut(),
            )
        } == 0
        {
            return String::new();
        }
        String::from_utf16_lossy(
            &buffer[..buffer.iter().position(|v| *v == 0).unwrap_or(buffer.len())],
        )
    }
    fn retry_after(value: &str) -> u64 {
        if let Ok(seconds) = value.trim().parse::<u64>() {
            return seconds.max(1);
        }
        let mut date = SYSTEMTIME::default();
        let mut file = FILETIME::default();
        unsafe {
            if WinHttpTimeToSystemTime(wide(value).as_ptr(), &mut date) != 0
                && SystemTimeToFileTime(&date, &mut file) != 0
            {
                let seconds =
                    (((file.dwHighDateTime as u64) << 32) | file.dwLowDateTime as u64) / 10_000_000;
                return seconds
                    .saturating_sub(11_644_473_600)
                    .saturating_sub(now())
                    .max(1);
            }
        }
        60
    }
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Content {
        Json,
        Html,
        Image,
    }

    impl Client {
        pub fn new(host: &str) -> Self {
            Self {
                host: host.into(),
                connection: None,
                session: None,
                next: None,
                blocked: false,
            }
        }

        pub fn get(
            &mut self,
            path: &str,
            cancelled: &impl Fn() -> bool,
        ) -> Result<Option<Vec<u8>>, String> {
            self.body(path, Content::Json, cancelled)
        }

        pub fn artwork_page(
            &mut self,
            path: &str,
            cancelled: &impl Fn() -> bool,
        ) -> Result<Option<Vec<u8>>, String> {
            self.body(path, Content::Html, cancelled)
        }

        fn body(
            &mut self,
            path: &str,
            content: Content,
            cancelled: &impl Fn() -> bool,
        ) -> Result<Option<Vec<u8>>, String> {
            self.request(path, content, None, cancelled)
                .map(|response| match response {
                    Some(ArtworkHttpResponse::Bytes(body)) => Some(body),
                    _ => None,
                })
        }

        pub fn artwork_image(
            &mut self,
            path: &str,
            cancelled: &impl Fn() -> bool,
        ) -> Result<Option<ArtworkHttpResponse>, String> {
            self.request(path, Content::Image, None, cancelled)
        }

        pub fn post_json(
            &mut self,
            path: &str,
            content_type: &str,
            bytes: &[u8],
        ) -> Result<Vec<u8>, String> {
            match self.request(path, Content::Json, Some((content_type, bytes)), &|| false)? {
                Some(ArtworkHttpResponse::Bytes(body)) => Ok(body),
                _ => Err("The recognition service returned no response.".into()),
            }
        }

        pub fn wait_for_cover_retry(
            &self,
            maximum: Duration,
            cancelled: &impl Fn() -> bool,
        ) -> bool {
            let Some(next) = self.next else { return false };
            if self.blocked || next.saturating_duration_since(Instant::now()) > maximum {
                return false;
            }
            while !cancelled() {
                let remaining = next.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return true;
                }
                std::thread::sleep(remaining.min(Duration::from_millis(100)));
            }
            false
        }

        fn request(
            &mut self,
            path: &str,
            content: Content,
            upload: Option<(&str, &[u8])>,
            cancelled: &impl Fn() -> bool,
        ) -> Result<Option<ArtworkHttpResponse>, String> {
            if self.blocked {
                return Err("Lyrics service requested a long cooldown. Try again later.".into());
            }
            if cancelled() {
                return Err("Lyrics search cancelled".into());
            }
            if let Some(next) = self.next {
                let delay = next.saturating_duration_since(Instant::now());
                if delay > Duration::from_millis(1100) {
                    return Err(format!(
                        "{} is busy. Retry in {} seconds.",
                        self.host,
                        delay.as_secs() + 1
                    ));
                }
                if !delay.is_zero() {
                    std::thread::sleep(delay);
                }
            }
            if cancelled() {
                return Err("Lyrics search cancelled".into());
            }
            let interval = if matches!(
                self.host.as_str(),
                "musicbrainz.org" | "farsichart.com" | "song.link"
            ) {
                1050
            } else {
                350
            };
            self.next = Some(Instant::now() + Duration::from_millis(interval));
            let start = Instant::now();
            unsafe {
                if self.session.is_none() {
                    let session = Handle::new(WinHttpOpen(
                        wide(concat!(
                            "MusicPlayer-Xdia/",
                            env!("CARGO_PKG_VERSION"),
                            " (unpublished Windows desktop player)"
                        ))
                        .as_ptr(),
                        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                        ptr::null(),
                        ptr::null(),
                        0,
                    ))?;
                    check(WinHttpSetTimeouts(session.0, 3000, 5000, 5000, 7000))?;
                    let connection =
                        Handle::new(WinHttpConnect(session.0, wide(&self.host).as_ptr(), 443, 0))?;
                    self.connection = Some(connection);
                    self.session = Some(session);
                }
                let request = Handle::new(WinHttpOpenRequest(
                    self.connection.as_ref().unwrap().0,
                    wide(if upload.is_some() { "POST" } else { "GET" }).as_ptr(),
                    wide(path).as_ptr(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    WINHTTP_FLAG_SECURE,
                ))?;
                let receive_timeout = if upload.is_some() || path.starts_with("/lrclib?") {
                    20_000
                } else {
                    7_000
                };
                check(WinHttpSetTimeouts(
                    request.0,
                    3000,
                    5000,
                    5000,
                    receive_timeout,
                ))?;
                let disabled = WINHTTP_DISABLE_REDIRECTS
                    | WINHTTP_DISABLE_COOKIES
                    | WINHTTP_DISABLE_AUTHENTICATION;
                check(WinHttpSetOption(
                    request.0,
                    WINHTTP_OPTION_DISABLE_FEATURE,
                    (&disabled as *const u32).cast(),
                    4,
                ))?;
                let mut headers = match content {
                    Content::Image => "Accept: image/jpeg, image/png\r\n",
                    Content::Html => "Accept: text/html\r\n",
                    Content::Json => "Accept: application/json\r\n",
                }
                .to_owned();
                let bytes = if let Some((kind, bytes)) = upload {
                    headers.push_str("Content-Type: ");
                    headers.push_str(kind);
                    headers.push_str("\r\n");
                    bytes
                } else {
                    &[]
                };
                let headers = wide(&headers);
                let length = bytes.len() as u32;
                check(WinHttpSendRequest(
                    request.0,
                    headers.as_ptr(),
                    headers.len() as u32 - 1,
                    if bytes.is_empty() {
                        ptr::null()
                    } else {
                        bytes.as_ptr().cast()
                    },
                    length,
                    length,
                    0,
                ))?;
                check(WinHttpReceiveResponse(request.0, ptr::null_mut()))?;
                if cancelled() {
                    return Err("Lyrics search cancelled".into());
                }
                let mut status = 0_u32;
                let mut length = 4;
                check(WinHttpQueryHeaders(
                    request.0,
                    WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                    ptr::null(),
                    (&mut status as *mut u32).cast(),
                    &mut length,
                    ptr::null_mut(),
                ))?;
                if status == 404 {
                    return Ok(None);
                }
                if content == Content::Image && matches!(status, 301 | 302 | 303 | 307 | 308) {
                    let location = header(request.0, WINHTTP_QUERY_LOCATION);
                    return Ok(Some(ArtworkHttpResponse::Redirect(location)));
                }
                if status == 429 || status == 503 {
                    use rand::Rng;
                    let delay = retry_after(&header(request.0, WINHTTP_QUERY_RETRY_AFTER));
                    let jitter = rand::rng().random_range(1..=(delay / 4).max(1));
                    self.next = Instant::now()
                        .checked_add(Duration::from_secs(delay.saturating_add(jitter)));
                    self.blocked = self.next.is_none();
                    return Err(format!(
                        "{} is busy (HTTP {status}). Retry in {} seconds.",
                        self.host,
                        delay.saturating_add(jitter)
                    ));
                }
                if status != 200 {
                    return Err(format!(
                        "Lyrics service unavailable (HTTP {status}). Try again later."
                    ));
                }
                let mime = header(request.0, WINHTTP_QUERY_CONTENT_TYPE).to_ascii_lowercase();
                let expected = match content {
                    Content::Image => mime.starts_with("image/"),
                    Content::Html => mime.starts_with("text/html"),
                    Content::Json => mime.contains("application/json"),
                };
                if !expected {
                    return Err("Online service returned an unexpected response".into());
                }
                let mut body = Vec::new();
                loop {
                    if cancelled() {
                        return Err("Lyrics search cancelled".into());
                    }
                    if start.elapsed() > Duration::from_millis(receive_timeout as u64 + 11_000) {
                        return Err("Lyrics request timed out. Try again.".into());
                    }
                    let mut buffer = [0_u8; 8192];
                    let mut read = 0;
                    check(WinHttpReadData(
                        request.0,
                        buffer.as_mut_ptr().cast(),
                        buffer.len() as u32,
                        &mut read,
                    ))?;
                    if read == 0 {
                        break;
                    }
                    if body.len() + read as usize > MAX_BYTES {
                        return Err("Lyrics response is too large".into());
                    }
                    body.extend_from_slice(&buffer[..read as usize]);
                }
                Ok(Some(ArtworkHttpResponse::Bytes(body)))
            }
        }
    }
    #[test]
    fn respects_numeric_and_http_date_retry_after() {
        assert_eq!(retry_after("120"), 120);
        assert!(retry_after("Thu, 01 Jan 2099 00:00:00 GMT") > 86400);
    }
}
#[cfg(not(windows))]
mod platform {
    use super::ArtworkHttpResponse;
    pub struct Client;
    impl Client {
        pub fn new(_: &str) -> Self {
            Self
        }

        pub fn get(&mut self, _: &str, _: &impl Fn() -> bool) -> Result<Option<Vec<u8>>, String> {
            Err("Online lyrics require Windows".into())
        }

        pub fn artwork_image(
            &mut self,
            _: &str,
            _: &impl Fn() -> bool,
        ) -> Result<Option<ArtworkHttpResponse>, String> {
            Err("Online artwork requires Windows".into())
        }

        pub fn artwork_page(
            &mut self,
            _: &str,
            _: &impl Fn() -> bool,
        ) -> Result<Option<Vec<u8>>, String> {
            Err("Online artwork requires Windows".into())
        }

        pub fn post_json(&mut self, _: &str, _: &str, _: &[u8]) -> Result<Vec<u8>, String> {
            Err("Online recognition requires Windows.".into())
        }

        pub fn wait_for_cover_retry(&self, _: super::Duration, _: &impl Fn() -> bool) -> bool {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn query() -> Query {
        Query {
            title: "A Song (Live)".into(),
            artist: "An Artist".into(),
            album: "Album".into(),
            duration: 180,
        }
    }
    fn record(title: &str, duration: f64, timed: bool) -> Record {
        Record {
            track_name: title.into(),
            artist_name: "An Artist".into(),
            duration,
            synced_lyrics: timed
                .then(|| "[00:01.00]Original test words\n[00:04.00]Next test line".into()),
            plain_lyrics: Some("Original test words".into()),
            ..Default::default()
        }
    }
    #[test]
    fn lyricsfile_word_times_override_legacy_lines_and_invalid_yaml_falls_back() {
        let mut record = record("A Song (Live)", 180.0, true);
        record.lyricsfile = Some(
            r#"
version: '1.0'
lines:
  - text: "باران و ماه"
    start_ms: 1000
    end_ms: 3700
    words:
      - {text: 'باران ', start_ms: 1215}
      - {text: 'و ', start_ms: 2370}
      - {text: 'ماه', start_ms: 3020}
"#
            .into(),
        );
        let parsed = record.parsed(false);
        let (words, estimated) = parsed.lines[0].wall_words(4.0);
        assert!(!estimated);
        assert_eq!(parsed.lines[0].text, "باران و ماه");
        assert!((words[0].time - 1.215).abs() < 0.001);
        assert!((words[2].time - 3.020).abs() < 0.001);
        assert!(words[0].accent.is_some() && words[2].accent.is_some());
        record.lyricsfile = Some("version: ['unsupported']".into());
        assert_eq!(record.parsed(false).lines[0].text, "Original test words");
    }
    #[test]
    fn matches_version_duration_and_prefers_timed() {
        let records = vec![
            record("A Song", 180.0, true),
            record("A Song (Live)", 195.0, true),
            record("A Song (Live)", 180.0, false),
            record("A Song (Live)", 181.0, true),
        ];
        let result = best_match(records, &query()).unwrap();
        assert!(result.timed());
        assert_eq!(result.duration, 181.0);
        assert!(result.parsed(false).synced);
    }
    #[test]
    fn rejects_ambiguous_artist_and_normalizes_persian() {
        let mut q = query();
        q.artist.clear();
        let a = record("A Song (Live)", 180.0, true);
        let mut b = a.clone();
        b.artist_name = "Someone Else".into();
        assert!(best_match(vec![a, b], &q).is_none());
        assert_eq!(normalize("كي می‌آيي؟"), normalize("کی می آیی"));
        assert_eq!(clean("Title [ MusicViral.ir ]"), "Title");
        assert_eq!(clean("Title [MusicViral.ir]"), "Title");
    }
    #[test]
    fn url_encoding_cannot_inject_query_parameters() {
        assert_eq!(encode("A&B +/"), "A%26B%20%2B%2F");
        assert_eq!(encode("سلام"), "%D8%B3%D9%84%D8%A7%D9%85");
    }

    #[test]
    fn query_keeps_artist_separate_and_discards_parenthetical_metadata() {
        let query = Query::from_media(
            "محسن چاوشی — کجایی (اجرای زنده (نسخه دوم))",
            "محسن چاوشی (خواننده)",
            "آلبوم (ریمستر)",
            235.0,
            Path::new("track.mp3"),
        )
        .unwrap();
        assert_eq!(query.title, "کجایی");
        assert_eq!(query.artist, "محسن چاوشی");
        assert_eq!(query.album, "آلبوم");
        assert_eq!(lyrics_land_keys(&query)[0], "v3:محسنچاوشی|کجایی");
        assert_eq!(
            song_title("Get Lucky （Radio Edit） — Daft Punk", "Daft Punk"),
            "Get Lucky"
        );
        assert_eq!(
            song_title("The Daft Punk Tribute", "Daft Punk"),
            "The Daft Punk Tribute"
        );
    }

    #[test]
    fn raft_keeps_collaborators_in_artist_and_removes_them_from_title() {
        let path = Path::new("upload.mp3");
        let mut track = crate::model::Track::new(path.into());
        track.title = "Matin Fattahi x NoTsH - RAFT (Official Visualizer)".into();
        track.artist = "Matin Fattahi, NoTsH".into();
        assert_eq!(track.display_title(), "RAFT");
        let query = Query::from_media(&track.title, &track.artist, "", 192.0, path).unwrap();
        assert_eq!(query.title, "RAFT");
        assert_eq!(query.artist, "Matin Fattahi, NoTsH");
        assert_eq!(lyrics_land_keys(&query)[0], "v3:matinfattahinotsh|raft");
        assert!(artist_matches("Matin Fattahi x NoTsH", &query.artist));
        track.title = "RAFT (Part II)".into();
        assert_eq!(track.display_title(), "RAFT (Part II)");
    }

    #[test]
    fn dash_prefix_is_removed_even_when_it_is_not_the_artist() {
        let path = Path::new("Upload Channel - RAFT.mp3");
        let mut track = crate::model::Track::new(path.into());
        track.title = "Upload Channel - RAFT (Official Visualizer)".into();
        track.artist = "Matin Fattahi, NoTsH".into();
        assert_eq!(track.display_title(), "RAFT");
        let query = Query::from_media(&track.title, &track.artist, "", 192.0, path).unwrap();
        assert_eq!(query.title, "RAFT");
        assert_eq!(query.artist, "Matin Fattahi, NoTsH");
        let query = Query::from_media(&track.title, "", "", 192.0, path).unwrap();
        assert_eq!(query.title, "RAFT");
        assert!(query.artist.is_empty());
        assert_eq!(
            song_title("Upload Channel — Re-Entry - Part II", ""),
            "Re-Entry - Part II"
        );
        assert_eq!(song_title("Re-Entry", ""), "Re-Entry");
        assert_eq!(
            song_title("Matin Fattahi x NoTsH - RAFT", "Matin Fattahi"),
            "RAFT"
        );
    }
    #[test]
    fn lyrics_land_preserves_persian_keys_and_tries_lead_artist() {
        let mut q = query();
        q.artist = "محسن چاوشی feat. علی".into();
        q.title = "کجایی (Live) | MusicFa".into();
        let keys = lyrics_land_keys(&q);
        assert_eq!(keys[0], "v3:محسنچاوشیfeatعلی|کجایی");
        assert_eq!(keys[1], "v3:محسنچاوشی|کجایی");
        assert!(keys.contains(&"v3:محسنچاوشی|کجاییlivemusicfa".into()));
    }

    #[test]
    fn lyrics_land_rejects_wrong_recording_then_handles_proxy_response() {
        let q = query();
        let mut paths = Vec::new();
        let result = fetch_lyrics_land(
            &q,
            |path| {
                paths.push(path.to_owned());
                let body = if path.starts_with("/lyrics?") {
                    r#"{"lrc":"[00:02.00]Wrong version","duration":195}"#
                } else {
                    r#"{"status":"found","lrc":"[00:02.00]<00:02.00>Word <00:02.50>cues","duration":180}"#
                };
                Ok(Some(body.as_bytes().to_vec()))
            },
            &|| false,
        )
        .unwrap()
        .unwrap()
        .parsed(false);
        assert_eq!(paths[0], "/lyrics?key=v3%3Aanartist%7Casong");
        assert_eq!(paths.last().unwrap(), &q.lyrics_land_proxy_path());
        assert_eq!(result.source, "LRCLIB");
        assert!(result.has_word_cues());

        for (status, success) in [("not_found", true), ("error", false)] {
            let result = fetch_lyrics_land(
                &q,
                |path| {
                    Ok(path
                        .starts_with("/lrclib?")
                        .then(|| format!(r#"{{"status":"{status}"}}"#).into_bytes()))
                },
                &|| false,
            );
            assert_eq!(result.is_ok(), success);
            assert!(result.ok().flatten().is_none());
        }
    }
    #[test]
    fn cache_survives_restart_and_verifies_full_query() {
        let root =
            std::env::temp_dir().join(format!("luma-lyrics-test-{}-{}", std::process::id(), now()));
        let q = query();
        write_cache(&root, &q, Some(record("A Song (Live)", 180.0, true)));
        assert!(read_cache(&root, &q).flatten().unwrap().timed());
        let mut invalid = q.clone();
        invalid.artist = "Another Artist".into();
        std::fs::copy(cache_path(&root, &q), cache_path(&root, &invalid)).unwrap();
        assert!(read_cache(&root, &invalid).is_none());
        write_cache(&root, &q, None);
        assert!(read_cache(&root, &q).unwrap().is_none());
        for entry in std::fs::read_dir(&root).unwrap().flatten() {
            std::fs::remove_file(entry.path()).unwrap();
        }
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    #[ignore = "uses the real Lyrics Land HTTPS API; no lyrics are printed"]
    fn live_https_lookup_returns_synced_lyrics() {
        let mut client = platform::Client::new(LYRICS_LAND_HOST);
        for (title, artist, album, duration, source) in [
            ("Pooste Shir", "Ebi", "", 192, "Lyrics Land"),
            (
                "Get Lucky",
                "Daft Punk",
                "Random Access Memories",
                369,
                "LRCLIB",
            ),
        ] {
            let query = Query {
                title: title.into(),
                artist: artist.into(),
                album: album.into(),
                duration,
            };
            let parsed = fetch_lyrics_land(&query, |path| client.get(path, &|| false), &|| false)
                .unwrap()
                .unwrap()
                .parsed(false);
            assert!(parsed.synced, "{title}");
            assert!(parsed.lines.len() > 5, "{title}");
            assert_eq!(parsed.source, source, "{title}");
            eprintln!("{title}: {} timed lines from {source}", parsed.lines.len());
        }
    }
    #[test]
    #[ignore = "uses the real LRCLIB HTTPS API; no lyrics are printed"]
    fn live_https_lookup_returns_word_cues() {
        let q = Query {
            title: "Blinding Lights".into(),
            artist: "The Weeknd".into(),
            album: String::new(),
            duration: 200,
        };
        let record = fetch_lrclib(&mut platform::Client::new(LRCLIB_HOST), &q, &|| false)
            .unwrap()
            .unwrap();
        let parsed = record.parsed(false);
        assert!(parsed.has_word_cues());
        assert!(parsed.lines.iter().enumerate().any(|(index, line)| {
            let end = parsed.lines.get(index + 1).map_or(200.0, |next| next.time);
            let (words, estimated) = line.wall_words(end);
            words.len() >= 3 && !estimated
        }));
    }
    #[test]
    fn latest_request_wins_and_cancel_discards_cached_result() {
        let root =
            std::env::temp_dir().join(format!("luma-lookup-test-{}-{}", std::process::id(), now()));
        let a = query();
        let mut b = a.clone();
        b.title = "Second Song".into();
        write_cache(&root, &a, Some(record("A Song (Live)", 180.0, true)));
        write_cache(&root, &b, Some(record("Second Song", 180.0, true)));
        let lookup = Lookup::start(root.clone(), || {});
        lookup.request(a, false);
        lookup.cancel();
        let token = lookup.request(b, false);
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(reply) = lookup.take() {
                assert_eq!(reply.token, token);
                assert!(reply.lyrics.unwrap().synced);
                break;
            }
            assert!(Instant::now() < deadline, "cached lookup did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
        lookup.cancel();
        assert!(lookup.take().is_none());
        drop(lookup);
        for entry in std::fs::read_dir(&root).unwrap().flatten() {
            std::fs::remove_file(entry.path()).unwrap();
        }
        std::fs::remove_dir(root).unwrap();
    }
}
