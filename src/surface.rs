// Media surfaces and playback controls shared by the video and music views.
impl Luma {
    fn stage(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let corner = if self.fullscreen && self.audio.status.has_video {
            0_u8
        } else {
            8_u8
        };
        if self.audio.status.has_video {
            panel(&p, r, theme::colors().inset, corner);
        }
        if self.audio.status.has_video
            && let Some(texture) = self.video_texture
            && let Some(video) = &self.audio.video
        {
            let area = if self.fullscreen { r } else { r.shrink(1.0) };
            p.rect_filled(area, corner.saturating_sub(1), Color32::BLACK);
            let source_height = self.audio.status.height.max(1) as f32;
            let native_aspect = if self.audio.status.display_aspect > 0.0 {
                self.audio.status.display_aspect
            } else {
                16.0 / 9.0
            };
            let aspect = match self.aspect {
                1 => 16.0 / 9.0,
                2 => 4.0 / 3.0,
                3 => 2.35,
                _ => native_aspect,
            };
            let height = area.height().min(area.width() / aspect);
            let picture = Rect::from_center_size(area.center(), vec2(height * aspect, height));
            let window = ui.ctx().content_rect().size() * ui.ctx().pixels_per_point();
            let output_height = source_height
                .min(window.y)
                .min(window.x / aspect)
                .clamp(1.0, 2160.0);
            let resolution = [
                (output_height * aspect).round().clamp(1.0, 4096.0) as i32,
                output_height.round() as i32,
            ];
            // Keep the surface size independent of queue/hover animations.
            // Their frames only transform an existing GPU texture.
            crate::video::Video::paint(video, ui, picture, texture, 0, resolution);
            let response = ui.interact(r.shrink(55.0), Id::new("video-surface"), Sense::click());
            if response.double_clicked() {
                self.set_fullscreen(ui.ctx(), !self.fullscreen);
            } else if response.clicked() {
                self.toggle();
            }
            let show = !self.fullscreen;
            if show {
                let badge = Rect::from_min_size(at(r, 20.0, 18.0), vec2(164.0, 30.0));
                p.rect_filled(badge, 15, Color32::from_black_alpha(145));
                icon(
                    &p,
                    badge.min + vec2(17.0, 15.0),
                    Icon::Film,
                    15.0,
                    Color32::WHITE,
                );
                text(
                    &p,
                    badge.min + vec2(33.0, 15.0),
                    Align2::LEFT_CENTER,
                    format!("{} × {}", self.audio.status.width, self.audio.status.height),
                    11.0,
                    Color32::WHITE,
                );
            }
            return;
        }
        self.music_focus(ui, r);
        if self.audio.status.loading {
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
        if ui.input(|i| !i.raw.hovered_files.is_empty()) {
            p.rect_filled(r.shrink(2.0), 21, theme::colors().panel);
            p.rect_stroke(
                r.shrink(12.0),
                14,
                Stroke::new(1.5_f32, accent()),
                StrokeKind::Inside,
            );
            icon(&p, r.center() - vec2(0.0, 32.0), Icon::Open, 38.0, accent());
            text(
                &p,
                r.center() + vec2(0.0, 25.0),
                Align2::CENTER_CENTER,
                "Release to open media or subtitles",
                20.0,
                fg(),
            );
        }
    }

    fn playback_options(&mut self, ui: &mut Ui, r: Rect) {
        let t =
            ui.ctx()
                .animate_bool_with_time(Id::new("playback-drawer"), self.options_open, 0.20);
        if t < 0.01 {
            return;
        }
        let rect = Rect::from_min_size(
            pos2(r.right() - 350.0 + (1.0 - t) * 24.0, r.top() + 12.0),
            vec2(338.0, (r.height() - 24.0).max(350.0)),
        );
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.multiply_opacity(t);
            ui.interact(rect, Id::new("playback-popup-surface"), Sense::click());
            panel(ui.painter(), rect, theme::colors().panel, 18);
            heading(ui.painter(), rect.min + vec2(21.0, 18.0), "Playback", 21.0);
            if control(
                ui,
                "close-playback",
                Rect::from_center_size(
                    rect.min + vec2(rect.width() - 29.0, 31.0),
                    Vec2::splat(28.0),
                ),
                Icon::Close,
                "Close playback options",
                false,
            )
            .clicked()
            {
                self.options_open = false;
            }
            let body = Rect::from_min_max(rect.min + vec2(21.0, 67.0), rect.max - vec2(21.0, 18.0));
            ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
                ui.set_clip_rect(body);
                ScrollArea::vertical()
                    .id_salt("playback-options-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_min_width(body.width() - 8.0);
                        ui.label(RichText::new("AUDIO TRACK").size(10.0).color(muted()));
                        let tracks = self.audio.status.tracks.clone();
                        let selected = tracks
                            .iter()
                            .find(|t| t.kind == "audio" && t.selected)
                            .map_or("Default".into(), |t| t.label());
                        ComboBox::from_id_salt("audio-track")
                            .width(274.0)
                            .selected_text(clipped(&selected, 34))
                            .show_ui(ui, |ui| {
                                for track in tracks.iter().filter(|t| t.kind == "audio") {
                                    if ui.selectable_label(track.selected, track.label()).clicked()
                                    {
                                        self.audio.send(Command::Property(
                                            "aid".into(),
                                            track.id.to_string(),
                                        ));
                                    }
                                }
                            });
                        ui.add_space(12.0);
                        ui.label(RichText::new("SUBTITLES").size(10.0).color(muted()));
                        let selected = tracks
                            .iter()
                            .find(|t| t.kind == "sub" && t.selected)
                            .map_or("Off".into(), |t| t.label());
                        ComboBox::from_id_salt("subtitle-track")
                            .width(274.0)
                            .selected_text(clipped(&selected, 34))
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(self.audio.status.subtitle_id == 0, "Off")
                                    .clicked()
                                {
                                    self.audio
                                        .send(Command::Property("sid".into(), "no".into()));
                                }
                                for track in tracks.iter().filter(|t| t.kind == "sub") {
                                    if ui.selectable_label(track.selected, track.label()).clicked()
                                    {
                                        self.audio.send(Command::Property(
                                            "sid".into(),
                                            track.id.to_string(),
                                        ));
                                    }
                                }
                            });
                        if ui
                            .add_sized([274.0, 30.0], Button::new("Load subtitle file…  Ctrl+L"))
                            .clicked()
                        {
                            self.dialog(ui.ctx(), DialogKind::Subtitle);
                        }
                        if ui
                            .checkbox(&mut self.subtitle_visible, "Show subtitles")
                            .changed()
                        {
                            self.audio.send(Command::Property(
                                "sub-visibility".into(),
                                if self.subtitle_visible { "yes" } else { "no" }.into(),
                            ));
                        }
                        ui.horizontal(|ui| {
                            ui.label("Delay");
                            let mut delay = self.audio.status.subtitle_delay;
                            if ui
                                .add(
                                    DragValue::new(&mut delay)
                                        .speed(0.05)
                                        .suffix(" s")
                                        .range(-120.0..=120.0),
                                )
                                .changed()
                            {
                                self.audio
                                    .send(Command::Property("sub-delay".into(), delay.to_string()));
                            }
                            if ui.small_button("Reset").clicked() {
                                self.audio
                                    .send(Command::Property("sub-delay".into(), "0".into()));
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Size");
                            if ui
                                .add(
                                    Slider::new(&mut self.library.subtitle_scale, 0.5..=2.0)
                                        .show_value(true)
                                        .fixed_decimals(2),
                                )
                                .changed()
                            {
                                self.audio.send(Command::Property(
                                    "sub-scale".into(),
                                    self.library.subtitle_scale.to_string(),
                                ));
                            }
                        });
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label("Speed");
                            ComboBox::from_id_salt("playback-speed")
                                .selected_text(format!("{}×", self.speed))
                                .show_ui(ui, |ui| {
                                    for speed in [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0] {
                                        if ui
                                            .selectable_value(
                                                &mut self.speed,
                                                speed,
                                                format!("{speed}×"),
                                            )
                                            .changed()
                                        {
                                            self.audio.send(Command::Speed(self.speed));
                                        }
                                    }
                                });
                        });
                        let aspects = ["Original", "16:9", "4:3", "Cinema 2.35:1"];
                        ui.horizontal(|ui| {
                            ui.label("Aspect");
                            ComboBox::from_id_salt("aspect")
                                .selected_text(aspects[self.aspect])
                                .show_ui(ui, |ui| {
                                    for (index, name) in aspects.iter().enumerate() {
                                        if ui
                                            .selectable_value(&mut self.aspect, index, *name)
                                            .changed()
                                        {
                                            self.audio.send(Command::Property(
                                                "video-aspect-override".into(),
                                                ["-1", "16:9", "4:3", "2.35"][index].into(),
                                            ));
                                        }
                                    }
                                });
                        });
                        ui.add_space(10.0);
                        ui.label(RichText::new("REPEAT A SECTION").size(10.0).color(muted()));
                        ui.horizontal(|ui| {
                            if ui
                                .button(
                                    self.loop_a
                                        .map_or("Set A".into(), |v| format!("A  {}", timestamp(v))),
                                )
                                .clicked()
                            {
                                self.loop_a = Some(self.audio.status.position);
                                self.audio.send(Command::Property(
                                    "ab-loop-a".into(),
                                    self.audio.status.position.to_string(),
                                ));
                            }
                            if ui
                                .button(
                                    self.loop_b
                                        .map_or("Set B".into(), |v| format!("B  {}", timestamp(v))),
                                )
                                .clicked()
                                && self.loop_a.is_some_and(|a| self.audio.status.position > a)
                            {
                                self.loop_b = Some(self.audio.status.position);
                                self.audio.send(Command::Property(
                                    "ab-loop-b".into(),
                                    self.audio.status.position.to_string(),
                                ));
                            }
                            if ui.small_button("Clear").clicked() {
                                self.loop_a = None;
                                self.loop_b = None;
                                self.audio
                                    .send(Command::Property("ab-loop-a".into(), "no".into()));
                                self.audio
                                    .send(Command::Property("ab-loop-b".into(), "no".into()));
                            }
                        });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui.button("Previous frame").clicked() {
                                self.audio.send(Command::Step(true));
                            }
                            if ui.button("Next frame").clicked() {
                                self.audio.send(Command::Step(false));
                            }
                        });
                        if ui
                            .add_sized([274.0, 31.0], Button::new("Save frame…  Ctrl+Shift+S"))
                            .clicked()
                        {
                            self.dialog(ui.ctx(), DialogKind::Screenshot);
                        }
                        ui.add_space(9.0);
                        if self.audio.status.has_video {
                            ui.label(
                                RichText::new(format!(
                                    "{} × {}  ·  {:.0} fps",
                                    self.audio.status.width,
                                    self.audio.status.height,
                                    self.audio.status.fps
                                ))
                                .size(10.0)
                                .color(muted()),
                            );
                            ui.label(
                                RichText::new(
                                    if self.audio.status.hwdec.is_empty()
                                        || self.audio.status.hwdec == "no"
                                    {
                                        "Software decoding".into()
                                    } else {
                                        format!("Hardware · {}", self.audio.status.hwdec)
                                    },
                                )
                                .size(10.0)
                                .color(muted()),
                            );
                        }
                    });
            });
        });
    }
}
