//! Local and embedded lyrics. Shaping is done once, not on animation frames.
use serde::{Deserialize, Serialize};
use std::path::Path;

type WordCues = Vec<(usize, f32)>;
type TimedText = (f32, (String, WordCues));

#[derive(Clone, Default, Debug, Serialize)]
pub struct LyricLine {
    pub time: f32,
    pub text: String,
    pub display: String,
    pub rtl: bool,
    #[serde(skip)]
    pub paragraphs: Vec<LyricParagraph>,
    #[serde(skip)]
    end: Option<f32>,
    #[serde(skip)]
    word_cues: WordCues,
}

#[derive(Clone, Debug)]
pub struct LyricParagraph {
    pub display: String,
    pub rtl: bool,
    pub accent: Option<(std::ops::Range<usize>, Accent)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Accent {
    Love,
    Night,
    Fire,
    Rain,
    Light,
    Heartbreak,
    Death,
    Ocean,
    Flower,
    Tears,
    Sun,
    Music,
    Flight,
    Star,
    Dream,
    Smile,
    Pain,
    Hope,
    Peace,
    Home,
    Travel,
    Time,
    Winter,
    Wind,
    City,
    Dance,
    Mountain,
    Butterfly,
    Coffee,
    Memory,
    Letter,
    Kiss,
    Hug,
    Bell,
}

impl Accent {
    pub fn emoji(self) -> &'static str {
        match self {
            Self::Love => "♥",
            Self::Night => "🌙",
            Self::Fire => "🔥",
            Self::Rain => "☔",
            Self::Light => "✨",
            Self::Heartbreak => "💔",
            Self::Death => "☠",
            Self::Ocean => "🌊",
            Self::Flower => "🌹",
            Self::Tears => "💧",
            Self::Sun => "☀",
            Self::Music => "♫",
            Self::Flight => "🕊",
            Self::Star => "★",
            Self::Dream => "☁",
            Self::Smile => "☺",
            Self::Pain => "⚡",
            Self::Hope => "🕯",
            Self::Peace => "☮",
            Self::Home => "🏠",
            Self::Travel => "✈",
            Self::Time => "🕒",
            Self::Winter => "❄",
            Self::Wind => "🍃",
            Self::City => "🌆",
            Self::Dance => "♪",
            Self::Mountain => "⛰",
            Self::Butterfly => "🦋",
            Self::Coffee => "☕",
            Self::Memory => "📷",
            Self::Letter => "✉",
            Self::Kiss => "💋",
            Self::Hug => "🤍",
            Self::Bell => "🔔",
        }
    }

