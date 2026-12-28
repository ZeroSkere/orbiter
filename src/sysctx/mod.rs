use crate::elevate;
use crate::input::{self, WindowInfo};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[cfg(windows)]
use windows::Win32::{
    Foundation::{BOOL, LPARAM, RECT},
    Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW},
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        Input::KeyboardAndMouse::GetKeyboardLayout,
    },
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub index: usize,
    pub name: String,
    pub is_primary: bool,
    pub bounds: [i32; 4],
    pub work_area: [i32; 4],
    pub dpi_scale: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppShortcut {
    pub name: String,
    pub path: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserFolders {
    pub home: Option<String>,
    pub desktop: Option<String>,
    pub documents: Option<String>,
    pub downloads: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemContext {
    pub os: String,
    pub arch: String,
    pub process_elevated: bool,
    pub keyboard_layout: String,
    pub monitors: Vec<MonitorInfo>,
    pub folders: UserFolders,
    pub foreground: Option<WindowInfo>,
    pub open_windows_count: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub matching_apps: Vec<AppShortcut>,
}

pub struct SysCtxCache {
    apps: Vec<AppShortcut>,
    last_scan: Option<Instant>,
}

impl SysCtxCache {
    pub fn new() -> Self {
        Self {
            apps: Vec::new(),
            last_scan: None,
        }
    }

    /// Collects rich OS & user environment context (monitors, keyboard layout, folders, apps).
    /// Pass `app_query` (supports `|` OR, e.g. `"ssms|ivms|chrome"`) to resolve user shortcuts/apps.
    pub fn snapshot(&mut self, app_query: Option<&str>, include_apps: bool) -> SystemContext {
        let monitors = list_monitors();
        let folders = user_folders();
        let fg = input::foreground_window_info();
        let wins = input::list_windows();

        let matching_apps = if include_apps || app_query.is_some() {
            self.ensure_apps_cached();
            filter_apps(&self.apps, app_query, 30)
        } else {
            Vec::new()
        };

        SystemContext {
            os: env::consts::OS.to_string(),
            arch: env::consts::ARCH.to_string(),
            process_elevated: elevate::is_current_process_elevated(),
            keyboard_layout: active_keyboard_layout(),
            monitors,
            folders,
            foreground: fg,
            open_windows_count: wins.len(),
            matching_apps,
        }
    }

    fn ensure_apps_cached(&mut self) {
        let stale = self
            .last_scan
            .map(|t| t.elapsed() > Duration::from_secs(30))
            .unwrap_or(true);
        if stale {
            self.apps = scan_user_apps();
            self.last_scan = Some(Instant::now());
        }
    }

    /// Resolves a friendly app name (e.g. `"AnyDesk"`, `"iVMS"`, `"Chrome"`) to its
    /// exact shortcut or executable path so `windows(action="launch", query=...)` works without paths!
    pub fn resolve_app_path(&mut self, query: &str) -> Option<AppShortcut> {
        self.ensure_apps_cached();
        let ql = query.trim().to_ascii_lowercase();
        if ql.is_empty() {
            return None;
        }
        // Prefer exact name match first, then prefix, then substring
        self.apps
            .iter()
            .find(|a| a.name.to_ascii_lowercase() == ql)
            .or_else(|| {
                self.apps
                    .iter()
                    .find(|a| a.name.to_ascii_lowercase().starts_with(&ql))
            })
            .or_else(|| {
                self.apps.iter().find(|a| {
                    a.name.to_ascii_lowercase().contains(&ql)
                        || a.path.to_ascii_lowercase().contains(&ql)
                })
            })
            .cloned()
    }
}

pub fn filter_apps(apps: &[AppShortcut], query: Option<&str>, limit: usize) -> Vec<AppShortcut> {
    let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) else {
        return apps.iter().take(limit).cloned().collect();
    };
    let terms: Vec<String> = q
        .split('|')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    apps.iter()
        .filter(|a| {
            let nl = a.name.to_ascii_lowercase();
            let pl = a.path.to_ascii_lowercase();
            terms.iter().any(|t| nl.contains(t) || pl.contains(t))
        })
        .take(limit)
        .cloned()
        .collect()
}

#[cfg(windows)]
pub fn list_monitors() -> Vec<MonitorInfo> {
    unsafe extern "system" fn enum_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let out = &mut *(lparam.0 as *mut Vec<MonitorInfo>);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut _).as_bool() {
            let rc = info.monitorInfo.rcMonitor;
            let wa = info.monitorInfo.rcWork;
            let name_len = info
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szDevice.len());
            let name = String::from_utf16_lossy(&info.szDevice[..name_len]);
            let is_primary = (info.monitorInfo.dwFlags & 1) != 0;
            let mut dpi_x = 96u32;
            let mut dpi_y = 96u32;
            let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
            let dpi_scale = ((dpi_x.max(96) as f64 / 96.0) * 100.0).round() / 100.0;
            out.push(MonitorInfo {
                index: out.len(),
                name,
                is_primary,
                bounds: [rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top],
                work_area: [wa.left, wa.top, wa.right - wa.left, wa.bottom - wa.top],
                dpi_scale,
            });
        }
        BOOL(1)
    }

    let mut monitors = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enum_proc),
            LPARAM(&mut monitors as *mut Vec<MonitorInfo> as isize),
        );
    }
    if monitors.is_empty() {
        let (wx, wy, ww, wh) = input::work_area_rect();
        let sb = input::full_screen_rect();
        monitors.push(MonitorInfo {
            index: 0,
            name: "DISPLAY1".into(),
            is_primary: true,
            bounds: sb,
            work_area: [wx, wy, ww, wh],
            dpi_scale: 1.0,
        });
    }
    monitors
}

