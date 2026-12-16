use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, Ellipse,
            EndPaint, FillRect, InvalidateRect, RoundRect, SelectObject, SetBkMode, SetTextColor,
            CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_QUALITY, DT_CENTER, DT_SINGLELINE,
            DT_VCENTER, FF_SWISS, FW_SEMIBOLD, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID,
            TRANSPARENT,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DispatchMessageW, PeekMessageW, RegisterClassW,
            SetLayeredWindowAttributes, SetWindowPos, ShowWindow, TranslateMessage, CS_HREDRAW,
            CS_VREDRAW, HWND_TOPMOST, LWA_ALPHA, LWA_COLORKEY, MSG, PM_REMOVE, SWP_NOACTIVATE,
            SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WNDCLASSW, WS_EX_LAYERED,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
};

#[derive(Debug, Clone)]
enum OverlayCmd {
    /// Show/update the glowing orange border around `rect` (or full work area if None) + HUD text.
    ShowFrame {
        rect: Option<[i32; 4]>,
        hud_text: String,
    },
    /// Update only the live HUD action text (keeps border visible).
    ShowAction(String),
    /// Move the glowing pointer tracking ring to physical `(x, y)` (pulse=true for click ripple).
    MoveRing { x: i32, y: i32, pulse: bool },
    /// Temporarily hide ring/HUD (e.g. during screenshot capture) or full hide on idle/abort.
    HideAll,
    /// Hide only the pointer ring while keeping the orange border + HUD alive.
    HideRing,
}

/// Click-through, non-activating visual overlay inspired by Claude Computer Use:
/// - Glowing Rust-orange (`#F97316`) border frame around the controlled screen/window
/// - Top HUD pill showing live action + `Esc x2 stop`
/// - Bright 56px Rust-orange pointer ring + amber click ripple following smooth cursor glides
#[derive(Clone)]
pub struct VisualOverlay {
    tx: Option<Sender<OverlayCmd>>,
}

impl VisualOverlay {
    pub fn start() -> Self {
        #[cfg(windows)]
        {
            let (tx, rx) = mpsc::channel::<OverlayCmd>();
            thread::Builder::new()
                .name("orbiter-overlay".into())
                .spawn(move || {
                    run_overlay_loop(rx);
                })
                .ok();
            Self { tx: Some(tx) }
        }
        #[cfg(not(windows))]
        {
            Self { tx: None }
        }
    }

    pub fn show_frame(&self, rect: Option<[i32; 4]>, hud_text: impl Into<String>) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(OverlayCmd::ShowFrame {
                rect,
                hud_text: hud_text.into(),
            });
        }
    }

    pub fn show_action(&self, text: impl Into<String>) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(OverlayCmd::ShowAction(text.into()));
        }
    }

    pub fn move_ring(&self, phys_x: i32, phys_y: i32, pulse: bool) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(OverlayCmd::MoveRing {
                x: phys_x,
                y: phys_y,
                pulse,
            });
        }
    }

    pub fn hide_ring(&self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(OverlayCmd::HideRing);
        }
    }

    pub fn hide(&self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(OverlayCmd::HideAll);
        }
    }
}

#[cfg(windows)]
const TRANSPARENT_KEY: u32 = 0x00FF00FF;
#[cfg(windows)]
const HUD_WIDTH: i32 = 540;
#[cfg(windows)]
const HUD_HEIGHT: i32 = 42;
#[cfg(windows)]
const RING_SIZE: i32 = 58;
#[cfg(windows)]
const BORDER_THICKNESS: i32 = 5;
#[cfg(windows)]
const IDLE_AUTO_HIDE_SECS: u64 = 12;