    pub fn rgb(self, dark: bool) -> [u8; 3] {
        match (self, dark) {
            (Self::Love, true) => [255, 166, 194],
            (Self::Night, true) => [195, 188, 255],
            (Self::Fire, true) => [255, 183, 132],
            (Self::Rain, true) => [153, 217, 255],
            (Self::Light, true) => [255, 222, 150],
            (Self::Heartbreak, true) => [252, 158, 177],
            (Self::Death, true) => [255, 143, 180],
            (Self::Ocean | Self::Tears, true) => [117, 207, 240],
            (Self::Flower, true) => [255, 153, 165],
            (Self::Sun, true) => [255, 209, 113],
            (Self::Music | Self::Flight, true) => [191, 183, 255],
            (Self::Star | Self::Smile | Self::Hope | Self::Bell, true) => [255, 222, 150],
            (Self::Dream | Self::City | Self::Dance | Self::Butterfly, true) => [198, 180, 255],
            (Self::Pain | Self::Kiss | Self::Hug, true) => [255, 159, 181],
            (Self::Peace | Self::Wind | Self::Mountain, true) => [155, 223, 186],
            (Self::Home | Self::Coffee | Self::Time | Self::Memory, true) => [249, 198, 154],
            (Self::Winter | Self::Travel | Self::Letter, true) => [161, 219, 255],
            (Self::Love | Self::Heartbreak, false) => [142, 35, 83],
            (Self::Night, false) => [78, 60, 148],
            (Self::Fire, false) => [152, 62, 33],
            (Self::Rain, false) => [25, 88, 136],
            (Self::Light, false) => [128, 83, 11],
            (Self::Death, false) => [147, 27, 73],
            (Self::Ocean | Self::Tears, false) => [16, 97, 134],
            (Self::Flower, false) => [149, 32, 63],
            (Self::Sun, false) => [137, 79, 10],
            (Self::Music | Self::Flight, false) => [81, 57, 153],
            (Self::Star | Self::Smile | Self::Hope | Self::Bell, false) => [128, 83, 11],
            (Self::Dream | Self::City | Self::Dance | Self::Butterfly, false) => [81, 57, 153],
            (Self::Pain | Self::Kiss | Self::Hug, false) => [149, 32, 63],
            (Self::Peace | Self::Wind | Self::Mountain, false) => [19, 102, 66],
            (Self::Home | Self::Coffee | Self::Time | Self::Memory, false) => [143, 73, 36],
            (Self::Winter | Self::Travel | Self::Letter, false) => [25, 88, 136],
        }
    }
}
#[derive(Clone, Default, Debug, Serialize)]
pub struct Lyrics {
    pub lines: Vec<LyricLine>,
    pub synced: bool,
    pub source: String,
}

#[derive(Deserialize)]
struct Lyricsfile {
    version: String,
    #[serde(default)]
    lines: Option<Vec<LyricsfileLine>>,
}

#[derive(Deserialize)]
struct LyricsfileLine {
    text: String,
    start_ms: u32,
    end_ms: Option<u32>,
    words: Option<Vec<LyricsfileWord>>,
}

#[derive(Deserialize)]
struct LyricsfileWord {
    text: String,
    start_ms: u32,
    end_ms: Option<u32>,
}

impl Lyrics {
    #[cfg(test)]
    pub fn has_word_cues(&self) -> bool {
        self.lines.iter().any(|line| !line.word_cues.is_empty())
    }

    pub fn from_lyricsfile(input: &str, source: String, duration: u32) -> Option<Self> {
        let options = serde_saphyr::options! {
            budget: serde_saphyr::budget! {
                max_depth: 20,
                max_anchors: 0,
                max_aliases: 0,
            },
        };
        let doc: Lyricsfile = serde_saphyr::from_str_with_options(input, options).ok()?;
        if doc.version != "1.0" {
            return None;
        }
        let limit = duration.saturating_add(3) * 1000;
        let mut lines: Vec<_> = doc
            .lines?
            .into_iter()
            .take(5000)
            .filter(|line| line.start_ms <= limit && line.text.len() <= 4096)
            .map(|line| {
                let mut cues = Vec::new();
                if let Some(words) = line.words {
                    let mut joined = String::new();
                    let mut previous = line.start_ms;
                    for word in words {
                        if word.start_ms < previous
                            || word.start_ms > limit
                            || word.end_ms.is_some_and(|end| end < word.start_ms)
                            || joined.len() + word.text.len() > line.text.len()
                        {
                            cues.clear();
                            break;
                        }
                        previous = word.start_ms;
                        if !word.text.trim().is_empty() {
                            cues.push((
                                joined.len() + word.text.len() - word.text.trim_start().len(),
                                word.start_ms as f32 / 1000.0,
                            ));
                        }
                        joined.push_str(&word.text);
                    }
                    if joined != line.text {
                        cues.clear();
                    }
                }
                let mut parsed = make_line(line.start_ms as f32 / 1000.0, line.text);
                parsed.word_cues = cues;
                parsed.end = line
                    .end_ms
                    .filter(|end| (line.start_ms..=limit).contains(end))
                    .map(|end| end as f32 / 1000.0);
                parsed
            })
            .collect();
        if !lines.iter().any(|line| !line.word_cues.is_empty()) {
            return None;
        }
        lines.sort_by(|a, b| a.time.total_cmp(&b.time));
        Some(Self {
            lines,
            synced: true,
            source,
        })
    }

