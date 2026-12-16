use std::sync::mpsc::{self, Sender};
use std::thread;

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
            SetLayeredWindowAttributes, SetWindowPos, ShowWindow, TranslateMessage,
            CS_HREDRAW, CS_VREDRAW, HWND_TOPMOST, LWA_ALPHA, LWA_COLORKEY, MSG, PM_REMOVE,
            SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WNDCLASSW, WS_EX_LAYERED,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
};

#[derive(Debug, Clone)]
enum OverlayCmd {
    ShowAction(String),
    MoveRing { x: i32, y: i32, pulse: bool },
    Hide,
}

/// Click-through, non-activating visual HUD + pointer ring so the user can watch
/// Orbiter's cursor and live actions in real time without ever stealing window focus.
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

    pub fn hide(&self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(OverlayCmd::Hide);
        }
    }
}

#[cfg(windows)]
const TRANSPARENT_KEY: u32 = 0x00FF00FF; // Magenta chroma key for ring transparency
#[cfg(windows)]
const HUD_WIDTH: i32 = 520;
#[cfg(windows)]
const HUD_HEIGHT: i32 = 40;
#[cfg(windows)]
const RING_SIZE: i32 = 44;

#[cfg(windows)]
static HUD_TEXT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
#[cfg(windows)]
static RING_PULSE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(windows)]
fn run_overlay_loop(rx: mpsc::Receiver<OverlayCmd>) {
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();

        let hud_class = w!("OrbiterHudClass");
        let ring_class = w!("OrbiterRingClass");

        let wc_hud = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(hud_wnd_proc),
            hInstance: hinst,
            lpszClassName: hud_class,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc_hud);

        let wc_ring = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(ring_wnd_proc),
            hInstance: hinst,
            lpszClassName: ring_class,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc_ring);

        let ex_style =
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;

        let work = crate::input::work_area_rect();
        let hud_x = work.0 + ((work.2 - HUD_WIDTH) / 2).max(0);
        let hud_y = work.1 + 12;

        let hud_hwnd = CreateWindowExW(
            ex_style,
            hud_class,
            w!("Orbiter HUD"),
            WS_POPUP,
            hud_x,
            hud_y,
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

        if !hud_hwnd.0.is_null() {
            let _ = SetLayeredWindowAttributes(hud_hwnd, COLORREF(0), 232, LWA_ALPHA);
        }
        if !ring_hwnd.0.is_null() {
            let _ = SetLayeredWindowAttributes(
                ring_hwnd,
                COLORREF(TRANSPARENT_KEY),
                255,
                LWA_COLORKEY,
            );
        }

        let mut msg = MSG::default();
        loop {
            // Drain all pending overlay commands
            while let Ok(cmd) = rx.try_recv() {
                match cmd {
                    OverlayCmd::ShowAction(text) => {
                        if let Ok(mut guard) = HUD_TEXT.lock() {
                            *guard = text;
                        }
                        if !hud_hwnd.0.is_null() {
                            let w = crate::input::work_area_rect();
                            let hx = w.0 + ((w.2 - HUD_WIDTH) / 2).max(0);
                            let hy = w.1 + 12;
                            let _ = SetWindowPos(
                                hud_hwnd,
                                HWND_TOPMOST,
                                hx,
                                hy,
                                HUD_WIDTH,
                                HUD_HEIGHT,
                                SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            );
                            let _ = ShowWindow(hud_hwnd, SW_SHOWNOACTIVATE);
                            let _ = InvalidateRect(hud_hwnd, None, true);
                        }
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
                    }
                    OverlayCmd::Hide => {
                        if !hud_hwnd.0.is_null() {
                            let _ = ShowWindow(hud_hwnd, SW_HIDE);
                        }
                        if !ring_hwnd.0.is_null() {
                            let _ = ShowWindow(ring_hwnd, SW_HIDE);
                        }
                    }
                }
            }

            // Pump Win32 window messages
            while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            thread::sleep(std::time::Duration::from_millis(12));
        }
    }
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
        let rect = RECT {
            left: 0,
            top: 0,
            right: HUD_WIDTH,
            bottom: HUD_HEIGHT,
        };

        // Deep obsidian background (#0E131D -> BGR 0x1D130E)
        let bg_brush = CreateSolidBrush(COLORREF(0x001D130E));
        FillRect(hdc, &rect, bg_brush);

        // Rust-orange border (#F97316 -> BGR 0x1673F9)
        let border_pen = CreatePen(PS_SOLID, 2, COLORREF(0x001673F9));
        let old_pen = SelectObject(hdc, border_pen);
        let old_brush = SelectObject(hdc, bg_brush);
        let _ = RoundRect(hdc, 1, 1, HUD_WIDTH - 1, HUD_HEIGHT - 1, 16, 16);

        // Live status dot (Rust orange)
        let dot_brush = CreateSolidBrush(COLORREF(0x001673F9));
        SelectObject(hdc, dot_brush);
        let _ = Ellipse(hdc, 14, 15, 24, 25);

        // Crisp text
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
        SetTextColor(hdc, COLORREF(0x00FAF8F5)); // Crisp off-white

        let label = HUD_TEXT
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| "ORBITER".to_string());
        let mut wide: Vec<u16> = format!("{label}   |   Esc x2 stop").encode_utf16().collect();
        let mut text_rect = RECT {
            left: 30,
            top: 0,
            right: HUD_WIDTH - 10,
            bottom: HUD_HEIGHT,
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

        // Fill with chroma key so background is 100% transparent
        let key_brush = CreateSolidBrush(COLORREF(TRANSPARENT_KEY));
        FillRect(hdc, &rect, key_brush);

        let pulse = RING_PULSE.load(std::sync::atomic::Ordering::Relaxed);
        let outer_color = if pulse {
            COLORREF(0x0030C8FF) // Bright amber-gold click pulse (BGR)
        } else {
            COLORREF(0x001673F9) // Rust-orange tracking ring (BGR)
        };
        let pen_w = if pulse { 4 } else { 3 };
        let inset = if pulse { 3 } else { 8 };

        let pen = CreatePen(PS_SOLID, pen_w, outer_color);
        let old_pen = SelectObject(hdc, pen);
        let old_brush = SelectObject(hdc, key_brush);

        let _ = Ellipse(hdc, inset, inset, RING_SIZE - inset, RING_SIZE - inset);

        if pulse {
            let inner_pen = CreatePen(PS_SOLID, 2, COLORREF(0x001673F9));
            SelectObject(hdc, inner_pen);
            let _ = Ellipse(hdc, 13, 13, RING_SIZE - 13, RING_SIZE - 13);
            SelectObject(hdc, pen);
            let _ = DeleteObject(inner_pen);
        }

        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(pen);
        let _ = DeleteObject(key_brush);
        let _ = EndPaint(hwnd, &ps);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
