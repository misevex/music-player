use crate::{
    model::Track,
    online_artwork::{CoverQuery, CoverSearch, CoverSource, fetch_cover},
    online_lyrics::LyricsClient,
};
use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

const MAX_TEMP_SIZE: u64 = 1_000_000;

pub struct Identification {
    pub title: String,
    pub artist: String,
    pub cover: Option<Vec<u8>>,
}
pub type JobResult = (PathBuf, Result<Option<Identification>, String>);

#[derive(Deserialize)]
struct Response {
    status: String,
    result: Option<Recording>,
    error: Option<ServiceError>,
}

#[derive(Deserialize)]
struct ServiceError {
    error_code: u32,
}

#[derive(Deserialize)]
struct Recording {
    title: String,
    artist: String,
    album: Option<String>,
    spotify: Option<Spotify>,
}

#[derive(Deserialize)]
struct Spotify {
    name: String,
    album: SpotifyAlbum,
}

#[derive(Deserialize)]
struct SpotifyAlbum {
    images: Vec<SpotifyImage>,
}

#[derive(Deserialize)]
struct SpotifyImage {
    url: String,
    width: Option<u32>,
}

struct AudioSample {
    folder: PathBuf,
}

impl Drop for AudioSample {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.folder.join("sample.wav"));
        let _ = fs::remove_dir(&self.folder);
    }
}

fn sample(input: &Path) -> Result<Vec<u8>, String> {
    let folder =
        std::env::temp_dir().join(format!("xdia-recognition-{:016x}", rand::random::<u64>()));
    fs::create_dir(&folder).map_err(|error| error.to_string())?;
    let sample = AudioSample { folder };
    let output = sample.folder.join("sample.wav");
    crate::mpv::Core::write_recognition_clip(input, &output)?;
    let length = fs::metadata(&output)
        .map_err(|_| "Could not read the audio sample.")?
        .len();
    if !(44..=MAX_TEMP_SIZE).contains(&length) {
        return Err(format!(
            "The player could not prepare a short audio sample ({length} bytes)."
        ));
    }
    let bytes = fs::read(output).map_err(|_| "Could not read the audio sample.")?;
    short_wav(&bytes).ok_or_else(|| "The player could not prepare a PCM audio sample.".into())
}

fn short_wav(bytes: &[u8]) -> Option<Vec<u8>> {
    if !bytes.starts_with(b"RIFF") || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let read_u16 = |data: &[u8], offset| {
        Some(u16::from_le_bytes(
            data.get(offset..offset + 2)?.try_into().ok()?,
        ))
    };
    let read_u32 = |data: &[u8], offset| {
        Some(u32::from_le_bytes(
            data.get(offset..offset + 4)?.try_into().ok()?,
        ))
    };
    let mut start = 12;
    let mut rate = None;
    while let Some(header) = bytes.get(start..start + 8) {
        let length = read_u32(header, 4)? as usize;
        start += 8;
        let chunk = bytes.get(start..start.saturating_add(length))?;
        match &header[..4] {
            b"fmt " => {
                if read_u16(chunk, 0)? != 1
                    || read_u16(chunk, 2)? != 1
                    || read_u16(chunk, 14)? != 16
                {
                    return None;
                }
                rate = Some(read_u32(chunk, 4)?);
            }
            b"data" => {
                let rate = rate.filter(|rate| (8_000..=48_000).contains(rate))?;
                let length = (chunk.len().min(rate as usize * 16) & !1) as u32;
                if length < rate {
                    return None;
                }
                let mut sample = Vec::with_capacity(length as usize + 44);
                sample.extend_from_slice(b"RIFF");
                sample.extend_from_slice(&(length + 36).to_le_bytes());
                sample.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
                sample.extend_from_slice(&rate.to_le_bytes());
                sample.extend_from_slice(&(rate * 2).to_le_bytes());
                sample.extend_from_slice(b"\x02\0\x10\0data");
                sample.extend_from_slice(&length.to_le_bytes());
                sample.extend_from_slice(&chunk[..length as usize]);
                return Some(sample);
            }
            _ => {}
        }
        start = start.checked_add(length + (length & 1))?;
    }
    None
}

