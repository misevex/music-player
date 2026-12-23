use crate::{
    audio::Status,
    lyrics::{Accent, LyricLine, WallWord},
    model::Library,
    theme,
};
use eframe::egui::{self, epaint::TextShape, *};
use std::{collections::HashMap, sync::Arc, time::Duration};

const ROWS_PER_PAGE: usize = 3;
const FONT: &str = "word-wall";

pub fn register_font(fonts: &mut FontDefinitions) {
    fonts.font_data.insert(
        FONT.into(),
        FontData::from_static(include_bytes!("../assets/lyrics/Vazirmatn-ExtraBold.ttf")).into(),
    );
    let mut family = fonts.families[&FontFamily::Proportional].clone();
    family.insert(0, FONT.into());
    fonts.families.insert(FontFamily::Name(FONT.into()), family);
}

pub fn lyric_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FONT.into()))
}

#[derive(Default)]
pub struct WordWall {
    layout: Option<WallLayout>,
    emoji: HashMap<Accent, Option<TextureHandle>>,
}

#[derive(PartialEq)]
struct LayoutKey {
    serial: u64,
    translated: bool,
    line: usize,
    size: Vec2,
    pixels_per_point: f32,
    end: f32,
    accents: bool,
}

struct WallLayout {
    key: LayoutKey,
    words: Vec<PlacedWord>,
    translation: Option<Arc<Galley>>,
    rows: usize,
    row_step: f32,
    emoji_size: f32,
    rtl: bool,
}

struct PlacedWord {
    pos: Vec2,
    row: usize,
    galley: Arc<Galley>,
    time: f32,
    accent: Option<Accent>,
    show_emoji: bool,
}

struct WallPose {
    anchor: Pos2,
    drift: Vec2,
    roll: f32,
    pitch: f32,
    yaw: f32,
    zoom: f32,
    distance: f32,
}

impl WallPose {
    fn new(anchor: Pos2, height: f32, position: f32) -> Self {
        Self {
            anchor,
            drift: vec2(
                (position * 0.49).sin() * 9.0,
                (position * 0.37 + 0.6).sin() * 6.0,
            ),
            roll: (position * 0.39).sin() * 0.022,
            pitch: (position * 0.43 + 0.4).sin() * 0.12,
            yaw: (position * 0.34).sin() * 0.14,
            zoom: 1.0 + (position * 0.47).sin() * 0.041,
            distance: (height * 1.8).max(400.0),
        }
    }

    fn project(&self, point: Pos2) -> (Pos2, f32) {
        let p = point - self.anchor;
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let depth = -p.x * sy * cp + p.y * sp;
        let scale = self.zoom / (1.0 + depth / self.distance);
        let planar = vec2(p.x * cy, p.y * cp + p.x * sy * sp);
        let rotation = egui::emath::Rot2::from_angle(self.roll);
        (self.anchor + self.drift + rotation * planar * scale, scale)
    }

    fn text(&self, position: Pos2, galley: Arc<Galley>, color: Color32) -> TextShape {
        let (position, scale) = self.project(position);
        let mut shape = TextShape::new(position, galley, color).with_angle(self.roll);
        if scale != 1.0 {
            shape.transform(egui::emath::TSTransform::new(
                position.to_vec2() * (1.0 - scale),
                scale,
            ));
        }
        shape
    }
}

#[cfg(test)]
#[test]
fn wall_pose_moves_gently() {
    let point = pos2(68.0, 94.0);
    let moving = WallPose::new(pos2(40.0, 80.0), 400.0, 9.0);
    let (shifted, scale) = moving.project(point);
    assert!(shifted != point && shifted.distance(point) < 20.0);
    assert!((0.93..=1.07).contains(&scale));
}

