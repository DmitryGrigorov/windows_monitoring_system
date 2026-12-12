//! Цвета: капсула следует теме панели задач Windows, акцент — Material You (M3) из seed-цвета
//! (`DynamicScheme` с вариантом TonalSpot); окно настроек получает стиль egui в духе M3.
//!
//! Темы оформления (`config::Theme`): режим (авто / тёмная / светлая), палитра (Material You, графит,
//! контрастная, своя) и свой цвет текста капсулы. Любая палитра проходит `M3::enforce`, а цвета капсул —
//! `Capsule`: контраст текста к фону не ниже 4,5 : 1 (WCAG AA), основного текста — 7 : 1.
use egui::{Color32, CornerRadius, Stroke, Visuals};
use material_colors::color::Rgb;
use crate::config::Theme;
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
        Self::variant(seed, dark, Variant::TonalSpot)
    }

    fn variant(seed: &str, dark: bool, variant: Variant) -> Self {
        let seed = Rgb::from_str(seed).unwrap_or_else(|_| Rgb::new(0x3F, 0x51, 0xB5));
        let s = DynamicScheme::by_variant(seed, &variant, dark, None);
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

    /// Палитра по теме оформления. `dark` — режим, уже выбранный с учётом «Авто»; у своей палитры
    /// режим задаёт её фон.
    pub fn themed(t: &Theme, dark: bool) -> Self {
        let mut m = match t.palette.as_str() {
            "graphite" => {
                // поверхности и текст — нейтральные серые, акцент — из seed-цвета
                let mut m = Self::build(&t.seed, dark);
                let g = Self::variant(&t.seed, dark, Variant::Monochrome);
                m.surface = g.surface;
                m.surface_container_low = g.surface_container_low;
                m.surface_container = g.surface_container;
                m.surface_container_high = g.surface_container_high;
                m.surface_container_highest = g.surface_container_highest;
                m.on_surface = g.on_surface;
                m.on_surface_variant = g.on_surface_variant;
                m.outline = g.outline;
                m.outline_variant = g.outline_variant;
                m.secondary_container = g.secondary_container;
                m.on_secondary_container = g.on_secondary_container;
                m
            }
            "contrast" => {
                let mut m = Self::build(&t.seed, dark);
                let (bg, fg) = if dark { (Color32::BLACK, Color32::WHITE) } else { (Color32::WHITE, Color32::BLACK) };
                m.surface = bg;
                m.surface_container_low = mix(bg, fg, 0.04);
                m.surface_container = mix(bg, fg, 0.07);
                m.surface_container_high = mix(bg, fg, 0.10);
                m.surface_container_highest = mix(bg, fg, 0.14);
                m.on_surface = fg;
                m.on_surface_variant = mix(fg, bg, 0.12);
                m.outline = mix(fg, bg, 0.2);
                m.outline_variant = mix(fg, bg, 0.45);
                m.secondary_container = mix(bg, m.primary, 0.35);
                m.on_secondary_container = fg;
                m
            }
            "custom" => Self::custom(t),
            _ => Self::build(&t.seed, dark),
        };
        m.enforce();
        m
    }

    /// Своя палитра из пяти цветов; негодный HEX — как в палитре по умолчанию.
    fn custom(t: &Theme) -> Self {
        let d = crate::config::CustomPalette::default();
        let c = &t.custom;
        let bg = parse_hex(&c.background).unwrap_or_else(|| parse_hex(&d.background).unwrap());
        let dark = luminance(bg) < 0.25;
        let mut m = Self::build(&t.seed, dark);
        let fg = parse_hex(&c.text).unwrap_or(m.on_surface);
        let accent = parse_hex(&c.accent).unwrap_or(m.primary);
        m.surface = bg;
        m.surface_container_low = mix(bg, fg, 0.03);
        m.surface_container = mix(bg, fg, 0.06);
        m.surface_container_high = mix(bg, fg, 0.09);
        m.surface_container_highest = mix(bg, fg, 0.13);
        m.on_surface = fg;
        m.on_surface_variant = parse_hex(&c.muted).unwrap_or(mix(fg, bg, 0.3));
        m.outline_variant = parse_hex(&c.border).unwrap_or(mix(bg, fg, 0.25));
        m.outline = mix(m.on_surface_variant, bg, 0.25);
        m.primary = accent;
        m.on_primary = if contrast(Color32::WHITE, accent) >= contrast(Color32::BLACK, accent) { Color32::WHITE } else { Color32::BLACK };
        m.tertiary = mix(accent, fg, 0.35);
        m.secondary_container = mix(bg, accent, 0.28);
        m.on_secondary_container = fg;
        m
    }

    /// Минимальный контраст ролей к поверхностям, на которых они рисуются: текст — 7 : 1, подписи,
    /// акцент и цвета состояний — 4,5 : 1, контуры элементов управления — 3 : 1.
    pub fn enforce(&mut self) {
        let surfaces = [self.surface, self.surface_container_high, self.surface_container_highest];
        let fix = |c: Color32, min: f32| surfaces.iter().fold(c, |c, bg| ensure_contrast(c, *bg, min));
        self.on_surface = fix(self.on_surface, 7.0);
        self.on_surface_variant = fix(self.on_surface_variant, 4.5);
        self.primary = fix(self.primary, 4.5);
        self.tertiary = fix(self.tertiary, 4.5);
        self.outline = fix(self.outline, 3.0);
        self.outline_variant = ensure_contrast(self.outline_variant, self.surface_container_high, 1.6);
        for c in [&mut self.good, &mut self.warn, &mut self.bad] {
            *c = fix(*c, 4.5);
        }
        self.on_primary = ensure_contrast(self.on_primary, self.primary, 4.5);
        self.on_secondary_container = ensure_contrast(self.on_secondary_container, self.secondary_container, 4.5);
    }
}

