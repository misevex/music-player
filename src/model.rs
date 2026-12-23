use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const EXTENSIONS: &[&str] = &[
    "mp3", "flac", "wav", "ogg", "m4a", "aac", "aif", "aiff", "opus", "wma", "mp4", "mkv", "webm",
    "avi", "mov", "m4v", "wmv", "ts", "m2ts", "mpg", "mpeg", "flv", "ogv",
];
pub const SUBTITLES: &[&str] = &["srt", "ass", "ssa", "vtt", "sub", "idx", "sup"];
pub fn is_video(path: &Path) -> bool {
    path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
        [
            "mp4", "mkv", "webm", "avi", "mov", "m4v", "wmv", "ts", "m2ts", "mpg", "mpeg", "flv",
            "ogv",
        ]
        .contains(&s.to_ascii_lowercase().as_str())
    })
}
pub fn is_subtitle(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| SUBTITLES.contains(&s.to_ascii_lowercase().as_str()))
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub favorite: bool,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub album_artist: String,
    #[serde(default)]
    pub disc: u32,
    #[serde(default)]
    pub number: u32,
    #[serde(default)]
    pub indexed: bool,
    #[serde(default)]
    pub cover: Option<PathBuf>,
}

impl Track {
    pub fn display_title(&self) -> String {
        static UPLOAD_LABEL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::Regex::new(r"(?i)\s*\((?:official(?:\s+(?:music\s+video|lyric\s+video|visualizer|video|audio|lyrics))?|music\s+video|lyric(?:s)?\s+video|visualizer)\)\s*$").unwrap()
        });
        let title = UPLOAD_LABEL.replace(&self.title, "");
        let title = main_title(&title, &without_parentheses(&self.artist));
        if title.is_empty() {
            self.title.clone()
        } else {
            title
        }
    }

    pub fn new(path: PathBuf) -> Self {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let (artist, title) = stem
            .split_once(" - ")
            .map(|(a, t)| (a.to_owned(), t.to_owned()))
            .unwrap_or_else(|| {
                (
                    if is_video(&path) {
                        "Local video"
                    } else {
                        "Local audio"
                    }
                    .into(),
                    stem.into_owned(),
                )
            });
        Self {
            path,
            title,
            artist,
            favorite: false,
            album: String::new(),
            album_artist: String::new(),
            disc: 0,
            number: 0,
            indexed: false,
            cover: None,
        }
    }

    pub fn format(&self) -> String {
        self.path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_uppercase()
    }

    pub fn album_key(&self) -> Option<(&str, &str)> {
        (!self.album.is_empty()).then_some((
            self.album.as_str(),
            if self.album_artist.is_empty() {
                self.artist.as_str()
            } else {
                self.album_artist.as_str()
            },
        ))
    }
}

pub(crate) fn without_parentheses(value: &str) -> String {
    let mut depth = 0_u32;
    let mut result = String::new();
    for character in value.chars() {
        match character {
            '(' | '（' => {
                if depth == 0 {
                    result.push(' ');
                }
                depth += 1;
            }
            ')' | '）' => depth = depth.saturating_sub(1),
            _ if depth == 0 => result.push(character),
            _ => {}
        }
    }
    result.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn normalize_metadata(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'ي' | 'ى' => 'ی',
            'ك' => 'ک',
            _ => c,
        })
        .filter(|c| c.is_alphanumeric())
        .collect()
}

pub(crate) fn artist_parts(value: &str) -> impl Iterator<Item = &str> {
    static COLLABORATION: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)[,،;&]|\s+[x×]\s+|\s+(?:feat(?:uring)?|ft|with)\.?\s+").unwrap()
    });
    COLLABORATION
        .split(value)
        .map(str::trim)
        .filter(|part| !part.is_empty())
}

