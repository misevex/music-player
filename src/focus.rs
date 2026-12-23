impl Luma {
    fn open_lyric_search(&mut self, now: f64) {
        if let Some(track) = self
            .audio
            .status
            .id
            .and_then(|id| self.library.tracks.get(id))
        {
            let artist = match track.artist.as_str() {
                "Local audio" | "Unknown artist" => String::new(),
                artist => artist.to_owned(),
            };
            self.lyric_search_form = Some(LyricSearchForm {
                path: track.path.clone(),
                title: track.display_title(),
                artist,
                opened_at: now,
            });
        }
    }

    fn lyric_search_ui(&mut self, ctx: &Context) {
        let Some(form) = &mut self.lyric_search_form else {
            return;
        };
        let playback = &self.audio.status;
        if self.page != Page::Listen
            || self.pending_media.is_some()
            || playback.has_video
            || playback
                .id
                .and_then(|id| self.library.tracks.get(id))
                .is_none_or(|track| track.path != form.path)
        {
            self.lyric_search_form = None;
            return;
        }
        let c = theme::colors();
        let t = ((ctx.input(|input| input.time) - form.opened_at) / 0.22).clamp(0.0, 1.0) as f32;
        if t < 1.0 {
            ctx.request_repaint();
        }
        let t = 1.0 - (1.0 - t).powi(3);
        let id = Id::new("manual-lyric-search");
        let frame = Frame::new()
            .fill(
                blend_color(c.panel, c.selected, if c.dark { 0.38 } else { 0.09 })
                    .gamma_multiply(t),
            )
            .stroke(Stroke::new(1.0_f32, c.faint.gamma_multiply(0.50 * t)))
            .corner_radius(22)
            .inner_margin(egui::Margin::same(23))
            .shadow(egui::epaint::Shadow {
                offset: [0, 14],
                blur: 32,
                spread: 0,
                color: Color32::from_black_alpha((95.0 * t) as u8),
            });
        let modal = Modal::new(id)
            .area(
                Modal::default_area(id).anchor(Align2::CENTER_CENTER, vec2(0.0, 10.0 * (1.0 - t))),
            )
            .backdrop_color(Color32::from_black_alpha((112.0 * t) as u8))
            .frame(frame)
            .show(ctx, |ui| {
                ui.multiply_opacity(t);
                ui.set_width(384.0);
                ui.spacing_mut().item_spacing.y = 7.0;
                ui.horizontal(|ui| {
                    let (badge, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                    panel(ui.painter(), badge, c.selected, 13);
                    icon(ui.painter(), badge.center(), Icon::Search, 21.0, c.text);
                    ui.add_space(4.0);
                    ui.label(RichText::new("Search lyrics manually").font(strong(21.0)));
                });
                ui.add_space(13.0);
                for (label, value, hint) in [
                    ("Artist", &mut form.artist, "Artist name"),
                    ("Song title", &mut form.title, "Song title"),
                ] {
                    ui.label(RichText::new(label).font(strong(13.0)).color(c.muted));
                    let field_id = id.with(label);
                    let focused = ui.memory(|memory| memory.has_focus(field_id));
                    let field_frame = Frame::new()
                        .fill(blend_color(c.inset, c.bg, 0.30))
                        .stroke(Stroke::new(
                            1.0_f32,
                            if focused {
                                blend_color(c.faint, c.text, 0.31)
                            } else {
                                c.line
                            },
                        ))
                        .corner_radius(12)
                        .inner_margin(egui::Margin::symmetric(12, 8));
                    field_frame.show(ui, |ui| {
                        ui.add_sized(
                            vec2(ui.available_width(), 22.0),
                            TextEdit::singleline(value)
                                .id(field_id)
                                .frame(false)
                                .char_limit(180)
                                .font(font(15.0))
                                .hint_text(hint)
                                .return_key(None),
                        );
                    });
                    ui.add_space(7.0);
                }
                let valid = crate::online_lyrics::Query::from_manual(
                    &form.title,
                    &form.artist,
                    playback.duration,
                )
                .is_some();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let submit = ui
                        .add_enabled(
                            valid,
                            Button::new(
                                RichText::new("Search online")
                                    .font(strong(13.0))
                                    .color(c.inverse),
                            )
                            .fill(c.text)
                            .corner_radius(11)
                            .min_size(vec2(122.0, 36.0)),
                        )
                        .clicked()
                        || (valid
                            && ui
                                .input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter)));
                    let cancel = ui
                        .add(
                            Button::new(RichText::new("Cancel").font(font(13.0)).color(c.muted))
                                .frame(false)
                                .min_size(vec2(70.0, 36.0)),
                        )
                        .clicked();
                    (submit, cancel)
                })
                .inner
            });
        if modal.inner.0
            && let Some(form) = self.lyric_search_form.take()
        {
            self.audio.send(Command::SearchLyrics {
                path: form.path,
                title: form.title,
                artist: form.artist,
            });
        } else if modal.inner.1 || modal.should_close() {
            self.lyric_search_form = None;
        }
    }

    fn paint_artwork_backdrop(&mut self, ui: &Ui, r: Rect) {
        let c = theme::colors();
        let Some(target) = self.current_artwork().map(|art| art.colors) else {
            self.backdrop_colors = None;
            return;
        };
        let now = ui.input(|input| input.time);
        let step = |since: f64| ((now - since) / 0.42).clamp(0.0, 1.0) as f32;
        let mix = |from: [Color32; 4], to: [Color32; 4], t: f32| {
            std::array::from_fn(|i| {
                Color32::from(Rgba::from(from[i]) * (1.0 - t) + Rgba::from(to[i]) * t)
            })
        };
        let (from, to, start) = self.backdrop_colors.get_or_insert((target, target, now));
        if *to != target {
            *from = mix(*from, *to, step(*start));
            *to = target;
            *start = now;
        }
        let t = step(*start);
        if t < 1.0 && *from != *to {
            ui.ctx().request_repaint();
        }
        let colors = mix(*from, *to, t * t * (3.0 - 2.0 * t));
        if !ui.input(|i| i.viewport().minimized.unwrap_or(false)) {
            ui.ctx().request_repaint_after(Duration::from_millis(28));
        }
        let phase = (now * 0.27).rem_euclid(std::f64::consts::TAU) as f32;
        let centers: [Vec2; 4] = std::array::from_fn(|i| {
            let angle = phase + i as f32 * std::f32::consts::FRAC_PI_2;
            vec2(0.50 + angle.cos() * 0.43, 0.49 + angle.sin() * 0.46)
        });
        // Blend broad radial fields on a fixed-size mesh. Only the background is softened.
        const W: u32 = 24;
        const H: u32 = 16;
        let mut mesh = Mesh::default();
        let amount = if c.dark { 0.69 } else { 0.49 };
        for y in 0..=H {
            let v = y as f32 / H as f32;
            for x in 0..=W {
                let u = x as f32 / W as f32;
                let mut color = c.bg;
                for (center, tint) in centers.iter().zip(colors) {
                    let delta = (vec2(u, v) - *center) * vec2(1.0, 0.83);
                    let weight = (-delta.length_sq() * 7.3).exp() * amount * (1.0 - 0.25 * u);
                    color = blend_color(color, tint, weight);
                }
                mesh.colored_vertex(
                    pos2(r.left() + u * r.width(), r.top() + v * r.height()),
                    color,
                );
                if x < W && y < H {
                    let index = y * (W + 1) + x;
                    mesh.add_triangle(index, index + 1, index + W + 1);
                    mesh.add_triangle(index + 1, index + W + 2, index + W + 1);
                }
            }
        }
        ui.painter().add(Shape::mesh(mesh));
    }

    fn music_focus(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let c = theme::colors();
        let track = self
            .audio
            .status
            .id
            .and_then(|id| self.library.tracks.get(id));
        let title = track.map_or("Nothing playing", |t| t.title.as_str());
        let artist = track.map_or("Open a song or video", |t| t.artist.as_str());
        let favorite = track.is_some_and(|t| t.favorite);
        if self
            .focus_labels
            .as_ref()
            .is_none_or(|key| key.0 != title || key.1 != artist)
        {
            let display_title =
                track.map_or_else(|| title.to_owned(), crate::model::Track::display_title);
            self.focus_title = crate::lyrics::display_text(&clipped(&display_title, 180));
            self.focus_artist = crate::lyrics::display_text(&clipped(artist, 120));
            self.focus_labels = Some((title.into(), artist.into()));
        }
        let left_width = (r.width() * 0.40).clamp(300.0, 640.0);
        let show_lyrics =
            self.pending_media.is_none() && !self.audio.status.display_lyrics().lines.is_empty();
        let center = ui
            .ctx()
            .animate_bool_with_time(Id::new("focus-centered"), !show_lyrics, 0.38);
        let center = center * center * (3.0 - 2.0 * center);
        let extra = center * 60.0;
        let side = (left_width - 24.0 + center * 28.0)
            .min(r.height() - 222.0 - extra)
            .clamp(190.0, 565.0);
        let mut job = egui::text::LayoutJob::simple(
            self.focus_title.clone(),
            strong(22.0),
            c.text,
            side - 40.0,
        );
        job.wrap.max_rows = 2;
        let title = p.layout_job(job);
        let mut job =
            egui::text::LayoutJob::simple(self.focus_artist.clone(), font(14.0), c.muted, side);
        job.wrap.max_rows = 1;
        let artist = p.layout_job(job);
        let height = side + title.size().y + artist.size().y + 184.0 + extra;
        let cover = Rect::from_min_size(
            pos2(
                egui::lerp((r.left() + left_width / 2.0)..=r.center().x, center) - side / 2.0,
                r.center().y - height / 2.0,
            ),
            Vec2::splat(side),
        );
        let zoom_t =
            ui.ctx()
                .animate_bool_with_time(Id::new("focus-cover-zoom"), self.enlarged_cover, 0.28);
        let zoom_t = zoom_t * zoom_t * (3.0 - 2.0 * zoom_t);
        ui.scope_builder(UiBuilder::new().max_rect(cover), |ui| {
            ui.multiply_opacity(1.0 - zoom_t);
            self.focus_cover(ui, cover, "focus-cover");
        });
        let title_pos = cover.left_bottom() + vec2(0.0, 24.0);
        let artist_pos = title_pos + vec2(0.0, title.size().y + 6.0);
        p.galley(title_pos, title, c.text);
        p.galley(artist_pos, artist.clone(), c.muted);
        if let Some(id) = self.audio.status.id
            && favorite_button(
                ui,
                ("focus-favorite", id),
                Rect::from_center_size(cover.right_bottom() + vec2(-12.0, 38.0), Vec2::splat(28.0)),
                favorite,
            )
        {
            self.library.tracks[id].favorite ^= true;
            self.save();
        }
        let seek_y = artist_pos.y + artist.size().y + 25.0;
        self.focus_transport(ui, cover.x_range(), seek_y, show_lyrics);
        if show_lyrics {
            let lyrics = Rect::from_min_max(
                pos2(r.left() + left_width + 40.0, r.top() + 10.0),
                r.max - vec2(12.0, 8.0),
            );
            ui.scope_builder(UiBuilder::new().max_rect(lyrics), |ui| {
                ui.multiply_opacity(1.0 - center);
                self.focus_lyrics(ui, lyrics);
            });
        }
        if zoom_t > 0.001 {
            if ui
                .interact(r, Id::new("focus-zoom-backdrop"), Sense::click())
                .clicked()
            {
                self.enlarged_cover = false;
                ui.ctx().request_repaint();
            }
            p.rect_filled(r, 0, c.bg.gamma_multiply(0.98 * zoom_t));
            let side = (r.height() - 28.0).min(r.width() - 80.0);
            let target = Rect::from_center_size(r.center(), Vec2::splat(side));
            let zoom = Rect::from_min_max(
                cover.min.lerp(target.min, zoom_t),
                cover.max.lerp(target.max, zoom_t),
            );
            self.focus_cover(ui, zoom, "zoom-cover");
            if control(
                ui,
                "focus-close-cover",
                Rect::from_center_size(r.right_top() + vec2(-12.0, 12.0), Vec2::splat(32.0)),
                Icon::Close,
                "Restore album layout",
                false,
            )
            .clicked()
            {
                self.enlarged_cover = false;
                ui.ctx().request_repaint();
            }
        }
    }

    fn focus_cover(&mut self, ui: &mut Ui, r: Rect, id: &str) {
        let p = ui.painter();
        let c = theme::colors();
        for layer in (1..=3).rev() {
            p.rect_filled(
                r.translate(vec2(0.0, 6.0 + layer as f32 * 2.0))
                    .expand(layer as f32 * 1.5),
                7 + layer,
                Color32::from_black_alpha(6),
            );
        }
        p.rect_filled(r, 7, c.inset);
        if let Some(art) = self.current_artwork() {
            art.paint(ui, r, 7);
        } else {
            p.circle_stroke(
                r.center(),
                r.width() * 0.27,
                Stroke::new(1.0_f32, white(13)),
            );
            icon(p, r.center(), Icon::Wave, r.width() * 0.13, c.muted);
        }
        let response = ui.interact(r, Id::new(id), Sense::click());
        response
            .widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Enlarge album cover"));
        let response = response
            .on_hover_cursor(CursorIcon::ZoomIn)
            .on_hover_text("Enlarge artwork · right-click for files");
        if response.clicked() {
            self.enlarged_cover ^= true;
            ui.ctx().request_repaint();
        }
        response.context_menu(|ui| {
            if ui.button("Open files…").clicked() {
                self.open(ui.ctx());
                ui.close();
            }
            if ui.button("Add folder…").clicked() {
                self.dialog(ui.ctx(), DialogKind::Folder);
                ui.close();
            }
        });
    }

    fn focus_transport(
        &mut self,
        ui: &mut Ui,
        range: egui::emath::Rangef,
        y: f32,
        show_lyrics: bool,
    ) {
        let p = ui.painter().clone();
        let c = theme::colors();
        let width = range.span();
        let center = range.center();
        let duration = self.audio.status.duration;
        let position = self.seek_preview.unwrap_or(self.audio.status.position);
        let value = if duration > 0.0 {
            (position / duration).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let seek = Rect::from_center_size(pos2(center, y), vec2((width - 100.0).max(80.0), 18.0));
        let (response, preview) = focus_slider(
            ui,
            "focus-seek",
            seek,
            value,
            duration > 0.0,
            "Playback position",
        );
        if let Some(value) = preview {
            self.seek_preview = Some(value * duration);
        }
        if (response.drag_stopped() || response.clicked())
            && let Some(position) = self.seek_preview.take()
        {
            self.audio.send(Command::Seek(position));
        }
        text(
            &p,
            pos2(range.min, y),
            Align2::LEFT_CENTER,
            timestamp(position),
            10.0,
            c.muted,
        );
        text(
            &p,
            pos2(range.max, y),
            Align2::RIGHT_CENTER,
            if duration > 0.0 {
                format!("−{}", timestamp((duration - position).max(0.0)))
            } else {
                "0:00".into()
            },
            10.0,
            c.muted,
        );
        let cy = y + 40.0;
        let outer = (width / 2.0 - 14.0).min(106.0);
        for (index, (dx, kind, label, active)) in [
            (-outer, Icon::Shuffle, "Shuffle", self.library.shuffle),
            (-48.0, Icon::Previous, "Previous track", false),
            (48.0, Icon::Next, "Next track", false),
            (
                outer,
                Icon::Repeat,
                "Repeat",
                self.library.repeat != Repeat::Off,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = Rect::from_center_size(pos2(center + dx, cy), Vec2::splat(34.0));
            let response = if matches!(kind, Icon::Previous | Icon::Next) {
                focus_glass_button(
                    ui,
                    ("focus-transport", index),
                    rect,
                    kind,
                    label,
                    false,
                    false,
                )
                .on_hover_text(label)
            } else {
                control(ui, ("focus-transport", index), rect, kind, label, active)
            };
            if response.clicked() {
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
                pos2(center + outer + 10.0, cy + 10.0),
                Align2::CENTER_CENTER,
                "1",
                8.0,
                c.text,
            );
        }
        let (glyph, label) = if self.audio.status.playing {
            (Icon::Pause, "Pause")
        } else {
            (Icon::Play, "Play")
        };
        if focus_glass_button(
            ui,
            "focus-play",
            Rect::from_center_size(pos2(center, cy), Vec2::splat(46.0)),
            glyph,
            label,
            false,
            false,
        )
        .on_hover_text(label)
        .clicked()
        {
            if self.library.tracks.is_empty() {
                self.open(ui.ctx());
            } else {
                self.toggle();
            }
        }
        let bottom = cy + 44.0;
        let volume_pill = Rect::from_min_size(pos2(range.min, bottom - 15.0), vec2(112.0, 30.0));
        let hover = ui.ctx().animate_bool_with_time(
            Id::new("focus-volume-hover"),
            ui.rect_contains_pointer(volume_pill),
            0.16,
        );
        paint_focus_glass(ui.painter(), volume_pill, (hover * 23.0) as u8);
        let mute = Rect::from_center_size(pos2(range.min + 17.0, bottom), Vec2::splat(26.0));
        let label = if self.muted { "Unmute" } else { "Mute" };
        let response = ui.interact(mute, Id::new("focus-mute"), Sense::click());
        let press = ui.ctx().animate_bool_with_time(
            response.id.with("press"),
            response.is_pointer_button_down_on(),
            0.09,
        );
        icon(
            ui.painter(),
            mute.center(),
            if self.muted {
                Icon::Muted
            } else {
                Icon::Volume
            },
            16.0 - press * 2.0,
            c.text,
        );
        response.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, self.muted, label));
        if response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(label)
            .clicked()
        {
            self.muted ^= true;
            self.audio.send(Command::Volume(if self.muted {
                0.0
            } else {
                self.library.volume
            }));
        }
        let volume = Rect::from_min_size(pos2(range.min + 33.0, bottom - 10.0), vec2(67.0, 20.0));
        let (response, value) = focus_slider(
            ui,
            "focus-volume",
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
        if self.pending_media.is_none()
            && !self.audio.status.loading
            && self.audio.status.id.is_some()
        {
            self.focus_lyric_actions(ui, range, bottom, show_lyrics);
        }
    }

    fn focus_lyric_actions(
        &mut self,
        ui: &mut Ui,
        range: egui::emath::Rangef,
        y: f32,
        show_lyrics: bool,
    ) {
        let wide = range.span() >= 364.0;
        let button = |right: f32, width| {
            Rect::from_min_size(pos2(right - width, y - 15.0), vec2(width, 30.0))
        };
        let search = button(range.max, if wide { 106.0 } else { 30.0 });
        if focus_glass_button(
            ui,
            "focus-search-lyrics",
            search,
            Icon::Search,
            "Search lyrics",
            self.audio.status.lyrics_searching,
            wide,
        )
        .on_hover_text("Search lyrics manually")
        .clicked()
        {
            self.open_lyric_search(ui.input(|input| input.time));
        }

        if show_lyrics {
            let translation = &self.audio.status.translation;
            let hint = if translation.running {
                "Translating…"
            } else if translation.visible {
                "Hide translation"
            } else if self.audio.status.translation_available() {
                "Show translation"
            } else {
                "Send lyric lines to MyMemory for Persian ↔ English translation."
            };
            let translate = button(search.left() - 6.0, if wide { 98.0 } else { 30.0 });
            let label = if translation.running {
                "Translating…"
            } else {
                "Translate"
            };
            if focus_glass_button(
                ui,
                "focus-translate",
                translate,
                Icon::Translate,
                label,
                translation.visible || translation.running,
                wide,
            )
            .on_hover_text(hint)
            .clicked()
                && !translation.running
            {
                self.audio
                    .send(Command::TranslateLyrics(self.audio.status.lyrics_serial));
            }
        }
    }

    fn focus_lyrics(&mut self, ui: &mut Ui, r: Rect) {
        let c = theme::colors();
        let body = Rect::from_min_max(r.min + vec2(0.0, 27.0), r.max - vec2(0.0, 52.0));
        let lyrics = self.audio.status.display_lyrics().clone();
        let word_wall =
            self.library.lyric_style == crate::model::LyricStyle::WordWall && lyrics.synced;
        if word_wall {
            self.word_wall
                .paint(ui, body, &self.audio.status, &self.library, self.speed);
        } else {
            let row = (body.height() * 0.225).clamp(98.0, 156.0);
            let anchor = body.height() * 0.44 - row / 2.0;
            let playback = &self.audio.status;
            let age = playback
                .position_sampled_at
                .map_or(0.0, |time| time.elapsed().as_secs_f32());
            let position = playback.position
                + if playback.playing {
                    age.min(0.22) * self.speed
                } else {
                    0.0
                };
            let current = lyrics.current(position);
            let pixels = ui.ctx().pixels_per_point();
            let last_line = (lyrics.lines.len() - 1) as f32;
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel != 0.0 && ui.input(|i| i.pointer.hover_pos().is_some_and(|p| body.contains(p)))
            {
                self.lyrics_follow = false;
                self.lyrics_scroll = (self.lyrics_scroll - wheel / row).clamp(0.0, last_line);
            }
            let target = if self.lyrics_follow && lyrics.synced {
                current.unwrap_or(0) as f32
            } else {
                self.lyrics_scroll.clamp(0.0, last_line)
            };
            let line_position = ui.ctx().animate_value_with_time(
                Id::new(("focus-lyric-scroll", self.lyrics_serial)),
                target,
                0.46,
            );
            if self.lyrics_follow {
                self.lyrics_scroll = line_position;
            }
            let scroll = line_position * row - anchor;
            let first = (scroll / row).floor().max(0.0) as usize;
            let end = (first + (body.height() / row).ceil() as usize + 2).min(lyrics.lines.len());
            let p = ui.painter().with_clip_rect(body);
            for index in first..end {
                let line = &lyrics.lines[index];
                let rect = Rect::from_min_size(
                    pos2(body.left(), body.top() + index as f32 * row - scroll),
                    vec2(body.width(), row),
                );
                let response = ui.interact(
                    rect.intersect(body),
                    Id::new(("focus-line", self.lyrics_serial, index)),
                    Sense::click(),
                );
                let active = current == Some(index);
                let t = ui
                    .ctx()
                    .animate_bool_with_time(response.id.with("active"), active, 0.42);
                let t = t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
                let distance = ((rect.center().y - (body.top() + body.height() * 0.44))
                    / (body.height() * 0.53))
                    .abs()
                    .clamp(0.0, 1.0);
                let edge = (rect.center().y - body.top()).min(body.bottom() - rect.center().y);
                let edge_alpha = (edge / 65.0).clamp(0.0, 1.0);
                let alpha = if lyrics.synced {
                    egui::lerp((0.56 - distance * 0.30)..=1.0, t)
                } else {
                    1.0
                };
                let opacity = alpha * edge_alpha;
                let mut galleys = Vec::new();
                let accents = self.library.lyric_accents && lyrics.synced;
                for (paragraph_index, paragraph) in line.paragraphs.iter().take(2).enumerate() {
                    let base = if paragraph.rtl {
                        (body.width() * 0.069).clamp(25.0, 54.0)
                    } else {
                        (body.width() * 0.058).clamp(22.0, 45.0)
                    };
                    let scale = if paragraph_index > 0 { 0.61 } else { 1.0 };
                    let size = (base * scale).round();
                    let font = crate::word_wall::lyric_font(size);
                    let job = lyric_layout(
                        paragraph,
                        font,
                        c.text,
                        (body.width() - 54.0 - size).max(64.0),
                        accents,
                        paragraph_index == 0,
                    );
                    let glyph = paragraph
                        .accent
                        .as_ref()
                        .filter(|_| accents && t > 0.02)
                        .map(|(_, accent)| (*accent, t * edge_alpha, size * 0.74));
                    galleys.push((paragraph.rtl, p.layout_job(job), glyph));
                }
                if galleys.is_empty() && active {
                    text(
                        &p,
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "•••",
                        23.0,
                        c.text.gamma_multiply(opacity),
                    );
                }
                let gap = if galleys.len() > 1 { 9.0 } else { 0.0 };
                let height = galleys
                    .iter()
                    .map(|(_, galley, _)| galley.size().y)
                    .sum::<f32>()
                    + gap;
                let lift = 6.0 * t;
                let mut y = rect.center().y - height / 2.0 - lift;
                for (rtl, galley, glyph) in galleys {
                    let x = if rtl {
                        body.right() - 17.0
                    } else {
                        body.center().x
                    };
                    let height = galley.size().y;
                    if let Some((accent, opacity, size)) = glyph {
                        let glyph_x = if rtl {
                            x - galley.size().x - size * 0.53
                        } else {
                            x + galley.size().x / 2.0 + size * 0.53
                        };
                        let glyph_x =
                            glyph_x.clamp(body.left() + size / 2.0, body.right() - size / 2.0);
                        self.word_wall.emoji(
                            &p,
                            accent,
                            Rect::from_center_size(
                                pos2(glyph_x, y + height / 2.0),
                                Vec2::splat(size),
                            ),
                            opacity,
                        );
                    }
                    let snap = |value: f32| (value * pixels).round() / pixels;
                    let origin = pos2(snap(x), snap(y));
                    p.add(
                        egui::epaint::TextShape::new(origin, galley, c.text)
                            .with_opacity_factor(opacity),
                    );
                    y += height + gap;
                }
                if lyrics.synced {
                    response.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Button,
                            true,
                            format!("Jump to {}", timestamp(line.time)),
                        )
                    });
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        self.audio.send(Command::Seek(line.time.max(0.0)));
                        self.lyrics_follow = true;
                    }
                }
            }
        }
        let footer = r.bottom() - 17.0;
        if !word_wall
            && !self.lyrics_follow
            && pill(
                ui,
                "focus-follow",
                Rect::from_min_size(pos2(r.left(), footer - 13.0), vec2(96.0, 26.0)),
                "Follow song",
                false,
            )
            .clicked()
        {
            self.lyrics_follow = true;
        }
    }
}

