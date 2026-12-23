use crate::{
    model::{Track, artist_parts, normalize_metadata},
    online_lyrics::{ArtworkHttpResponse, LyricsClient, encode},
};
use serde::Deserialize;
use std::{
    collections::HashSet,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::{
        LazyLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

const ARCHIVE: &str = "https://coverartarchive.org";
const FARSI_CHART: &str = "farsichart.com";
const AUDIO_DB: &str = "www.theaudiodb.com";
const ONLY_HITS: &str = "onlyhitsradio.net";
const SONGLINK: &str = "song.link";
const MAX_IMAGE_BYTES: u64 = 2_000_000;
const CACHE_ENTRIES: usize = 96;
static TEMP_ID: AtomicU64 = AtomicU64::new(0);

fn musicbrainz_quote(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn clean_cover_name(value: &str) -> String {
    static SOURCE_SUFFIX: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)\s*(?:\[from\s+[^\]]+\]|\[(?:official\s+)?(?:audio|music video|lyrics|visualizer)\]|(?:[~|\[(-]\s*|\s+)(?:https?://)?[a-z0-9-]+(?:\.[a-z0-9-]+)*\.(?:com|net|org|ir)\b[^\s]*)\s*$").unwrap()
    });
    static FEATURE_SUFFIX: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)\s*\((?:feat(?:uring)?|ft)\.?\s+[^()]+\)\s*$").unwrap()
    });
    let value = SOURCE_SUFFIX.replace(value, "");
    let value = FEATURE_SUFFIX.replace(&value, "");
    value
        .replace('_', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct CoverQuery {
    title: String,
    artist: String,
    album: String,
}

impl CoverQuery {
    pub(crate) fn for_track(track: &Track) -> Option<Self> {
        static FILE_CREDIT: LazyLock<regex::Regex> = LazyLock::new(|| {
            regex::Regex::new(r"^(.+?)\s{2,}([\p{L}][\p{L}\p{N} .'&-]*)$").unwrap()
        });
        let bound = |text: &str| {
            text.trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(180)
                .collect::<String>()
        };
        let display_title = track.display_title();
        let mut artist = bound(&track.artist);
        if matches!(
            normalize_metadata(&artist).as_str(),
            "" | "localaudio" | "localvideo" | "unknown" | "unknownartist"
        ) {
            artist.clear();
        }
        let mut title = display_title.as_str();
        if artist.is_empty()
            && let Some(parts) = FILE_CREDIT.captures(&display_title)
            && normalize_metadata(&parts[1])
                .chars()
                .any(|c| c.is_numeric())
        {
            title = parts.get(1)?.as_str();
            artist = bound(&parts[2]);
        }
        let title = bound(&clean_cover_name(title));
        if normalize_metadata(&title).is_empty() {
            return None;
        }
        Some(Self {
            title,
            artist,
            album: bound(&clean_cover_name(&track.album)),
        })
    }

    fn search_path(&self, with_album: bool) -> String {
        let artist = artist_parts(&self.artist).next().unwrap_or(&self.artist);
        let mut expression = format!("recording:\"{}\"", musicbrainz_quote(&self.title));
        if !artist.is_empty() {
            expression.push_str(&format!(" AND artist:\"{}\"", musicbrainz_quote(artist)));
        }
        if with_album {
            expression.push_str(&format!(
                " AND release:\"{}\"",
                musicbrainz_quote(&self.album)
            ));
        }
        format!(
            "/ws/2/recording?query={}&limit={}&fmt=json",
            encode(&expression),
            if artist.is_empty() { 50 } else { 16 }
        )
    }
}

#[derive(Clone, Copy)]
pub(crate) enum CoverSource {
    FarsiChart,
    AudioDb,
    OnlyHits,
    MusicBrainz,
    Songlink,
}

impl CoverSource {
    pub(crate) const ALL: [Self; 5] = [
        Self::FarsiChart,
        Self::AudioDb,
        Self::OnlyHits,
        Self::MusicBrainz,
        Self::Songlink,
    ];

    fn host(self) -> &'static str {
        match self {
            Self::FarsiChart => FARSI_CHART,
            Self::AudioDb => AUDIO_DB,
            Self::OnlyHits => ONLY_HITS,
            Self::MusicBrainz => "musicbrainz.org",
            Self::Songlink => SONGLINK,
        }
    }
}

pub(crate) struct CoverSearch {
    source: CoverSource,
    client: LyricsClient,
}

impl CoverSearch {
    pub(crate) fn new(source: CoverSource) -> Self {
        Self {
            source,
            client: LyricsClient::new(source.host()),
        }
    }

    pub(crate) fn download(
        &mut self,
        query: &CoverQuery,
        art_track: Option<&str>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Option<Vec<u8>>, String> {
        match self.source {
            CoverSource::FarsiChart => Ok(self.farsi_cover(query, cancelled)),
            CoverSource::AudioDb => Ok(self.audio_db_cover(query, cancelled)),
            CoverSource::OnlyHits => self.only_hits_cover(query, cancelled),
            CoverSource::MusicBrainz => self.musicbrainz_cover(query, cancelled),
            CoverSource::Songlink => match art_track {
                Some(id) => self.songlink_cover(query, id, cancelled),
                None => Ok(None),
            },
        }
    }

    fn songlink_cover(
        &mut self,
        query: &CoverQuery,
        id: &str,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Option<Vec<u8>>, String> {
        let Some(page) = self.client.artwork_page(&format!("/y/{id}"), cancelled)? else {
            return Ok(None);
        };
        let Some(url) = std::str::from_utf8(&page)
            .ok()
            .and_then(|html| songlink_cover_url(query, id, html))
        else {
            return Ok(None);
        };
        if url.starts_with("https://yt3.googleusercontent.com/") && url.contains("=w120-h120-") {
            let large = url.replacen("=w120-h120-", "=w512-h512-", 1);
            if let Ok(Some(image)) = fetch_cover(&large, cancelled) {
                return Ok(Some(image));
            }
        }
        fetch_cover(&url, cancelled)
    }

    fn only_hits_cover(
        &mut self,
        query: &CoverQuery,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Option<Vec<u8>>, String> {
        let Some(artist) = artist_parts(&query.artist).next() else {
            return Ok(None);
        };
        let slug = encode(
            &artist
                .split_whitespace()
                .collect::<Vec<_>>()
                .join("-")
                .to_lowercase(),
        );
        let Some(page) = self
            .client
            .artwork_page(&format!("/en/music/artist/{slug}"), cancelled)?
        else {
            return Ok(None);
        };
        let Some(path) = std::str::from_utf8(&page)
            .ok()
            .and_then(|html| only_hits_track_path(query, artist, html))
        else {
            return Ok(None);
        };
        let Some(page) = self.client.artwork_page(&path, cancelled)? else {
            return Ok(None);
        };
        let image = std::str::from_utf8(&page)
            .ok()
            .and_then(|html| only_hits_image(query, artist, html));
        match image.as_deref() {
            Some(url) => fetch_cover(url, cancelled),
            None => Ok(None),
        }
    }

    fn farsi_cover(
        &mut self,
        query: &CoverQuery,
        cancelled: &impl Fn() -> bool,
    ) -> Option<Vec<u8>> {
        let direct = artist_parts(&query.artist).next().map(|artist| {
            let slug = [artist, &query.title]
                .into_iter()
                .flat_map(|part| part.split(|c: char| !c.is_alphanumeric()))
                .filter(|word| !word.is_empty())
                .collect::<Vec<_>>()
                .join("-")
                .to_lowercase();
            format!("/songs/{}", encode(&slug))
        });
        if let Some(path) = direct.as_deref()
            && let Some(url) = self.farsi_song_cover(query, path, cancelled)
            && let Some(image) = download_cover(&url, cancelled)
        {
            return Some(image);
        }

        let search = format!("/search?q={}", encode(&query.title));
        let page = self
            .client
            .artwork_page(&search, cancelled)
            .ok()
            .flatten()?;
        let html = std::str::from_utf8(&page).ok()?;
        let mut matched = None;
        for path in farsi_search_paths(query, html) {
            if direct.as_deref() == Some(path) {
                continue;
            }
            if let Some(url) = self.farsi_song_cover(query, path, cancelled) {
                if matched.is_some() && query.artist.is_empty() {
                    return None;
                }
                matched = Some(url);
                if !query.artist.is_empty() {
                    break;
                }
            }
        }
        download_cover(&matched?, cancelled)
    }

    fn farsi_song_cover(
        &mut self,
        query: &CoverQuery,
        path: &str,
        cancelled: &impl Fn() -> bool,
    ) -> Option<String> {
        let page = self.client.artwork_page(path, cancelled).ok().flatten()?;
        farsi_cover_url(query, std::str::from_utf8(&page).ok()?)
    }

    fn audio_db_cover(
        &mut self,
        query: &CoverQuery,
        cancelled: &impl Fn() -> bool,
    ) -> Option<Vec<u8>> {
        let artist = artist_parts(&query.artist).next()?;
        if !query.album.is_empty() {
            let path = format!(
                "/api/v1/json/123/searchalbum.php?s={}&a={}",
                encode(artist),
                encode(&query.album)
            );
            if let Some(image) = self.audio_db_album(&path, artist, &query.album, cancelled) {
                return Some(image);
            }
        }
        let path = format!(
            "/api/v1/json/123/searchtrack.php?s={}&t={}",
            encode(artist),
            encode(&query.title)
        );
        let response = self.client.get(&path, cancelled).ok().flatten()?;
        let tracks: AudioDbTracks = serde_json::from_slice(&response).ok()?;
        let track = tracks.track?.into_iter().find(|track| {
            normalize_metadata(&clean_cover_name(&track.title)) == normalize_metadata(&query.title)
                && normalize_metadata(&track.artist) == normalize_metadata(artist)
                && (query.album.is_empty()
                    || normalize_metadata(&track.album) == normalize_metadata(&query.album))
        })?;
        let album_id = track.album_id.parse::<u64>().ok()?;
        let path = format!("/api/v1/json/123/album.php?m={album_id}");
        self.audio_db_album(&path, artist, &track.album, cancelled)
    }

    fn audio_db_album(
        &mut self,
        path: &str,
        artist: &str,
        title: &str,
        cancelled: &impl Fn() -> bool,
    ) -> Option<Vec<u8>> {
        let response = self.client.get(path, cancelled).ok().flatten()?;
        let albums: AudioDbAlbums = serde_json::from_slice(&response).ok()?;
        let url = albums.album?.into_iter().find_map(|album| {
            (normalize_metadata(&album.title) == normalize_metadata(title)
                && normalize_metadata(&album.artist) == normalize_metadata(artist))
            .then_some(album.image)
            .flatten()
        })?;
        download_cover(&url, cancelled)
    }

    fn musicbrainz_cover(
        &mut self,
        query: &CoverQuery,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Option<Vec<u8>>, String> {
        let searches: &[bool] = if query.album.is_empty() {
            &[false]
        } else if query.artist.is_empty() {
            &[true]
        } else {
            &[true, false]
        };
        let mut tried = HashSet::new();
        let mut failure = None;
        for &with_album in searches {
            let path = query.search_path(with_album);
            let response = self.musicbrainz_request(&path, cancelled);
            let data = match response {
                Ok(Some(data)) => data,
                Ok(None) => continue,
                Err(error) => {
                    if !cancelled() {
                        cover_diagnostic(&format!("MusicBrainz: {error}"));
                    }
                    failure = Some(error);
                    continue;
                }
            };
            let Ok(search) = serde_json::from_slice::<SearchResult>(&data) else {
                cover_diagnostic("MusicBrainz returned unreadable recording data");
                continue;
            };
            for path in cover_candidates(query, search).into_iter().take(6) {
                if tried.insert(path.clone()) {
                    if cancelled() {
                        return Ok(None);
                    }
                    match fetch_cover(&format!("{ARCHIVE}{path}"), cancelled) {
                        Ok(Some(image)) => return Ok(Some(image)),
                        Ok(None) => {}
                        Err(error) => {
                            cover_diagnostic(&error);
                            failure = Some(error);
                        }
                    }
                }
            }
        }
        if cancelled() {
            return Ok(None);
        }
        match self.musicbrainz_album(query, cancelled) {
            Ok(None) => failure.map_or(Ok(None), Err),
            result => result,
        }
    }

    fn musicbrainz_album(
        &mut self,
        query: &CoverQuery,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Option<Vec<u8>>, String> {
        let Some(artist) = artist_parts(&query.artist)
            .next()
            .filter(|_| !query.album.is_empty())
        else {
            return Ok(None);
        };
        let expression = format!(
            "releasegroup:\"{}\" AND artist:\"{}\"",
            musicbrainz_quote(&query.album),
            musicbrainz_quote(artist)
        );
        let path = format!(
            "/ws/2/release-group?query={}&limit=8&fmt=json",
            encode(&expression)
        );
        let Some(bytes) = self.musicbrainz_request(&path, cancelled)? else {
            return Ok(None);
        };
        let Ok(results) = serde_json::from_slice::<ReleaseGroups>(&bytes) else {
            return Ok(None);
        };
        let mut matched = matching_release_groups(query, artist, &results);
        let Some(id) = matched.next() else {
            return Ok(None);
        };
        if matched.next().is_some() {
            return Ok(None);
        }
        fetch_cover(
            &format!("{ARCHIVE}/release-group/{id}/front-500"),
            cancelled,
        )
    }

    fn musicbrainz_request(
        &mut self,
        path: &str,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Option<Vec<u8>>, String> {
        let mut response = self.client.get(path, cancelled);
        for _ in 0..2 {
            if response.is_ok()
                || !self
                    .client
                    .wait_for_cover_retry(Duration::from_secs(8), cancelled)
            {
                break;
            }
            response = self.client.get(path, cancelled);
        }
        response
    }
}

pub(crate) struct CoverLookup {
    root: Option<PathBuf>,
}

impl CoverLookup {
    pub(crate) fn new() -> Self {
        let root = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|path| path.join("Luma/cover-cache"));
        Self { root }
    }

    pub(crate) fn cached(&self, query: &CoverQuery) -> Option<Vec<u8>> {
        let path = self.path(query)?;
        if fs::metadata(&path).ok()?.len() > MAX_IMAGE_BYTES {
            return None;
        }
        fs::read(path).ok()
    }

    pub(crate) fn save(&self, query: &CoverQuery, jpeg: &[u8]) {
        let Some(path) = self.path(query) else { return };
        let Some(root) = path.parent() else { return };
        if fs::create_dir_all(root).is_err() || jpeg.len() as u64 > MAX_IMAGE_BYTES {
            return;
        }
        let temporary = path.with_extension(format!(
            "{}-{}.tmp",
            std::process::id(),
            TEMP_ID.fetch_add(1, Ordering::Relaxed)
        ));
        if fs::write(&temporary, jpeg).is_ok() && fs::rename(&temporary, &path).is_err() {
            let _ = fs::remove_file(temporary);
        }
        prune_cache(root);
    }

    fn path(&self, query: &CoverQuery) -> Option<PathBuf> {
        let mut hash = DefaultHasher::new();
        query.hash(&mut hash);
        Some(
            self.root
                .as_ref()?
                .join(format!("{:016x}.jpg", hash.finish())),
        )
    }
}

fn only_hits_title(query: &CoverQuery, title: &str) -> bool {
    if query.title.chars().any(char::is_alphabetic) {
        normalize_metadata(&clean_cover_name(title)) == normalize_metadata(&query.title)
    } else {
        title.trim() == query.title
    }
}

pub(crate) fn art_track_id<'a>(url: &'a str, description: &str) -> Option<&'a str> {
    if !description
        .lines()
        .any(|line| line.trim().starts_with("Provided to YouTube by "))
        || !description
            .lines()
            .any(|line| line.trim() == "Auto-generated by YouTube.")
    {
        return None;
    }
    let url = url.trim();
    let id = [
        "https://www.youtube.com/watch?v=",
        "https://music.youtube.com/watch?v=",
        "https://youtu.be/",
    ]
    .into_iter()
    .find_map(|prefix| url.strip_prefix(prefix))?;
    let id = id.split(['&', '?', '#']).next()?;
    (id.len() == 11
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')))
    .then_some(id)
}

fn songlink_cover_url(query: &CoverQuery, id: &str, html: &str) -> Option<String> {
    static META: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"<meta\s+property="og:(title|url|image)"\s+content="([^"]+)""#).unwrap()
    });
    let mut title = None;
    let mut url = None;
    let mut image = None;
    for field in META.captures_iter(html) {
        let value = field.get(2)?.as_str();
        match &field[1] {
            "title" => title = Some(value),
            "url" => url = Some(value),
            "image" => image = Some(value),
            _ => {}
        }
    }
    if url?.strip_prefix("https://song.link/y/") != Some(id) {
        return None;
    }
    let title = title?
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    let (page_title, page_artist) = title.rsplit_once(" by ")?;
    let page_artist = normalize_metadata(page_artist);
    if !only_hits_title(query, page_title)
        || !artist_parts(&query.artist).any(|artist| normalize_metadata(artist) == page_artist)
    {
        return None;
    }
    let image = image?.replace("&amp;", "&");
    let (host, _) = cover_url(&image)?;
    matches!(host, "yt3.googleusercontent.com" | "i.scdn.co").then_some(image)
}

fn only_hits_track_path(query: &CoverQuery, artist: &str, html: &str) -> Option<String> {
    let group = music_schema(html).find(|record| {
        record["@type"] == "MusicGroup"
            && record["name"]
                .as_str()
                .is_some_and(|name| normalize_metadata(name) == normalize_metadata(artist))
    })?;
    let mut tracks = group["track"].as_array()?.iter().filter(|track| {
        track["@type"] == "MusicRecording"
            && track["name"]
                .as_str()
                .is_some_and(|title| only_hits_title(query, title))
    });
    let url = tracks.next()?["url"].as_str()?;
    let id = url.strip_prefix("https://onlyhitsradio.net/en/music/track/")?;
    if tracks.next().is_some() || id.len() != 12 || !id.bytes().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(format!("/en/music/track/{id}"))
}

fn only_hits_image(query: &CoverQuery, artist: &str, html: &str) -> Option<String> {
    let recording = music_schema(html).find(|record| {
        record["@type"] == "MusicRecording"
            && record["name"]
                .as_str()
                .is_some_and(|title| only_hits_title(query, title))
            && record["byArtist"].as_array().is_some_and(|credits| {
                credits.iter().any(|credit| {
                    credit["name"]
                        .as_str()
                        .is_some_and(|name| normalize_metadata(name) == normalize_metadata(artist))
                })
            })
    })?;
    let image = recording["image"]
        .as_str()?
        .strip_prefix("https://onlyhitsradio.net/cdn/")?;
    cover_url(image)?;
    Some(image.to_owned())
}

fn music_schema(html: &str) -> impl Iterator<Item = serde_json::Value> + '_ {
    static SCHEMA: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"(?s)<script type="application/ld\+json">\s*(.*?)\s*</script>"#)
            .unwrap()
    });
    SCHEMA
        .captures_iter(html)
        .filter_map(|script| serde_json::from_str(&script[1]).ok())
}

fn farsi_cover_url(query: &CoverQuery, html: &str) -> Option<String> {
    let title = normalize_metadata(&query.title);
    static COVER: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#"<img class="sp-cover" src="([^"]+)""#).unwrap());
    let artist = normalize_metadata(artist_parts(&query.artist).next().unwrap_or_default());
    for record in music_schema(html) {
        if record["@type"] != "MusicRecording"
            || !["name", "alternateName"].iter().any(|field| {
                record[*field]
                    .as_str()
                    .is_some_and(|name| normalize_metadata(name) == title)
            })
        {
            continue;
        }
        let credits = &record["byArtist"];
        let credits = credits
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_else(|| std::slice::from_ref(credits));
        if !artist.is_empty()
            && !credits.iter().any(|credit| {
                ["name", "alternateName"].iter().any(|field| {
                    credit[*field]
                        .as_str()
                        .is_some_and(|name| normalize_metadata(name) == artist)
                })
            })
        {
            continue;
        }
        if let Some(url) = COVER
            .captures(html)
            .and_then(|capture| capture.get(1))
            .map(|url| url.as_str())
            .filter(|url| cover_url(url).is_some())
        {
            return Some(url.to_owned());
        }
        if let Some(url) = record["image"].as_array().and_then(|images| {
            images
                .iter()
                .filter_map(|image| image.as_str())
                .find(|url| cover_url(url).is_some())
        }) {
            return Some(url.to_owned());
        }
    }
    None
}

fn farsi_search_paths<'a>(query: &CoverQuery, html: &'a str) -> Vec<&'a str> {
    static ROW: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"(?s)<a class="ss-row" href="(/songs/[a-zA-Z0-9%_-]+)"[^>]*>[^<]*(?:<img[^>]*>)?\s*<span class="ss-tx"><span class="ss-n"><bdi>([^<]+)</bdi>"#).unwrap()
    });
    let title = normalize_metadata(&query.title);
    let mut results: Vec<_> = ROW
        .captures_iter(html)
        .map(|row| {
            (
                normalize_metadata(&row[2]) != title,
                row.get(1).unwrap().as_str(),
            )
        })
        .collect();
    results.sort_by_key(|row| row.0);
    let exact = results.iter().take_while(|row| !row.0).count();
    if query.artist.is_empty() && exact > 1 {
        return Vec::new();
    }
    results.into_iter().take(3).map(|(_, path)| path).collect()
}

