use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, Visuals};
use std::sync::Arc;

// Dark glass palette — zero pure #FFFFFF anywhere.
// NOTE: `from_rgba_premultiplied` requires r,g,b <= a (otherwise OpenGL blends additively!).
pub const BG_BASE: Color32 = Color32::from_rgb(11, 15, 25);
pub const BG_CARD: Color32 = Color32::from_rgba_premultiplied(18, 25, 39, 232); // ~#141B2A @ 91%
pub const BG_CARD_PRIMARY: Color32 = Color32::from_rgba_premultiplied(22, 31, 49, 240); // ~#172134 @ 94%
pub const BG_PILL: Color32 = Color32::from_rgb(28, 37, 56);
pub const BG_TRACK: Color32 = Color32::from_rgb(15, 22, 36);

pub const BORDER_GLASS: Color32 = Color32::from_rgba_premultiplied(22, 26, 33, 38); // slate @ 15%
pub const BORDER_HIGHLIGHT: Color32 = Color32::from_rgba_premultiplied(28, 30, 34, 32); // soft highlight @ 12%
pub const BORDER_DIVIDER: Color32 = Color32::from_rgba_premultiplied(18, 21, 27, 32); // divider @ 12%

// Soft off-whites for calm contrast
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(229, 235, 245); // #E5EBF5
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(203, 213, 225); // #CBD5E1
pub const TEXT_MUTED: Color32 = Color32::from_rgb(139, 155, 180); // #8B9BB4
pub const TEXT_CAPTION: Color32 = Color32::from_rgb(100, 116, 139); // #64748B

// Cyan-violet accents
pub const ACCENT_CYAN: Color32 = Color32::from_rgb(34, 211, 238); // #22D3EE
pub const ACCENT_VIOLET: Color32 = Color32::from_rgb(139, 92, 246); // #8B5CF6
pub const ACCENT_VIOLET_SOFT: Color32 = Color32::from_rgb(167, 139, 250); // #A78BFA

// Battery health stops
pub const BATT_GREEN: Color32 = Color32::from_rgb(34, 197, 94); // #22C55E
pub const BATT_YELLOW: Color32 = Color32::from_rgb(250, 204, 21); // #FACC15
pub const BATT_RED: Color32 = Color32::from_rgb(244, 63, 94); // #F43F5E
pub const BATT_UNKNOWN: Color32 = Color32::from_rgb(100, 116, 139);

pub const FAMILY_SEMIBOLD: &str = "semibold";
pub const FAMILY_BOLD: &str = "bold";

pub fn font_regular(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn font_semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_SEMIBOLD.into()))
}

pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_BOLD.into()))
}

pub fn configure_fonts_and_visuals(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    // Load Segoe UI system fonts if available (keeps release binary tiny).
    load_system_font(
        &mut fonts,
        "segoe_ui",
        "C:\\Windows\\Fonts\\segoeui.ttf",
        FontFamily::Proportional,
    );
    load_system_font_family(
        &mut fonts,
        "segoe_ui_semibold",
        "C:\\Windows\\Fonts\\seguisb.ttf",
        FAMILY_SEMIBOLD,
    );
    load_system_font_family(
        &mut fonts,
        "segoe_ui_bold",
        "C:\\Windows\\Fonts\\segoeuib.ttf",
        FAMILY_BOLD,
    );

    ctx.set_fonts(fonts);

    let mut visuals = Visuals::dark();
    visuals.window_fill = BG_BASE;
    visuals.panel_fill = BG_BASE;
    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.inactive.bg_fill = Color32::from_rgba_unmultiplied(30, 41, 61, 180);
    visuals.widgets.hovered.bg_fill = Color32::from_rgba_unmultiplied(45, 62, 92, 220);
    visuals.widgets.active.bg_fill = Color32::from_rgba_unmultiplied(56, 76, 112, 240);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_SECONDARY);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(56, 189, 248, 70);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT_CYAN);
    ctx.set_visuals(visuals);
}

fn load_system_font(fonts: &mut FontDefinitions, key: &str, path: &str, family: FontFamily) {
    if let Ok(bytes) = std::fs::read(path) {
        fonts
            .font_data
            .insert(key.to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, key.to_owned());
    }
}

fn load_system_font_family(fonts: &mut FontDefinitions, key: &str, path: &str, name: &str) {
    let family = FontFamily::Name(name.into());
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    fonts.families.insert(family.clone(), fallback);
    if let Ok(bytes) = std::fs::read(path) {
        fonts
            .font_data
            .insert(key.to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, key.to_owned());
    }
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
    )
}

/// Maps 0.0 (red) -> 0.5 (yellow) -> 1.0 (green).
pub fn health_color(frac: f32) -> Color32 {
    let f = frac.clamp(0.0, 1.0);
    if f < 0.5 {
        lerp_color(BATT_RED, BATT_YELLOW, f * 2.0)
    } else {
        lerp_color(BATT_YELLOW, BATT_GREEN, (f - 0.5) * 2.0)
    }
}
