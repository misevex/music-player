// The player surface is painted with vector controls and one cached scene texture.
// Hover, press and panel transitions request frames only until they settle.

fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    for (name, path) in [
        ("interface", "C:/Windows/Fonts/segoeui.ttf"),
        ("semibold", "C:/Windows/Fonts/seguisb.ttf"),
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.into(), FontData::from_owned(bytes).into());
            if name == "interface" {
                fonts
                    .families
                    .get_mut(&FontFamily::Proportional)
                    .unwrap()
                    .insert(0, name.into());
            } else {
                let mut fallbacks = fonts.families[&FontFamily::Proportional].clone();
                fallbacks.insert(0, name.into());
                fonts
                    .families
                    .insert(FontFamily::Name("semibold".into()), fallbacks);
            }
        }
    }
    if !fonts
        .families
        .contains_key(&FontFamily::Name("semibold".into()))
    {
        fonts.families.insert(
            FontFamily::Name("semibold".into()),
            fonts.families[&FontFamily::Proportional].clone(),
        );
    }
    let mut emoji = fonts.families[&FontFamily::Proportional].clone();
    if let Ok(bytes) = std::fs::read("C:/Windows/Fonts/seguiemj.ttf") {
        fonts
            .font_data
            .insert("windows-emoji".into(), FontData::from_owned(bytes).into());
        emoji.insert(0, "windows-emoji".into());
    }
    fonts
        .families
        .insert(FontFamily::Name("lyric-emoji".into()), emoji);
    crate::word_wall::register_font(&mut fonts);
    ctx.set_fonts(fonts);
}

fn font(size: f32) -> FontId {
    FontId::proportional(size)
}
fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}
fn white(alpha: u8) -> Color32 {
    if theme::colors().dark {
        Color32::from_white_alpha(alpha)
    } else {
        Color32::from_black_alpha(alpha)
    }
}
fn at(rect: Rect, x: f32, y: f32) -> Pos2 {
    rect.min + vec2(x, y)
}
fn text(p: &Painter, pos: Pos2, anchor: Align2, value: impl ToString, size: f32, color: Color32) {
    p.text(pos, anchor, value.to_string(), font(size), color);
}
fn heading(p: &Painter, pos: Pos2, value: impl ToString, size: f32) {
    p.text(pos, Align2::LEFT_TOP, value.to_string(), strong(size), fg());
}
fn clipped(value: &str, length: usize) -> String {
    if value.chars().count() > length {
        format!(
            "{}…",
            value
                .chars()
                .take(length.saturating_sub(1))
                .collect::<String>()
        )
    } else {
        value.into()
    }
}

#[derive(Clone, Copy)]
enum Icon {
    Home,
    Library,
    Play,
    Pause,
    Stop,
    Previous,
    Next,
    Shuffle,
    Repeat,
    Volume,
    Muted,
    Queue,
    Expand,
    Open,
    Search,
    Translate,
    Settings,
    Heart,
    HeartFilled,
    Plus,
    Close,
    Headphones,
    Wave,
    Film,
}