#[cfg(windows)]
static HUD_TEXT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
#[cfg(windows)]
static RING_PULSE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(windows)]
fn run_overlay_loop(rx: mpsc::Receiver<OverlayCmd>) {
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();

        let hud_class = w!("OrbiterHudClassV3");
        let ring_class = w!("OrbiterRingClassV3");
        let border_class = w!("OrbiterBorderClassV3");

        let _ = RegisterClassW(&WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(hud_wnd_proc),
            hInstance: hinst,
            lpszClassName: hud_class,
            ..Default::default()
        });
        let _ = RegisterClassW(&WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(ring_wnd_proc),
            hInstance: hinst,
            lpszClassName: ring_class,
            ..Default::default()
        });
        let _ = RegisterClassW(&WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(border_wnd_proc),
            hInstance: hinst,
            lpszClassName: border_class,
            ..Default::default()
        });

        let ex_style =
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;

        let hud_hwnd = CreateWindowExW(
            ex_style,
            hud_class,
            w!("Orbiter HUD"),
            WS_POPUP,
            0,
            0,
            HUD_WIDTH,
            HUD_HEIGHT,
            HWND::default(),
            None,
            hinst,
            None,
        )
        .unwrap_or_default();

        let ring_hwnd = CreateWindowExW(
            ex_style,
            ring_class,
            w!("Orbiter Ring"),
            WS_POPUP,
            0,
            0,
            RING_SIZE,
            RING_SIZE,
            HWND::default(),
            None,
            hinst,
            None,
        )
        .unwrap_or_default();

        // 4 ultra-thin click-through border strips (top, bottom, left, right)
        let mut borders = [HWND::default(); 4];
        for b in &mut borders {
            *b = CreateWindowExW(
                ex_style,
                border_class,
                w!("Orbiter Border"),
                WS_POPUP,
                0,
                0,
                10,
                10,
                HWND::default(),
                None,
                hinst,
                None,
            )
            .unwrap_or_default();
            if !b.0.is_null() {
                let _ = SetLayeredWindowAttributes(*b, COLORREF(0), 235, LWA_ALPHA);
            }
        }

        if !hud_hwnd.0.is_null() {
            let _ = SetLayeredWindowAttributes(hud_hwnd, COLORREF(0), 238, LWA_ALPHA);
        }
        if !ring_hwnd.0.is_null() {
            let _ = SetLayeredWindowAttributes(
                ring_hwnd,
                COLORREF(TRANSPARENT_KEY),
                255,
                LWA_COLORKEY,
            );
        }

        let mut active_rect: Option<[i32; 4]> = None;
        let mut visible = false;
        let mut last_activity = Instant::now();
        let mut msg = MSG::default();

        loop {
            while let Ok(cmd) = rx.try_recv() {
                match cmd {
                    OverlayCmd::ShowFrame { rect, hud_text } => {
                        active_rect = rect;
                        if let Ok(mut guard) = HUD_TEXT.lock() {
                            *guard = hud_text;
                        }
                        let area = active_rect.unwrap_or_else(|| {
                            let (x, y, w, h) = crate::input::work_area_rect();
                            [x, y, w, h]
                        });
                        position_borders(&borders, area);
                        position_hud(hud_hwnd, area);
                        visible = true;
                        last_activity = Instant::now();
                    }
                    OverlayCmd::ShowAction(text) => {
                        if let Ok(mut guard) = HUD_TEXT.lock() {
                            *guard = text;
                        }
                        let area = active_rect.unwrap_or_else(|| {
                            let (x, y, w, h) = crate::input::work_area_rect();
                            [x, y, w, h]
                        });
                        position_borders(&borders, area);
                        position_hud(hud_hwnd, area);
                        visible = true;
                        last_activity = Instant::now();
                    }
                    OverlayCmd::MoveRing { x, y, pulse } => {
                        RING_PULSE.store(pulse, std::sync::atomic::Ordering::Relaxed);
                        if !ring_hwnd.0.is_null() {
                            let rx0 = x - RING_SIZE / 2;
                            let ry0 = y - RING_SIZE / 2;
                            let _ = SetWindowPos(
                                ring_hwnd,
                                HWND_TOPMOST,
                                rx0,
                                ry0,
                                RING_SIZE,
                                RING_SIZE,
                                SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            );
                            let _ = ShowWindow(ring_hwnd, SW_SHOWNOACTIVATE);
                            let _ = InvalidateRect(ring_hwnd, None, true);
                        }
                        last_activity = Instant::now();
                    }
                    OverlayCmd::HideRing => {
                        if !ring_hwnd.0.is_null() {
                            let _ = ShowWindow(ring_hwnd, SW_HIDE);
                        }
                    }
                    OverlayCmd::HideAll => {
                        hide_windows(hud_hwnd, ring_hwnd, &borders);
                        visible = false;
                    }
                }
            }

            if visible && last_activity.elapsed() > Duration::from_secs(IDLE_AUTO_HIDE_SECS) {
                hide_windows(hud_hwnd, ring_hwnd, &borders);
                visible = false;
            }

            while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            thread::sleep(Duration::from_millis(10));
        }
    }
}