fn focus_glass_button(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    rect: Rect,
    glyph: Icon,
    label: &str,
    selected: bool,
    show_label: bool,
) -> Response {
    let c = theme::colors();
    let response = ui.interact(rect, Id::new(id), Sense::click());
    let hover = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        response.hovered() || response.has_focus(),
        0.16,
    );
    let press = ui.ctx().animate_bool_with_time(
        response.id.with("press"),
        response.is_pointer_button_down_on(),
        0.09,
    );
    let active = ui
        .ctx()
        .animate_bool_with_time(response.id.with("active"), selected, 0.16);
    let glass = rect
        .shrink(press * 1.2)
        .translate(vec2(0.0, -hover * (1.0 - press)));
    let brightness = (hover * 23.0 + active * 28.0) as u8;
    let painter = ui.painter();
    paint_focus_glass(painter, glass, brightness);
    let icon_center = if show_label {
        let label = painter.layout_no_wrap(label.to_owned(), strong(11.0), c.text);
        let left = glass.center().x - (label.size().x + 19.0) / 2.0;
        painter.galley(
            pos2(left + 19.0, glass.center().y - label.size().y / 2.0),
            label,
            c.text,
        );
        pos2(left + 6.5, glass.center().y)
    } else {
        glass.center()
    };
    icon(
        painter,
        icon_center,
        glyph,
        rect.height() * 0.54 - press,
        c.text,
    );
    response.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, selected, label));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn paint_focus_glass(painter: &Painter, glass: Rect, brightness: u8) {
    let c = theme::colors();
    let radius = (glass.height() / 2.0).round() as u8;
    painter.rect_filled(
        glass.translate(vec2(0.0, 2.0)),
        radius,
        Color32::from_black_alpha(20),
    );
    painter.rect_filled(
        glass,
        radius,
        white((if c.dark { 31 } else { 103 }) + brightness),
    );
    painter.rect_filled(
        Rect::from_min_max(
            glass.min + vec2(2.0, 1.5),
            pos2(glass.right() - 2.0, glass.center().y + 1.0),
        ),
        11,
        white(if c.dark { 11 } else { 42 }),
    );
    painter.rect_stroke(
        glass,
        radius,
        Stroke::new(1.0_f32, white((if c.dark { 64 } else { 180 }) + brightness)),
        StrokeKind::Inside,
    );
}

