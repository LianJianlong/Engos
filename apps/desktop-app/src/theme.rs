//! Authentic SOLIDWORKS 2025/2026 Light Silver-Grey Desktop CAD Theme & CJK Font Loader.

use egui::{Color32, FontData, FontDefinitions, FontFamily, Stroke, Style, Visuals};
use std::path::Path;

pub const SW_BG_CHROME: Color32 = Color32::from_rgb(240, 240, 240);
pub const SW_MENU_BG: Color32 = Color32::from_rgb(242, 243, 245);
pub const SW_RIBBON_BG: Color32 = Color32::from_rgb(247, 248, 250);
pub const SW_GROUP_HDR: Color32 = Color32::from_rgb(232, 236, 242);
pub const SW_BORDER: Color32 = Color32::from_rgb(205, 210, 218);
pub const SW_BLUE: Color32 = Color32::from_rgb(0, 102, 204);
pub const SW_BLUE_SOFT: Color32 = Color32::from_rgb(212, 232, 252);
pub const SW_OK: Color32 = Color32::from_rgb(21, 128, 61);
pub const SW_WARN: Color32 = Color32::from_rgb(180, 83, 9);
pub const SW_ERR: Color32 = Color32::from_rgb(198, 28, 44);
pub const SW_TEXT: Color32 = Color32::from_rgb(30, 34, 40);
pub const SW_MUTED: Color32 = Color32::from_rgb(102, 110, 122);

pub fn install_solidworks_theme(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut candidate_paths: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidate_paths.push(dir.join("cjk_font.ttf"));
            candidate_paths.push(dir.join("../Resources/cjk_font.ttf"));
            candidate_paths.push(dir.join("../Resources/cjk_font.ttc"));
        }
    }
    for p in [
        // macOS (ab_glyph-compatible TrueType CJK fonts first; PingFang.ttc can fail on modern macOS)
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/System/Library/Fonts/STHeiti Medium.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        "/Library/Fonts/Arial Unicode.ttf",
        "/System/Library/Fonts/Supplemental/Songti.ttc",
        "/System/Library/Fonts/PingFang.ttc",
        // Windows
        "C:\\Windows\\Fonts\\msyh.ttc",
        "C:\\Windows\\Fonts\\simhei.ttf",
        "C:\\Windows\\Fonts\\simsun.ttc",
        // Linux
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    ] {
        candidate_paths.push(Path::new(p).to_path_buf());
    }
    for path in candidate_paths {
        if path.exists() {
            if let Ok(bytes) = std::fs::read(&path) {
                fonts
                    .font_data
                    .insert("cjk_sans".to_owned(), FontData::from_owned(bytes));
                fonts
                    .families
                    .entry(FontFamily::Proportional)
                    .or_default()
                    .insert(0, "cjk_sans".to_owned());
                fonts
                    .families
                    .entry(FontFamily::Monospace)
                    .or_default()
                    .push("cjk_sans".to_owned());
                break;
            }
        }
    }
    ctx.set_fonts(fonts);

    // Authentic SOLIDWORKS 2025/2026 Neutral Silver-Grey Flat Industrial Visuals
    let mut visuals = Visuals::light();
    visuals.panel_fill = SW_BG_CHROME;
    visuals.window_fill = Color32::WHITE;
    visuals.extreme_bg_color = Color32::WHITE;
    visuals.faint_bg_color = Color32::from_rgb(246, 248, 251);
    visuals.selection.bg_fill = SW_BLUE_SOFT;
    visuals.selection.stroke = Stroke::new(1.0_f32, SW_BLUE);

    visuals.widgets.noninteractive.bg_fill = SW_BG_CHROME;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, SW_BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, SW_TEXT);

    visuals.widgets.inactive.bg_fill = Color32::from_rgb(248, 249, 250);
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(208, 213, 220));
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, SW_TEXT);
    visuals.widgets.inactive.rounding = egui::Rounding::same(2.0);

    visuals.widgets.hovered.bg_fill = SW_BLUE_SOFT;
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(226, 240, 253);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(122, 178, 232));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(18, 24, 34));
    visuals.widgets.hovered.rounding = egui::Rounding::same(2.0);

    visuals.widgets.active.bg_fill = Color32::from_rgb(196, 224, 250);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, SW_BLUE);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(15, 23, 42));

    let mut style = Style::default();
    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(5.0, 3.0);
    style.spacing.button_padding = egui::vec2(6.0, 2.0);
    ctx.set_style(style);
}
