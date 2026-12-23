use crate::{
    lyrics::Lyrics,
    online_lyrics::{LyricsClient, encode},
};
use serde::Deserialize;
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

const HOST: &str = "api.mymemory.translated.net";
const MAX_QUERY_BYTES: usize = 500;

struct Job {
    revision: u64,
    lyrics: Arc<Lyrics>,
    cancelled: Arc<AtomicBool>,
}

pub struct Reply {
    pub revision: u64,
    pub lyrics: Option<Arc<Lyrics>>,
    pub message: String,
}

pub struct Translator {
    jobs: mpsc::SyncSender<Job>,
    replies: mpsc::Receiver<Reply>,
    active: Option<Arc<AtomicBool>>,
}

impl Translator {
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (jobs, requests) = mpsc::sync_channel::<Job>(1);
        let (results, replies) = mpsc::channel();
        std::thread::Builder::new()
            .name("luma-lyrics-translation".into())
            .spawn(move || {
                let mut client = LyricsClient::new(HOST);
                while let Ok(job) = requests.recv() {
                    let cancelled = || job.cancelled.load(Ordering::Acquire);
                    let reply = translate_song(&mut client, job.revision, &job.lyrics, &cancelled);
                    if !cancelled() && results.send(reply).is_ok() {
                        wake();
                    }
                }
            })
            .expect("lyrics translation worker");
        Self {
            jobs,
            replies,
            active: None,
        }
    }

    pub fn request(&mut self, revision: u64, lyrics: Arc<Lyrics>) -> bool {
        let cancelled = Arc::new(AtomicBool::new(false));
        if self
            .jobs
            .try_send(Job {
                revision,
                lyrics,
                cancelled: cancelled.clone(),
            })
            .is_err()
        {
            return false;
        }
        self.active = Some(cancelled);
        true
    }

    pub fn cancel(&mut self) {
        if let Some(active) = self.active.take() {
            active.store(true, Ordering::Release);
        }
    }

    pub fn take(&self) -> Option<Reply> {
        self.replies.try_recv().ok()
    }
}

impl Drop for Translator {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn language_pair(line: &str) -> &'static str {
    // Same per-line Arabic-script check used by Lyrics Land.
    if line.chars().any(|c| matches!(c, '\u{0600}'..='\u{06ff}' | '\u{0750}'..='\u{077f}' | '\u{08a0}'..='\u{08ff}')) {
        "fa|en"
    } else {
        "en|fa"
    }
}