fn icon(p: &Painter, center: Pos2, kind: Icon, size: f32, color: Color32) {
    let s = size / 24.0;
    let pt = |x: f32, y: f32| center + vec2(x * s, y * s);
    let stroke = Stroke::new(1.65_f32 * s, color);
    let line = |points: &[(f32, f32)]| {
        p.add(Shape::line(
            points.iter().map(|&(x, y)| pt(x, y)).collect(),
            stroke,
        ));
    };
    let polygon = |points: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(
            points.iter().map(|&(x, y)| pt(x, y)).collect(),
            color,
            Stroke::NONE,
        ));
    };
    match kind {
        Icon::Home => {
            line(&[(-9.0, -1.0), (0.0, -9.0), (9.0, -1.0)]);
            line(&[(-7.0, -2.0), (-7.0, 8.0), (7.0, 8.0), (7.0, -2.0)]);
        }
        Icon::Library => {
            line(&[(-8.0, -7.0), (-8.0, 8.0)]);
            line(&[(-3.0, -7.0), (-3.0, 8.0)]);
            line(&[(2.0, -7.0), (2.0, 8.0)]);
            line(&[(6.0, -7.0), (10.0, 8.0)]);
        }
        Icon::Film => {
            p.rect_stroke(
                Rect::from_center_size(center, vec2(20.0 * s, 16.0 * s)),
                3,
                stroke,
                StrokeKind::Inside,
            );
            for x in [-6.0, 6.0] {
                line(&[(x, -7.0), (x, 7.0)]);
            }
            for y in [-3.0, 3.0] {
                line(&[(-9.0, y), (-6.0, y)]);
                line(&[(6.0, y), (9.0, y)]);
            }
        }
        Icon::Play => polygon(&[(-5.0, -8.0), (8.0, 0.0), (-5.0, 8.0)]),
        Icon::Pause => {
            for x in [-4.0, 4.0] {
                p.rect_filled(
                    Rect::from_center_size(pt(x, 0.0), vec2(3.4 * s, 15.0 * s)),
                    1,
                    color,
                );
            }
        }
        Icon::Stop => {
            p.rect_filled(
                Rect::from_center_size(center, Vec2::splat(11.0 * s)),
                2,
                color,
            );
        }
        Icon::Previous | Icon::Next => {
            let d = if matches!(kind, Icon::Next) {
                1.0
            } else {
                -1.0
            };
            polygon(&[(-5.0 * d, -7.0), (5.0 * d, 0.0), (-5.0 * d, 7.0)]);
            line(&[(7.0 * d, -7.0), (7.0 * d, 7.0)]);
        }
        Icon::Shuffle => {
            line(&[(-9.0, -6.0), (-5.0, -6.0), (5.0, 6.0), (9.0, 6.0)]);
            line(&[(-9.0, 6.0), (-5.0, 6.0), (-2.0, 2.5)]);
            line(&[(2.0, -2.5), (5.0, -6.0), (9.0, -6.0)]);
            for d in [-1.0, 1.0] {
                line(&[(6.0, 3.0 * d), (9.0, 6.0 * d), (6.0, 9.0 * d)]);
            }
        }
        Icon::Repeat => {
            line(&[
                (-8.0, 1.0),
                (-8.0, -4.0),
                (-5.0, -7.0),
                (8.0, -7.0),
                (4.0, -10.0),
            ]);
            line(&[(8.0, -7.0), (5.0, -3.0)]);
            line(&[
                (8.0, -1.0),
                (8.0, 4.0),
                (5.0, 7.0),
                (-8.0, 7.0),
                (-4.0, 10.0),
            ]);
            line(&[(-8.0, 7.0), (-5.0, 3.0)]);
        }
        Icon::Volume | Icon::Muted => {
            line(&[
                (-9.0, -3.0),
                (-5.0, -3.0),
                (0.0, -8.0),
                (0.0, 8.0),
                (-5.0, 3.0),
                (-9.0, 3.0),
                (-9.0, -3.0),
            ]);
            if matches!(kind, Icon::Muted) {
                line(&[(4.0, -3.0), (10.0, 3.0)]);
                line(&[(4.0, 3.0), (10.0, -3.0)]);
            } else {
                line(&[(4.0, -4.0), (6.0, -2.0), (6.0, 2.0), (4.0, 4.0)]);
                line(&[(7.0, -7.0), (10.0, -3.0), (10.0, 3.0), (7.0, 7.0)]);
            }
        }
        Icon::Queue => {
            for y in [-6.0, 0.0, 6.0] {
                line(&[(-8.0, y), (4.0, y)]);
            }
            polygon(&[(7.0, 2.0), (12.0, 5.0), (7.0, 8.0)]);
        }
        Icon::Expand => {
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                line(&[(x * 3.0, y * 9.0), (x * 9.0, y * 9.0), (x * 9.0, y * 3.0)]);
            }
        }
        Icon::Open => {
            line(&[
                (-9.0, -4.0),
                (-9.0, -7.0),
                (-2.0, -7.0),
                (1.0, -4.0),
                (9.0, -4.0),
                (9.0, 8.0),
                (-9.0, 8.0),
                (-9.0, -4.0),
            ]);
            line(&[(-9.0, -2.0), (9.0, -2.0)]);
        }
        Icon::Search => {
            p.circle_stroke(pt(-2.0, -2.0), 6.0 * s, stroke);
            line(&[(3.0, 3.0), (9.0, 9.0)]);
        }
        Icon::Translate => {
            line(&[(-10.0, -6.0), (2.0, -6.0)]);
            line(&[(-4.0, -9.0), (-4.0, -6.0)]);
            line(&[(-1.0, -6.0), (-2.0, -2.0), (-6.0, 2.0), (-10.0, 4.0)]);
            line(&[(-8.0, -3.0), (-6.0, 0.0), (-2.0, 3.0)]);
            line(&[(1.0, 9.0), (6.0, -2.0), (11.0, 9.0)]);
            line(&[(3.0, 5.0), (9.0, 5.0)]);
        }
        Icon::Settings => {
            for (x, y) in [(-7.0, -4.0), (0.0, 5.0), (7.0, -1.0)] {
                line(&[(x, -9.0), (x, y - 2.0)]);
                line(&[(x, y + 2.0), (x, 9.0)]);
                p.circle_stroke(pt(x, y), 2.1 * s, stroke);
            }
        }
        Icon::Heart | Icon::HeartFilled => {
            let points: Vec<_> = (0..=40)
                .map(|i| {
                    let a = i as f32 / 40.0 * std::f32::consts::TAU;
                    let x = 16.0 * a.sin().powi(3) / 1.9;
                    let y = -(13.0 * a.cos()
                        - 5.0 * (2.0 * a).cos()
                        - 2.0 * (3.0 * a).cos()
                        - (4.0 * a).cos())
                        / 1.9;
                    pt(x, y)
                })
                .collect();
            if matches!(kind, Icon::HeartFilled) {
                let mut mesh = Mesh::default();
                mesh.colored_vertex(center, color);
                for point in points {
                    mesh.colored_vertex(point, color);
                }
                for edge in 1..41 {
                    mesh.add_triangle(0, edge, edge + 1);
                }
                p.add(Shape::mesh(mesh));
            } else {
                p.add(Shape::line(points, stroke));
            }
        }
        Icon::Plus => {
            line(&[(-7.0, 0.0), (7.0, 0.0)]);
            line(&[(0.0, -7.0), (0.0, 7.0)]);
        }
        Icon::Close => {
            line(&[(-5.0, -5.0), (5.0, 5.0)]);
            line(&[(5.0, -5.0), (-5.0, 5.0)]);
        }
        Icon::Headphones => {
            let points = (0..=20)
                .map(|i| {
                    let a = std::f32::consts::PI + i as f32 / 20.0 * std::f32::consts::PI;
                    pt(a.cos() * 8.0, a.sin() * 8.0)
                })
                .collect();
            p.add(Shape::line(points, stroke));
            for x in [-7.0, 7.0] {
                p.rect_stroke(
                    Rect::from_center_size(pt(x, 3.0), vec2(4.0 * s, 9.0 * s)),
                    2,
                    stroke,
                    StrokeKind::Inside,
                );
            }
        }
        Icon::Wave => {
            for (x, h) in [
                (-8.0, 5.0),
                (-4.0, 12.0),
                (0.0, 18.0),
                (4.0, 9.0),
                (8.0, 5.0),
            ] {
                line(&[(x, -h / 2.0), (x, h / 2.0)]);
            }
        }
    }
}

fn panel(p: &Painter, rect: Rect, fill: Color32, radius: u8) {
    let radius = radius.min(8);
    // Shadows and highlights are a few vector primitives, not blur passes.
    p.rect_filled(
        rect.translate(vec2(0.0, 1.0)),
        radius,
        Color32::from_black_alpha(12),
    );
    p.rect_filled(rect, radius, fill);
    p.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0_f32, line()),
        StrokeKind::Inside,
    );
    p.hline(
        rect.left() + radius as f32..=rect.right() - radius as f32,
        rect.top() + 0.5,
        Stroke::new(1.0_f32, white(16)),
    );
}

fn blend_color(a: Color32, b: Color32, fraction: f32) -> Color32 {
    let mix = |x: u8, y: u8| egui::lerp(f32::from(x)..=f32::from(y), fraction).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

fn control(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    rect: Rect,
    kind: Icon,
    label: &str,
    selected: bool,
) -> Response {
    let response = ui.interact(rect, Id::new(id), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool(response.id.with("hover"), response.hovered());
    let press = ui.ctx().animate_bool_with_time(
        response.id.with("press"),
        response.is_pointer_button_down_on(),
        ui.style().animation_time.min(0.1),
    );
    let painted = rect.shrink(press * 1.5);
    ui.painter().rect_filled(
        painted,
        11,
        if selected {
            theme::colors().panel
        } else {
            white((hover * 17.0) as u8)
        },
    );
    if selected {
        ui.painter().rect_stroke(
            painted,
            11,
            Stroke::new(1.0_f32, white(20)),
            StrokeKind::Inside,
        );
    }
    icon(
        ui.painter(),
        painted.center(),
        kind,
        19.0 - press,
        if selected {
            fg()
        } else {
            Color32::from(egui::lerp(Rgba::from(muted())..=Rgba::from(fg()), hover))
        },
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(label)
}

fn favorite_button(ui: &mut Ui, id: impl std::hash::Hash, rect: Rect, favorite: bool) -> bool {
    let response = ui.interact(rect, Id::new(id), Sense::click());
    let clicked = response.clicked();
    let selected = favorite ^ clicked;
    let now = ui.input(|input| input.time);
    let burst = response.id.with("burst");
    let progress = ui.ctx().data_mut(|data| {
        if clicked && selected {
            data.insert_temp(burst, now);
        }
        let progress = data
            .get_temp::<f64>(burst)
            .map(|start| ((now - start) / 0.36) as f32);
        if !selected || progress.is_some_and(|t| t >= 1.0) {
            data.remove::<f64>(burst);
            None
        } else {
            progress
        }
    });
    let red = Color32::from_rgb(240, 56, 83);
    let hover = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        response.hovered() || response.has_focus(),
        0.14,
    );
    let center = rect.center();
    let mut size = 19.0 + hover * 1.2;
    if let Some(t) = progress {
        let travel = 1.0 - (1.0 - t).powi(2);
        let fade = (1.0 - t).powi(2);
        size += (t * std::f32::consts::PI).sin() * fade * 9.0;
        for i in 0..6 {
            let angle = -2.95 + i as f32 * 0.55;
            let direction = vec2(angle.cos(), angle.sin());
            ui.painter().circle_filled(
                center + direction * (8.0 + 13.0 * travel),
                (1.2 + (i % 2) as f32 * 0.55) * (1.0 - 0.45 * t),
                red.gamma_multiply(fade),
            );
        }
        ui.ctx().request_repaint();
    }
    let (glyph, color) = if selected {
        (Icon::HeartFilled, red)
    } else {
        (Icon::Heart, blend_color(muted(), fg(), hover))
    };
    icon(ui.painter(), center, glyph, size, color);
    let label = if selected {
        "Remove from favorites"
    } else {
        "Add to favorites"
    };
    response.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, selected, label));
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(label);
    clicked
}

