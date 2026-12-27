//! Colours and type. The app itself stays grey, so that the colours of the sounds stand out:
//! what is chosen is paper white, not tinted.
use egui::{Color32, FontFamily, FontId, epaint::Shadow};
use std::cell::Cell;


#[derive(Clone, Copy)]
pub struct Theme {
    pub table: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub hover: Color32,
    pub line: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub on: Color32,
    pub on_text: Color32,
    pub good: Color32,
    pub bad: Color32,
    pub shade: u8,
    pub dark: bool,
}
const fn g(v: u8) -> Color32 { Color32::from_gray(v) }
pub const DARK: Theme = Theme { table: g(23), panel: g(31), raised: g(44), hover: g(58), line: g(50), text: g(236), dim: g(158), on: Color32::from_rgb(243, 240, 233), on_text: g(24), good: Color32::from_rgb(126, 201, 140), bad: Color32::from_rgb(236, 128, 110), shade: 110, dark: true };
pub const LIGHT: Theme = Theme { table: g(226), panel: g(246), raised: g(232), hover: g(219), line: g(214), text: g(28), dim: g(102), on: g(34), on_text: g(250), good: Color32::from_rgb(42, 130, 66), bad: Color32::from_rgb(190, 56, 36), shade: 46, dark: false };

thread_local!(static NOW: Cell<Theme> = const { Cell::new(DARK) });
pub fn theme() -> Theme { NOW.get() }

pub const BOLD: &str = "bold";
pub fn font(size: f32) -> FontId { FontId::new(size, FontFamily::Proportional) }
pub fn bold(size: f32) -> FontId { FontId::new(size, FontFamily::Name(BOLD.into())) }

pub fn shadow() -> Shadow { let t = theme(); Shadow { offset: [0, 5], blur: 22, spread: 0, color: Color32::from_black_alpha(t.shade) } }

pub fn setup(ctx: &egui::Context, dark: bool) {
    use egui::{FontData, FontDefinitions};
    let mut f = FontDefinitions::empty();
    let mut add = |name: &str, data: &'static [u8]| { let mut d = FontData::from_static(data); d.tweak.hinting = Some(false); f.font_data.insert(name.into(), std::sync::Arc::new(d)); };
    add("text", include_bytes!("../../../assets/fonts/Bricolage-400.ttf"));
    add("bold", include_bytes!("../../../assets/fonts/Bricolage-600.ttf"));
    f.families.insert(FontFamily::Proportional, vec!["text".into()]);
    f.families.insert(FontFamily::Monospace, vec!["text".into()]);
    f.families.insert(FontFamily::Name(BOLD.into()), vec!["bold".into()]);
    ctx.set_fonts(f);
    apply(ctx, dark);
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    let t = if dark { DARK } else { LIGHT };
    NOW.set(t);
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.all_styles_mut(|s| {
        use egui::TextStyle as S;
        s.text_styles = [(S::Small, font(11.0)), (S::Body, font(13.0)), (S::Button, font(13.0)), (S::Heading, bold(17.0)), (S::Monospace, font(12.0))].into();
        s.spacing.item_spacing = egui::vec2(6.0, 6.0);
        s.spacing.scroll.floating = true;
        s.spacing.scroll.bar_width = 6.0;
        s.interaction.selectable_labels = false;
        s.interaction.tooltip_delay = 0.45;
        s.animation_time = 0.12;
        let v = &mut s.visuals;
        v.dark_mode = dark;
        v.override_text_color = Some(t.text);
        v.panel_fill = t.panel;
        v.window_fill = t.panel;
        v.extreme_bg_color = t.raised;
        v.window_stroke = egui::Stroke::new(1.0, t.line);
        v.window_shadow = shadow();
        v.popup_shadow = shadow();
        v.window_corner_radius = 12.into();
        v.menu_corner_radius = 12.into();
        v.selection.bg_fill = t.on.gamma_multiply(0.28);
        v.selection.stroke = egui::Stroke::new(1.0, t.text);
        for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.bg_fill = t.raised; w.weak_bg_fill = t.raised; w.corner_radius = 7.into(); w.expansion = 0.0;
            w.bg_stroke = egui::Stroke::NONE; w.fg_stroke = egui::Stroke::new(1.0, t.text);
        }
        v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, t.line);
    });
}

/// Colours for channels, patterns and tracks. Neighbours in a song are five places apart, so they never look alike.
const HUES: [[[u8; 3]; 12]; 2] = [[[250, 147, 140], [241, 158, 99], [230, 186, 90], [190, 202, 103], [127, 201, 130], [96, 202, 176], [81, 200, 212], [88, 192, 248], [141, 178, 255], [186, 164, 251], [220, 152, 224], [242, 145, 184]],
    [[207, 94, 88], [199, 106, 24], [186, 137, 0], [144, 156, 19], [68, 156, 75], [0, 158, 130], [0, 154, 169], [0, 146, 208], [91, 130, 221], [141, 114, 211], [177, 100, 182], [199, 92, 139]]];
pub fn hue(i: u8) -> Color32 { let c = HUES[theme().dark as usize ^ 1][i as usize % 12]; Color32::from_rgb(c[0], c[1], c[2]) }
/// What can be read on a coloured ground.
pub fn ink() -> Color32 { if theme().dark { Color32::from_rgb(22, 21, 20) } else { Color32::WHITE } }
pub fn mix(a: Color32, b: Color32, k: f32) -> Color32 { a.lerp_to_gamma(b, k) }