fn emoji_png(accent: Accent) -> &'static [u8] {
    macro_rules! portraits {
        ($($variant:ident => $name:literal),+ $(,)?) => {
            match accent {
                $(Accent::$variant => include_bytes!(concat!("../assets/lyrics/emoji/", $name, ".png")),)+
            }
        };
    }
    portraits!(
        Love => "love", Night => "night", Fire => "fire", Rain => "rain",
        Light => "light", Heartbreak => "heartbreak", Death => "death",
        Ocean => "ocean", Flower => "flower", Tears => "tears", Sun => "sun",
        Music => "music", Flight => "flight", Star => "star", Dream => "dream",
        Smile => "smile", Pain => "pain", Hope => "hope", Peace => "peace",
        Home => "home", Travel => "travel", Time => "time", Winter => "winter",
        Wind => "wind", City => "city", Dance => "dance", Mountain => "mountain",
        Butterfly => "butterfly", Coffee => "coffee", Memory => "memory",
        Letter => "letter", Kiss => "kiss", Hug => "hug", Bell => "bell",
    )
}

fn paint_emoji(
    cache: &mut HashMap<Accent, Option<TextureHandle>>,
    painter: &Painter,
    accent: Accent,
    rect: Rect,
    opacity: f32,
) {
    let texture = cache.entry(accent).or_insert_with(|| {
        let rgba = image::load_from_memory_with_format(emoji_png(accent), image::ImageFormat::Png)
            .ok()?
            .into_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        Some(painter.ctx().load_texture(
            format!("word-wall-{accent:?}"),
            ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()),
            TextureOptions::LINEAR,
        ))
    });
    let tint = Color32::WHITE.gamma_multiply(opacity);
    if let Some(texture) = texture {
        painter.image(
            texture.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            tint,
        );
    } else {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            accent.emoji(),
            FontId::new(rect.height() * 0.76, FontFamily::Name("lyric-emoji".into())),
            tint,
        );
    }
}

impl WordWall {
    pub fn emoji(&mut self, painter: &Painter, accent: Accent, rect: Rect, opacity: f32) {
        paint_emoji(&mut self.emoji, painter, accent, rect, opacity);
    }

