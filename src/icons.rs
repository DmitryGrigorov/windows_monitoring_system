//! Значки программ для таблицы процессов, как в Диспетчере задач.
//!
//! Значок достаётся из exe (`ExtractIconExW`, 32 × 32 — чётко и при 200 %) в фоновом потоке `icons`
//! и один раз превращается в текстуру egui; дальше берётся из кэша по пути. У процесса без пути
//! (чужой процесс с повышенными правами, демо-таблица) exe ищется по имени: свой exe, папка Windows,
//! реестр «App Paths». Не нашёлся — общий значок программы.

use egui::{ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};

/// Размер извлекаемого значка, пиксели.
pub const SIZE: usize = 32;

enum Slot {
    Pending,
    Ready(TextureHandle),
    /// Своего значка нет — рисуется общий.
    Default,
}

#[derive(Default)]
pub struct Icons {
    cache: HashMap<String, Slot>,
    default: Option<TextureHandle>,
    worker: Option<(Sender<Job>, Receiver<(String, Option<ColorImage>)>)>,
}

/// Что извлечь: ключ кэша, путь к exe (если известен) и имя процесса.
struct Job {
    key: String,
    exe: Option<String>,
    name: String,
}

impl Icons {
    /// Ключ кэша: путь к exe, а без него — имя процесса.
    fn key(exe: Option<&str>, name: &str) -> String {
        match exe {
            Some(p) if !p.is_empty() => p.to_lowercase(),
            _ => format!("?{}", name.to_lowercase()),
        }
    }

    /// Принять готовые значки; звать раз в кадр до `get`.
    pub fn poll(&mut self, ctx: &egui::Context) {
        let Some((_, rx)) = &self.worker else { return };
        let mut got = false;
        while let Ok((key, img)) = rx.try_recv() {
            got = true;
            let slot = match img {
                Some(img) if key == DEFAULT_KEY => {
                    self.default = Some(ctx.load_texture("icon:default", img, TextureOptions::LINEAR));
                    Slot::Default
                }
                Some(img) => Slot::Ready(ctx.load_texture(format!("icon:{key}"), img, TextureOptions::LINEAR)),
                None => Slot::Default,
            };
            self.cache.insert(key, slot);
        }
        if got {
            ctx.request_repaint();
        }
    }

    /// Значок процесса; пока он не готов — `None` (место под него всё равно оставлено).
    pub fn get(&mut self, exe: Option<&str>, name: &str) -> Option<&TextureHandle> {
        let key = Self::key(exe, name);
        if !self.cache.contains_key(&key) {
            let (tx, _) = self.worker.get_or_insert_with(|| {
                let (jobs, rx) = spawn();
                let _ = jobs.send(Job { key: DEFAULT_KEY.into(), exe: None, name: String::new() });
                (jobs, rx)
            });
            if tx.send(Job { key: key.clone(), exe: exe.map(str::to_string), name: name.to_string() }).is_ok() {
                self.cache.insert(key.clone(), Slot::Pending);
            }
        }
        match self.cache.get(&key)? {
            Slot::Ready(t) => Some(t),
            Slot::Default => self.default.as_ref(),
            Slot::Pending => None,
        }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.cache.len()
    }
}

const DEFAULT_KEY: &str = "*default*";

fn spawn() -> (Sender<Job>, Receiver<(String, Option<ColorImage>)>) {
    let (jobs_tx, jobs_rx) = channel::<Job>();
    let (out_tx, out_rx) = channel();
    std::thread::Builder::new()
        .name("icons".into())
        .spawn(move || {
            // SHGetFileInfo требует COM в потоке
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            }
            // окно закрыто — отправитель уничтожен, поток выходит
            while let Ok(job) = jobs_rx.recv() {
                let img = if job.key == DEFAULT_KEY {
                    default_icon()
                } else {
                    job.exe.filter(|p| !p.is_empty()).or_else(|| find_exe(&job.name)).and_then(|p| from_file(&p))
                };
                if out_tx.send((job.key, img)).is_err() {
                    break;
                }
            }
        })
        .expect("icons thread");
    (jobs_tx, out_rx)
}

/// Путь к exe по имени процесса: свой exe, папка Windows, затем «App Paths» в реестре.
pub fn find_exe(name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    let file = if name.to_lowercase().ends_with(".exe") { name.to_string() } else { format!("{name}.exe") };
    if let Ok(own) = std::env::current_exe() {
        if own.file_name().is_some_and(|f| f.to_string_lossy().eq_ignore_ascii_case(&file)) {
            return Some(own.to_string_lossy().into_owned());
        }
    }
    let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    for dir in [format!(r"{win}\System32"), win.clone()] {
        let p = std::path::Path::new(&dir).join(&file);
        if p.is_file() {
            return Some(p.to_string_lossy().into_owned());
        }
    }
    app_path(&file)
}

