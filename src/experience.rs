#[derive(Clone, Copy)]
struct NavigationMotion {
    x: f32,
    velocity: f32,
    tilt: f32,
    glow_at: Pos2,
    updated_at: f64,
}

fn navigation_glass(ui: &mut Ui, tabs: Rect, page: &mut Page, artwork_tint: Option<Color32>) {
    let c = theme::colors();
    let painter = ui.painter().clone();
    let selected = match *page {
        Page::Home => Some(0),
        Page::Listen => Some(1),
        Page::Library | Page::Favorites => Some(2),
        _ => None,
    };
    let id = Id::new("navigation-glass");
    let (now, pointer, hover_pos) = ui.input(|input| {
        (
            input.time,
            input.pointer.interact_pos(),
            input.pointer.hover_pos(),
        )
    });
    let hovered = ui.rect_contains_pointer(tabs);
    let width = (tabs.width() - 24.0) / 3.0;
    let center = |index: f32| tabs.left() + 8.0 + width / 2.0 + index * (width + 4.0);
    let nearest = |x: f32| ((x - center(0.0)) / (width + 4.0)).round().clamp(0.0, 2.0) as usize;
    let pages = [
        (Page::Home, "Main", Icon::Home),
        (Page::Listen, "Now playing", Icon::Wave),
        (Page::Library, "Library", Icon::Library),
    ];
    let responses: [Response; 3] = std::array::from_fn(|index| {
        let boundary = |index: usize| match index {
            0 => tabs.left(),
            3 => tabs.right(),
            _ => center(index as f32) - (width + 4.0) / 2.0,
        };
        let rect = Rect::from_min_max(
            pos2(boundary(index), tabs.top()),
            pos2(boundary(index + 1), tabs.bottom()),
        );
        ui.interact(rect, id.with(index), Sense::click_and_drag())
    });
    let holding = responses.iter().any(Response::is_pointer_button_down_on);
    let tracking = if holding {
        pointer
    } else {
        hover_pos.filter(|_| hovered)
    };
    let pointer_x = pointer.filter(|_| holding).map(|pos| pos.x);
    let selected_x = center(selected.unwrap_or(0) as f32);
    let target = pointer_x
        .unwrap_or(selected_x)
        .clamp(center(0.0), center(2.0));
    let target_tilt = pointer_x.map_or(0.0, |x| {
        ((x - tabs.center().x) / tabs.width()).clamp(-0.5, 0.5) * 8.0
    });
    let motion = ui.ctx().data_mut(|data| {
        let motion = data.get_temp_mut_or_insert_with(id, || NavigationMotion {
            x: selected_x,
            velocity: 0.0,
            tilt: 0.0,
            glow_at: tabs.center(),
            updated_at: now,
        });
        let elapsed = ((now - motion.updated_at) * 60.0).clamp(0.0, 4.0) as f32;
        let steps = elapsed.ceil().max(1.0) as u32;
        let step = elapsed / steps as f32;
        let (stiffness, damping) = if pointer_x.is_some() {
            (0.16, 0.72_f32)
        } else {
            (0.12, 0.68_f32)
        };
        for _ in 0..steps {
            motion.velocity =
                (motion.velocity + (target - motion.x) * stiffness * step) * damping.powf(step);
            motion.x += motion.velocity * step;
        }
        if (motion.x - target).abs() <= 0.1 && motion.velocity.abs() <= 0.05 {
            motion.x = target;
            motion.velocity = 0.0;
        }
        if let Some(pos) = tracking {
            motion.glow_at = pos.clamp(tabs.min, tabs.max);
        }
        motion.tilt += (target_tilt - motion.tilt) * (1.0 - 0.88_f32.powf(elapsed));
        motion.updated_at = now;
        *motion
    });
    if (motion.x - target).abs() > 0.1
        || motion.velocity.abs() > 0.05
        || (motion.tilt - target_tilt).abs() > 0.05
    {
        ui.ctx().request_repaint();
    }
    let glow = ui
        .ctx()
        .animate_bool_with_time(id.with("glow"), hovered || holding, 0.30);
    let show =
        ui.ctx()
            .animate_bool_with_time(id.with("lens"), selected.is_some() || holding, 0.20);
    let tint = |color: Color32, alpha| {
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
    };
    let glass = artwork_tint.map_or(c.inset, |artwork| blend_color(c.inset, artwork, 0.24));
    let reflect = artwork_tint.map_or(c.muted, |artwork| blend_color(c.muted, artwork, 0.32));
    let slant = |x: f32| motion.tilt * (x - tabs.center().x) / tabs.width();
    painter.rect_filled(
        tabs.translate(vec2(0.0, 3.0)),
        26,
        Color32::from_black_alpha(42),
    );
    painter.rect_filled(tabs, 26, tint(glass, if c.dark { 177 } else { 190 }));
    if glow > 0.0 {
        navigation_gradient(&painter, tabs, |pos| {
            let distance = ((pos - motion.glow_at) / vec2(104.0, 46.0)).length();
            tint(
                reflect,
                ((1.0 - distance).max(0.0).powi(2) * glow * 52.0) as u8,
            )
        });
    }
    painter.rect_stroke(
        tabs,
        26,
        Stroke::new(1.0_f32, tint(reflect, 64)),
        StrokeKind::Inside,
    );
    if show > 0.0 {
        let wobble = if holding {
            ui.ctx().request_repaint();
            (now * 10.0).sin() as f32 * 0.8
        } else {
            0.0
        };
        let stretch = (motion.velocity.abs() / 56.0).min(0.25);
        let x = motion.x.clamp(center(0.0), center(2.0));
        let lens = Rect::from_center_size(
            pos2(x, tabs.center().y + slant(x) + wobble),
            vec2(
                (width * (1.0 + stretch)).min(2.0 * (x - tabs.left()).min(tabs.right() - x) - 6.0),
                tabs.height() - 8.0,
            ),
        );
        navigation_gradient(&painter, lens, |pos| {
            let y = (pos.y - lens.top()) / lens.height();
            let color = blend_color(blend_color(reflect, Color32::WHITE, 0.4), reflect, y);
            tint(
                color,
                (show
                    * (if c.dark {
                        105.0 - 57.0 * y
                    } else {
                        110.0 - 35.0 * y
                    })) as u8,
            )
        });
        painter.rect_stroke(
            lens,
            (lens.height() / 2.0).round() as u8,
            Stroke::new(1.0_f32, tint(reflect, (show * 125.0) as u8)),
            StrokeKind::Inside,
        );
    }
    for (index, ((target, label, glyph), response)) in pages.into_iter().zip(responses).enumerate()
    {
        let active = selected == Some(index);
        let lift = ui
            .ctx()
            .animate_bool_with_time(response.id.with("lift"), active, 0.35);
        let press = ui.ctx().animate_bool_with_time(
            response.id.with("press"),
            response.is_pointer_button_down_on(),
            0.10,
        );
        let x = center(index as f32);
        let y = tabs.center().y + slant(x);
        let color = if active || response.hovered() || response.has_focus() {
            c.text
        } else {
            c.muted
        };
        let bounce = (std::f32::consts::PI * lift).sin() * 0.55;
        icon(
            &painter,
            pos2(x, y - 8.5 - lift - bounce + press),
            glyph,
            17.0 * (1.0 + 0.12 * lift) - press,
            color,
        );
        painter.text(
            pos2(x, y + 8.0 + press),
            Align2::CENTER_CENTER,
            label,
            strong(11.0),
            color,
        );
        response
            .widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, label));
        let response = response.on_hover_cursor(CursorIcon::PointingHand);
        let choice = if response.drag_stopped() {
            pointer
                .filter(|pos| tabs.contains(*pos))
                .map(|pos| pages[nearest(pos.x)].0)
        } else {
            response.clicked().then_some(target)
        };
        if let Some(choice) = choice {
            *page = choice;
            ui.ctx().request_repaint();
        }
    }
}