    pub fn paint(&mut self, ui: &Ui, body: Rect, status: &Status, library: &Library, speed: f32) {
        let lyrics = status.display_lyrics();
        let age = status
            .position_sampled_at
            .map_or(0.0, |time| time.elapsed().as_secs_f32());
        let position = if status.playing {
            status.position + age.min(0.22) * speed
        } else {
            status.position
        };
        let painter = ui.painter().with_clip_rect(body);
        let palette = theme::colors();
        let Some(index) = lyrics.current(position) else {
            if status.playing
                && let Some(first) = lyrics.lines.first()
            {
                wake_at(ui.ctx(), first.time - position, speed);
            }
            instrumental(&painter, body);
            return;
        };
        let line = &lyrics.lines[index];
        let next_line = lyrics.lines.get(index + 1).map(|next| next.time);
        let end = next_line.unwrap_or({
            if status.duration > line.time {
                status.duration
            } else {
                line.time + 5.0
            }
        });
        let key = LayoutKey {
            serial: status.lyrics_serial,
            translated: status.translation.visible,
            line: index,
            size: body.size(),
            pixels_per_point: ui.ctx().pixels_per_point(),
            end,
            accents: library.lyric_accents,
        };
        if self.layout.as_ref().is_none_or(|layout| layout.key != key) {
            self.layout = Some(WallLayout::new(&painter, key, line));
        }
        let layout = self.layout.as_ref().unwrap();
        let current_word = layout
            .words
            .iter()
            .enumerate()
            .filter(|(_, word)| word.time <= position)
            .max_by(|(_, a), (_, b)| a.time.total_cmp(&b.time));
        let current_row = current_word.map_or(0, |(_, word)| word.row);
        let first = current_row / ROWS_PER_PAGE * ROWS_PER_PAGE;
        let last = (first + ROWS_PER_PAGE).min(layout.rows);
        let rows_height = layout.rows.min(ROWS_PER_PAGE) as f32 * layout.row_step;
        let y = (body.top() + body.height() * 0.40 - rows_height * 0.5).max(body.top() + 3.0);
        let origin = pos2(body.center().x, y);
        let pose = WallPose::new(
            origin + vec2(0.0, rows_height * 0.5),
            body.height(),
            position,
        );
        let entry = if !status.playing {
            1.0
        } else {
            let t = ((position - line.time) / (0.44 * speed.max(0.1))).clamp(0.0, 1.0);
            t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
        };
        let entry_offset = vec2(0.0, 11.0 * (1.0 - entry));
        let mut next = next_line;
        if layout.words.is_empty() {
            instrumental(&painter, body);
        }
        for (index, word) in layout.words.iter().enumerate() {
            if word.time > position {
                next = Some(next.map_or(word.time, |next| next.min(word.time)));
                continue;
            }
            if !(first..last).contains(&word.row) {
                continue;
            }
            let elapsed = (position - word.time) / speed.max(0.1);
            let t = if !status.playing {
                1.0
            } else {
                (elapsed / 0.34).clamp(0.0, 1.0)
            };
            let eased = t * t * (3.0 - 2.0 * t);
            let pos = origin + word.pos + entry_offset + vec2(0.0, (1.0 - eased) * 7.0);
            if pos.y + word.galley.size().y < body.top() || pos.y > body.bottom() {
                continue;
            }
            let speaking = current_word.is_some_and(|(active, _)| index == active);
            let opacity = eased * (0.74 + 0.26 * entry) * if speaking { 1.0 } else { 0.68 };
            if let Some(accent) = word.accent.filter(|_| word.show_emoji) {
                let size = layout.emoji_size;
                let x = if layout.rtl {
                    -size - 5.0
                } else {
                    word.galley.size().x + 5.0
                };
                let offset = vec2(x, (word.galley.size().y - size) * 0.50);
                let (center, scale) = pose.project(pos + offset + Vec2::splat(size * 0.5));
                paint_emoji(
                    &mut self.emoji,
                    &painter,
                    accent,
                    Rect::from_center_size(center, Vec2::splat(size * scale)),
                    opacity,
                );
            }
            let color = word.accent.map_or(palette.text, |accent| {
                let [r, g, b] = accent.rgb(palette.dark);
                Color32::from_rgb(r, g, b)
            });
            painter.add(
                pose.text(pos, word.galley.clone(), color)
                    .with_override_text_color(color)
                    .with_opacity_factor(opacity),
            );
        }
        if last == layout.rows
            && layout.words.iter().any(|word| word.time <= position)
            && let Some(translation) = &layout.translation
        {
            let offset = vec2(
                -translation.size().x / 2.0,
                (last - first) as f32 * layout.row_step + 13.0,
            );
            painter.add(
                pose.text(
                    origin + offset + entry_offset,
                    translation.clone(),
                    palette.muted,
                )
                .with_override_text_color(palette.muted)
                .with_opacity_factor(entry),
            );
        }
        if status.playing {
            if !layout.words.is_empty() {
                let interval = if library.low_power { 28 } else { 20 };
                ui.ctx()
                    .request_repaint_after(Duration::from_millis(interval));
            }
            if let Some(next) = next {
                wake_at(ui.ctx(), next - position, speed);
            }
        }
    }
}

fn wake_at(ctx: &Context, seconds: f32, speed: f32) {
    ctx.request_repaint_after(Duration::from_secs_f32(
        (seconds / speed.max(0.1)).clamp(0.012, 2.0),
    ));
}

fn instrumental(painter: &Painter, body: Rect) {
    painter.text(
        body.center(),
        Align2::CENTER_CENTER,
        "•••",
        FontId::proportional(27.0),
        theme::colors().muted,
    );
}

