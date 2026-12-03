//! Цвета: капсула следует теме панели задач Windows, акцент — Material You (M3) из seed-цвета
//! (`DynamicScheme` с вариантом TonalSpot); окно настроек получает стиль egui в духе M3.
use egui::{Color32, CornerRadius, Stroke, Visuals};
use material_colors::color::Rgb;
use material_colors::dynamic_color::{DynamicScheme, MaterialDynamicColors as C, Variant};
use std::str::FromStr;

#[derive(Clone, Debug, PartialEq)]
pub struct M3 {
    pub dark: bool,
    pub primary: Color32,
    pub on_primary: Color32,
    pub tertiary: Color32,
    pub secondary_container: Color32,
    pub on_secondary_container: Color32,
    pub surface: Color32,
    pub surface_container_low: Color32,
    pub surface_container: Color32,
    pub surface_container_high: Color32,
    pub surface_container_highest: Color32,
    pub on_surface: Color32,
    pub on_surface_variant: Color32,
    pub outline: Color32,
    pub outline_variant: Color32,
    /// Предупреждение / авария (температура, давление памяти).
    pub good: Color32,
    pub warn: Color32,
    pub bad: Color32,
    /// Раскладка загрузки CPU как в htop: user / kernel / io / low.
    pub user: Color32,
    pub kernel: Color32,
    pub io: Color32,
    pub low: Color32,
}