fn action(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    rect: Rect,
    label: &str,
    kind: Icon,
    bright: bool,
) -> Response {
    let response = ui.interact(rect, Id::new(id), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool(response.id.with("hover"), response.hovered());
    let press = ui.ctx().animate_bool_with_time(
        response.id.with("press"),
        response.is_pointer_button_down_on(),
        ui.style().animation_time.min(0.1),
    );
    let r = rect.shrink(press * 1.5).translate(vec2(0.0, -hover));
    let fill = if bright {
        fg()
    } else {
        white(22 + (hover * 12.0) as u8)
    };
    let color = if bright {
        theme::colors().inverse
    } else {
        fg()
    };
    ui.painter().rect_filled(r, 12, fill);
    ui.painter().rect_stroke(
        r,
        12,
        Stroke::new(1.0_f32, white(if bright { 30 } else { 22 })),
        StrokeKind::Inside,
    );
    icon(
        ui.painter(),
        pos2(r.left() + 21.0, r.center().y),
        kind,
        17.0,
        color,
    );
    ui.painter().text(
        pos2(r.center().x + 9.0, r.center().y),
        Align2::CENTER_CENTER,
        label,
        strong(12.0),
        color,
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

impl Luma {
    fn queue(&mut self, ui: &mut Ui, r: Rect) {
        let c = theme::colors();
        panel(ui.painter(), r, c.panel, 16);
        heading(ui.painter(), at(r, 19.0, 15.0), "Up next", 21.0);
        let add = Rect::from_center_size(r.right_top() + vec2(-66.0, 30.0), Vec2::splat(30.0));
        if control(ui, "queue-add", add, Icon::Plus, "Add files", false).clicked() {
            self.open(ui.ctx());
        }
        if control(
            ui,
            "queue-close",
            add.translate(vec2(34.0, 0.0)),
            Icon::Close,
            "Close queue",
            false,
        )
        .clicked()
        {
            self.queue_open = false;
        }
        let current = self
            .audio
            .status
            .id
            .and_then(|id| self.library.tracks.get(id));
        if let Some(track) = current {
            let item = Rect::from_min_size(at(r, 16.0, 57.0), vec2(r.width() - 32.0, 58.0));
            ui.painter().rect_filled(item, 10, c.inset);
            icon(
                ui.painter(),
                item.left_center() + vec2(22.0, 0.0),
                Icon::Wave,
                17.0,
                c.text,
            );
            text(
                ui.painter(),
                item.left_center() + vec2(44.0, -11.0),
                Align2::LEFT_CENTER,
                "Now playing",
                10.0,
                c.muted,
            );
            text(
                ui.painter(),
                item.left_center() + vec2(44.0, 10.0),
                Align2::LEFT_CENTER,
                clipped(&track.display_title(), 38),
                13.0,
                c.text,
            );
        }
        let top = if current.is_some() { 135.0 } else { 64.0 };
        let body = Rect::from_min_max(at(r, 12.0, top), r.max - vec2(12.0, 14.0));
        let next = self.audio.status.id.map_or(0, |id| id + 1);
        let len = self.library.tracks.len();
        let ordered = !self.library.shuffle && self.library.repeat != Repeat::One;
        let wrap = if self.library.repeat == Repeat::All && ordered {
            next.min(len)
        } else {
            0
        };
        let items = len.saturating_sub(next) + wrap;
        if items == 0 || !ordered {
            let label = if self.library.tracks.is_empty() {
                "Add music or video to the queue"
            } else if self.library.shuffle {
                "Shuffle is on"
            } else if !ordered {
                "Repeating the current track"
            } else {
                "End of queue"
            };
            text(
                ui.painter(),
                body.center(),
                Align2::CENTER_CENTER,
                label,
                13.0,
                c.muted,
            );
            return;
        }
        let mut play = None;
        ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
            ui.set_clip_rect(body);
            ScrollArea::vertical().id_salt("up-next-list").show_rows(
                ui,
                49.0,
                items,
                |ui, rows| {
                    for row in rows {
                        let id = (next + row) % len;
                        let track = &self.library.tracks[id];
                        let (rect, response) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 49.0), Sense::click());
                        let hover = ui.ctx().animate_bool(response.id, response.hovered());
                        ui.painter()
                            .rect_filled(rect, 9, white((15.0 * hover) as u8));
                        icon(
                            ui.painter(),
                            rect.left_center() + vec2(22.0, 0.0),
                            if crate::model::is_video(&track.path) {
                                Icon::Film
                            } else {
                                Icon::Wave
                            },
                            16.0,
                            c.muted,
                        );
                        text(
                            ui.painter(),
                            rect.left_center() + vec2(44.0, -8.0),
                            Align2::LEFT_CENTER,
                            clipped(&track.display_title(), 39),
                            13.0,
                            c.text,
                        );
                        text(
                            ui.painter(),
                            rect.left_center() + vec2(44.0, 11.0),
                            Align2::LEFT_CENTER,
                            clipped(&track.artist, 44),
                            10.0,
                            c.muted,
                        );
                        response.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::Button,
                                true,
                                format!("Play {}", track.display_title()),
                            )
                        });
                        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            play = Some(id);
                        }
                    }
                },
            );
        });
        if let Some(id) = play {
            self.play(id);
        }
    }

    fn track_list(&mut self, ui: &mut Ui, r: Rect, compact: bool) {
        let query = self.search.to_lowercase();
        let album = if compact || !self.album_view {
            None
        } else {
            self.selected_album
                .as_ref()
                .map(|(name, artist)| (name.as_str(), artist.as_str()))
        };
        let mut indices: Vec<_> = self
            .library
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                (self.page != Page::Favorites || t.favorite)
                    && album.is_none_or(|key| t.album_key() == Some(key))
                    && (query.is_empty()
                        || t.title.to_lowercase().contains(&query)
                        || t.artist.to_lowercase().contains(&query)
                        || t.album.to_lowercase().contains(&query))
            })
            .map(|(id, _)| id)
            .collect();
        if album.is_some() {
            indices.sort_by_key(|&id| {
                let track = &self.library.tracks[id];
                (
                    track.disc.max(1),
                    if track.number == 0 {
                        u32::MAX
                    } else {
                        track.number
                    },
                    id,
                )
            });
        }
        let mut play = None;
        let mut favorite = None;
        let mut remove = None;
        ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
            ui.set_clip_rect(r);
            ui.spacing_mut().item_spacing.y = 5.0;
            ScrollArea::vertical()
                .id_salt(if compact {
                    "queue-scroll"
                } else {
                    "library-scroll"
                })
                .auto_shrink([false, false])
                .show_rows(ui, 62.0, indices.len(), |ui, range| {
                    for position in range {
                        let id = indices[position];
                        let track = &self.library.tracks[id];
                        let (rect, response) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::click());
                        let active = self.audio.status.id == Some(id);
                        let hover = ui
                            .ctx()
                            .animate_bool(response.id.with("row"), response.hovered());
                        ui.painter().rect_filled(
                            rect.shrink(1.0),
                            10,
                            white(if active { 14 } else { (hover * 8.0) as u8 }),
                        );
                        if active {
                            ui.painter().rect_filled(
                                Rect::from_min_size(rect.min + vec2(1.0, 19.0), vec2(2.0, 24.0)),
                                1,
                                accent(),
                            );
                        }
                        let cover =
                            Rect::from_min_size(rect.min + vec2(10.0, 10.0), Vec2::splat(42.0));
                        ui.painter().rect_filled(cover, 8, theme::colors().inset);
                        let request = if active {
                            ArtworkRequest::Playing
                        } else {
                            ArtworkRequest::Visible
                        };
                        if let Some(art) = self.catalog.get(track, request) {
                            art.paint(ui, cover, 8);
                        } else {
                            icon(
                                ui.painter(),
                                cover.center(),
                                if crate::model::is_video(&track.path) {
                                    Icon::Film
                                } else if active && self.audio.status.playing {
                                    Icon::Wave
                                } else {
                                    Icon::Headphones
                                },
                                18.0,
                                if active { accent() } else { white(110) },
                            );
                        }
                        let count = if compact {
                            20
                        } else {
                            ((rect.width() - 200.0) / 7.0).max(22.0) as usize
                        };
                        ui.painter().text(
                            rect.min + vec2(64.0, 12.0),
                            Align2::LEFT_TOP,
                            clipped(&track.display_title(), count),
                            strong(12.0),
                            if active { accent() } else { fg() },
                        );
                        text(
                            ui.painter(),
                            rect.min + vec2(64.0, 37.0),
                            Align2::LEFT_TOP,
                            clipped(
                                &crate::lyrics::display_text(
                                    &if track.album.is_empty() || compact {
                                        track.artist.clone()
                                    } else {
                                        format!("{} · {}", track.artist, track.album)
                                    },
                                ),
                                count,
                            ),
                            10.0,
                            muted(),
                        );
                        if !compact {
                            text(
                                ui.painter(),
                                pos2(rect.right() - 77.0, rect.center().y),
                                Align2::RIGHT_CENTER,
                                track.format(),
                                10.0,
                                muted(),
                            );
                            if favorite_button(
                                ui,
                                ("favorite", id),
                                Rect::from_center_size(
                                    pos2(rect.right() - 28.0, rect.center().y),
                                    Vec2::splat(32.0),
                                ),
                                track.favorite,
                            ) {
                                favorite = Some(id);
                            }
                        }
                        response.context_menu(|ui| {
                            if ui.button("Play").clicked() {
                                play = Some(id);
                                ui.close();
                            }
                            if !crate::model::is_video(&track.path)
                                && ui
                                    .add_enabled(
                                        self.recognition_job.is_none(),
                                        Button::new("Identify by sound…"),
                                    )
                                    .clicked()
                            {
                                self.recognition_prompt = Some(track.path.clone());
                                ui.close();
                            }
                            if ui.button("Remove from queue").clicked() {
                                remove = Some(id);
                                ui.close();
                            }
                        });
                        response.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::Button,
                                true,
                                format!("Play {}", track.display_title()),
                            )
                        });
                        if response.on_hover_cursor(CursorIcon::PointingHand).clicked()
                            && (compact
                                || ui.input(|i| {
                                    i.pointer
                                        .interact_pos()
                                        .is_some_and(|pos| pos.x < rect.right() - 47.0)
                                }))
                        {
                            play = Some(id);
                        }
                    }
                });
        });
        if let Some(id) = favorite {
            self.library.tracks[id].favorite ^= true;
            self.save();
        }
        if let Some(id) = play {
            self.play(id);
        }
        if let Some(id) = remove {
            self.remove_track(id);
        }
    }

    fn collection(&mut self, ui: &mut Ui, r: Rect) {
        panel(ui.painter(), r, theme::colors().inset, 22);
        heading(
            ui.painter(),
            at(r, 30.0, 26.0),
            if self.page == Page::Favorites {
                "Favorites"
            } else {
                "Your library"
            },
            28.0,
        );
        text(
            ui.painter(),
            at(r, 31.0, 77.0),
            Align2::LEFT_CENTER,
            "Your files, all in one place.",
            12.0,
            muted(),
        );
        let search = Rect::from_min_size(at(r, r.width() - 286.0, 30.0), vec2(255.0, 36.0));
        ui.painter().rect_filled(search, 10, white(5));
        icon(
            ui.painter(),
            search.min + vec2(17.0, 18.0),
            Icon::Search,
            16.0,
            muted(),
        );
        ui.scope_builder(
            UiBuilder::new().max_rect(search.shrink2(vec2(35.0, 7.0))),
            |ui| {
                ui.add(
                    TextEdit::singleline(&mut self.search)
                        .frame(false)
                        .hint_text("Search your library")
                        .desired_width(190.0),
                );
            },
        );
        if pill(
            ui,
            "library-all",
            Rect::from_min_size(at(r, 30.0, 106.0), vec2(80.0, 31.0)),
            "All files",
            self.page != Page::Favorites && !self.album_view,
        )
        .clicked()
        {
            self.page = Page::Library;
            self.album_view = false;
            self.selected_album = None;
        }
        if pill(
            ui,
            "library-fav",
            Rect::from_min_size(at(r, 118.0, 106.0), vec2(92.0, 31.0)),
            "Favorites",
            self.page == Page::Favorites,
        )
        .clicked()
        {
            self.page = Page::Favorites;
            self.album_view = false;
            self.selected_album = None;
        }
        if pill(
            ui,
            "library-albums",
            Rect::from_min_size(at(r, 218.0, 106.0), vec2(78.0, 31.0)),
            "Albums",
            self.album_view,
        )
        .clicked()
        {
            self.page = Page::Library;
            self.album_view = true;
            self.selected_album = None;
        }
        let body = Rect::from_min_max(at(r, 22.0, 157.0), r.max - vec2(22.0, 20.0));
        if self.library.tracks.is_empty() {
            icon(
                ui.painter(),
                body.center() - vec2(0.0, 49.0),
                Icon::Open,
                40.0,
                muted(),
            );
            text(
                ui.painter(),
                body.center(),
                Align2::CENTER_CENTER,
                "Start with something you love.",
                21.0,
                fg(),
            );
            if action(
                ui,
                "empty-library-open",
                Rect::from_center_size(body.center() + vec2(0.0, 64.0), vec2(130.0, 40.0)),
                "Add files",
                Icon::Plus,
                true,
            )
            .clicked()
            {
                self.open(ui.ctx());
            }
        } else if self.album_view && self.selected_album.is_none() {
            self.albums(ui, body);
        } else if let Some((name, artist)) =
            self.selected_album.as_ref().filter(|_| self.album_view)
        {
            heading(
                ui.painter(),
                at(body, 11.0, 3.0),
                crate::lyrics::display_text(&clipped(&format!("{name} · {artist}"), 64)),
                19.0,
            );
            self.track_list(ui, Rect::from_min_max(at(body, 0.0, 38.0), body.max), false);
        } else {
            self.track_list(ui, body, false);
        }
    }

    fn albums(&mut self, ui: &mut Ui, body: Rect) {
        let query = self.search.to_lowercase();
        let mut groups =
            std::collections::BTreeMap::<(&str, &str), Vec<&crate::model::Track>>::new();
        for track in &self.library.tracks {
            if let Some((name, artist)) = track.album_key()
                && (query.is_empty()
                    || name.to_lowercase().contains(&query)
                    || artist.to_lowercase().contains(&query))
            {
                groups.entry((name, artist)).or_default().push(track);
            }
        }
        if groups.is_empty() {
            let label = if self
                .library
                .tracks
                .iter()
                .any(|track| !track.indexed && !crate::model::is_video(&track.path))
            {
                "Reading album tags…"
            } else if query.is_empty() {
                "No album tags in your library"
            } else {
                "No matching albums"
            };
            text(
                ui.painter(),
                body.center(),
                Align2::CENTER_CENTER,
                label,
                15.0,
                muted(),
            );
            return;
        }
        let entries: Vec<_> = groups.into_iter().collect();
        let columns = (body.width() / 170.0).floor().max(1.0) as usize;
        let width = (body.width() - 13.0) / columns as f32;
        let height = width.min(209.0) + 32.0;
        let mut open = None;
        ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
            ui.set_clip_rect(body);
            ScrollArea::vertical()
                .id_salt("albums-grid")
                .auto_shrink([false, false])
                .show_rows(ui, height, entries.len().div_ceil(columns), |ui, rows| {
                    for row in rows {
                        let (area, _) = ui
                            .allocate_exact_size(vec2(body.width() - 13.0, height), Sense::hover());
                        for col in 0..columns {
                            let Some(&((name, artist), ref tracks)) =
                                entries.get(row * columns + col)
                            else {
                                break;
                            };
                            let tile = Rect::from_min_size(
                                at(area, col as f32 * width + 4.0, 2.0),
                                vec2(width - 10.0, height - 4.0),
                            );
                            let response = ui.interact(
                                tile,
                                Id::new(("album-tile", name, artist)),
                                Sense::click(),
                            );
                            if response.hovered() {
                                ui.painter().rect_filled(tile, 10, white(13));
                            }
                            let side = (tile.width() - 16.0).min(height - 58.0);
                            let image = Rect::from_center_size(
                                pos2(tile.center().x, tile.top() + 8.0 + side / 2.0),
                                Vec2::splat(side),
                            );
                            ui.painter().rect_filled(image, 9, theme::colors().panel);
                            if let Some(art) = tracks.iter().take(3).find_map(|track| {
                                self.catalog.get(track, ArtworkRequest::Local).cloned()
                            }) {
                                art.paint(ui, image, 9);
                            } else {
                                icon(ui.painter(), image.center(), Icon::Wave, 35.0, muted());
                            }
                            let len = (side / 7.1) as usize;
                            heading(
                                ui.painter(),
                                pos2(image.left(), image.bottom() + 10.0),
                                crate::lyrics::display_text(&clipped(name, len)),
                                13.0,
                            );
                            text(
                                ui.painter(),
                                pos2(image.left(), image.bottom() + 34.0),
                                Align2::LEFT_CENTER,
                                crate::lyrics::display_text(&clipped(artist, len)),
                                11.0,
                                muted(),
                            );
                            response.widget_info(|| {
                                WidgetInfo::labeled(
                                    WidgetType::Button,
                                    true,
                                    format!("Open album {name}"),
                                )
                            });
                            if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                open = Some((name.to_owned(), artist.to_owned()));
                            }
                        }
                    }
                });
        });
        if let Some(album) = open {
            self.selected_album = Some(album);
            self.search.clear();
        }
    }

    fn dock(&mut self, ui: &mut Ui, r: Rect) {
        let c = theme::colors();
        let p = ui.painter().clone();
        panel(&p, r, c.panel, 16);
        let duration = self.audio.status.duration;
        let position = self.seek_preview.unwrap_or(self.audio.status.position);
        let progress = if duration > 0.0 {
            (position / duration).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let seek = Rect::from_min_max(r.min + vec2(17.0, 3.0), r.right_top() + vec2(-17.0, 19.0));
        let (response, preview) = focus_slider(
            ui,
            "dock-progress",
            seek,
            progress,
            duration > 0.0,
            "Playback position",
        );
        if let Some(value) = preview {
            self.seek_preview = Some(duration * value);
        }
        if (response.drag_stopped() || response.clicked())
            && let Some(value) = self.seek_preview.take()
        {
            self.audio.send(Command::Seek(value));
        }
        let y = r.top() + 51.0;
        let thumb = Rect::from_center_size(pos2(r.left() + 37.0, y), Vec2::splat(42.0));
        if let Some(art) = self.current_artwork() {
            art.paint(ui, thumb, 8);
        } else if self.pending_media.is_none()
            && self.audio.status.has_video
            && let Some(texture) = self.video_texture
        {
            egui::Image::new((texture, thumb.size()))
                .corner_radius(8)
                .paint_at(ui, thumb);
        } else {
            p.rect_filled(thumb, 8, c.inset);
            icon(&p, thumb.center(), Icon::Wave, 18.0, c.muted);
        }
        let track = self
            .audio
            .status
            .id
            .and_then(|id| self.library.tracks.get(id));
        let title = crate::lyrics::display_text(&clipped(
            &track.map_or_else(
                || "Nothing playing".into(),
                crate::model::Track::display_title,
            ),
            31,
        ));
        let artist = crate::lyrics::display_text(&clipped(
            track.map_or("Open a song or video", |t| t.artist.as_str()),
            32,
        ));
        p.text(
            thumb.right_center() + vec2(12.0, -9.0),
            Align2::LEFT_CENTER,
            title,
            strong(13.0),
            c.text,
        );
        text(
            &p,
            thumb.right_center() + vec2(12.0, 10.0),
            Align2::LEFT_CENTER,
            artist,
            11.0,
            c.muted,
        );
        let info = Rect::from_min_size(thumb.min, vec2((r.width() * 0.25).min(260.0), 42.0));
        let response = ui.interact(info, Id::new("dock-now-playing"), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Show now playing"));
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.page = Page::Listen;
        }
        let x = r.center().x;
        for (index, (dx, kind, label, active)) in [
            (-96.0, Icon::Shuffle, "Shuffle", self.library.shuffle),
            (-52.0, Icon::Previous, "Previous track", false),
            (52.0, Icon::Next, "Next track", false),
            (
                96.0,
                Icon::Repeat,
                "Repeat",
                self.library.repeat != Repeat::Off,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if control(
                ui,
                ("dock-transport", index),
                Rect::from_center_size(pos2(x + dx, y), Vec2::splat(34.0)),
                kind,
                label,
                active,
            )
            .clicked()
            {
                match index {
                    0 => {
                        self.library.shuffle ^= true;
                        self.save();
                    }
                    1 => self.previous(),
                    2 => self.next(false),
                    _ => {
                        self.library.repeat = self.library.repeat.cycle();
                        self.save();
                    }
                }
            }
        }
        if self.library.repeat == Repeat::One {
            text(
                &p,
                pos2(x + 107.0, y + 9.0),
                Align2::CENTER_CENTER,
                "1",
                8.0,
                c.text,
            );
        }
        let play = Rect::from_center_size(pos2(x, y), Vec2::splat(42.0));
        let response = ui.interact(play, Id::new("dock-play"), Sense::click());
        let hover = ui
            .ctx()
            .animate_bool(response.id.with("hover"), response.hovered());
        let press = ui.ctx().animate_bool(
            response.id.with("press"),
            response.is_pointer_button_down_on(),
        );
        p.circle_filled(play.center(), 20.0 + hover * 2.0 - press * 3.0, c.text);
        icon(
            &p,
            play.center(),
            if self.audio.status.playing {
                Icon::Pause
            } else {
                Icon::Play
            },
            22.0,
            c.inverse,
        );
        response.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                true,
                if self.audio.status.playing {
                    "Pause"
                } else {
                    "Play"
                },
            )
        });
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            if self.library.tracks.is_empty() {
                self.open(ui.ctx());
            } else {
                self.toggle();
            }
        }
        text(
            &p,
            pos2(x + 128.0, y),
            Align2::LEFT_CENTER,
            format!("{} / {}", timestamp(position), timestamp(duration)),
            10.0,
            c.muted,
        );
        if control(
            ui,
            "dock-stop",
            Rect::from_center_size(pos2(r.left() + 263.0, y), Vec2::splat(27.0)),
            Icon::Stop,
            "Stop playback",
            false,
        )
        .clicked()
        {
            self.stop();
        }
        let right = r.right() - 29.0;
        for (index, (kind, label, active)) in [
            (Icon::Queue, "Up next", self.queue_open),
            (
                if self.muted {
                    Icon::Muted
                } else {
                    Icon::Volume
                },
                "Mute or unmute",
                false,
            ),
            (
                Icon::Expand,
                if self.fullscreen {
                    "Exit fullscreen"
                } else {
                    "Fullscreen"
                },
                self.fullscreen,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if self.page == Page::Listen && index == 0 {
                continue;
            }
            let dx = [148.0, 114.0, 0.0][index];
            if control(
                ui,
                ("dock-tools", index),
                Rect::from_center_size(pos2(right - dx, y), Vec2::splat(30.0)),
                kind,
                label,
                active,
            )
            .clicked()
            {
                match index {
                    0 => {
                        self.queue_open ^= true;
                        self.devices_open = false;
                        self.options_open = false;
                    }
                    1 => {
                        self.muted ^= true;
                        self.audio.send(Command::Volume(if self.muted {
                            0.0
                        } else {
                            self.library.volume
                        }));
                    }
                    _ => self.set_fullscreen(ui.ctx(), !self.fullscreen),
                }
            }
        }
        let volume = Rect::from_min_size(pos2(right - 93.0, y - 10.0), vec2(67.0, 20.0));
        let (response, value) = focus_slider(
            ui,
            "dock-volume",
            volume,
            if self.muted { 0.0 } else { self.library.volume },
            true,
            "Volume",
        );
        if let Some(value) = value {
            self.muted = false;
            self.library.volume = value;
            self.audio.send(Command::Volume(value));
        }
        if response.drag_stopped() || response.clicked() {
            self.save();
        }
    }
}