impl WallLayout {
    fn new(painter: &Painter, key: LayoutKey, line: &LyricLine) -> Self {
        let (words, _) = line.wall_words(key.end);
        let width = (key.size.x * 0.97).max(72.0);
        let font_size = (width * if line.rtl { 0.186 } else { 0.166 })
            .min(key.size.y * 0.18)
            .clamp(30.0, 105.0);
        let emoji_size = font_size * 0.77;
        let (words, rows, row_step) = place_words(
            painter,
            &words,
            width,
            font_size,
            emoji_size,
            line.rtl,
            key.accents,
        );
        let translation = if words.is_empty() {
            None
        } else {
            line.paragraphs.get(1).map(|paragraph| {
                let font = lyric_font((font_size * 0.37).clamp(14.0, 24.0));
                let mut job = egui::text::LayoutJob {
                    wrap: egui::text::TextWrapping {
                        max_width: width,
                        max_rows: 1,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                job.append(
                    &paragraph.display,
                    0.0,
                    TextFormat::simple(font, Color32::WHITE),
                );
                painter.layout_job(job)
            })
        };
        Self {
            key,
            words,
            translation,
            rows,
            row_step,
            emoji_size,
            rtl: line.rtl,
        }
    }
}

fn place_words(
    painter: &Painter,
    words: &[WallWord],
    width: f32,
    size: f32,
    emoji_size: f32,
    rtl: bool,
    accents: bool,
) -> (Vec<PlacedWord>, usize, f32) {
    let font = lyric_font(size);
    let mut placed = Vec::with_capacity(words.len());
    let mut widths = Vec::with_capacity(words.len());
    let gap = size * 0.20;
    let step = size * 1.12;
    let mut previous_badge = None;
    for (index, word) in words.iter().enumerate() {
        let accent = word.accent.filter(|_| accents);
        let show_emoji = word.emoji
            && accent.is_some_and(|accent| {
                let duplicate = previous_badge
                    .is_some_and(|(previous, at)| previous == accent && index - at == 1);
                if !duplicate {
                    previous_badge = Some((accent, index));
                }
                !duplicate
            });
        let badge = if show_emoji { emoji_size + 5.0 } else { 0.0 };
        let mut job = egui::text::LayoutJob::simple(
            word.display.clone(),
            font.clone(),
            Color32::WHITE,
            (width - badge).max(1.0),
        );
        job.sections[0].format.line_height = Some(step);
        job.wrap.max_rows = 1;
        let galley = painter.layout_job(job);
        widths.push(galley.size().x + badge);
        placed.push(PlacedWord {
            pos: Vec2::ZERO,
            row: 0,
            galley,
            time: word.time,
            accent,
            show_emoji,
        });
    }
    let mut rows = wrap_rows(&widths, width, gap);
    for ratio in [0.81, 0.65, 0.52] {
        if rows.len() >= ROWS_PER_PAGE {
            break;
        }
        let narrower = wrap_rows(&widths, width * ratio, gap);
        if (rows.len()..=ROWS_PER_PAGE).contains(&narrower.len()) {
            rows = narrower;
        }
    }
    let count = rows.len();
    let block_width = rows.iter().map(|(_, width)| *width).fold(0.0, f32::max);
    for (row, (range, row_width)) in rows.into_iter().enumerate() {
        let levels: Vec<_> = words[range.clone()].iter().map(|word| word.level).collect();
        let mut x = if rtl {
            block_width * 0.5 - row_width
        } else {
            -block_width * 0.5
        };
        for index in unicode_bidi::BidiInfo::reorder_visual(&levels) {
            let word = &mut placed[range.start + index];
            let badge = if word.show_emoji {
                emoji_size + 5.0
            } else {
                0.0
            };
            word.row = row;
            word.pos = vec2(
                x + if rtl { badge } else { 0.0 },
                (row % ROWS_PER_PAGE) as f32 * step,
            );
            x += word.galley.size().x + badge + gap;
        }
    }
    (placed, count, step)
}

fn wrap_rows(widths: &[f32], width: f32, gap: f32) -> Vec<(std::ops::Range<usize>, f32)> {
    let mut rows = Vec::new();
    let mut start = 0;
    let mut line = 0.0;
    for (index, &word) in widths.iter().enumerate() {
        if index > start && line + gap + word > width {
            rows.push((start..index, line));
            start = index;
            line = 0.0;
        }
        line += word + if index == start { 0.0 } else { gap };
    }
    if start < widths.len() {
        rows.push((start..widths.len(), line));
    }
    rows
}