fn translate_song(
    client: &mut LyricsClient,
    revision: u64,
    original: &Lyrics,
    cancelled: &impl Fn() -> bool,
) -> Reply {
    let mut lyrics = original.clone();
    let mut cache = HashMap::<String, String>::new();
    let mut count = 0;
    let mut error = None;
    for line in &mut lyrics.lines {
        if cancelled() {
            break;
        }
        let text = line.text.trim();
        if line.paragraphs.len() != 1 || !text.chars().any(char::is_alphabetic) {
            continue;
        }
        let translated = if let Some(translated) = cache.get(text) {
            translated.clone()
        } else {
            match translate_line(client, text, cancelled) {
                Ok(translated) => {
                    cache.insert(text.to_owned(), translated.clone());
                    translated
                }
                Err(reason) => {
                    error = Some(reason);
                    break;
                }
            }
        };
        line.add_translation(&translated);
        count += 1;
    }
    let message = match (count, error) {
        (0, Some(error)) => error,
        (_, Some(error)) => format!("MyMemory translated {count} lines. {error}"),
        (0, None) => "No new lines to translate.".into(),
        (_, None) => "Translation by MyMemory".into(),
    };
    Reply {
        revision,
        lyrics: (count > 0).then(|| Arc::new(lyrics)),
        message,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Response {
    response_status: serde_json::Value,
    response_data: Option<ResponseData>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResponseData {
    translated_text: String,
}

fn translate_line(
    client: &mut LyricsClient,
    text: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<String, String> {
    let pair = encode(language_pair(text));
    let mut remaining = text;
    let mut translated = Vec::new();
    while !remaining.is_empty() {
        let end = remaining.floor_char_boundary(remaining.len().min(MAX_QUERY_BYTES));
        let end = if end < remaining.len() {
            remaining[..end]
                .rfind(char::is_whitespace)
                .filter(|&i| i > 0)
                .unwrap_or(end)
        } else {
            end
        };
        let (part, rest) = remaining.split_at(end);
        remaining = rest.trim_start();
        let path = format!("/get?q={}&langpair={pair}", encode(part));
        let data = client
            .get(&path, cancelled)?
            .ok_or("MyMemory returned no translation.")?;
        translated.push(parse_response(&data)?);
    }
    Ok(translated.join(" "))
}

fn parse_response(data: &[u8]) -> Result<String, String> {
    let response: Response =
        serde_json::from_slice(data).map_err(|_| "MyMemory returned an invalid response.")?;
    let status = response
        .response_status
        .as_u64()
        .or_else(|| response.response_status.as_str()?.parse().ok());
    match status {
        Some(200) => {}
        Some(429) => {
            return Err("MyMemory's translation limit was reached. Try again later.".into());
        }
        _ => return Err("MyMemory could not translate this line.".into()),
    }
    let text = response
        .response_data
        .ok_or("MyMemory returned no translation.")?
        .translated_text;
    let text = decode_entities(&text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        return Err("MyMemory returned an empty translation.".into());
    }
    Ok(text)
}

fn decode_entities(mut text: &str) -> String {
    let mut decoded = String::new();
    while let Some((before, after)) = text.split_once('&') {
        decoded.push_str(before);
        let token = after.split_once(';').filter(|(token, _)| token.len() <= 10);
        let replacement = token.and_then(|(token, rest)| {
            let character = match token {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                token => {
                    let number = token.strip_prefix('#')?;
                    let code = if let Some(hex) = number.strip_prefix(['x', 'X']) {
                        u32::from_str_radix(hex, 16).ok()?
                    } else {
                        number.parse().ok()?
                    };
                    char::from_u32(code)?
                }
            };
            Some((character, rest))
        });
        if let Some((character, rest)) = replacement {
            decoded.push(character);
            text = rest;
        } else {
            decoded.push('&');
            text = after;
        }
    }
    decoded.push_str(text);
    decoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_direction_for_each_line_and_decodes_mymemory_text() {
        assert_eq!(language_pair("صبح بخیر"), "fa|en");
        assert_eq!(language_pair("Good morning"), "en|fa");
        assert_eq!(language_pair("Good morning، دوست من"), "fa|en");
        assert_eq!(
            parse_response(br#"{"responseStatus":"200","responseData":{"translatedText":"It&#39;s sunny &amp; warm."}}"#).unwrap(),
            "It's sunny & warm."
        );
        assert!(
            parse_response(
                br#"{"responseStatus":429,"responseData":{"translatedText":"quota warning"}}"#
            )
            .is_err()
        );
    }

    #[test]
    fn translation_preserves_the_original_word_cues() {
        let mut lyrics = Lyrics::parse("[00:02.00]<00:02.00>Good <00:02.50>morning", "test".into());
        let line = &mut lyrics.lines[0];
        line.add_translation("صبح بخیر");
        assert_eq!(line.time, 2.0);
        assert_eq!(line.text, "Good morning");
        assert!(line.paragraphs[1].rtl);
        let (words, estimated) = line.wall_words(4.0);
        assert!(!estimated);
        assert_eq!(words[1].time, 2.5);
    }

    #[test]
    #[ignore = "uses the live MyMemory service"]
    fn live_mymemory_translates_both_directions() {
        let mut client = LyricsClient::new(HOST);
        let persian = translate_line(&mut client, "Good morning", &|| false).unwrap();
        let english = translate_line(&mut client, "صبح بخیر", &|| false).unwrap();
        assert_eq!(language_pair(&persian), "fa|en");
        assert_eq!(language_pair(&english), "en|fa");
        assert_ne!(english, "صبح بخیر");
        assert_ne!(persian, "Good morning");
    }
}