    pub fn parse(input: &str, source: String) -> Self {
        let input = &input[..input.floor_char_boundary(input.len().min(2_000_000))];
        let mut timed = Vec::new();
        let mut plain = Vec::new();
        let mut offset = 0.0;
        for raw in input.trim_start_matches('\u{feff}').lines().take(5000) {
            if timed.len() >= 5000 {
                break;
            }
            let line = raw[..raw.floor_char_boundary(raw.len().min(4096))].trim();
            if line.is_empty() {
                continue;
            }
            if let Some(value) = line
                .strip_prefix("[offset:")
                .and_then(|s| s.strip_suffix(']'))
            {
                offset = value
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0)
                    / 1000.0;
                continue;
            }
            let mut rest = line;
            let mut times = Vec::new();
            while let Some(after) = rest.strip_prefix('[') {
                if times.len() >= 16 {
                    break;
                }
                let Some(end) = after.find(']') else {
                    break;
                };
                let Some(time) = parse_time(&after[..end]) else {
                    break;
                };
                times.push(time);
                rest = after[end + 1..].trim_start();
            }
            if let Some(first) = times.first().copied() {
                let (text, cues) = strip_word_cues(rest);
                for time in times {
                    let cues: Vec<_> = cues
                        .iter()
                        .map(|&(byte, cue)| (byte, cue + time - first))
                        .collect();
                    timed.push((time, (text.clone(), cues)));
                }
            } else if !(line.starts_with('[') && line.ends_with(']') && line.contains(':')) {
                plain.push(line.to_owned());
            }
        }
        let synced = !timed.is_empty();
        if synced {
            timed.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut joined: Vec<TimedText> = Vec::new();
            for (time, (text, cues)) in timed {
                if let Some((previous, (line, primary_cues))) = joined.last_mut()
                    && (*previous - time).abs() < 0.001
                {
                    if !text.is_empty() && !line.lines().any(|s| s == text) {
                        if !line.is_empty() {
                            line.push('\n');
                        } else {
                            *primary_cues = cues;
                        }
                        line.push_str(&text);
                    }
                } else {
                    joined.push((time, (text, cues)));
                }
            }
            Self {
                synced,
                source,
                lines: joined
                    .into_iter()
                    .map(|(time, (text, mut cues))| {
                        for (_, time) in &mut cues {
                            *time = (*time + offset).max(0.0);
                        }
                        let mut line = make_line((time + offset).max(0.0), text);
                        line.word_cues = cues;
                        line
                    })
                    .collect(),
            }
        } else {
            Self {
                synced,
                source,
                lines: plain
                    .into_iter()
                    .map(|text| make_line(-1.0, text))
                    .collect(),
            }
        }
    }
    pub fn from_file(path: &Path) -> Result<Self, String> {
        let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
        if size > 2_000_000 {
            return Err("Lyrics file exceeds 2 MB".into());
        }
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let text = if bytes.starts_with(&[0xff, 0xfe]) {
            String::from_utf16_lossy(
                &bytes[2..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| u16::from_le_bytes([p[0], p[1]]))
                    .collect::<Vec<_>>(),
            )
        } else if bytes.starts_with(&[0xfe, 0xff]) {
            String::from_utf16_lossy(
                &bytes[2..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| u16::from_be_bytes([p[0], p[1]]))
                    .collect::<Vec<_>>(),
            )
        } else {
            String::from_utf8(bytes)
                .map_err(|_| "Save the lyrics file as UTF-8 or UTF-16".to_owned())?
        };
        Ok(Self::parse(
            &text,
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        ))
    }
    pub fn current(&self, position: f32) -> Option<usize> {
        if !self.synced {
            return None;
        }
        self.lines
            .partition_point(|line| line.time <= position)
            .checked_sub(1)
    }
}
fn parse_time(value: &str) -> Option<f32> {
    let (minute, second) = value.split_once(':')?;
    let minute = minute.parse::<u32>().ok()?;
    let second = second.parse::<f32>().ok()?;
    if !second.is_finite() || !(0.0..60.0).contains(&second) {
        return None;
    }
    Some(minute as f32 * 60.0 + second)
}

