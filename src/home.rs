impl Luma {
    fn home_view(&mut self, ui: &mut Ui, r: Rect) {
        let c = theme::colors();
        let rect = Rect::from_min_max(r.min + vec2(20.0, 12.0), r.max - vec2(20.0, 2.0));
        let p = ui.painter().clone();
        let hero_height = (rect.height() * 0.53).clamp(196.0, 310.0);
        let hero = Rect::from_min_size(rect.min, vec2(rect.width(), hero_height));
        let art_colors = self.current_artwork().map(|art| art.colors);
        let tint = art_colors.map_or(Color32::from_rgb(90, 119, 160), |colors| colors[1]);
        let tint = Color32::from(egui::lerp(
            Rgba::from(c.panel)..=Rgba::from(tint),
            if c.dark { 0.32 } else { 0.18 },
        ));
        p.rect_filled(hero, 16, tint);
        p.rect_stroke(hero, 16, Stroke::new(1.0_f32, c.line), StrokeKind::Inside);
        let art_side = hero_height - 40.0;
        let art = Rect::from_min_size(
            hero.right_top() + vec2(-art_side - 22.0, 20.0),
            Vec2::splat(art_side),
        );
        if let Some(cover) = self.current_artwork() {
            cover.paint(ui, art, 12);
        } else {
            p.rect_filled(art, 12, white(13));
            icon(&p, art.center(), Icon::Wave, art.width() * 0.27, c.muted);
            p.circle_stroke(
                art.center(),
                art.width() * 0.32,
                Stroke::new(1.0_f32, white(32)),
            );
        }
        let track = self
            .audio
            .status
            .id
            .and_then(|id| self.library.tracks.get(id));
        let track_caption =
            track.map(|track| crate::lyrics::display_text(&clipped(&track.display_title(), 64)));
        heading(&p, hero.min + vec2(27.0, 25.0), "Music Player", 37.0);
        let intro = if track_caption.is_some() {
            "Now playing"
        } else {
            "Your music and videos"
        };
        text(
            &p,
            hero.min + vec2(29.0, 94.0),
            Align2::LEFT_CENTER,
            intro,
            14.0,
            c.text,
        );
        if let Some(title) = track_caption {
            let mut job = egui::text::LayoutJob::simple(
                title,
                strong(23.0),
                c.text,
                art.left() - hero.left() - 64.0,
            );
            job.wrap.max_rows = 1;
            p.galley(hero.min + vec2(29.0, 107.0), p.layout_job(job), c.text);
        }
        let buttons = hero.left_bottom() + vec2(26.0, -55.0);
        let label = if track.is_some() {
            "Now playing"
        } else {
            "Open files"
        };
        if action(
            ui,
            "home-feature",
            Rect::from_min_size(buttons, vec2(153.0, 37.0)),
            label,
            if track.is_some() {
                Icon::Play
            } else {
                Icon::Open
            },
            true,
        )
        .clicked()
        {
            if track.is_some() {
                self.page = Page::Listen;
            } else {
                self.open(ui.ctx());
            }
        }
        if action(
            ui,
            "home-library",
            Rect::from_min_size(buttons + vec2(165.0, 0.0), vec2(116.0, 37.0)),
            "Library",
            Icon::Queue,
            false,
        )
        .clicked()
        {
            self.page = Page::Library;
        }

        let top = hero.bottom() + 22.0;
        heading(&p, pos2(rect.left(), top), "Recently added", 22.0);
        if self.library.tracks.is_empty() {
            text(
                &p,
                pos2(rect.left(), top + 53.0),
                Align2::LEFT_CENTER,
                "Open a file or add a folder to build your library.",
                14.0,
                c.muted,
            );
            if action(
                ui,
                "home-folder",
                Rect::from_min_size(pos2(rect.left(), top + 76.0), vec2(142.0, 32.0)),
                "Add folder",
                Icon::Plus,
                false,
            )
            .clicked()
            {
                self.dialog(ui.ctx(), DialogKind::Folder);
            }
            return;
        }
        let count = ((rect.width() / 190.0) as usize).clamp(3, 6);
        let width = (rect.width() - (count - 1) as f32 * 12.0) / count as f32;
        let height = (rect.bottom() - top - 40.0).clamp(102.0, 166.0);
        let mut play = None;
        for (index, (id, track)) in self
            .library
            .tracks
            .iter()
            .enumerate()
            .rev()
            .take(count)
            .enumerate()
        {
            let tile = Rect::from_min_size(
                pos2(rect.left() + index as f32 * (width + 12.0), top + 36.0),
                vec2(width, height),
            );
            let response = ui.interact(tile, Id::new(("home-media", id)), Sense::click());
            let t = ui.ctx().animate_bool(response.id, response.hovered());
            let tile = tile.translate(vec2(0.0, -4.0 * t));
            p.rect_filled(
                tile,
                12,
                Color32::from(egui::lerp(Rgba::from(c.panel)..=Rgba::from(c.hover), t)),
            );
            let center = tile.left_top() + vec2(29.0, 29.0);
            let active = self.audio.status.id == Some(id);
            let request = if active {
                ArtworkRequest::Playing
            } else {
                ArtworkRequest::Visible
            };
            if let Some(artwork) = self.catalog.get(track, request) {
                let thumb = Rect::from_min_size(
                    tile.min + vec2(12.0, 9.0),
                    Vec2::splat((height - 65.0).clamp(34.0, 84.0)),
                );
                artwork.paint(ui, thumb, 7);
                if response.hovered() {
                    p.circle_filled(thumb.center(), 13.0, Color32::from_black_alpha(155));
                    icon(&p, thumb.center(), Icon::Play, 13.0, Color32::WHITE);
                }
            } else {
                p.circle_filled(center, 16.0, white(19));
                let kind = if response.hovered() || active {
                    Icon::Play
                } else if crate::model::is_video(&track.path) {
                    Icon::Film
                } else {
                    Icon::Wave
                };
                icon(&p, center, kind, 15.0, c.text);
            }
            let limit = (width / 7.6) as usize;
            p.text(
                tile.left_bottom() + vec2(14.0, -43.0),
                Align2::LEFT_CENTER,
                crate::lyrics::display_text(&clipped(&track.display_title(), limit)),
                strong(13.0),
                c.text,
            );
            text(
                &p,
                tile.left_bottom() + vec2(14.0, -21.0),
                Align2::LEFT_CENTER,
                crate::lyrics::display_text(&clipped(&track.artist, limit + 2)),
                11.0,
                c.muted,
            );
            response.widget_info(|| {
                WidgetInfo::labeled(
                    WidgetType::Button,
                    true,
                    format!("Play {}", track.display_title()),
                )
            });
            if !crate::model::is_video(&track.path) {
                response.context_menu(|ui| {
                    if ui
                        .add_enabled(
                            self.recognition_job.is_none(),
                            Button::new("Identify by sound…"),
                        )
                        .clicked()
                    {
                        self.recognition_prompt = Some(track.path.clone());
                        ui.close();
                    }
                });
            }
            if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                play = Some(id);
            }
        }
        if let Some(id) = play {
            self.play(id);
        }
    }
}
