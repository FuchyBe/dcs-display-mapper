//! "Cockpit glass" palette and egui style (from the design spec).
use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke};

pub const BG: Color32 = Color32::from_rgb(0x07, 0x0A, 0x0D);
pub const BG2: Color32 = Color32::from_rgb(0x0A, 0x0F, 0x13);
pub const PANEL: Color32 = Color32::from_rgb(0x0E, 0x14, 0x19);
pub const PANEL2: Color32 = Color32::from_rgb(0x14, 0x1C, 0x22);
pub const PANEL3: Color32 = Color32::from_rgb(0x1A, 0x24, 0x2C);
pub const INPUT: Color32 = Color32::from_rgb(0x05, 0x08, 0x0A);
pub const LINE: Color32 = Color32::from_rgb(0x1E, 0x2A, 0x33);
pub const LINE2: Color32 = Color32::from_rgb(0x2B, 0x3A, 0x45);
pub const HOVER_LINE: Color32 = Color32::from_rgb(0x4B, 0x61, 0x72);
pub const TEXT: Color32 = Color32::from_rgb(0xD8, 0xE4, 0xEB);
pub const MUTED: Color32 = Color32::from_rgb(0x7F, 0x91, 0x9D);
pub const DIM: Color32 = Color32::from_rgb(0x56, 0x66, 0x73);
pub const ACCENT: Color32 = Color32::from_rgb(0x3D, 0xDC, 0x97);
pub const ACCENT_FILL: Color32 = Color32::from_rgb(0x1A, 0x90, 0x60);
pub const ACCENT_TEXT: Color32 = Color32::from_rgb(0x04, 0x17, 0x0F);
pub const CYAN: Color32 = Color32::from_rgb(0x38, 0xBD, 0xF8);
pub const VIOLET: Color32 = Color32::from_rgb(0xA7, 0x8B, 0xFA);
pub const SLATE: Color32 = Color32::from_rgb(0x8A, 0x9A, 0xA8);
pub const AMBER: Color32 = Color32::from_rgb(0xFF, 0xB8, 0x4D);
pub const RED: Color32 = Color32::from_rgb(0xFF, 0x61, 0x59);
pub const RED_TEXT: Color32 = Color32::from_rgb(0xFF, 0x9D, 0x96);

pub fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// On Windows, Segoe UI (proportional) and Cascadia/Consolas (mono) for a native look; egui fonts stay as fallback.
fn system_fonts(ctx: &egui::Context) {
    let dir = std::path::Path::new(&std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into())).join("Fonts");
    let mut fonts = egui::FontDefinitions::default();
    let mut add = |key: &str, files: &[&str], fam: egui::FontFamily| {
        for f in files {
            if let Ok(b) = std::fs::read(dir.join(f)) {
                fonts.font_data.insert(key.into(), std::sync::Arc::new(egui::FontData::from_owned(b)));
                fonts.families.entry(fam).or_default().insert(0, key.into());
                return;
            }
        }
    };
    add("segoe", &["segoeui.ttf"], egui::FontFamily::Proportional);
    add("mono", &["CascadiaMono.ttf", "consola.ttf"], egui::FontFamily::Monospace);
    // symbol fallback (✔ ⚠ …) after the main fonts
    if let Ok(b) = std::fs::read(dir.join("seguisym.ttf")) {
        fonts.font_data.insert("sym".into(), std::sync::Arc::new(egui::FontData::from_owned(b)));
        for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts.families.entry(fam).or_default().push("sym".into());
        }
    }
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context) {
    if cfg!(windows) {
        system_fonts(ctx);
    }
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG2;
    v.window_fill = PANEL;
    v.extreme_bg_color = INPUT;
    v.faint_bg_color = PANEL;
    v.override_text_color = Some(TEXT);
    v.hyperlink_color = CYAN;
    v.selection.bg_fill = alpha(ACCENT, 90);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.window_stroke = Stroke::new(1.0, LINE2);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    let w = &mut v.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    w.inactive.bg_fill = PANEL2;
    w.inactive.weak_bg_fill = PANEL2;
    w.inactive.bg_stroke = Stroke::new(1.0, LINE2);
    w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    w.hovered.bg_fill = PANEL3;
    w.hovered.weak_bg_fill = PANEL3;
    w.hovered.bg_stroke = Stroke::new(1.0, HOVER_LINE);
    w.active.bg_fill = PANEL3;
    w.active.weak_bg_fill = PANEL3;
    w.active.bg_stroke = Stroke::new(1.0, ACCENT);
    for s in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        s.corner_radius = CornerRadius::same(6);
    }
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(12.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.window_margin = Margin::same(14);
        use egui::{FontId, TextStyle::*};
        s.text_styles.insert(Body, FontId::proportional(13.5));
        s.text_styles.insert(Button, FontId::proportional(13.5));
        s.text_styles.insert(Small, FontId::proportional(11.0));
        s.text_styles.insert(Heading, FontId::proportional(16.0));
        s.text_styles.insert(Monospace, FontId::monospace(12.5));
    });
}

pub fn card() -> egui::Frame {
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, LINE)).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(11))
}

/// Small uppercase section title preceded by an accent bar.
pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(3.0, 12.0), egui::Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(2), ACCENT);
        ui.label(egui::RichText::new(text.to_uppercase()).size(11.0).strong().color(MUTED));
    });
}

pub fn primary_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.to_string()).strong().color(ACCENT_TEXT)).fill(ACCENT_FILL).stroke(Stroke::new(1.0, Color32::from_rgb(0x37, 0xE0, 0xA0))).corner_radius(CornerRadius::same(7))
}

pub fn danger_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.to_string()).color(RED_TEXT)).fill(alpha(RED, 20)).stroke(Stroke::new(1.0, alpha(RED, 100)))
}

pub fn ghost_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.to_string()).color(MUTED)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE)
}