fn navigation_gradient(painter: &Painter, rect: Rect, mut color: impl FnMut(Pos2) -> Color32) {
    let mut mesh = Mesh::default();
    let radius = rect.height() / 2.0;
    const ROWS: u32 = 12;
    const COLS: u32 = 16;
    for row in 0..=ROWS {
        let y = rect.top() + rect.height() * row as f32 / ROWS as f32;
        let inset = radius
            - (radius * radius - (y - rect.center().y).powi(2))
                .max(0.0)
                .sqrt();
        for col in 0..=COLS {
            let x = egui::lerp(
                (rect.left() + inset)..=(rect.right() - inset),
                col as f32 / COLS as f32,
            );
            let pos = pos2(x, y);
            mesh.colored_vertex(pos, color(pos));
            if row < ROWS && col < COLS {
                let vertex = row * (COLS + 1) + col;
                mesh.add_triangle(vertex, vertex + 1, vertex + COLS + 1);
                mesh.add_triangle(vertex + 1, vertex + COLS + 2, vertex + COLS + 1);
            }
        }
    }
    painter.add(Shape::mesh(mesh));
}
impl Luma {
    fn chrome(&mut self, ui: &mut Ui, r: Rect, focus: bool) {
        let p = ui.painter().clone();
        let c = theme::colors();
        let title = Rect::from_min_max(r.min, pos2(r.right(), r.top() + 38.0));
        let drag = Rect::from_min_max(title.min, pos2(title.right() - 138.0, title.bottom()));
        let response = ui.interact(drag, Id::new("windows-title-drag"), Sense::click_and_drag());
        if !self.fullscreen && response.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if !self.fullscreen && response.double_clicked() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(
                !ui.input(|i| i.viewport().maximized.unwrap_or(false)),
            ));
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        if !self.fullscreen && self.updates.available() {
            let update = Rect::from_min_size(at(r, 175.0, 7.0), vec2(116.0, 25.0));
            if ui.put(update, Button::new("Update available")).clicked() {
                self.updates.show_details();
            }
        }
        let brand = Rect::from_min_size(at(r, 15.0, 2.0), vec2(154.0, 37.0));
        let response = ui.interact(brand, Id::new("go-home"), Sense::click());
        let hover = ui.ctx().animate_bool(response.id, response.hovered());
        let brand_tint = if c.dark {
            Color32::from_rgb(157, 184, 255)
        } else {
            Color32::from_rgb(63, 54, 152)
        };
        icon(&p, at(r, 30.0, 19.0), Icon::Wave, 21.0, fg());
        p.text(
            at(r, 47.0, 11.0),
            Align2::LEFT_CENTER,
            "Music Player",
            strong(15.0),
            fg(),
        );
        let far_tint = if c.dark {
            Color32::from_rgb(179, 132, 255)
        } else {
            Color32::from_rgb(103, 53, 141)
        };
        let mut wordmark = egui::text::LayoutJob::default();
        for (index, letter) in ["X", "d", "i", "a"].into_iter().enumerate() {
            let tint = blend_color(brand_tint, far_tint, index as f32 / 3.0);
            let tint = blend_color(tint, c.text, hover * 0.20);
            wordmark.append(letter, 0.0, TextFormat::simple(strong(13.0), tint));
        }
        let wordmark = p.layout_job(wordmark);
        p.galley(
            at(r, 47.0, 28.0 - wordmark.size().y / 2.0),
            wordmark,
            brand_tint,
        );
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Home"));
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.page = Page::Home;
        }
        for (index, label) in ["Minimize", "Maximize or restore", "Close"]
            .into_iter()
            .enumerate()
        {
            let rect = Rect::from_min_size(
                pos2(r.right() - 138.0 + index as f32 * 46.0, r.top()),
                vec2(46.0, 34.0),
            );
            let response = ui.interact(rect, Id::new(("caption", index)), Sense::click());
            let hover = ui
                .ctx()
                .animate_bool_with_time(response.id, response.hovered(), 0.1);
            let close = Color32::from_rgb(196, 43, 28);
            if hover > 0.0 {
                p.rect_filled(
                    rect,
                    0,
                    if index == 2 {
                        close.gamma_multiply(hover)
                    } else {
                        white((hover * 18.0) as u8)
                    },
                );
            }
            let color = if index == 2 && hover > 0.5 {
                Color32::WHITE
            } else {
                c.text
            };
            let center = rect.center();
            match index {
                0 => {
                    p.line_segment(
                        [center + vec2(-5.0, 0.5), center + vec2(5.0, 0.5)],
                        Stroke::new(1.0_f32, color),
                    );
                }
                1 => {
                    if ui.input(|i| i.viewport().maximized.unwrap_or(false)) {
                        p.rect_stroke(
                            Rect::from_center_size(center + vec2(1.0, -1.0), Vec2::splat(8.0)),
                            0,
                            Stroke::new(1.0_f32, color),
                            StrokeKind::Inside,
                        );
                        let front =
                            Rect::from_center_size(center + vec2(-1.0, 1.0), Vec2::splat(8.0));
                        p.rect_filled(front, 0, if hover > 0.0 { c.hover } else { c.bg });
                        p.rect_stroke(front, 0, Stroke::new(1.0_f32, color), StrokeKind::Inside);
                    } else {
                        p.rect_stroke(
                            Rect::from_center_size(center, Vec2::splat(10.0)),
                            0,
                            Stroke::new(1.0_f32, color),
                            StrokeKind::Inside,
                        );
                    }
                }
                _ => {
                    for sign in [-1.0, 1.0] {
                        p.line_segment(
                            [
                                center + vec2(-5.0, -5.0 * sign),
                                center + vec2(5.0, 5.0 * sign),
                            ],
                            Stroke::new(1.0_f32, color),
                        );
                    }
                }
            }
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
            if response.on_hover_text(label).clicked() {
                ui.ctx().send_viewport_cmd(match index {
                    0 => ViewportCommand::Minimized(true),
                    1 if self.fullscreen => {
                        self.set_fullscreen(ui.ctx(), false);
                        continue;
                    }
                    1 => ViewportCommand::Maximized(
                        !ui.input(|i| i.viewport().maximized.unwrap_or(false)),
                    ),
                    _ => ViewportCommand::Close,
                });
            }
        }
        let tabs = Rect::from_min_size(at(r, 24.0, 44.0), vec2(292.0, 50.0));
        let artwork_tint = self.backdrop_colors.as_ref().map(|(from, to, start)| {
            let t = ((ui.input(|input| input.time) - start) / 0.42).clamp(0.0, 1.0) as f32;
            blend_color(from[0], to[0], t * t * (3.0 - 2.0 * t))
        });
        navigation_glass(ui, tabs, &mut self.page, artwork_tint);
        let right = r.right() - 34.0;
        for (index, (kind, label, active)) in [
            (Icon::Open, "Open media", false),
            (Icon::Queue, "Up next", self.queue_open),
            (
                Icon::Expand,
                if self.fullscreen {
                    "Exit fullscreen"
                } else {
                    "Fullscreen"
                },
                self.fullscreen,
            ),
            (Icon::Settings, "Settings", self.page == Page::Settings),
        ]
        .into_iter()
        .enumerate()
        {
            let listening = self.page == Page::Listen;
            if listening && index == 1 {
                continue;
            }
            let slot = if listening && index == 0 { 1 } else { index };
            let rect = Rect::from_center_size(
                pos2(right - (3 - slot) as f32 * 39.0, tabs.center().y),
                Vec2::splat(33.0),
            );
            if control(ui, ("toolbar", index), rect, kind, label, active).clicked() {
                match index {
                    0 => self.open(ui.ctx()),
                    1 => {
                        self.queue_open ^= true;
                        self.devices_open = false;
                        self.options_open = false;
                    }
                    2 => self.set_fullscreen(ui.ctx(), !self.fullscreen),
                    _ => {
                        self.page = if self.page == Page::Settings {
                            Page::Home
                        } else {
                            Page::Settings
                        }
                    }
                }
            }
        }
        if !focus {
            p.hline(
                r.left() + 24.0..=r.right() - 24.0,
                r.top() + 98.0,
                Stroke::new(1.0_f32, c.line),
            );
        }
    }

    fn preferences(&mut self, ui: &mut Ui, r: Rect) {
        let content = Rect::from_center_size(r.center(), vec2(r.width().min(1120.0), r.height()));
        ui.scope_builder(UiBuilder::new().max_rect(content), |ui| {
            ScrollArea::vertical()
                .id_salt("settings-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let (content, _) =
                        ui.allocate_exact_size(vec2(content.width() - 12.0, 757.0), Sense::hover());
                    self.settings_cards(ui, content);
                    #[cfg(all(windows, target_arch = "x86_64"))]
                    ui.horizontal(|ui| {
                        ui.add_space(16.0);
                        self.updates.settings(ui);
                    });
                });
        });
    }

    fn settings_cards(&mut self, ui: &mut Ui, content: Rect) {
        let c = theme::colors();
        heading(ui.painter(), at(content, 16.0, 12.0), "Settings", 32.0);
        #[cfg(windows)]
        if action(
            ui,
            "windows-default-apps",
            Rect::from_min_size(content.right_top() + vec2(-197.0, 11.0), vec2(181.0, 36.0)),
            "Windows default apps",
            Icon::Settings,
            false,
        )
        .clicked()
            && !crate::windows_identity::open_default_apps()
        {
            self.error = Some("Could not open Windows Default Apps.".into());
        }
        let width = (content.width() - 52.0) / 2.0;
        let appearance = Rect::from_min_size(at(content, 16.0, 65.0), vec2(width, 204.0));
        let playback = Rect::from_min_size(at(content, 36.0 + width, 65.0), vec2(width, 390.0));
        for (card, title) in [(appearance, "Appearance"), (playback, "Playback & lyrics")] {
            panel(ui.painter(), card, c.panel, 16);
            heading(ui.painter(), at(card, 22.0, 18.0), title, 17.0);
        }
        self.theme_cards(ui, appearance);
        self.playback_settings(ui, playback);

        let output = Rect::from_min_size(at(content, 16.0, 281.0), vec2(width, 51.0));
        let response = ui.interact(output, Id::new("settings-output"), Sense::click());
        panel(
            ui.painter(),
            output,
            if response.hovered() {
                c.selected
            } else {
                c.panel
            },
            12,
        );
        icon(
            ui.painter(),
            at(output, 24.0, 25.0),
            Icon::Headphones,
            18.0,
            c.text,
        );
        heading(ui.painter(), at(output, 45.0, 7.0), "Audio output", 14.0);
        text(
            ui.painter(),
            at(output, 45.0, 35.0),
            Align2::LEFT_CENTER,
            clipped(&self.devices.state.current.name, 43),
            11.0,
            c.muted,
        );
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Audio output"));
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.devices_open ^= true;
            if self.devices_open {
                self.devices.refresh();
            }
        }

        let eq = Rect::from_min_size(
            at(content, 16.0, 471.0),
            vec2(content.width() - 32.0, 268.0),
        );
        self.equalizer_settings(ui, eq);
    }

    fn equalizer_settings(&mut self, ui: &mut Ui, card: Rect) {
        use crate::model::{EQ_FREQUENCIES, EQ_LIMIT};
        let c = theme::colors();
        panel(ui.painter(), card, c.panel, 16);
        heading(ui.painter(), at(card, 22.0, 17.0), "Equalizer", 17.0);
        let toggle = Rect::from_min_size(at(card, 22.0, 47.0), vec2(106.0, 28.0));
        let mut apply = ui
            .put(
                toggle,
                Checkbox::new(&mut self.library.equalizer.enabled, "Enabled"),
            )
            .changed();
        let enabled = self.library.equalizer.enabled;
        let reset = Rect::from_min_size(pos2(card.right() - 100.0, toggle.top()), vec2(78.0, 28.0));
        if pill(ui, "equalizer-reset", reset, "Reset", false).clicked() {
            self.library.equalizer.gains.fill(0);
            apply = true;
        }
        let step = (card.width() - 56.0) / EQ_FREQUENCIES.len() as f32;
        for (index, frequency) in EQ_FREQUENCIES.into_iter().enumerate() {
            let x = card.left() + 28.0 + (index as f32 + 0.5) * step;
            let column = Rect::from_center_size(pos2(x, card.top() + 159.0), vec2(30.0, 134.0));
            let gain = &mut self.library.equalizer.gains[index];
            let name = format!("{frequency} Hz");
            let mut band = ui.new_child(
                UiBuilder::new()
                    .max_rect(column)
                    .layout(Layout::top_down(Align::Center)),
            );
            if !enabled {
                band.disable();
            }
            band.spacing_mut().slider_width = 101.0;
            let response = band.add(
                Slider::new(gain, -EQ_LIMIT..=EQ_LIMIT)
                    .vertical()
                    .show_value(false),
            );
            response.widget_info(|| WidgetInfo::slider(enabled, f64::from(*gain), &name));
            apply |= response.drag_stopped() || (response.changed() && !response.dragged());
            text(
                ui.painter(),
                pos2(x, card.top() + 212.0),
                Align2::CENTER_CENTER,
                format!("{:+} dB", *gain),
                11.0,
                c.muted,
            );
            text(
                ui.painter(),
                pos2(x, card.top() + 235.0),
                Align2::CENTER_CENTER,
                name,
                12.0,
                c.text,
            );
        }
        if apply {
            self.audio.send(Command::Equalizer(self.library.equalizer));
            self.save();
        }
    }

    fn theme_cards(&mut self, ui: &mut Ui, card: Rect) {
        let c = theme::colors();
        let width = (card.width() - 64.0) / 2.0;
        for (i, (theme, name, preview)) in [
            (
                crate::model::Theme::Light,
                "Light",
                crate::theme::Palette::LIGHT,
            ),
            (
                crate::model::Theme::Dark,
                "Dark",
                crate::theme::Palette::DARK,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = Rect::from_min_size(
                card.min + vec2(24.0 + i as f32 * (width + 16.0), 65.0),
                vec2(width, 127.0),
            );
            let response = ui.interact(rect, Id::new(("theme-card", i)), Sense::click());
            let selected = self.library.theme == theme;
            let hover = ui
                .ctx()
                .animate_bool(response.id.with("hover"), response.hovered());
            let preview_rect = rect.translate(vec2(0.0, -3.0 * hover));
            ui.painter().rect_filled(preview_rect, 12, preview.bg);
            ui.painter().rect_stroke(
                preview_rect,
                12,
                Stroke::new(
                    if selected { 2.0_f32 } else { 1.0_f32 },
                    if selected { c.text } else { c.line },
                ),
                StrokeKind::Inside,
            );
            let art = Rect::from_min_size(
                preview_rect.min + vec2(13.0, 19.0),
                vec2(width * 0.38, 63.0),
            );
            vertical_gradient(
                ui.painter(),
                art,
                Color32::from_rgb(86, 108, 139),
                Color32::from_rgb(135, 85, 111),
            );
            for j in 0..3 {
                let fraction = [0.23, 0.31, 0.16][j];
                let line = Rect::from_min_size(
                    pos2(art.right() + 10.0, art.top() + 12.0 + j as f32 * 15.0),
                    vec2(width * fraction, 3.0),
                );
                ui.painter().rect_filled(
                    line,
                    2,
                    if j == 1 { preview.text } else { preview.faint },
                );
            }
            text(
                ui.painter(),
                preview_rect.left_bottom() + vec2(13.0, -19.0),
                Align2::LEFT_CENTER,
                name,
                12.0,
                preview.text,
            );
            response.widget_info(|| {
                WidgetInfo::selected(WidgetType::RadioButton, true, selected, name)
            });
            if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.library.theme = theme;
                self.backdrop_set = false;
                self.backdrop_colors = None;
                theme::apply(ui.ctx(), theme);
                self.save();
            }
        }
    }

    fn playback_settings(&mut self, ui: &mut Ui, card: Rect) {
        use crate::model::LyricStyle;
        for (index, (title, subtitle, selected)) in [
            (
                "Resume videos",
                "Continue from the saved position.",
                self.library.resume_video,
            ),
            (
                "Online lyrics",
                "Search Lyrics Land and LRCLIB using song details.",
                self.library.online_lyrics,
            ),
            (
                "Lyric accents",
                "Highlight selected words with color and emoji.",
                self.library.lyric_accents,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            self.setting_row(
                ui,
                Rect::from_min_size(
                    card.min + vec2(12.0, 57.0 + index as f32 * 63.0),
                    vec2(card.width() - 24.0, 57.0),
                ),
                index,
                title,
                subtitle,
                selected,
            );
        }
        let row = Rect::from_min_size(at(card, 12.0, 248.0), vec2(card.width() - 24.0, 57.0));
        heading(ui.painter(), at(row, 12.0, 8.0), "Lyric display", 14.0);
        text(
            ui.painter(),
            at(row, 12.0, 35.0),
            Align2::LEFT_CENTER,
            "Choose how synced lyrics appear.",
            11.0,
            muted(),
        );
        for (index, (label, style)) in [
            ("Lines", LyricStyle::Lines),
            ("Word Wall", LyricStyle::WordWall),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = Rect::from_min_size(
                pos2(row.right() - 165.0 + index as f32 * 80.0, row.top() + 14.0),
                vec2(76.0, 29.0),
            );
            let selected = self.library.lyric_style == style;
            if ui
                .put(
                    rect,
                    Button::new(label)
                        .wrap_mode(TextWrapMode::Extend)
                        .selected(selected),
                )
                .clicked()
                && !selected
            {
                self.library.lyric_style = style;
                self.lyrics_follow = true;
                self.lyrics_scroll = 0.0;
                self.save();
            }
        }
        if pill(
            ui,
            "settings-subtitles",
            Rect::from_min_size(at(card, 24.0, 329.0), vec2(145.0, 30.0)),
            "Audio & subtitles",
            self.options_open,
        )
        .clicked()
        {
            self.options_open ^= true;
            self.devices_open = false;
        }
    }

    fn setting_row(
        &mut self,
        ui: &mut Ui,
        row: Rect,
        index: usize,
        title: &str,
        subtitle: &str,
        selected: bool,
    ) {
        let c = theme::colors();
        let response = ui.interact(row, Id::new(("setting-row", index)), Sense::click());
        let hover = ui
            .ctx()
            .animate_bool(response.id.with("hover"), response.hovered());
        let t = ui
            .ctx()
            .animate_bool(response.id.with("selection"), selected);
        ui.painter()
            .rect_filled(row, 10, white((hover * 15.0) as u8));
        heading(ui.painter(), row.min + vec2(12.0, 8.0), title, 14.0);
        text(
            ui.painter(),
            row.min + vec2(12.0, 35.0),
            Align2::LEFT_CENTER,
            subtitle,
            11.0,
            c.muted,
        );
        let toggle = Rect::from_center_size(row.right_center() - vec2(31.0, 0.0), vec2(41.0, 23.0));
        ui.painter().rect_filled(
            toggle,
            12,
            Color32::from(egui::lerp(Rgba::from(c.selected)..=Rgba::from(c.text), t)),
        );
        ui.painter().circle_filled(
            pos2(toggle.left() + 11.5 + 18.0 * t, toggle.center().y),
            7.5,
            if selected { c.inverse } else { c.muted },
        );
        response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, selected, title));
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            match index {
                0 => self.library.resume_video ^= true,
                1 => {
                    self.library.online_lyrics ^= true;
                    self.audio
                        .send(Command::OnlineLyrics(self.library.online_lyrics));
                }
                _ => self.library.lyric_accents ^= true,
            }
            self.save();
        }
    }

    fn device_popup(&mut self, ui: &mut Ui, r: Rect) {
        let t = ui
            .ctx()
            .animate_bool_with_time(Id::new("device-popup"), self.devices_open, 0.18);
        if t < 0.01 {
            return;
        }
        let c = theme::colors();
        let rect = Rect::from_min_size(
            pos2(r.right() - 360.0, r.top() + 10.0 + (1.0 - t) * 8.0),
            vec2(348.0, (r.height() - 20.0).min(570.0)),
        );
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.multiply_opacity(t);
            ui.interact(rect, Id::new("device-popup-surface"), Sense::click());
            panel(ui.painter(), rect, c.panel, 8);
            heading(
                ui.painter(),
                rect.min + vec2(21.0, 18.0),
                "Audio output",
                19.0,
            );
            if control(
                ui,
                "close-devices",
                Rect::from_center_size(
                    rect.min + vec2(rect.width() - 28.0, 31.0),
                    Vec2::splat(28.0),
                ),
                Icon::Close,
                "Close devices",
                false,
            )
            .clicked()
            {
                self.devices_open = false;
            }
            let image = Rect::from_center_size(
                pos2(rect.center().x, rect.top() + 127.0),
                vec2(140.0, 124.0),
            );
            if let Some(texture) = &self.device_texture {
                let size = texture.size_vec2();
                let size = size * (image.width() / size.x).min(image.height() / size.y);
                egui::Image::new((texture.id(), size))
                    .corner_radius(6)
                    .paint_at(ui, Rect::from_center_size(image.center(), size));
            } else {
                device_illustration(ui.painter(), image, self.devices.state.kind);
            }
            let name = if self.devices.state.current.name.is_empty() {
                "Detecting output…"
            } else {
                &self.devices.state.current.name
            };
            ui.painter().text(
                pos2(rect.center().x, rect.top() + 212.0),
                Align2::CENTER_CENTER,
                clipped(name, 38),
                strong(15.0),
                c.text,
            );
            text(
                ui.painter(),
                pos2(rect.center().x, rect.top() + 239.0),
                Align2::CENTER_CENTER,
                &self.devices.state.transport,
                11.0,
                c.muted,
            );
            if let Some(percent) = self.devices.state.battery {
                let center = pos2(rect.center().x - 25.0, rect.top() + 267.0);
                let battery = Rect::from_center_size(center, vec2(29.0, 13.0));
                ui.painter().rect_stroke(
                    battery,
                    3,
                    Stroke::new(1.0_f32, c.text),
                    StrokeKind::Inside,
                );
                ui.painter().rect_filled(
                    Rect::from_center_size(center + vec2(16.0, 0.0), vec2(2.0, 5.0)),
                    1,
                    c.text,
                );
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        battery.min + vec2(3.0, 3.0),
                        vec2(23.0 * percent as f32 / 100.0, 7.0),
                    ),
                    1,
                    c.text,
                );
                text(
                    ui.painter(),
                    center + vec2(25.0, 0.0),
                    Align2::LEFT_CENTER,
                    format!("{percent}%"),
                    13.0,
                    c.text,
                );
            } else if self.devices.state.transport == "Bluetooth" {
                text(
                    ui.painter(),
                    pos2(rect.center().x, rect.top() + 267.0),
                    Align2::CENTER_CENTER,
                    "Battery not reported by Windows",
                    11.0,
                    c.muted,
                );
            }
            let body =
                Rect::from_min_max(rect.min + vec2(18.0, 299.0), rect.max - vec2(18.0, 55.0));
            ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
                ui.set_clip_rect(body);
                ScrollArea::vertical()
                    .id_salt("output-endpoints")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if ui
                            .add_sized(
                                [body.width() - 8.0, 32.0],
                                Button::new("Windows default")
                                    .selected(self.output_choice == "auto"),
                            )
                            .clicked()
                        {
                            self.audio
                                .send(Command::Property("audio-device".into(), "auto".into()));
                        }
                        for output in self.devices.state.outputs.clone() {
                            if ui
                                .add_sized(
                                    [body.width() - 8.0, 34.0],
                                    Button::new(clipped(&output.name, 39)).selected(
                                        self.devices.state.current.id == output.id
                                            && self.output_choice != "auto",
                                    ),
                                )
                                .clicked()
                            {
                                self.audio.send(Command::Property(
                                    "audio-device".into(),
                                    format!("wasapi/{}", output.id),
                                ));
                            }
                        }
                    });
            });
            let photo = Rect::from_min_size(
                pos2(rect.left() + 18.0, rect.bottom() - 39.0),
                vec2(185.0, 27.0),
            );
            if pill(ui, "device-image", photo, "Choose device image…", false).clicked() {
                self.dialog(ui.ctx(), DialogKind::DeviceImage);
            }
            if control(
                ui,
                "refresh-devices",
                Rect::from_center_size(
                    pos2(rect.right() - 33.0, rect.bottom() - 26.0),
                    Vec2::splat(28.0),
                ),
                Icon::Repeat,
                "Refresh device details",
                false,
            )
            .clicked()
            {
                self.devices.refresh();
            }
        });
    }
}

