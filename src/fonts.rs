//! Шрифты Windows: список семейств из реестра и загрузка нужного семейства в egui.
//! egui не умеет выбирать толщину внутри семейства, поэтому для капсулы регистрируются
//! отдельные семейства «w300»…«w800» — каждое указывает на ближайшее начертание.
use egui::{FontData, FontDefinitions, FontFamily};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

const KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";

pub const WEIGHTS: [u32; 6] = [300, 400, 500, 600, 700, 800];

#[derive(Clone, Debug)]
struct Face {
    family: String,
    weight: u32,
    italic: bool,
    file: PathBuf,
}

fn fonts_dir() -> PathBuf {
    std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows")).join("Fonts")
}

const STYLES: &[(&str, u32)] = &[
    (" ExtraLight", 200),
    (" Thin", 100),
    (" Semilight", 350),
    (" SemiLight", 350),
    (" Light", 300),
    (" Regular", 400),
    (" Medium", 500),
    (" Semibold", 600),
    (" SemiBold", 600),
    (" Demibold", 600),
    (" ExtraBold", 800),
    (" Bold", 700),
    (" Black", 900),
    (" Heavy", 900),
];

/// "Segoe UI Semibold Italic (TrueType)" -> ("Segoe UI", 600, italic)
fn parse_name(raw: &str) -> Vec<(String, u32, bool)> {
    let base = raw.split(" (").next().unwrap_or(raw);
    base.split(" & ")
        .filter_map(|part| {
            let mut s = part.trim().to_string();
            let mut weight = 400;
            let mut italic = false;
            loop {
                let before = s.len();
                for suf in [" Italic", " Oblique"] {
                    if let Some(x) = s.strip_suffix(suf) {
                        s = x.to_string();
                        italic = true;
                    }
                }
                for (suf, w) in STYLES {
                    if let Some(x) = s.strip_suffix(suf) {
                        s = x.to_string();
                        if weight == 400 {
                            weight = *w;
                        }
                    }
                }
                for suf in [" Condensed", " Narrow"] {
                    if let Some(x) = s.strip_suffix(suf) {
                        s = x.to_string();
                    }
                }
                if s.len() == before {
                    break;
                }
            }
            (!s.is_empty() && !s.starts_with('@')).then_some((s, weight, italic))
        })
        .collect()
}

fn faces() -> &'static Vec<Face> {
    static F: std::sync::OnceLock<Vec<Face>> = std::sync::OnceLock::new();
    F.get_or_init(|| {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        use winreg::RegKey;
        let mut out = Vec::new();
        for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            let Ok(key) = RegKey::predef(root).open_subkey(KEY) else { continue };
            for (name, value) in key.enum_values().flatten() {
                let file = value.to_string();
                let file = file.trim_matches('"');
                let path = if file.contains('\\') { PathBuf::from(file) } else { fonts_dir().join(file) };
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                if !matches!(ext.as_str(), "ttf" | "otf" | "ttc") {
                    continue;
                }
                for (family, weight, italic) in parse_name(&name) {
                    out.push(Face { family, weight, italic, file: path.clone() });
                }
            }
        }
        out
    })
}

/// Файл ближайшего по толщине прямого (не курсивного) начертания семейства.
fn face_file(family: &str, weight: u32) -> Option<PathBuf> {
    let list: Vec<&Face> = faces().iter().filter(|f| f.family.eq_ignore_ascii_case(family) && !f.italic).collect();
    // при равенстве расстояний берём более жирное: 500 → 600 у Segoe UI выглядит ближе к Medium
    list.iter()
        .min_by_key(|f| ((f.weight as i32 - weight as i32).abs() * 2, if f.weight >= weight { 0 } else { 1 }))
        .map(|f| f.file.clone())
}

fn load(path: &PathBuf, cache: &mut BTreeMap<PathBuf, String>, defs: &mut FontDefinitions) -> Option<String> {
    if let Some(name) = cache.get(path) {
        return Some(name.clone());
    }
    let bytes = std::fs::read(path).ok()?;
    let name = format!("file:{}", path.display());
    defs.font_data.insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
    cache.insert(path.clone(), name.clone());
    Some(name)
}

/// Имя семейства egui для толщины виджета.
pub fn weight_family(weight: u32) -> FontFamily {
    let w = WEIGHTS.iter().min_by_key(|x| (**x as i32 - weight as i32).abs()).copied().unwrap_or(400);
    FontFamily::Name(format!("w{w}").into())
}

/// Семейство для значков (Segoe Fluent Icons / MDL2 Assets).
pub fn icons() -> FontFamily {
    FontFamily::Name("icons".into())
}

/// Полужирный шрифт интерфейса настроек.
pub fn ui_bold() -> FontFamily {
    FontFamily::Name("ui-bold".into())
}

/// Собирает шрифты: интерфейс на Segoe UI, виджет — выбранное семейство по толщинам,
/// запасные шрифты для ₽, стрелок и прочих символов.
pub fn build(widget_family: &str) -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    let mut cache = BTreeMap::new();
    let ui_regular = face_file("Segoe UI", 400).and_then(|p| load(&p, &mut cache, &mut defs));
    let ui_semibold = face_file("Segoe UI", 600).and_then(|p| load(&p, &mut cache, &mut defs));
    let symbols = ["seguisym.ttf"]
        .iter()
        .filter_map(|f| load(&fonts_dir().join(f), &mut cache, &mut defs))
        .collect::<Vec<_>>();

    let icon_font = ["SegoeIcons.ttf", "segmdl2.ttf"].iter().find_map(|f| load(&fonts_dir().join(f), &mut cache, &mut defs));

    // встроенные шрифты egui, которые есть в этой версии (набор меняется от версии к версии)
    let builtin: Vec<String> = ["Ubuntu-Light", "NotoEmoji-Regular", "emoji-icon-font", "egui-icons"]
        .iter()
        .filter(|n| defs.font_data.contains_key(**n))
        .map(|n| n.to_string())
        .collect();
    let fallback = |first: Option<String>| -> Vec<String> {
        let mut v: Vec<String> = first.into_iter().collect();
        v.extend(ui_regular.clone());
        v.extend(symbols.iter().cloned());
        v.extend(builtin.iter().cloned());
        v.dedup();
        v
    };

    defs.families.insert(FontFamily::Proportional, fallback(ui_regular.clone()));
    defs.families.insert(ui_bold(), fallback(ui_semibold.or(ui_regular.clone())));
    let mut mono = vec![];
    mono.extend(face_file("Consolas", 400).and_then(|p| load(&p, &mut cache, &mut defs)));
    mono.extend(fallback(None));
    defs.families.insert(FontFamily::Monospace, mono);

    defs.families.insert(icons(), icon_font.into_iter().chain(fallback(None)).collect());

    for w in WEIGHTS {
        let own = face_file(widget_family, w).or_else(|| face_file("Segoe UI", w));
        let first = own.and_then(|p| load(&p, &mut cache, &mut defs));
        defs.families.insert(weight_family(w), fallback(first));
    }
    defs
}