pub fn identify(track: &Track, token: &str) -> Result<Option<Identification>, String> {
    let token = token.trim();
    if token.is_empty() || token.len() > 200 || token.chars().any(char::is_control) {
        return Err("Enter a valid AudD API token.".into());
    }
    let bytes = sample(&track.path)?;
    let boundary = format!("xdia-{:016x}", rand::random::<u64>());
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"api_token\"\r\n\r\n{token}\r\n\
        --{boundary}\r\nContent-Disposition: form-data; name=\"return\"\r\n\r\nspotify\r\n\
        --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"sample.wav\"\r\n\
        Content-Type: audio/wav\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(&bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let response = LyricsClient::new("api.audd.io")
        .post_json(
            "/",
            &format!("multipart/form-data; boundary={boundary}"),
            &body,
        )
        .map_err(|error| format!("AudD request failed. {error}"))?;
    let response: Response = serde_json::from_slice(&response)
        .map_err(|_| "AudD returned an unreadable recognition result.")?;
    if response.status != "success" {
        let code = response.error.map_or(0, |error| error.error_code);
        return Err(format!("AudD did not complete recognition (code {code})."));
    }
    let Some(recording) = response.result else {
        return Ok(None);
    };
    if recording.title.trim().is_empty() || recording.artist.trim().is_empty() {
        return Ok(None);
    }
    let cover = if compatible_version(&track.title, &recording.title) {
        release_cover(track, &recording)
    } else {
        None
    };
    Ok(Some(Identification {
        title: recording.title,
        artist: recording.artist,
        cover,
    }))
}

fn version_label(title: &str) -> Option<String> {
    use std::sync::LazyLock;
    static VERSION: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)[(\[]([^()\[\]]*\b(?:re?mix|mix|slowed|sped up|nightcore|instrumental|live|cover)\b[^()\[\]]*)[)\]]\s*$").unwrap()
    });
    VERSION
        .captures(title)
        .map(|part| crate::model::normalize_metadata(&part[1]))
}

fn compatible_version(local: &str, recognized: &str) -> bool {
    version_label(local).is_none_or(|version| version_label(recognized).as_ref() == Some(&version))
}

fn release_cover(track: &Track, recording: &Recording) -> Option<Vec<u8>> {
    if let Some(spotify) = &recording.spotify
        && crate::model::normalize_metadata(&spotify.name)
            == crate::model::normalize_metadata(&recording.title)
        && let Some(image) = spotify
            .album
            .images
            .iter()
            .filter(|image| image.url.starts_with("https://i.scdn.co/image/"))
            .min_by_key(|image| image.width.unwrap_or(512).abs_diff(512))
        && let Ok(Some(bytes)) = fetch_cover(&image.url, &|| false)
    {
        return Some(bytes);
    }
    let mut recognized = Track::new(track.path.clone());
    recognized.title.clone_from(&recording.title);
    recognized.artist.clone_from(&recording.artist);
    recognized.album = recording.album.clone().unwrap_or_default();
    let query = CoverQuery::for_track(&recognized)?;
    [
        CoverSource::AudioDb,
        CoverSource::OnlyHits,
        CoverSource::FarsiChart,
        CoverSource::MusicBrainz,
    ]
    .into_iter()
    .find_map(|source| {
        CoverSearch::new(source)
            .download(&query, None, &|| false)
            .ok()
            .flatten()
    })
}

#[cfg(test)]
#[test]
fn recognition_keeps_distinct_remix_artwork_separate() {
    assert!(compatible_version("8050207", "A Song"));
    assert!(!compatible_version("Paeize Hayedeh ( MiX )", "Paeize"));
    assert!(!compatible_version(
        "A Song (Slowed)",
        "A Song (Ultra Slowed)"
    ));
    assert!(compatible_version("A Song (Slowed)", "A Song (SLOWED)"));
}

#[cfg(test)]
#[test]
#[ignore = "requires the local library and bundled mpv runtime"]
fn samples_the_three_library_files_without_sending_audio() {
    let tracks = crate::model::Library::load().tracks;
    for wanted in ["Paeize Hayedeh", "8050207", "audio_2026-12-06"] {
        let track = tracks
            .iter()
            .find(|track| track.title.starts_with(wanted))
            .expect("library track");
        let bytes = sample(&track.path).unwrap_or_else(|error| panic!("{wanted}: {error}"));
        assert!(bytes.len() > 44);
        eprintln!("{wanted}: {} WAV bytes", bytes.len());
    }
}