#[derive(Deserialize)]
struct AudioDbTracks {
    track: Option<Vec<AudioDbTrack>>,
}

#[derive(Deserialize)]
struct AudioDbTrack {
    #[serde(rename = "strTrack")]
    title: String,
    #[serde(rename = "strArtist")]
    artist: String,
    #[serde(rename = "strAlbum")]
    album: String,
    #[serde(rename = "idAlbum")]
    album_id: String,
}

#[derive(Deserialize)]
struct AudioDbAlbums {
    album: Option<Vec<AudioDbAlbum>>,
}

#[derive(Deserialize)]
struct AudioDbAlbum {
    #[serde(rename = "strAlbum")]
    title: String,
    #[serde(rename = "strArtist")]
    artist: String,
    #[serde(rename = "strAlbumThumb")]
    image: Option<String>,
}

fn prune_cache(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let mut files: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let metadata = entry.metadata().ok()?;
            (metadata.is_file() && path.extension().is_some_and(|ext| ext == "jpg"))
                .then(|| (metadata.modified().ok(), path))
        })
        .collect();
    files.sort_unstable_by_key(|(modified, _)| *modified);
    let excess = files.len().saturating_sub(CACHE_ENTRIES);
    for (_, path) in files.into_iter().take(excess) {
        let _ = fs::remove_file(path);
    }
}