fn device_illustration(p: &Painter, r: Rect, kind: crate::devices::DeviceKind) {
    use crate::devices::DeviceKind;
    let center = r.center();
    let c = theme::colors();
    let stroke = Stroke::new(2.0_f32, c.text);
    match kind {
        DeviceKind::AirPods | DeviceKind::Earbuds => {
            for sign in [-1.0, 1.0] {
                let ear = center + vec2(sign * 25.0, -20.0);
                p.add(Shape::ellipse_filled(ear, vec2(13.0, 17.0), c.text));
                p.rect_filled(
                    Rect::from_center_size(ear + vec2(sign * 5.0, 23.0), vec2(9.0, 38.0)),
                    5,
                    c.text,
                );
                p.add(Shape::ellipse_filled(
                    ear + vec2(-sign * 4.0, -1.0),
                    vec2(4.0, 7.0),
                    c.inverse,
                ));
            }
            let case = Rect::from_center_size(center + vec2(0.0, 38.0), vec2(92.0, 48.0));
            p.rect_filled(case, 15, c.text);
            p.line_segment(
                [
                    case.min + vec2(7.0, 15.0),
                    pos2(case.right() - 7.0, case.top() + 15.0),
                ],
                Stroke::new(1.0_f32, c.inverse.gamma_multiply(0.5)),
            );
        }
        DeviceKind::Headphones => {
            let points = (0..=32)
                .map(|i| {
                    let a = std::f32::consts::PI + i as f32 / 32.0 * std::f32::consts::PI;
                    center + vec2(a.cos() * 39.0, a.sin() * 42.0)
                })
                .collect();
            p.add(Shape::line(points, Stroke::new(7.0_f32, c.text)));
            for x in [-35.0, 35.0] {
                p.rect_filled(
                    Rect::from_center_size(center + vec2(x, 10.0), vec2(18.0, 40.0)),
                    7,
                    c.text,
                );
            }
        }
        DeviceKind::Display => {
            let screen = Rect::from_center_size(center - vec2(0.0, 9.0), vec2(112.0, 72.0));
            p.rect_stroke(screen, 5, stroke, StrokeKind::Inside);
            p.line_segment([center + vec2(0.0, 29.0), center + vec2(0.0, 45.0)], stroke);
            p.line_segment(
                [center + vec2(-24.0, 45.0), center + vec2(24.0, 45.0)],
                stroke,
            );
        }
        DeviceKind::Speakers => {
            for x in [-32.0, 32.0] {
                let box_rect = Rect::from_center_size(center + vec2(x, 0.0), vec2(40.0, 86.0));
                p.rect_stroke(box_rect, 5, stroke, StrokeKind::Inside);
                p.circle_stroke(center + vec2(x, 12.0), 12.0, stroke);
                p.circle_filled(center + vec2(x, -23.0), 4.0, c.text);
            }
        }
    }
}