fn c(rgb: Rgb) -> Color32 {
    Color32::from_rgb(rgb.red, rgb.green, rgb.blue)
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

impl M3 {
    pub fn build(seed: &str, dark: bool) -> Self {
        let seed = Rgb::from_str(seed).unwrap_or_else(|_| Rgb::new(0x3F, 0x51, 0xB5));
        let s = DynamicScheme::by_variant(seed, &Variant::TonalSpot, dark, None);
        let g = |col| c(s.get_rgb(col));
        let pick = |d: u32, l: u32| hex(if dark { d } else { l });
        Self {
            dark,
            primary: g(C::primary()),
            on_primary: g(C::on_primary()),
            tertiary: g(C::tertiary()),
            secondary_container: g(C::secondary_container()),
            on_secondary_container: g(C::on_secondary_container()),
            surface: g(C::surface()),
            surface_container_low: g(C::surface_container_low()),
            surface_container: g(C::surface_container()),
            surface_container_high: g(C::surface_container_high()),
            surface_container_highest: g(C::surface_container_highest()),
            on_surface: g(C::on_surface()),
            on_surface_variant: g(C::on_surface_variant()),
            outline: g(C::outline()),
            outline_variant: g(C::outline_variant()),
            good: pick(0x7BDA8F, 0x1E8E3E),
            warn: pick(0xFFC266, 0xB06000),
            bad: pick(0xFF8A80, 0xC5221F),
            user: pick(0x7BDA8F, 0x188038),
            kernel: pick(0xFF8A80, 0xD93025),
            io: pick(0x6DD5E8, 0x00838F),
            low: pick(0x8AB4F8, 0x1A57C9),
        }
    }
}

/// Цвет текста капсулы — как у часов самой панели задач.
pub fn taskbar_fg(light: bool) -> Color32 {
    if light {
        hex(0x1B1B1F)
    } else {
        hex(0xF3F3F5)
    }
}

/// Подложка капсулы, когда автоскрытая панель задач уехала, а капсула осталась под курсором.
pub fn taskbar_backdrop(light: bool, accent: Option<[u8; 3]>) -> Color32 {
    match accent {
        Some([r, g, b]) => Color32::from_rgb(r, g, b),
        None if light => hex(0xF3F3F3),
        None => hex(0x1C1C1E),
    }
}

pub fn alpha(c: Color32, a: f32) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Стиль egui для окна настроек в духе M3: скругления, тональные поверхности, акцент primary.
pub fn apply_settings_style(ctx: &egui::Context, m: &M3) {
    let mut v = if m.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = m.surface;
    v.window_fill = m.surface_container_high;
    v.extreme_bg_color = m.surface_container_highest;
    v.faint_bg_color = m.surface_container_low;
    v.code_bg_color = m.surface_container;
    v.override_text_color = Some(m.on_surface);
    v.hyperlink_color = m.primary;
    v.selection.bg_fill = alpha(m.primary, 0.35);
    v.selection.stroke = Stroke::new(1.0, m.primary);
    v.window_corner_radius = CornerRadius::same(16);
    v.menu_corner_radius = CornerRadius::same(12);
    v.window_stroke = Stroke::new(1.0, m.outline_variant);

    let w = &mut v.widgets;
    let r = CornerRadius::same(10);
    w.noninteractive.bg_fill = m.surface_container_low;
    w.noninteractive.weak_bg_fill = m.surface_container_low;
    w.noninteractive.bg_stroke = Stroke::new(1.0, m.outline_variant);
    w.noninteractive.fg_stroke = Stroke::new(1.0, m.on_surface_variant);
    w.noninteractive.corner_radius = r;
    for (st, bg, stroke) in [
        (&mut w.inactive, m.surface_container_highest, m.outline_variant),
        (&mut w.hovered, alpha(m.primary, 0.14), m.outline),
        (&mut w.active, alpha(m.primary, 0.24), m.primary),
        (&mut w.open, m.secondary_container, m.outline),
    ] {
        st.bg_fill = bg;
        st.weak_bg_fill = bg;
        st.bg_stroke = Stroke::new(1.0, stroke);
        st.fg_stroke = Stroke::new(1.5, m.on_surface);
        st.corner_radius = r;
        st.expansion = 0.0;
    }
    ctx.all_styles_mut(|s| {
        s.visuals = v.clone();
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(14.0, 6.0);
        s.spacing.interact_size.y = 30.0;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheme_depends_on_seed_and_mode() {
        let dark = M3::build("#3F51B5", true);
        let light = M3::build("#3F51B5", false);
        assert!(dark.dark && !light.dark);
        assert_ne!(dark.primary, light.primary);
        // тёмная поверхность темнее светлой
        assert!(dark.surface.r() < light.surface.r());
        assert_ne!(M3::build("#E91E63", true).primary, dark.primary);
        // цвета предупреждений и раскладки CPU — свои для каждой темы
        assert_eq!(dark.warn, hex(0xFFC266));
        assert_eq!(light.warn, hex(0xB06000));
        assert_ne!(dark.user, dark.kernel);
    }

    #[test]
    fn bad_seed_falls_back_to_indigo() {
        assert_eq!(M3::build("не цвет", true), M3::build("#3F51B5", true));
        assert_eq!(M3::build("", false), M3::build("#3F51B5", false));
    }

    #[test]
    fn alpha_clamps_and_keeps_rgb() {
        let c = hex(0x112233);
        // Color32 хранит цвет премультиплицированным: после деления цвет может уйти на единицу
        let [r, g, b, a] = alpha(c, 0.5).to_srgba_unmultiplied();
        assert_eq!(a, 128);
        assert!([(r, 0x11), (g, 0x22), (b, 0x33)].iter().all(|(x, y)| x.abs_diff(*y) <= 1));
        assert_eq!(alpha(c, 2.0).a(), 255);
        assert_eq!(alpha(c, -1.0).a(), 0);
    }

    #[test]
    fn taskbar_colors() {
        assert_ne!(taskbar_fg(true), taskbar_fg(false));
        assert_eq!(taskbar_backdrop(true, Some([1, 2, 3])), Color32::from_rgb(1, 2, 3));
        assert_eq!(taskbar_backdrop(false, None), hex(0x1C1C1E));
        assert_eq!(taskbar_backdrop(true, None), hex(0xF3F3F3));
    }

    #[test]
    fn settings_style_uses_scheme() {
        let ctx = egui::Context::default();
        for dark in [true, false] {
            let m = M3::build("#3F51B5", dark);
            apply_settings_style(&ctx, &m);
            let s = ctx.global_style();
            assert_eq!(s.visuals.panel_fill, m.surface);
            assert_eq!(s.visuals.dark_mode, dark);
            assert_eq!(s.visuals.hyperlink_color, m.primary);
            assert_eq!(s.spacing.interact_size.y, 30.0);
        }
    }
}