fn pill(ui: &mut Ui, id: impl std::hash::Hash, r: Rect, label: &str, selected: bool) -> Response {
    let response = ui.interact(r, Id::new(id), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool(response.id.with("hover"), response.hovered());
    ui.painter().rect_filled(
        r,
        8,
        white(if selected { 18 } else { (hover * 10.0) as u8 }),
    );
    text(
        ui.painter(),
        r.center(),
        Align2::CENTER_CENTER,
        label,
        11.0,
        if selected { fg() } else { muted() },
    );
    response
        .widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, label));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn vertical_gradient(p: &Painter, r: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    for (pos, color) in [
        (r.left_top(), top),
        (r.right_top(), top),
        (r.right_bottom(), bottom),
        (r.left_bottom(), bottom),
    ] {
        mesh.colored_vertex(pos, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(Shape::mesh(mesh));
}

impl eframe::App for Luma {
    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        let palette = match self.library.theme {
            crate::model::Theme::Light => theme::Palette::LIGHT,
            crate::model::Theme::Dark => theme::Palette::DARK,
        };
        palette.bg.to_normalized_gamma_f32()
    }
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        theme::select(self.library.theme);
        #[cfg(all(windows, target_arch = "x86_64"))]
        self.updates.poll(ctx);
        self.sync_fullscreen(ctx, frame);
        if self.devices.poll() && self.devices.state.image_key != self.device_image_key {
            self.device_image_key = self.devices.state.image_key.clone();
            self.device_texture = self.devices.state.image.as_ref().map(|image| {
                ctx.load_texture(
                    "audio-output-image",
                    (**image).clone(),
                    TextureOptions::LINEAR,
                )
            });
        }
        if !self.backdrop_set {
            native_backdrop(
                frame,
                self.library.theme == crate::model::Theme::Dark,
                self.fullscreen,
            );
            self.backdrop_set = true;
        }
        if self.audio.poll() {
            self.remember_position();
            self.next(true);
        }
        if self.pending_media.is_some()
            && self.pending_media == self.audio.status.id
            && !self.audio.status.loading
        {
            self.pending_media = None;
        }
        #[cfg(windows)]
        if let Ok(paths) = self.launch_requests.try_recv() {
            if ctx.input(|input| input.viewport().minimized == Some(true)) {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            }
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            if !paths.is_empty() {
                self.import_media(paths, true);
            }
            ctx.request_repaint();
        }
        if !self.audio.status.audio_output.is_empty()
            && self.audio.status.audio_output != self.output_choice
        {
            self.output_choice = self.audio.status.audio_output.clone();
            self.devices.select(self.output_choice.clone());
        }
        if self.audio.status.lyrics_serial != self.lyrics_serial {
            self.lyrics_serial = self.audio.status.lyrics_serial;
            self.lyrics_scroll = 0.0;
            self.lyrics_follow = true;
        }
        if self.video_texture.is_none()
            && let Some(video) = &self.audio.video
            && let Ok(mut video) = video.lock()
        {
            self.video_texture = Some(video.register(frame));
        }
        let now = ctx.input(|i| i.time);
        if self.catalog.poll(ctx, &mut self.library.tracks) {
            self.library_scan_save = Some(now + 0.6);
        }
        if let Some(deadline) = self.library_scan_save {
            if now >= deadline {
                self.library_scan_save = None;
                self.save();
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(deadline - now));
            }
        }
        #[cfg(windows)]
        self.update_media_session(ctx, frame);
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        if pointer != self.last_pointer
            || ctx.input(|i| {
                i.pointer.any_pressed() || i.events.iter().any(|e| matches!(e, Event::Key { .. }))
            })
        {
            self.interaction_at = now;
            self.last_pointer = pointer;
        }
        if self.audio.status.id != self.last_media_id {
            self.last_media_id = self.audio.status.id;
            self.cover_changed_at = now;
            self.enlarged_cover = false;
        }
        if self.page == Page::Listen || (self.audio.status.has_video && !self.previous_video) {
            self.queue_open = false;
        }
        if self.page != Page::Settings {
            self.devices_open = false;
            self.options_open = false;
        }
        self.previous_video = self.audio.status.has_video;
        if self.audio.status.metadata_serial != self.metadata_serial {
            self.metadata_serial = self.audio.status.metadata_serial;
            self.cover_changed_at = now;
            let mut changed = false;
            if let Some(track) = self
                .audio
                .status
                .id
                .and_then(|id| self.library.tracks.get_mut(id))
            {
                if !self.audio.status.title.is_empty() && track.title != self.audio.status.title {
                    track.title = self.audio.status.title.clone();
                    changed = true;
                }
                if !self.audio.status.artist.is_empty() && track.artist != self.audio.status.artist
                {
                    track.artist = self.audio.status.artist.clone();
                    changed = true;
                }
                if !self.audio.status.album.is_empty() && track.album != self.audio.status.album {
                    track.album = self.audio.status.album.clone();
                    changed = true;
                }
            }
            if changed {
                self.save();
            }
        }
        if let Some(video) = &self.audio.video
            && let Ok(video) = video.lock()
        {
            video.set_visible(
                self.page == Page::Listen
                    && self.audio.status.has_video
                    && !ctx.input(|i| i.viewport().minimized.unwrap_or(false)),
            );
        }
        if let Some(error) = self.audio.status.error.take() {
            self.error = Some(error);
        }
        if let Some(receiver) = &self.files {
            match receiver.try_recv() {
                Ok(paths) => {
                    self.files = None;
                    if let Some(result) = paths {
                        match result {
                            DialogResult::DeviceImage(id, path) => {
                                self.library.device_images.insert(id.clone(), path.clone());
                                self.devices.set_image(id, path);
                                self.save();
                            }
                            DialogResult::Media(paths) => self.import(paths),
                            DialogResult::Subtitle(path) => {
                                self.audio.send(Command::Subtitle(path))
                            }
                            DialogResult::Screenshot(path) => {
                                self.audio.send(Command::Screenshot(path))
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.files = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let dropped = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect::<Vec<_>>()
        });
        if !dropped.is_empty() {
            self.import(dropped);
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        let update_dialog_open = self.updates.dialog_open();
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        let update_dialog_open = false;
        if self.lyric_search_form.is_none() && !update_dialog_open {
            self.shortcuts(ctx);
        }
        if self.lyric_search_form.is_none()
            && !update_dialog_open
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F11))
        {
            self.set_fullscreen(ctx, !self.fullscreen);
        }
        if self.lyric_search_form.is_none()
            && !update_dialog_open
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            if self.fullscreen {
                self.set_fullscreen(ctx, false);
            } else if self.enlarged_cover {
                self.enlarged_cover = false;
            } else {
                self.queue_open = false;
                self.options_open = false;
                self.devices_open = false;
            }
        }
        if !self.library.low_power && self.audio.status.playing {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            let r = ctx.viewport_rect();
            ui.set_clip_rect(r);
            let focus = self.page == Page::Listen && !self.audio.status.has_video;
            ui.painter().rect_filled(r, 0, theme::colors().bg);
            if focus {
                self.paint_artwork_backdrop(ui, r);
            } else {
                self.backdrop_colors = None;
            }
            if self.page != Page::Listen
                && self.audio.status.has_video
                && let Some(video) = &self.audio.video
            {
                crate::video::Video::skip_paint(video, ui);
            }
            let cinema =
                self.fullscreen && self.audio.status.has_video && self.page == Page::Listen;
            let controls_visible = !cinema
                || now - self.interaction_at < 2.5
                || self.options_open
                || self.queue_open
                || self.devices_open
                || self.files.is_some();
            if cinema && now - self.interaction_at < 2.5 {
                ctx.request_repaint_after(Duration::from_secs_f64(
                    2.5 - (now - self.interaction_at),
                ));
            }
            let controls_alpha =
                ctx.animate_bool_with_time(Id::new("cinema-controls"), controls_visible, 0.20);
            if cinema && controls_alpha < 0.01 {
                ctx.set_cursor_icon(CursorIcon::None);
            }
            if !cinema {
                self.chrome(ui, r, focus);
            }
            let base = if cinema {
                r
            } else if focus {
                let margin = (r.width() * 0.095).clamp(44.0, 200.0);
                Rect::from_min_max(at(r, margin, 96.0), r.max - vec2(margin, 46.0))
            } else {
                Rect::from_min_max(at(r, 24.0, 108.0), r.max - vec2(24.0, 140.0))
            };
            let now = ctx.input(|i| i.time);
            if self.last_page != self.page {
                self.page_changed_at = now;
                self.last_page = self.page;
            }
            let elapsed = if cinema || now < self.viewport_refresh_until {
                1.0
            } else {
                ((now - self.page_changed_at) / 0.32).clamp(0.0, 1.0) as f32
            };
            let reveal = 1.0 - (1.0 - elapsed).powi(3);
            if elapsed < 1.0 {
                ctx.request_repaint();
            }
            let offset = vec2(10.0 * (1.0 - reveal), 13.0 * (1.0 - reveal));
            ui.scope_builder(UiBuilder::new().max_rect(base), |ui| {
                ui.set_clip_rect(base);
                ui.multiply_opacity(reveal);
                match self.page {
                    Page::Home => self.home_view(ui, base.translate(offset)),
                    Page::Listen => self.stage(ui, base.translate(offset)),
                    Page::Library | Page::Favorites => self.collection(ui, base.translate(offset)),
                    Page::Settings => self.preferences(ui, base.translate(offset)),
                }
            });
            let queue_t = ctx.animate_bool_with_time(
                Id::new("queue-reveal"),
                self.queue_open && self.page != Page::Listen,
                0.29,
            );
            if queue_t > 0.001 && self.page != Page::Listen {
                let t = queue_t * queue_t * (3.0 - 2.0 * queue_t);
                let height = (r.height() - 210.0).clamp(290.0, 530.0);
                let queue = Rect::from_min_size(
                    r.right_bottom() - vec2(381.0, height + 109.0 - 27.0 * (1.0 - t)),
                    vec2(355.0, height),
                );
                ui.scope_builder(UiBuilder::new().max_rect(queue), |ui| {
                    ui.multiply_opacity(t);
                    ui.interact(queue, Id::new("queue-surface"), Sense::click());
                    self.queue(ui, queue);
                });
            }
            if cinema && controls_alpha > 0.01 {
                ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
                    ui.multiply_opacity(controls_alpha);
                    vertical_gradient(
                        ui.painter(),
                        Rect::from_min_size(r.min, vec2(r.width(), 120.0)),
                        Color32::from_black_alpha(210),
                        Color32::TRANSPARENT,
                    );
                    theme::select(crate::model::Theme::Dark);
                    self.chrome(ui, r, false);
                    theme::select(self.library.theme);
                });
            }
            if self.page == Page::Settings {
                self.playback_options(ui, base);
                self.device_popup(ui, base);
            }
            let dock = Rect::from_min_max(
                pos2(r.left() + 24.0, r.bottom() - 98.0),
                r.max - vec2(24.0, 16.0),
            );
            if !focus && (!cinema || controls_alpha > 0.01) {
                ui.scope_builder(UiBuilder::new().max_rect(dock), |ui| {
                    ui.multiply_opacity(if cinema { controls_alpha } else { 1.0 });
                    if cinema {
                        theme::select(crate::model::Theme::Dark);
                    }
                    self.dock(ui, dock);
                    theme::select(self.library.theme);
                });
            }
            if let Some(error) = self.error.clone() {
                let toast = Rect::from_center_size(
                    pos2(r.center().x, dock.top() - 29.0),
                    vec2((r.width() - 140.0).min(700.0), 44.0),
                );
                panel(ui.painter(), toast, theme::colors().inset, 12);
                text(
                    ui.painter(),
                    toast.left_center() + vec2(15.0, 0.0),
                    Align2::LEFT_CENTER,
                    clipped(&error, 90),
                    12.0,
                    fg(),
                );
                if control(
                    ui,
                    "dismiss-error",
                    Rect::from_center_size(
                        toast.right_center() - vec2(22.0, 0.0),
                        Vec2::splat(29.0),
                    ),
                    Icon::Close,
                    "Dismiss error",
                    false,
                )
                .clicked()
                {
                    self.error = None;
                }
            }
            if !self.fullscreen {
                ui.painter().rect_stroke(
                    r.shrink(0.5),
                    6,
                    Stroke::new(1.0_f32, white(28)),
                    StrokeKind::Inside,
                );
            }
            if !self.fullscreen && !ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
                let grip = Rect::from_min_size(r.max - vec2(15.0, 15.0), vec2(15.0, 15.0));
                let response = ui
                    .interact(grip, Id::new("window-resize"), Sense::drag())
                    .on_hover_cursor(CursorIcon::ResizeNwSe);
                if response.drag_started() {
                    ctx.send_viewport_cmd(ViewportCommand::BeginResize(ResizeDirection::SouthEast));
                }
            }
        });
        self.lyric_search_ui(ctx);
        self.recognition_ui(ctx);
        #[cfg(all(windows, target_arch = "x86_64"))]
        self.updates.dialog(ctx);
    }
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.save();
        if let Some(gl) = gl {
            self.audio.shutdown(gl);
        }
    }
}

