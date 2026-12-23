use crate::model::Theme;
use eframe::egui::{self, Color32, Stroke};
use std::cell::Cell;

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub inset: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub line: Color32,
    pub hover: Color32,
    pub selected: Color32,
    pub inverse: Color32,
    pub dark: bool,
}
impl Palette {
    pub const DARK: Self = Self {
        bg: Color32::from_gray(6),
        panel: Color32::from_gray(13),
        inset: Color32::from_gray(19),
        text: Color32::from_gray(250),
        muted: Color32::from_gray(185),
        faint: Color32::from_gray(138),
        line: Color32::from_gray(38),
        hover: Color32::from_gray(24),
        selected: Color32::from_gray(33),
        inverse: Color32::from_gray(9),
        dark: true,
    };
    pub const LIGHT: Self = Self {
        bg: Color32::from_rgb(246, 246, 247),
        panel: Color32::from_rgb(255, 255, 255),
        inset: Color32::from_rgb(240, 240, 242),
        text: Color32::from_rgb(26, 26, 29),
        muted: Color32::from_rgb(108, 108, 116),
        faint: Color32::from_rgb(168, 168, 174),
        line: Color32::from_rgb(226, 226, 230),
        hover: Color32::from_rgb(232, 232, 236),
        selected: Color32::from_rgb(222, 222, 228),
        inverse: Color32::WHITE,
        dark: false,
    };
}
thread_local! {static ACTIVE:Cell<Palette>=const{Cell::new(Palette::DARK)};}
pub fn colors() -> Palette {
    ACTIVE.with(Cell::get)
}
pub fn select(theme: Theme) {
    ACTIVE.with(|c| {
        c.set(if theme == Theme::Dark {
            Palette::DARK
        } else {
            Palette::LIGHT
        })
    });
}
pub fn apply(ctx: &egui::Context, theme: Theme) {
    select(theme);
    let c = colors();
    let mut style = (*ctx.style()).clone();
    style.visuals = if c.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    style.visuals.override_text_color = Some(c.text);
    style.visuals.panel_fill = c.panel;
    style.visuals.window_fill = c.panel;
    style.visuals.text_edit_bg_color = Some(c.inset);
    style.visuals.selection.bg_fill = c.selected;
    style.visuals.selection.stroke = Stroke::new(1.0_f32, c.text);
    for (state, fill) in [
        (&mut style.visuals.widgets.inactive, c.inset),
        (&mut style.visuals.widgets.hovered, c.hover),
        (&mut style.visuals.widgets.active, c.selected),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0_f32, c.line);
        state.fg_stroke = Stroke::new(1.0_f32, c.text);
        state.corner_radius = egui::CornerRadius::same(6);
    }
    style.spacing.interact_size = egui::vec2(34.0, 30.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.animation_time = 0.18;
    ctx.set_style(style);
}