fn lyric_layout(
    paragraph: &crate::lyrics::LyricParagraph,
    font: FontId,
    color: Color32,
    width: f32,
    accents: bool,
    primary: bool,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob {
        halign: if paragraph.rtl {
            Align::Max
        } else {
            Align::Center
        },
        wrap: egui::text::TextWrapping {
            max_width: width,
            max_rows: if primary { 2 } else { 1 },
            ..Default::default()
        },
        ..Default::default()
    };
    let style = TextFormat::simple(font.clone(), color);
    if accents && let Some((range, accent)) = &paragraph.accent {
        let [red, green, blue] = accent.rgb(theme::colors().dark);
        let marked = Color32::from_rgb(red, green, blue);
        job.append(&paragraph.display[..range.start], 0.0, style.clone());
        job.append(
            &paragraph.display[range.clone()],
            0.0,
            TextFormat::simple(font, marked),
        );
        job.append(&paragraph.display[range.end..], 0.0, style);
    } else {
        job.append(&paragraph.display, 0.0, style);
    }
    job
}

#[cfg(test)]
#[test]
fn lyric_layout_keeps_the_accent_color_in_the_glyph_format() {
    let accent = crate::lyrics::Accent::Fire;
    let paragraph = crate::lyrics::LyricParagraph {
        display: "Some fire".into(),
        rtl: false,
        accent: Some((5..9, accent)),
    };
    let layout = lyric_layout(
        &paragraph,
        FontId::proportional(24.0),
        Color32::WHITE,
        300.0,
        true,
        true,
    );
    let [red, green, blue] = accent.rgb(theme::colors().dark);
    assert_eq!(layout.sections[0].format.color, Color32::WHITE);
    assert_eq!(layout.sections[1].byte_range, 5..9);
    assert_eq!(
        layout.sections[1].format.color,
        Color32::from_rgb(red, green, blue)
    );
}

fn focus_slider(
    ui: &Ui,
    id: &str,
    rect: Rect,
    value: f32,
    enabled: bool,
    label: &str,
) -> (Response, Option<f32>) {
    let response = ui.interact(
        rect,
        Id::new(id),
        if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let p = ui.painter();
    let palette = theme::colors();
    let color = palette.text;
    let y = rect.center().y;
    p.rect_filled(
        Rect::from_min_size(pos2(rect.left(), y - 2.0), vec2(rect.width(), 4.0)),
        2,
        if palette.dark {
            white(45)
        } else {
            Color32::from_black_alpha(42)
        },
    );
    if value > 0.0 {
        p.rect_filled(
            Rect::from_min_size(pos2(rect.left(), y - 2.0), vec2(rect.width() * value, 4.0)),
            2,
            color.gamma_multiply(0.76),
        );
    }
    if enabled && (response.hovered() || response.dragged()) {
        p.circle_filled(pos2(rect.left() + rect.width() * value, y), 3.5, color);
    }
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Slider, enabled, label));
    let value = if enabled && (response.dragged() || response.clicked()) {
        response
            .interact_pointer_pos()
            .map(|pos| ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0))
    } else {
        None
    };
    (response, value)
}