#[cfg(windows)]
unsafe fn position_borders(borders: &[HWND; 4], area: [i32; 4]) {
    let [x, y, w, h] = area;
    let t = BORDER_THICKNESS;
    let rects = [
        [x, y, w, t],                 // Top
        [x, y + h - t, w, t],         // Bottom
        [x, y, t, h],                 // Left
        [x + w - t, y, t, h],         // Right
    ];
    for (hwnd, r) in borders.iter().zip(rects.iter()) {
        if !hwnd.0.is_null() {
            let _ = SetWindowPos(
                *hwnd,
                HWND_TOPMOST,
                r[0],
                r[1],
                r[2].max(1),
                r[3].max(1),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = ShowWindow(*hwnd, SW_SHOWNOACTIVATE);
            let _ = InvalidateRect(*hwnd, None, true);
        }
    }
}

#[cfg(windows)]
unsafe fn position_hud(hud_hwnd: HWND, area: [i32; 4]) {
    if hud_hwnd.0.is_null() {
        return;
    }
    let [x, y, w, _h] = area;
    let hud_w = HUD_WIDTH.min((w - 24).max(260));
    let hx = x + ((w - hud_w) / 2).max(0);
    let hy = y + BORDER_THICKNESS + 6;
    let _ = SetWindowPos(
        hud_hwnd,
        HWND_TOPMOST,
        hx,
        hy,
        hud_w,
        HUD_HEIGHT,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
    let _ = ShowWindow(hud_hwnd, SW_SHOWNOACTIVATE);
    let _ = InvalidateRect(hud_hwnd, None, true);
}

#[cfg(windows)]
unsafe fn hide_windows(hud_hwnd: HWND, ring_hwnd: HWND, borders: &[HWND; 4]) {
    if !hud_hwnd.0.is_null() {
        let _ = ShowWindow(hud_hwnd, SW_HIDE);
    }
    if !ring_hwnd.0.is_null() {
        let _ = ShowWindow(ring_hwnd, SW_HIDE);
    }
    for b in borders {
        if !b.0.is_null() {
            let _ = ShowWindow(*b, SW_HIDE);
        }
    }
}

#[cfg(windows)]
unsafe extern "system" fn border_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    const WM_PAINT: u32 = 0x000F;
    if msg == WM_PAINT {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        // Bright Claude/Rust orange (#F97316 -> BGR 0x001673F9)
        let brush = CreateSolidBrush(COLORREF(0x001673F9));
        FillRect(hdc, &ps.rcPaint, brush);
        let _ = DeleteObject(brush);
        let _ = EndPaint(hwnd, &ps);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(windows)]
unsafe extern "system" fn hud_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    const WM_PAINT: u32 = 0x000F;
    if msg == WM_PAINT {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut rect = RECT::default();
        let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rect);
        let w = (rect.right - rect.left).max(100);
        let h = (rect.bottom - rect.top).max(30);

        let bg_brush = CreateSolidBrush(COLORREF(0x001D130E));
        FillRect(hdc, &rect, bg_brush);

        let border_pen = CreatePen(PS_SOLID, 2, COLORREF(0x001673F9));
        let old_pen = SelectObject(hdc, border_pen);
        let old_brush = SelectObject(hdc, bg_brush);
        let _ = RoundRect(hdc, 1, 1, w - 1, h - 1, 18, 18);

        let dot_brush = CreateSolidBrush(COLORREF(0x001673F9));
        SelectObject(hdc, dot_brush);
        let _ = Ellipse(hdc, 14, (h / 2) - 5, 24, (h / 2) + 5);

        let font = CreateFontW(
            17,
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            DEFAULT_QUALITY.0 as u32,
            FF_SWISS.0 as u32,
            PCWSTR(w!("Segoe UI").as_ptr()),
        );
        let old_font = SelectObject(hdc, font);
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, COLORREF(0x00FAF8F5));

        let label = HUD_TEXT
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| "ORBITER".to_string());
        let mut wide: Vec<u16> = format!("{label}   |   Esc x2 stop").encode_utf16().collect();
        let mut text_rect = RECT {
            left: 30,
            top: 0,
            right: w - 10,
            bottom: h,
        };
        DrawTextW(
            hdc,
            &mut wide,
            &mut text_rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        SelectObject(hdc, old_font);
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(font);
        let _ = DeleteObject(dot_brush);
        let _ = DeleteObject(border_pen);
        let _ = DeleteObject(bg_brush);
        let _ = EndPaint(hwnd, &ps);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(windows)]
unsafe extern "system" fn ring_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    const WM_PAINT: u32 = 0x000F;
    if msg == WM_PAINT {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let rect = RECT {
            left: 0,
            top: 0,
            right: RING_SIZE,
            bottom: RING_SIZE,
        };

        let key_brush = CreateSolidBrush(COLORREF(TRANSPARENT_KEY));
        FillRect(hdc, &rect, key_brush);

        let pulse = RING_PULSE.load(std::sync::atomic::Ordering::Relaxed);
        let outer_color = if pulse {
            COLORREF(0x0030C8FF) // Bright amber-gold click halo (BGR)
        } else {
            COLORREF(0x001673F9) // Bright Rust-orange tracking ring (BGR)
        };
        let pen_w = if pulse { 5 } else { 4 };
        let inset = if pulse { 3 } else { 9 };

        let pen = CreatePen(PS_SOLID, pen_w, outer_color);
        let old_pen = SelectObject(hdc, pen);
        let old_brush = SelectObject(hdc, key_brush);

        // Outer ring
        let _ = Ellipse(hdc, inset, inset, RING_SIZE - inset, RING_SIZE - inset);

        // Inner high-contrast dot at exact cursor center
        let c = RING_SIZE / 2;
        let dot_brush = CreateSolidBrush(outer_color);
        SelectObject(hdc, dot_brush);
        let _ = Ellipse(hdc, c - 4, c - 4, c + 4, c + 4);

        if pulse {
            SelectObject(hdc, key_brush);
            let inner_pen = CreatePen(PS_SOLID, 3, COLORREF(0x001673F9));
            SelectObject(hdc, inner_pen);
            let _ = Ellipse(hdc, 15, 15, RING_SIZE - 15, RING_SIZE - 15);
            SelectObject(hdc, pen);
            let _ = DeleteObject(inner_pen);
        }

        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(dot_brush);
        let _ = DeleteObject(pen);
        let _ = DeleteObject(key_brush);
        let _ = EndPaint(hwnd, &ps);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