pub(crate) fn main_title(title: &str, artist: &str) -> String {
    let separator = |c: char| c.is_whitespace() || matches!(c, '-' | '–' | '—' | '|' | ':' | '•');
    let trim = |value: &str| value.trim_matches(separator).to_owned();
    let artist_key = normalize_metadata(artist);
    let mut artists: Vec<_> = artist_parts(artist).map(normalize_metadata).collect();
    artists.sort_unstable();
    let repeated = |part: &str| {
        if !artist_key.is_empty() && normalize_metadata(part) == artist_key {
            return true;
        }
        if artists.len() < 2 {
            return false;
        }
        let mut credited: Vec<_> = artist_parts(part).map(normalize_metadata).collect();
        credited.sort_unstable();
        credited == artists
    };
    // A spaced dash separates an uploader or credit prefix from the song title.
    // Keep hyphens within a word and dashes within a parenthetical title.
    let mut depth = 0_u32;
    for (index, character) in title.char_indices() {
        match character {
            '(' | '（' => depth += 1,
            ')' | '）' => depth = depth.saturating_sub(1),
            '-' | '–' | '—' | '−' if depth == 0 => {
                let before = &title[..index];
                let after = &title[index + character.len_utf8()..];
                if before.ends_with(char::is_whitespace)
                    && after.starts_with(char::is_whitespace)
                    && !before.trim().is_empty()
                    && !after.trim().is_empty()
                {
                    return if repeated(after) {
                        trim(before)
                    } else {
                        trim(after)
                    };
                }
            }
            _ => {}
        }
    }
    if !artist_key.is_empty() && normalize_metadata(title) != artist_key {
        for (index, character) in title.char_indices() {
            if separator(character) {
                let before = &title[..index];
                let after = &title[index + character.len_utf8()..];
                if repeated(before) && !after.trim_matches(separator).is_empty() {
                    return trim(after);
                }
                if repeated(after) && !before.trim_matches(separator).is_empty() {
                    return trim(before);
                }
            }
        }
    }
    trim(title)
}

pub fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| EXTENSIONS.contains(&s.to_ascii_lowercase().as_str()))
}

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

impl Repeat {
    pub fn cycle(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum LyricStyle {
    Lines,
    #[default]
    WordWall,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub tracks: Vec<Track>,
    pub volume: f32,
    pub low_power: bool,
    pub glass: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub resume_video: bool,
    pub positions: std::collections::HashMap<PathBuf, f32>,
    pub subtitle_scale: f32,
    pub theme: Theme,
    pub device_images: std::collections::HashMap<String, PathBuf>,
    pub online_lyrics: bool,
    pub lyric_accents: bool,
    pub lyric_style: LyricStyle,
    pub equalizer: Equalizer,
}

pub const EQ_FREQUENCIES: [u32; 8] = [63, 125, 250, 500, 1000, 2000, 4000, 8000];
pub const EQ_LIMIT: i8 = 12;

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Equalizer {
    pub enabled: bool,
    pub gains: [i8; EQ_FREQUENCIES.len()],
}

impl Default for Library {
    fn default() -> Self {
        Self {
            tracks: vec![],
            volume: 0.65,
            low_power: true,
            glass: true,
            shuffle: false,
            repeat: Repeat::Off,
            resume_video: true,
            positions: std::collections::HashMap::new(),
            subtitle_scale: 1.0,
            theme: Theme::Dark,
            device_images: std::collections::HashMap::new(),
            online_lyrics: true,
            lyric_accents: true,
            lyric_style: LyricStyle::default(),
            equalizer: Equalizer::default(),
        }
    }
}

impl Library {
    pub fn load() -> Self {
        let mut data: Self = std::fs::read(config_path())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        if !data.volume.is_finite() {
            data.volume = 0.65;
        }
        data.volume = data.volume.clamp(0.0, 1.0);
        for gain in &mut data.equalizer.gains {
            *gain = (*gain).clamp(-EQ_LIMIT, EQ_LIMIT);
        }
        data
    }

    pub fn save(&self) -> Result<(), String> {
        let path = config_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        let pending = path.with_extension("tmp");
        std::fs::write(&pending, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&pending, &path).map_err(|e| e.to_string())
    }

    pub fn add(&mut self, paths: Vec<PathBuf>) -> usize {
        let before = self.tracks.len();
        for path in paths {
            if supported(&path) && !self.tracks.iter().any(|t| t.path == path) {
                self.tracks.push(Track::new(path));
            }
        }
        self.tracks.len() - before
    }
}

pub(crate) fn config_path() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(".local"))
        .join("Luma")
        .join("library.json")
}

pub fn timestamp(seconds: f32) -> String {
    let seconds = seconds.max(0.0) as u64;
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn importing_deduplicates_and_filters() {
        let mut library = Library::default();
        assert_eq!(
            library.add(vec![
                "Artist - Track.MP3".into(),
                "Artist - Track.MP3".into(),
                "photo.png".into()
            ]),
            1
        );
        assert_eq!(library.tracks[0].artist, "Artist");
        assert_eq!(library.tracks[0].title, "Track");
    }
    #[test]
    fn durations_include_hours() {
        assert_eq!(timestamp(3661.0), "1:01:01");
        assert_eq!(timestamp(125.0), "2:05");
    }
}