#[derive(Deserialize)]
struct SearchResult {
    count: Option<usize>,
    recordings: Vec<Recording>,
}

#[derive(Deserialize)]
struct Recording {
    title: String,
    #[serde(rename = "artist-credit", default)]
    artists: Vec<Credit>,
    #[serde(default)]
    releases: Vec<Release>,
}

#[derive(Deserialize)]
struct Credit {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct ReleaseGroups {
    #[serde(rename = "release-groups")]
    groups: Vec<AlbumGroup>,
}

#[derive(Deserialize)]
struct AlbumGroup {
    id: String,
    title: String,
    #[serde(rename = "artist-credit", default)]
    artists: Vec<Credit>,
}

fn matching_release_groups<'a>(
    query: &CoverQuery,
    artist: &str,
    results: &'a ReleaseGroups,
) -> impl Iterator<Item = &'a str> {
    let album = normalize_metadata(&query.album);
    let artist = normalize_metadata(artist);
    results.groups.iter().filter_map(move |group| {
        (normalize_metadata(&clean_cover_name(&group.title)) == album
            && group
                .artists
                .first()
                .is_some_and(|credit| normalize_metadata(&credit.name) == artist)
            && valid_mbid(&group.id))
        .then_some(group.id.as_str())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songlink_accepts_only_the_verified_art_track() {
        let query = CoverQuery::for_track(&Track::new("Gbnga - 2026.m4a".into())).unwrap();
        let id = "HC03NpSvxQM";
        let link = "https://www.youtube.com/watch?v=HC03NpSvxQM";
        let description =
            "Provided to YouTube by DistroKid\n2026 · Gbnga\nAuto-generated by YouTube.";
        assert_eq!(art_track_id(link, description), Some(id));
        assert!(art_track_id(link, "User-uploaded video").is_none());
        assert!(
            art_track_id(
                "https://www.youtube.com.example/watch?v=HC03NpSvxQM",
                description
            )
            .is_none()
        );
        let page = r#"<meta property="og:url" content="https://song.link/y/HC03NpSvxQM"/><meta property="og:title" content="2026 by Gbnga"/><meta property="og:image" content="https://yt3.googleusercontent.com/cover=w120-h120-l90-rj"/>"#;
        assert_eq!(
            songlink_cover_url(&query, id, page).as_deref(),
            Some("https://yt3.googleusercontent.com/cover=w120-h120-l90-rj")
        );
        assert!(songlink_cover_url(&query, "zzzzzzzzzzz", page).is_none());
        assert!(
            songlink_cover_url(
                &query,
                id,
                &page.replace("2026 by Gbnga", "2026 by Another artist")
            )
            .is_none()
        );
    }

    fn query() -> CoverQuery {
        CoverQuery {
            title: "Get Lucky".into(),
            artist: "Daft Punk".into(),
            album: "Random Access Memories".into(),
        }
    }

    #[test]
    fn artwork_query_uses_known_artist_and_prioritizes_matching_album() {
        let response = serde_json::from_value(serde_json::json!({
            "recordings": [
                {"title":"Get Lucky","artist-credit":[{"name":"Someone Else"}],
                 "releases":[{"id":"aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa","title":"Random Access Memories"}]},
                {"title":"Get Lucky","artist-credit":[{"name":"Daft Punk"}],
                 "releases":[
                    {"id":"bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb","title":"Singles","status":"Official"},
                    {"id":"cccccccc-cccc-cccc-cccc-cccccccccccc","title":"Random Access Memories","status":"Official",
                     "release-group":{"id":"dddddddd-dddd-dddd-dddd-dddddddddddd"}}
                 ]}
            ]
        })).unwrap();
        let paths = cover_candidates(&query(), response);
        assert_eq!(
            paths[0],
            "/release-group/dddddddd-dddd-dddd-dddd-dddddddddddd/front-500"
        );
        assert!(paths.iter().all(|path| !path.contains("aaaaaaaa")));
        assert!(
            query()
                .search_path(true)
                .contains("release%3A%22Random%20Access%20Memories%22")
        );
    }

    #[test]
    fn filename_title_can_match_a_cover_without_artist_tags() {
        let track = Track::new("آهنگ نمونه ~ TajMusics.com.mp3".into());
        let query = CoverQuery::for_track(&track).unwrap();
        assert_eq!(query.title, "آهنگ نمونه");
        assert!(query.artist.is_empty());
        assert!(!query.search_path(false).contains("artist"));

        let mut response = serde_json::json!({
            "count": 1,
            "recordings": [{
                "title": "آهنگ‌ نمونه",
                "artist-credit": [{"name": "خواننده"}],
                "releases": [{"id": "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa", "title": "آلبوم"}]
            }]
        });
        let paths = cover_candidates(&query, serde_json::from_value(response.clone()).unwrap());
        assert_eq!(
            paths,
            ["/release/aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa/front-500"]
        );

        let mut other = response["recordings"][0].clone();
        other["artist-credit"][0]["name"] = "اجرای دیگر".into();
        response["recordings"].as_array_mut().unwrap().push(other);
        response["count"] = 2.into();
        let paths = cover_candidates(&query, serde_json::from_value(response).unwrap());
        assert!(paths.is_empty());
    }

    #[test]
    fn farsi_catalog_checks_titles_before_taking_page_artwork() {
        let query = CoverQuery::for_track(&Track::new("پلوتم.mp3".into())).unwrap();
        let results = r#"<a class="ss-row" href="/songs/tm-bax-palootam" data-ss-opt><img class="ss-av" src="placeholder"><span class="ss-tx"><span class="ss-n"><bdi>Palootam</bdi></span></span></a>"#;
        assert_eq!(
            farsi_search_paths(&query, results),
            ["/songs/tm-bax-palootam"]
        );
        let page = r#"<script type="application/ld+json">{"@type":"MusicRecording","name":"Palootam","alternateName":"پلوتم","byArtist":{"name":"TM Bax"}}</script>
        <img class="sp-cover" src="https://assets.rjassets.com/static/mp3/test/cover-thumb.jpg">"#;
        let expected = "https://assets.rjassets.com/static/mp3/test/cover-thumb.jpg";
        assert_eq!(farsi_cover_url(&query, page).as_deref(), Some(expected));
        assert!(farsi_cover_url(&query, &page.replace("پلوتم", "عنوان دیگر")).is_none());
    }

    #[test]
    fn cover_query_uses_release_names_and_keeps_version_labels() {
        let track =
            Track::new("Justice - Flower In A Hurricane (feat. SZA) [from GTAVI].mp3".into());
        let query = CoverQuery::for_track(&track).unwrap();
        assert_eq!(query.title, "Flower In A Hurricane");
        assert_eq!(query.artist, "Justice");
        let track = Track::new("6.3   Xcho.mp3".into());
        let query = CoverQuery::for_track(&track).unwrap();
        assert_eq!((&*query.title, &*query.artist), ("6.3", "Xcho"));
        assert_eq!(clean_cover_name("Example (Slowed)"), "Example (Slowed)");
    }

    #[test]
    fn musicbrainz_album_matches_the_release_and_its_lead_artist() {
        let result = serde_json::from_value(serde_json::json!({
            "release-groups": [
                {"id":"aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa","title":"Random Access Memories",
                    "artist-credit":[{"name":"Someone Else"}]},
                {"id":"bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb","title":"Random Access Memories",
                    "artist-credit":[{"name":"Daft Punk"}]},
                {"id":"cccccccc-cccc-cccc-cccc-cccccccccccc","title":"Random Access Memories (Drumless Edition)",
                    "artist-credit":[{"name":"Daft Punk"}]}
            ]
        })).unwrap();
        let groups: Vec<_> = matching_release_groups(&query(), "Daft Punk", &result).collect();
        assert_eq!(groups, ["bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb"]);
    }

    #[test]
    fn only_hits_validates_the_track_title_and_artist() {
        let query = CoverQuery::for_track(&Track::new("Xcho - 6.3.mp3".into())).unwrap();
        let artist = r#"<script type="application/ld+json">{"@type":"MusicGroup","name":"Xcho","track":[{"@type":"MusicRecording","name":"6.3","url":"https://onlyhitsradio.net/en/music/track/DGA092463389"}]}</script>"#;
        assert_eq!(
            only_hits_track_path(&query, "Xcho", artist).as_deref(),
            Some("/en/music/track/DGA092463389")
        );
        assert!(only_hits_track_path(&query, "Xcho", &artist.replace("6.3", "63")).is_none());
        let track = r#"<script type="application/ld+json">{"@type":"MusicRecording","name":"6.3","byArtist":[{"name":"Xcho"}],"image":"https://onlyhitsradio.net/cdn/https://i.scdn.co/image/sample"}</script>"#;
        assert_eq!(
            only_hits_image(&query, "Xcho", track).as_deref(),
            Some("https://i.scdn.co/image/sample")
        );
        assert!(only_hits_image(&query, "Another artist", track).is_none());
    }

    #[test]
    fn artwork_redirects_stay_on_https_archive_hosts() {
        assert!(cover_url("https://dn721601.ca.archive.org/0/items/cover.jpg").is_some());
        assert!(cover_url("https://archive.org.example.com/image.jpg").is_none());
        assert!(cover_url("https://user@archive.org/image.jpg").is_none());
        assert!(cover_url("http://archive.org/image.jpg").is_none());
    }

    #[test]
    #[ignore = "uses MusicBrainz and Cover Art Archive over HTTPS"]
    fn live_cover_lookup_downloads_a_front_cover() {
        let bytes = CoverSource::ALL
            .into_iter()
            .find_map(|source| {
                CoverSearch::new(source)
                    .download(&query(), None, &|| false)
                    .ok()
                    .flatten()
            })
            .expect("front cover");
        let image = image::load_from_memory(&bytes).unwrap();
        assert!(image.width() >= 250 && image.height() >= 250);
        eprintln!(
            "Downloaded a {}×{} front cover.",
            image.width(),
            image.height()
        );
    }
}

#[derive(Deserialize)]
struct Release {
    id: String,
    title: String,
    status: Option<String>,
    #[serde(rename = "release-group")]
    group: Option<ReleaseGroup>,
}

#[derive(Deserialize)]
struct ReleaseGroup {
    id: String,
}

fn cover_candidates(query: &CoverQuery, search: SearchResult) -> Vec<String> {
    let title = normalize_metadata(&query.title);
    let album = normalize_metadata(&query.album);
    let artist = normalize_metadata(&query.artist);
    let artists: Vec<_> = artist_parts(&query.artist)
        .map(normalize_metadata)
        .collect();
    // A title-only match needs the full result set to check for other artists.
    if artist.is_empty()
        && search
            .count
            .is_some_and(|count| count > search.recordings.len())
    {
        return Vec::new();
    }
    let mut matched_artist = None;
    let mut releases = Vec::new();
    for recording in search
        .recordings
        .into_iter()
        .filter(|recording| normalize_metadata(&clean_cover_name(&recording.title)) == title)
    {
        let credits: Vec<_> = recording
            .artists
            .iter()
            .map(|credit| normalize_metadata(&credit.name))
            .collect();
        if artist.is_empty() {
            if credits.is_empty()
                || credits.iter().any(String::is_empty)
                || (!album.is_empty()
                    && !recording
                        .releases
                        .iter()
                        .any(|release| normalize_metadata(&release.title) == album))
            {
                continue;
            }
            if matched_artist
                .as_ref()
                .is_some_and(|matched| matched != &credits)
            {
                return Vec::new();
            }
            matched_artist = Some(credits);
            releases.extend(
                recording.releases.into_iter().filter(|release| {
                    album.is_empty() || normalize_metadata(&release.title) == album
                }),
            );
        } else if credits.contains(&artist)
            || (!artists.is_empty() && artists.iter().all(|artist| credits.contains(artist)))
            || artists
                .first()
                .is_some_and(|lead| credits.first() == Some(lead))
        {
            releases.extend(recording.releases);
        }
    }
    releases.sort_by_key(|release| {
        (
            !album.is_empty() && normalize_metadata(&release.title) != album,
            release.status.as_deref() != Some("Official"),
        )
    });
    let mut seen = HashSet::new();
    let mut paths = Vec::new();
    for release in releases {
        let group = release.group.as_ref().map(|value| value.id.as_str());
        for (kind, id) in [
            ("release-group", group),
            ("release", Some(release.id.as_str())),
        ] {
            if let Some(id) = id.filter(|id| valid_mbid(id)) {
                let path = format!("/{kind}/{id}/front-500");
                if seen.insert(path.clone()) {
                    paths.push(path);
                }
            }
        }
    }
    paths
}

fn valid_mbid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

fn cover_url(url: &str) -> Option<(&str, &str)> {
    let (host, rest) = url.strip_prefix("https://")?.split_once('/')?;
    if !host
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.'))
        || !(host == "coverartarchive.org"
            || host == "archive.org"
            || host.ends_with(".archive.org")
            || (host == "i.scdn.co" && rest.starts_with("image/"))
            || host == "yt3.googleusercontent.com"
            || (host == "assets.rjassets.com" && rest.starts_with("static/mp3/"))
            || (host == "r2.theaudiodb.com" && rest.starts_with("images/media/album/")))
        || rest.chars().any(|c| c.is_control() || c == '\\')
    {
        return None;
    }
    Some((host, rest))
}

fn download_cover(url: &str, cancelled: &impl Fn() -> bool) -> Option<Vec<u8>> {
    fetch_cover(url, cancelled)
        .map_err(|error| cover_diagnostic(&error))
        .ok()
        .flatten()
}

pub(crate) fn fetch_cover(
    url: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<Option<Vec<u8>>, String> {
    let mut url = url.to_owned();
    for _ in 0..4 {
        let Some((host, path)) = cover_url(&url) else {
            return Ok(None);
        };
        let Some(response) = LyricsClient::new(host)
            .artwork_image(&format!("/{path}"), cancelled)
            .map_err(|error| format!("Cover image from {host}: {error}"))?
        else {
            return Ok(None);
        };
        match response {
            ArtworkHttpResponse::Bytes(image) => return Ok(Some(image)),
            ArtworkHttpResponse::Redirect(location) => url = location,
        }
    }
    Ok(None)
}

pub(crate) fn cover_diagnostic(message: &str) {
    if std::env::var_os("LUMA_DIAGNOSTICS").is_some() {
        eprintln!("Online artwork: {message}");
    }
}