fn strip_word_cues(line: &str) -> (String, WordCues) {
    let mut text = String::with_capacity(line.len());
    let mut cues = Vec::new();
    let mut rest = line;
    while let Some((prefix, candidate)) = rest.split_once('<') {
        text.push_str(prefix);
        if let Some(end) = candidate.bytes().take(18).position(|byte| byte == b'>')
            && let Some(time) = parse_time(&candidate[..end])
        {
            cues.push((text.len(), time));
            rest = &candidate[end + 1..];
        } else {
            text.push('<');
            rest = candidate;
        }
    }
    text.push_str(rest);
    (text, cues)
}

fn lyric_script(ch: char) -> Option<bool> {
    if matches!(ch, '\u{0600}'..='\u{06ff}') && ch.is_alphabetic() {
        Some(true)
    } else if ch.is_ascii_alphanumeric() {
        Some(false)
    } else {
        None
    }
}

fn visual_order(text: &str) -> (String, bool) {
    let mut spaced = String::new();
    let mut previous = None;
    for ch in text.chars() {
        let current = lyric_script(ch);
        if previous.zip(current).is_some_and(|(a, b)| a != b) {
            spaced.push(' ');
        }
        spaced.push(ch);
        previous = current;
    }
    let shaped = arabic_reshaper::arabic_reshape(&spaced);
    let bidi = unicode_bidi::BidiInfo::new(&shaped, None);
    match bidi.paragraphs.first() {
        Some(p) => (
            bidi.reorder_line(p, p.range.clone()).into_owned(),
            p.level.is_rtl(),
        ),
        None => (shaped, false),
    }
}

fn accent_span(logical: &str, display: &str) -> Option<(std::ops::Range<usize>, Accent)> {
    word_ranges(logical).into_iter().find_map(|range| {
        let word = crate::lyric_accents::trim_word(&logical[range]);
        let accent = crate::lyric_accents::for_word(word)?;
        let shaped = visual_order(word).0;
        display.match_indices(&shaped).find_map(|(start, part)| {
            let end = start + part.len();
            let left = display[..start].chars().next_back();
            let right = display[end..].chars().next();
            (!left.is_some_and(char::is_alphabetic) && !right.is_some_and(char::is_alphabetic))
                .then_some((start..end, accent))
        })
    })
}