#[cfg(windows)]
fn native_hwnd(frame: &eframe::Frame) -> Option<windows_sys::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::Win32(handle) = frame.window_handle().ok()?.as_raw() else {
        return None;
    };
    Some(handle.hwnd.get() as _)
}

#[cfg(windows)]
fn fullscreen_client_is_fitted(frame: &eframe::Frame) -> bool {
    use windows_sys::Win32::{
        Foundation::{POINT, RECT},
        Graphics::Gdi::{
            ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO,
            MonitorFromWindow,
        },
        UI::WindowsAndMessaging::{
            GetClientRect, GetWindowRect, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
        },
    };
    let Some(hwnd) = native_hwnd(frame) else {
        return true;
    };
    let mut monitor = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mut client = RECT::default();
    let mut outer = RECT::default();
    let mut origin = POINT::default();
    // Work in physical screen coordinates, including monitors with a negative origin.
    unsafe {
        let display = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(display, &mut monitor) == 0
            || GetClientRect(hwnd, &mut client) == 0
            || GetWindowRect(hwnd, &mut outer) == 0
            || ClientToScreen(hwnd, &mut origin) == 0
            || client.right == 0
            || client.bottom == 0
        {
            return true;
        }
        let target = monitor.rcMonitor;
        let dx = target.left - origin.x;
        let dy = target.top - origin.y;
        let dw = (target.right - target.left) - client.right;
        let dh = (target.bottom - target.top) - client.bottom;
        if (dx, dy, dw, dh) == (0, 0, 0, 0) {
            return true;
        }
        // Account for any non-client frame that Windows kept during the transition.
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            outer.left + dx,
            outer.top + dy,
            outer.right - outer.left + dw,
            outer.bottom - outer.top + dh,
            SWP_NOACTIVATE | SWP_NOZORDER,
        ) == 0
    }
}