/// Тёмная ли палитра для режима темы: «Авто» — как панель задач Windows.
pub fn dark_mode(t: &Theme, taskbar_light: bool) -> bool {
    match t.mode.as_str() {
        "dark" => true,
        "light" => false,
        _ => !taskbar_light,
    }
}

pub fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.trim();
    let s = s.strip_prefix('#').unwrap_or(s);
    (s.len() == 6).then(|| Color32::from_hex(&format!("#{s}")).ok()).flatten()
}

pub fn to_hex(c: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

/// Относительная яркость sRGB по WCAG 2.x.
pub fn luminance(c: Color32) -> f32 {
    let lin = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

/// Контраст двух непрозрачных цветов (1 … 21).
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Смесь цветов: `k` = 0 — `a`, 1 — `b` (непрозрачный результат).
pub fn mix(a: Color32, b: Color32, k: f32) -> Color32 {
    let k = k.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round() as u8;
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

/// Цвет `fg`, сдвинутый к белому или чёрному (куда контраст выше) настолько, чтобы контраст к `bg`
/// был не меньше `min`. Уже достаточный цвет не меняется — оттенок палитры сохраняется.
pub fn ensure_contrast(fg: Color32, bg: Color32, min: f32) -> Color32 {
    if contrast(fg, bg) >= min {
        return fg;
    }
    let target = if contrast(Color32::WHITE, bg) >= contrast(Color32::BLACK, bg) { Color32::WHITE } else { Color32::BLACK };
    (1..=40).map(|i| mix(fg, target, i as f32 / 40.0)).find(|c| contrast(*c, bg) >= min).unwrap_or(target)
}

/// Цвета капсулы: фон и четыре уровня текста — все читаются на фоне.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capsule {
    pub bg: Color32,
    /// Числа и время — не меньше 7 : 1.
    pub fg: Color32,
    /// Дата, вторая строка блока.
    pub dim: Color32,
    /// Подписи блоков («CPU»).
    pub label: Color32,
    /// Тихий текст (тег пояса, единицы) — тоже не меньше 4,5 : 1.
    pub quiet: Color32,
    /// Обводка подложки (плавающая капсула).
    pub border: Color32,
    /// Непрозрачность подложки (плавающая капсула; в панели задач подложки нет — 1).
    pub opacity: f32,
}

impl Capsule {
    fn on(bg: Color32, fg: Color32, border: Color32, opacity: f32) -> Self {
        let fg = ensure_contrast(fg, bg, 7.0);
        let level = |k: f32, min: f32| ensure_contrast(mix(bg, fg, k), bg, min);
        Self { bg, fg, dim: level(0.85, 5.5), label: level(0.75, 4.5), quiet: level(0.66, 4.5), border, opacity }
    }

    /// Капсула в панели задач: текст как у часов панели (или свой цвет), фон — цвет панели.
    pub fn taskbar(t: &Theme, light: bool, accent: Option<[u8; 3]>) -> Self {
        let bg = taskbar_backdrop(light, accent);
        let fg = parse_hex(&t.capsule_text).unwrap_or_else(|| taskbar_fg(light));
        Self::on(bg, fg, Color32::TRANSPARENT, 1.0)
    }

    /// Плавающая капсула: своя подложка по теме. Прозрачность не опускается ниже той, при которой
    /// текст ещё читается на любом фоне под капсулой (белое окно, чёрное, серое).
    pub fn floating(m: &M3, opacity: f32) -> Self {
        let bg = m.surface_container;
        let fg = ensure_contrast(m.on_surface, bg, 7.0);
        let border = ensure_contrast(m.outline_variant, bg, 1.8);
        let legible = |a: f32| [Color32::WHITE, Color32::BLACK, Color32::from_gray(128)].iter().all(|under| contrast(fg, mix(*under, bg, a)) >= 4.5);
        let mut a = opacity.clamp(0.0, 1.0);
        while a < 1.0 && !legible(a) {
            a = (a + 0.02).min(1.0);
        }
        Self::on(bg, fg, border, a)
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

#[cfg(test)]
mod theme_tests {
    use super::*;
    use crate::config::Theme;

    fn theme(palette: &str, seed: &str) -> Theme {
        Theme { palette: palette.into(), seed: seed.into(), ..Theme::default() }
    }

    #[test]
    fn every_palette_keeps_contrast() {
        for palette in ["material", "graphite", "contrast", "custom"] {
            for seed in ["#3F51B5", "#FFB300", "#00FF00", "#C2185B"] {
                for dark in [true, false] {
                    let m = M3::themed(&theme(palette, seed), dark);
                    for bg in [m.surface, m.surface_container_high, m.surface_container_highest] {
                        assert!(contrast(m.on_surface, bg) >= 7.0, "{palette} {seed} {dark}: текст");
                        for (name, c) in [("подписи", m.on_surface_variant), ("акцент", m.primary), ("предупреждение", m.warn), ("авария", m.bad)] {
                            assert!(contrast(c, bg) >= 4.5, "{palette} {seed} {dark}: {name} {:.2}", contrast(c, bg));
                        }
                    }
                    assert!(contrast(m.on_primary, m.primary) >= 4.5);
                    assert!(contrast(m.on_secondary_container, m.secondary_container) >= 4.5);
                }
            }
        }
    }

    #[test]
    fn modes_and_custom_palette() {
        let mut t = Theme::default();
        assert!(dark_mode(&t, false) && !dark_mode(&t, true));
        t.mode = "light".into();
        assert!(!dark_mode(&t, false));
        t.mode = "dark".into();
        assert!(dark_mode(&t, true));
        // своя палитра: тёмная или светлая — по фону; плохой текст подтягивается до читаемого
        t.palette = "custom".into();
        t.custom.background = "#FAFAFA".into();
        t.custom.text = "#DDDDDD".into();
        let m = M3::themed(&t, true);
        assert!(!m.dark && m.surface == Color32::from_rgb(0xFA, 0xFA, 0xFA));
        assert!(contrast(m.on_surface, m.surface) >= 7.0);
        t.custom.background = "не цвет".into();
        assert!(M3::themed(&t, false).dark, "негодный фон — как по умолчанию (тёмный)");
        assert_eq!(parse_hex("12abEF"), Some(Color32::from_rgb(0x12, 0xAB, 0xEF)));
        assert_eq!(parse_hex("#12ab"), None);
        assert_eq!(to_hex(Color32::from_rgb(1, 2, 255)), "#0102FF");
        assert!((contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
    }

    #[test]
    fn capsule_text_is_readable_everywhere() {
        let mut t = Theme::default();
        for light in [true, false] {
            for accent in [None, Some([255, 200, 0]), Some([0, 60, 160]), Some([128, 128, 128])] {
                for text in ["", "#808080", "#FFFF00"] {
                    t.capsule_text = text.into();
                    let c = Capsule::taskbar(&t, light, accent);
                    // на серой панели 7 : 1 недостижимо — тогда лучший из возможных (чёрный или белый)
                    let best = contrast(Color32::WHITE, c.bg).max(contrast(Color32::BLACK, c.bg));
                    assert!(contrast(c.fg, c.bg) >= 7.0f32.min(best) - 0.01, "{light} {accent:?} {text}");
                    for x in [c.dim, c.label, c.quiet] {
                        assert!(contrast(x, c.bg) >= 4.5, "{light} {accent:?} {text}");
                    }
                }
            }
        }
        // плавающая: прозрачность поднимается до читаемой на любом фоне, высокая — не трогается
        for dark in [true, false] {
            let m = M3::themed(&Theme::default(), dark);
            let low = Capsule::floating(&m, 0.2);
            assert!(low.opacity > 0.2);
            for under in [Color32::WHITE, Color32::BLACK] {
                assert!(contrast(low.fg, mix(under, low.bg, low.opacity)) >= 4.5);
            }
            assert_eq!(Capsule::floating(&m, 1.0).opacity, 1.0);
        }
    }
}