fn make_line(time: f32, text: String) -> LyricLine {
    let mut marked = false;
    let paragraphs: Vec<_> = text
        .lines()
        .map(|line| {
            let (display, rtl) = visual_order(line);
            let accent = if marked {
                None
            } else {
                accent_span(line, &display)
            };
            marked |= accent.is_some();
            LyricParagraph {
                display,
                rtl,
                accent,
            }
        })
        .collect();
    let rtl = paragraphs.first().is_some_and(|p| p.rtl);
    let display = paragraphs
        .iter()
        .map(|p| p.display.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    LyricLine {
        time,
        text,
        display,
        rtl,
        paragraphs,
        end: None,
        word_cues: Vec::new(),
    }
}

pub struct WallWord {
    pub display: String,
    pub level: unicode_bidi::Level,
    pub time: f32,
    pub accent: Option<Accent>,
    pub emoji: bool,
}

impl LyricLine {
    pub(crate) fn add_translation(&mut self, translation: &str) {
        let (display, rtl) = visual_order(translation);
        self.paragraphs.push(LyricParagraph {
            display,
            rtl,
            accent: None,
        });
    }

    pub fn wall_words(&self, end: f32) -> (Vec<WallWord>, bool) {
        let primary = self.text.lines().next().unwrap_or_default();
        let bidi = unicode_bidi::BidiInfo::new(primary, None);
        let ranges = word_ranges(primary);
        let count = ranges.len();
        if count == 0 {
            return (Vec::new(), false);
        }
        let end = end.min(self.end.unwrap_or(end)).max(self.time);
        let mut anchors = vec![(0, self.time)];
        let mut exact = 0;
        let mut cue_index = 0;
        for (index, range) in ranges.iter().enumerate() {
            let from = cue_index;
            while self
                .word_cues
                .get(cue_index)
                .is_some_and(|cue| cue.0 <= range.start)
            {
                cue_index += 1;
            }
            if from < cue_index {
                let time = self.word_cues[cue_index - 1].1;
                let last = anchors.last_mut().unwrap();
                if time >= last.1 && time <= end {
                    if index == 0 {
                        last.1 = time;
                    } else {
                        anchors.push((index, time));
                    }
                    exact += 1;
                }
            }
        }
        let (index, time) = *anchors.last().unwrap();
        let explicit_end = self.word_cues.get(cue_index).and_then(|&(byte, cue)| {
            (byte >= primary.trim_end().len() && (time..=end).contains(&cue)).then_some(cue)
        });
        let estimated_end = (time + (count - index) as f32 * 0.65).min(end);
        anchors.push((count, explicit_end.unwrap_or(estimated_end)));

        let mut next = 1;
        let words = ranges
            .into_iter()
            .enumerate()
            .map(|(index, range)| {
                if index == anchors[next].0 {
                    next += 1;
                }
                let (start_index, start_time) = anchors[next - 1];
                let (end_index, end_time) = anchors[next];
                let progress = (index - start_index) as f32 / (end_index - start_index) as f32;
                let word = &primary[range.clone()];
                let display = visual_order(word).0;
                let emoji_accent = crate::lyric_accents::for_word(word);
                WallWord {
                    display,
                    level: bidi.levels[range.start],
                    time: start_time + (end_time - start_time) * progress,
                    accent: emoji_accent.or_else(|| crate::lyric_accents::color_only(word)),
                    emoji: emoji_accent.is_some(),
                }
            })
            .collect();
        (words, exact != count)
    }
}

fn word_ranges(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = None;
    let mut previous = None;
    for (byte, ch) in text.char_indices() {
        let script = lyric_script(ch);
        if (ch.is_whitespace() || previous.zip(script).is_some_and(|(a, b)| a != b))
            && let Some(start) = start.take()
        {
            ranges.push(start..byte);
        }
        if !ch.is_whitespace() {
            start.get_or_insert(byte);
        }
        previous = script;
    }
    if let Some(start) = start {
        ranges.push(start..text.len());
    }
    ranges
}

pub fn display_text(text: &str) -> String {
    text.lines()
        .map(|line| visual_order(line).0)
        .collect::<Vec<_>>()
        .join("\n")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_offsets_repeated_times_and_translations() {
        let data = Lyrics::parse(
            "[ar:Test]\n[offset:250]\n[00:02.10][00:04.100]Hello\n[00:02.10]سلام\n[00:08.00]Next",
            "test".into(),
        );
        assert!(data.synced);
        assert_eq!(data.lines.len(), 3);
        assert!((data.lines[0].time - 2.35).abs() < 0.001);
        assert!(data.lines[0].text.contains("سلام"));
        assert_eq!(data.current(4.5), Some(1));
        assert_eq!(data.current(1.0), None);
    }
    #[test]
    fn plain_lyrics_are_not_falsely_synchronized() {
        let data = Lyrics::parse("First\nSecond", "embedded".into());
        assert!(!data.synced);
        assert_eq!(data.current(4.0), None);
        assert_eq!(data.lines.len(), 2);
    }
    #[test]
    fn enhanced_lyrics_keep_word_cues_with_offsets_and_repeats() {
        let lyrics = Lyrics::parse(
            "[offset:200]\n[00:02.00][00:12.00]<00:02.25>از <00:02.70>خدا <00:03.10>مرگ\n[00:02.00]A translation\n[00:08.00]Next",
            "enhanced".into(),
        );
        assert_eq!(lyrics.lines[0].text, "از خدا مرگ\nA translation");
        let (words, estimated) = lyrics.lines[0].wall_words(8.2);
        assert!(!estimated);
        assert_eq!(words.len(), 3);
        assert!((words[0].time - 2.45).abs() < 0.001);
        assert!((words[2].time - 3.30).abs() < 0.001);
        assert_eq!(words[2].accent, Some(Accent::Death));
        assert!(words.iter().all(|word| word.level.is_rtl()));
        let (repeated, _) = lyrics.lines[2].wall_words(16.0);
        assert!((repeated[1].time - 12.90).abs() < 0.001);
    }

    #[test]
    fn line_only_lyrics_estimate_word_order_and_keep_mixed_script() {
        let line = make_line(5.0, "عشقlove می‌خوام now".into());
        let (words, estimated) = line.wall_words(6.0);
        assert!(estimated);
        assert_eq!(words.len(), 4);
        assert!(words[0].level.is_rtl());
        assert_eq!(words[1].display, "love");
        assert_eq!(words[3].display, "now");
        assert_eq!(
            words.iter().map(|word| word.time).collect::<Vec<_>>(),
            [5.0, 5.25, 5.5, 5.75]
        );
    }
    #[test]
    fn word_wall_recognizes_several_keywords_in_the_same_mixed_line() {
        let line = make_line(0.0, "خاطره‌هام و snowflakes کنار پنجره".into());
        let (words, _) = line.wall_words(10.0);
        assert_eq!(
            words
                .iter()
                .filter_map(|word| word.accent)
                .collect::<Vec<_>>(),
            [Accent::Memory, Accent::Winter, Accent::Home]
        );
        assert_eq!(
            line.paragraphs[0]
                .accent
                .as_ref()
                .map(|(_, accent)| *accent),
            Some(Accent::Memory)
        );
    }
    #[test]
    fn word_wall_separates_color_only_words_from_emoji_words() {
        let line = make_line(0.0, "بمون rain نفس moon".into());
        let (words, _) = line.wall_words(10.0);
        assert_eq!(
            words
                .iter()
                .map(|word| (word.accent, word.emoji))
                .collect::<Vec<_>>(),
            [
                (Some(Accent::Love), false),
                (Some(Accent::Rain), true),
                (Some(Accent::Ocean), false),
                (Some(Accent::Night), true),
            ]
        );
    }

    #[test]
    fn persian_is_shaped_without_changing_original() {
        let line = make_line(0.0, "سلام دنیا".into());
        assert!(line.rtl);
        assert_eq!(line.text, "سلام دنیا");
        assert_ne!(line.display, line.text);
    }
    #[test]
    fn mixed_lyrics_keep_spacing_and_highlight_a_real_word() {
        let line = make_line(0.0, "عشقlove\nGoodbye, my heart".into());
        let first = &line.paragraphs[0];
        assert!(first.rtl && !line.paragraphs[1].rtl);
        assert!(first.display.split_whitespace().any(|word| word == "love"));
        let (range, accent) = first.accent.clone().unwrap();
        assert_eq!(accent, Accent::Love);
        assert!(!first.display[range].is_empty());
        assert!(line.paragraphs[1].accent.is_none());
    }
    #[test]
    fn untrusted_lyrics_have_bounded_timestamp_expansion() {
        let input = format!("{}Original words", "[00:01.00]".repeat(2000));
        let parsed = Lyrics::parse(&input, "test".into());
        assert!(parsed.lines.len() <= 16);
        assert!(parsed.lines.iter().all(|l| l.display.len() < 5000));
    }
}