#[cfg(not(windows))]
fn fullscreen_client_is_fitted(_: &eframe::Frame) -> bool {
    true
}

#[cfg(windows)]
fn native_backdrop(frame: &eframe::Frame, dark: bool, fullscreen: bool) {
    use windows_sys::Win32::{
        Graphics::Dwm::{DwmExtendFrameIntoClientArea, DwmSetWindowAttribute},
        UI::Controls::MARGINS,
    };
    let Some(hwnd) = native_hwnd(frame) else {
        return;
    };
    // HWND belongs to this frame and all pointed-to values outlive these calls.
    unsafe {
        let inset = 0;
        let margins = MARGINS {
            cxLeftWidth: inset,
            cxRightWidth: inset,
            cyTopHeight: inset,
            cyBottomHeight: inset,
        };
        DwmExtendFrameIntoClientArea(hwnd, &margins);
        let backdrop: u32 = 1;
        let dark: u32 = u32::from(dark);
        let corner: u32 = if fullscreen { 1 } else { 2 };
        DwmSetWindowAttribute(hwnd, 38, (&backdrop as *const u32).cast(), 4);
        DwmSetWindowAttribute(hwnd, 20, (&dark as *const u32).cast(), 4);
        DwmSetWindowAttribute(hwnd, 33, (&corner as *const u32).cast(), 4);
    }
}
#[cfg(not(windows))]
fn native_backdrop(_: &eframe::Frame, _: bool, _: bool) {}