/// `HKLM` / `HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths\<file>` — где установлена программа.
fn app_path(file: &str) -> Option<String> {
    use windows::Win32::System::Registry::*;
    let sub: Vec<u16> = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{file}").encode_utf16().chain(std::iter::once(0)).collect();
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let mut buf = [0u16; 520];
        let mut size = (buf.len() * 2) as u32;
        let ok = unsafe { RegGetValueW(root, windows::core::PCWSTR(sub.as_ptr()), None, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size)) }.is_ok();
        if ok {
            let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
            let p = String::from_utf16_lossy(&buf[..n]).trim_matches('"').to_string();
            if std::path::Path::new(&p).is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Первый значок exe в RGBA.
pub fn from_file(path: &str) -> Option<ColorImage> {
    from_resource(path, 0)
}

/// Значок с номером `index` из exe / dll.
fn from_resource(path: &str, index: i32) -> Option<ColorImage> {
    use windows::Win32::UI::Shell::ExtractIconExW;
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut large = HICON::default();
    let n = unsafe { ExtractIconExW(windows::core::PCWSTR(wide.as_ptr()), index, Some(&mut large), None, 1) };
    if n == 0 || large.is_invalid() {
        return None;
    }
    let img = to_image(large);
    unsafe {
        let _ = DestroyIcon(large);
    }
    img
}

/// Общий значок программы — у процессов, чей exe не нашёлся или без значка. Оболочка иногда не
/// отдаёт его (одновременные вызовы из разных потоков) — тогда классический значок окна из shell32.
fn default_icon() -> Option<ColorImage> {
    shell_exe_icon().or_else(|| {
        let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        from_resource(&format!(r"{win}\System32\shell32.dll"), 2)
    })
}

fn shell_exe_icon() -> Option<ColorImage> {
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
    use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES};
    use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;
    let mut info = SHFILEINFOW::default();
    let r = unsafe { SHGetFileInfoW(windows::core::w!(".exe"), FILE_ATTRIBUTE_NORMAL, Some(&mut info), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES) };
    if r == 0 || info.hIcon.is_invalid() {
        return None;
    }
    let img = to_image(info.hIcon);
    unsafe {
        let _ = DestroyIcon(info.hIcon);
    }
    img
}

/// HICON → RGBA `SIZE × SIZE`: рисуем значок в 32-битный DIB. У старых значков без альфа-канала
/// прозрачность берётся из маски.
fn to_image(icon: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<ColorImage> {
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::WindowsAndMessaging::{DrawIconEx, DI_IMAGE, DI_MASK, DI_NORMAL};
    let s = SIZE as i32;
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: s, biHeight: -s, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
            return None;
        };
        let old = SelectObject(dc, bmp.into());
        let draw = |flags| -> Option<Vec<u8>> {
            let px = std::slice::from_raw_parts_mut(bits as *mut u8, SIZE * SIZE * 4);
            px.fill(0);
            DrawIconEx(dc, 0, 0, icon, s, s, 0, None, flags).ok()?;
            let _ = GdiFlush();
            Some(px.to_vec())
        };
        let mut rgba = draw(DI_NORMAL);
        if let Some(px) = rgba.as_mut().filter(|px| px.chunks(4).all(|p| p[3] == 0)) {
            // без альфа-канала: непрозрачно всё, где маска чёрная
            if let (Some(color), Some(mask)) = (draw(DI_IMAGE), draw(DI_MASK)) {
                for (i, c) in color.chunks(4).enumerate() {
                    let transparent = mask[i * 4] > 127;
                    px[i * 4..i * 4 + 4].copy_from_slice(&[c[0], c[1], c[2], if transparent { 0 } else { 255 }]);
                }
            }
        }
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        let rgba = rgba?;
        // BGRA с предумноженной альфой → RGBA
        let pixels = rgba.chunks(4).map(|p| egui::Color32::from_rgba_premultiplied(p[2], p[1], p[0], p[3])).collect();
        Some(ColorImage::new([SIZE, SIZE], pixels))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_of_system_programs() {
        let explorer = find_exe("explorer.exe").expect("explorer.exe в папке Windows");
        let img = from_file(&explorer).expect("значок Проводника");
        assert_eq!(img.size, [SIZE, SIZE]);
        // у значка есть и прозрачные, и непрозрачные точки
        assert!(img.pixels.iter().any(|p| p.a() == 255) && img.pixels.iter().any(|p| p.a() == 0));
        assert!(default_icon().is_some_and(|i| i.pixels.iter().any(|p| p.a() > 0)));
        assert_eq!(find_exe("svchost").map(|p| p.to_lowercase().ends_with(r"system32\svchost.exe")), Some(true));
        assert!(find_exe("такой-программы-нет.exe").is_none() && find_exe("").is_none());
        assert!(from_file(r"C:\нет\такого.exe").is_none());
        assert_eq!(Icons::key(Some(r"C:\A\B.exe"), "B.exe"), r"c:\a\b.exe");
        assert_eq!(Icons::key(None, "Game.exe"), "?game.exe");
    }

    /// Поток отдаёт значки, кэш не запрашивает одно и то же дважды, без exe — общий значок.
    #[test]
    fn cache_fills_from_the_worker() {
        let ctx = egui::Context::default();
        let mut icons = Icons::default();
        assert!(icons.get(None, "explorer.exe").is_none());
        assert!(icons.get(None, "такой-программы-нет.exe").is_none());
        assert_eq!(icons.len(), 2);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            icons.poll(&ctx);
            if icons.get(None, "explorer.exe").is_some() && icons.get(None, "такой-программы-нет.exe").is_some() {
                break;
            }
            assert!(std::time::Instant::now() < until, "значки не пришли");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let own = icons.get(None, "explorer.exe").unwrap().id();
        let other = icons.get(None, "такой-программы-нет.exe").unwrap().id();
        assert_ne!(own, other, "у Проводника свой значок, у неизвестной программы — общий");
        assert_eq!(icons.len(), 3, "два процесса и общий значок");
    }
}