#[cfg(not(windows))]
pub fn list_monitors() -> Vec<MonitorInfo> {
    let (wx, wy, ww, wh) = input::work_area_rect();
    let sb = input::full_screen_rect();
    vec![MonitorInfo {
        index: 0,
        name: "PRIMARY".into(),
        is_primary: true,
        bounds: sb,
        work_area: [wx, wy, ww, wh],
        dpi_scale: 1.0,
    }]
}

#[cfg(windows)]
pub fn active_keyboard_layout() -> String {
    let hkl = unsafe { GetKeyboardLayout(0) };
    let lang_id = (hkl.0 as usize & 0xFFFF) as u16;
    match lang_id {
        0x0409 => "en-US".into(),
        0x0809 => "en-GB".into(),
        0x0c0a | 0x040a => "es-ES".into(),
        0x080a | 0x200a | 0x240a | 0x2c0a | 0x340a => "es-LA".into(),
        0x0416 => "pt-BR".into(),
        0x040c => "fr-FR".into(),
        0x0407 => "de-DE".into(),
        other => format!("0x{other:04x}"),
    }
}

#[cfg(not(windows))]
pub fn active_keyboard_layout() -> String {
    env::var("LANG").unwrap_or_else(|_| "unknown".into())
}

pub fn user_folders() -> UserFolders {
    let home = env::var_os("USERPROFILE")
        .or_else(|| env::var_os("HOME"))
        .map(PathBuf::from);
    let sub = |name: &str| {
        home.as_ref().and_then(|h| {
            let p = h.join(name);
            if p.exists() {
                Some(p.to_string_lossy().to_string())
            } else {
                None
            }
        })
    };
    UserFolders {
        home: home.as_ref().map(|h| h.to_string_lossy().to_string()),
        desktop: sub("Desktop"),
        documents: sub("Documents"),
        downloads: sub("Downloads"),
    }
}

fn scan_user_apps() -> Vec<AppShortcut> {
    let mut out = Vec::new();

    #[cfg(windows)]
    {
        if let Some(up) = env::var_os("USERPROFILE").map(PathBuf::from) {
            collect_shortcuts(&up.join("Desktop"), "desktop", 1, &mut out);
        }
        if let Some(ad) = env::var_os("APPDATA").map(PathBuf::from) {
            collect_shortcuts(
                &ad.join(r"Microsoft\Windows\Start Menu\Programs"),
                "start_menu",
                3,
                &mut out,
            );
        }
        if let Some(pd) = env::var_os("ProgramData").map(PathBuf::from) {
            collect_shortcuts(
                &pd.join(r"Microsoft\Windows\Start Menu\Programs"),
                "common_start_menu",
                3,
                &mut out,
            );
        }
    }

    #[cfg(target_os = "macos")]
    {
        collect_macos_apps(Path::new("/Applications"), "applications", &mut out);
        if let Some(h) = env::var_os("HOME").map(PathBuf::from) {
            collect_macos_apps(&h.join("Applications"), "user_applications", &mut out);
        }
    }

    #[cfg(target_os = "linux")]
    {
        collect_linux_desktop_entries(Path::new("/usr/share/applications"), "applications", &mut out);
        if let Some(h) = env::var_os("HOME").map(PathBuf::from) {
            collect_linux_desktop_entries(
                &h.join(".local/share/applications"),
                "user_applications",
                &mut out,
            );
        }
    }

    out.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    out.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
    out
}

#[cfg(windows)]
fn collect_shortcuts(dir: &Path, source: &str, depth: usize, out: &mut Vec<AppShortcut>) {
    if !dir.exists() || out.len() >= 500 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= 500 {
            break;
        }
        let path = entry.path();
        if path.is_dir() && depth > 0 {
            collect_shortcuts(&path, source, depth - 1, out);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            if ext.eq_ignore_ascii_case("lnk")
                || ext.eq_ignore_ascii_case("exe")
                || ext.eq_ignore_ascii_case("appref-ms")
            {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    let lower = stem.to_ascii_lowercase();
                    if lower.contains("uninstall") || lower.contains("desinstalar") {
                        continue;
                    }
                    out.push(AppShortcut {
                        name: stem.to_string(),
                        path: path.to_string_lossy().to_string(),
                        source: source.to_string(),
                    });
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn collect_macos_apps(dir: &Path, source: &str, out: &mut Vec<AppShortcut>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("app") {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                out.push(AppShortcut {
                    name: stem.to_string(),
                    path: path.to_string_lossy().to_string(),
                    source: source.to_string(),
                });
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn collect_linux_desktop_entries(dir: &Path, source: &str, out: &mut Vec<AppShortcut>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("desktop") {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                out.push(AppShortcut {
                    name: stem.to_string(),
                    path: path.to_string_lossy().to_string(),
                    source: source.to_string(),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_apps_supports_pipe_or_queries() {
        let apps = vec![
            AppShortcut {
                name: "iVMS-4200".into(),
                path: r"C:\Users\Public\Desktop\iVMS-4200.lnk".into(),
                source: "desktop".into(),
            },
            AppShortcut {
                name: "SQL Server Management Studio".into(),
                path: r"C:\ProgramData\...\SSMS.lnk".into(),
                source: "common_start_menu".into(),
            },
            AppShortcut {
                name: "Notepad".into(),
                path: r"C:\Windows\notepad.exe".into(),
                source: "start_menu".into(),
            },
        ];
        let matched = filter_apps(&apps, Some("ivms|ssms"), 10);
        assert_eq!(matched.len(), 2);
        assert_eq!(matched[0].name, "iVMS-4200");
        assert_eq!(matched[1].name, "SQL Server Management Studio");
    }
}
