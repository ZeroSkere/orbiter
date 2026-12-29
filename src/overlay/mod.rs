use std::sync::mpsc::Sender;
#[cfg(windows)]
use std::sync::mpsc;
#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use std::time::{Duration, Instant};

#[cfg(windows)]
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, CombineRgn, CreateEllipticRgn, CreateFontW, CreatePen, CreatePolygonRgn,
            CreateRoundRectRgn, CreateSolidBrush, DeleteObject, DrawTextW, Ellipse, EndPaint,
            FillRect, InvalidateRect, Polygon, RoundRect, SelectObject, SetBkMode, SetTextColor,
            SetWindowRgn, UpdateWindow, ALTERNATE, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
            DEFAULT_QUALITY, DT_CENTER, DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_BOLD, FW_SEMIBOLD,
            OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, RGN_DIFF, RGN_OR, TRANSPARENT,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, PeekMessageW,
            RegisterClassW, SetLayeredWindowAttributes, SetWindowPos, ShowWindow, TranslateMessage,
            CS_HREDRAW, CS_VREDRAW, HWND_TOPMOST, LWA_ALPHA, MSG, PM_REMOVE, SWP_NOACTIVATE,
            SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WNDCLASSW, WS_EX_LAYERED,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
};

#[derive(Debug, Clone)]
enum OverlayCmd {
    ShowFrame {
        rect: Option<[i32; 4]>,
        hud_text: String,
    },
    ShowAction(String),
    MoveCursor {
        x: i32,
        y: i32,
    },
    ClickRipple {
        x: i32,
        y: i32,
    },
    Annotate {
        rect: [i32; 4],
        label: String,
        duration_ms: u64,
    },
    HideAll,
}

/// Click-through, non-activating visual overlay inspired by Claude Computer Use & Antigravity Browser:
/// - Glowing Rust-orange (`#F97316`) 5px border frame around the controlled window/screen
/// - Top obsidian HUD pill showing live step + `Esc x2 stop`
/// - Custom geometric Rust-orange agent cursor arrow + `"ORBITER"` pill badge at the exact pointer tip
/// - Animated expanding amber/orange click ripple on every click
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
            let _ = tx.send(OverlayCmd::MoveCursor {
                x: phys_x,
                y: phys_y,
            });
            if pulse {
                let _ = tx.send(OverlayCmd::ClickRipple {
                    x: phys_x,
                    y: phys_y,
                });
            }
        }
    }

    pub fn annotate(&self, rect: [i32; 4], label: impl Into<String>, duration_ms: u64) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(OverlayCmd::Annotate {
                rect,
                label: label.into(),
                duration_ms: duration_ms.clamp(500, 30_000),
            });
        }
    }

    pub fn hide(&self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(OverlayCmd::HideAll);
        }
    }
}

#[cfg(windows)]
const HUD_WIDTH: i32 = 540;
#[cfg(windows)]
const HUD_HEIGHT: i32 = 42;
#[cfg(windows)]
const CURSOR_W: i32 = 104;
#[cfg(windows)]
const CURSOR_H: i32 = 44;
#[cfg(windows)]
const RIPPLE_MAX: i32 = 64;
#[cfg(windows)]
const BORDER_THICKNESS: i32 = 5;
#[cfg(windows)]
const IDLE_AUTO_HIDE_SECS: u64 = 12;

#[cfg(windows)]
static HUD_TEXT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

#[cfg(windows)]
struct RippleAnim {
    x: i32,
    y: i32,
    started: Instant,
}

#[cfg(windows)]
fn run_overlay_loop(rx: mpsc::Receiver<OverlayCmd>) {
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();

        let hud_class = w!("OrbiterHudClassV5");
        let cursor_class = w!("OrbiterCursorClassV5");
        let ripple_class = w!("OrbiterRippleClassV5");
        let border_class = w!("OrbiterBorderClassV5");

        let _ = RegisterClassW(&WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(hud_wnd_proc),
            hInstance: hinst,
            lpszClassName: hud_class,
            ..Default::default()
        });
        let _ = RegisterClassW(&WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(cursor_wnd_proc),
            hInstance: hinst,
            lpszClassName: cursor_class,
            ..Default::default()
        });
        let _ = RegisterClassW(&WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(ripple_wnd_proc),
            hInstance: hinst,
            lpszClassName: ripple_class,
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

        let cursor_hwnd = CreateWindowExW(
            ex_style,
            cursor_class,
            w!("Orbiter Cursor"),
            WS_POPUP,
            0,
            0,
            CURSOR_W,
            CURSOR_H,
            HWND::default(),
            None,
            hinst,
            None,
        )
        .unwrap_or_default();

        let ripple_hwnd = CreateWindowExW(
            ex_style,
            ripple_class,
            w!("Orbiter Ripple"),
            WS_POPUP,
            0,
            0,
            RIPPLE_MAX,
            RIPPLE_MAX,
            HWND::default(),
            None,
            hinst,
            None,
        )
        .unwrap_or_default();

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
        if !cursor_hwnd.0.is_null() {
            let _ = SetLayeredWindowAttributes(cursor_hwnd, COLORREF(0), 245, LWA_ALPHA);
            apply_cursor_badge_region(cursor_hwnd);
        }
        if !ripple_hwnd.0.is_null() {
            let _ = SetLayeredWindowAttributes(ripple_hwnd, COLORREF(0), 230, LWA_ALPHA);
        }

        let mut active_rect: Option<[i32; 4]> = None;
        let mut visible = false;
        let mut last_activity = Instant::now();
        let mut auto_hide_ms: u64 = IDLE_AUTO_HIDE_SECS * 1000;
        let mut active_ripple: Option<RippleAnim> = None;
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
                        auto_hide_ms = IDLE_AUTO_HIDE_SECS * 1000;
                        last_activity = Instant::now();
                    }
                    OverlayCmd::Annotate {
                        rect,
                        label,
                        duration_ms,
                    } => {
                        if let Ok(mut guard) = HUD_TEXT.lock() {
                            *guard = format!("GUIDE  {label}");
                        }
                        position_borders(&borders, rect);
                        position_hud(hud_hwnd, rect);
                        visible = true;
                        auto_hide_ms = duration_ms;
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
                        auto_hide_ms = IDLE_AUTO_HIDE_SECS * 1000;
                        last_activity = Instant::now();
                    }
                    OverlayCmd::MoveCursor { x, y } => {
                        if !cursor_hwnd.0.is_null() {
                            // Top-left tip of the arrow at (0,0) lands directly on (x,y)
                            let _ = SetWindowPos(
                                cursor_hwnd,
                                HWND_TOPMOST,
                                x,
                                y,
                                CURSOR_W,
                                CURSOR_H,
                                SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            );
                            let _ = ShowWindow(cursor_hwnd, SW_SHOWNOACTIVATE);
                            let _ = InvalidateRect(cursor_hwnd, None, true);
                            let _ = UpdateWindow(cursor_hwnd);
                        }
                        visible = true;
                        last_activity = Instant::now();
                    }
                    OverlayCmd::ClickRipple { x, y } => {
                        active_ripple = Some(RippleAnim {
                            x,
                            y,
                            started: Instant::now(),
                        });
                        last_activity = Instant::now();
                    }
                    OverlayCmd::HideAll => {
                        active_ripple = None;
                        hide_windows(hud_hwnd, cursor_hwnd, ripple_hwnd, &borders);
                        visible = false;
                    }
                }
            }

            // Animate expanding click ripple (240ms smooth expansion + fade)
            if let Some(ref rip) = active_ripple {
                let elapsed_ms = rip.started.elapsed().as_millis() as f64;
                let duration_ms = 240.0;
                if elapsed_ms >= duration_ms {
                    if !ripple_hwnd.0.is_null() {
                        let _ = ShowWindow(ripple_hwnd, SW_HIDE);
                    }
                    active_ripple = None;
                } else if !ripple_hwnd.0.is_null() {
                    let t = (elapsed_ms / duration_ms).clamp(0.0, 1.0);
                    let eased = 1.0 - (1.0 - t).powi(2);
                    let radius = (10.0 + eased * ((RIPPLE_MAX as f64 / 2.0) - 10.0)).round() as i32;
                    let alpha = ((1.0 - t * 0.85) * 235.0).round() as u8;
                    apply_ripple_region(ripple_hwnd, radius);
                    let _ = SetLayeredWindowAttributes(ripple_hwnd, COLORREF(0), alpha, LWA_ALPHA);
                    let _ = SetWindowPos(
                        ripple_hwnd,
                        HWND_TOPMOST,
                        rip.x - RIPPLE_MAX / 2,
                        rip.y - RIPPLE_MAX / 2,
                        RIPPLE_MAX,
                        RIPPLE_MAX,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                    let _ = ShowWindow(ripple_hwnd, SW_SHOWNOACTIVATE);
                    let _ = InvalidateRect(ripple_hwnd, None, true);
                    let _ = UpdateWindow(ripple_hwnd);
                }
            }

            if visible && last_activity.elapsed() > Duration::from_millis(auto_hide_ms) {
                active_ripple = None;
                hide_windows(hud_hwnd, cursor_hwnd, ripple_hwnd, &borders);
                visible = false;
            }

            while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            thread::sleep(Duration::from_millis(12));
        }
    }
}

/// Builds the exact combined region for the custom Claude/Antigravity-style cursor arrow + `"ORBITER"` pill.
#[cfg(windows)]
unsafe fn apply_cursor_badge_region(hwnd: HWND) {
    let arrow_pts = [
        POINT { x: 0, y: 0 },
        POINT { x: 0, y: 23 },
        POINT { x: 6, y: 18 },
        POINT { x: 11, y: 27 },
        POINT { x: 15, y: 25 },
        POINT { x: 10, y: 16 },
        POINT { x: 18, y: 15 },
    ];
    let rgn_arrow = CreatePolygonRgn(&arrow_pts, ALTERNATE);
    let rgn_pill = CreateRoundRectRgn(18, 16, CURSOR_W, 42, 12, 12);
    let rgn_combined = CreateEllipticRgn(0, 0, 1, 1);
    let _ = CombineRgn(rgn_combined, rgn_arrow, rgn_pill, RGN_OR);
    let _ = DeleteObject(rgn_arrow);
    let _ = DeleteObject(rgn_pill);
    let _ = SetWindowRgn(hwnd, rgn_combined, true);
}

#[cfg(windows)]
unsafe fn apply_ripple_region(hwnd: HWND, outer_r: i32) {
    let c = RIPPLE_MAX / 2;
    let inner_r = (outer_r - 5).max(1);
    let rgn_out = CreateEllipticRgn(c - outer_r, c - outer_r, c + outer_r, c + outer_r);
    let rgn_in = CreateEllipticRgn(c - inner_r, c - inner_r, c + inner_r, c + inner_r);
    let rgn_ring = CreateEllipticRgn(0, 0, 1, 1);
    let _ = CombineRgn(rgn_ring, rgn_out, rgn_in, RGN_DIFF);
    let _ = DeleteObject(rgn_out);
    let _ = DeleteObject(rgn_in);
    let _ = SetWindowRgn(hwnd, rgn_ring, true);
}

#[cfg(windows)]
unsafe fn position_borders(borders: &[HWND; 4], area: [i32; 4]) {
    let [x, y, w, h] = area;
    let t = BORDER_THICKNESS;
    let rects = [
        [x, y, w, t],
        [x, y + h - t, w, t],
        [x, y, t, h],
        [x + w - t, y, t, h],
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
unsafe fn hide_windows(hud_hwnd: HWND, cursor_hwnd: HWND, ripple_hwnd: HWND, borders: &[HWND; 4]) {
    for h in [hud_hwnd, cursor_hwnd, ripple_hwnd] {
        if !h.0.is_null() {
            let _ = ShowWindow(h, SW_HIDE);
        }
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
        let brush = CreateSolidBrush(COLORREF(0x001673F9));
        FillRect(hdc, &ps.rcPaint, brush);
        let _ = DeleteObject(brush);
        let _ = EndPaint(hwnd, &ps);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(windows)]
unsafe extern "system" fn ripple_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    const WM_PAINT: u32 = 0x000F;
    if msg == WM_PAINT {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        // Bright amber-gold expanding click ripple
        let brush = CreateSolidBrush(COLORREF(0x0030C8FF));
        FillRect(hdc, &ps.rcPaint, brush);
        let _ = DeleteObject(brush);
        let _ = EndPaint(hwnd, &ps);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(windows)]
unsafe extern "system" fn cursor_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    const WM_PAINT: u32 = 0x000F;
    if msg == WM_PAINT {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);

        // 1. Draw the crisp Rust-orange pointer arrow with white outline
        let arrow_pts = [
            POINT { x: 1, y: 1 },
            POINT { x: 1, y: 21 },
            POINT { x: 6, y: 16 },
            POINT { x: 11, y: 25 },
            POINT { x: 14, y: 23 },
            POINT { x: 9, y: 15 },
            POINT { x: 16, y: 14 },
        ];
        let orange_brush = CreateSolidBrush(COLORREF(0x001673F9));
        let white_pen = CreatePen(PS_SOLID, 2, COLORREF(0x00FFFFFF));
        let old_brush = SelectObject(hdc, orange_brush);
        let old_pen = SelectObject(hdc, white_pen);
        let _ = Polygon(hdc, &arrow_pts);

        // 2. Draw the sleek dark obsidian "ORBITER" badge pill with orange border
        let pill_brush = CreateSolidBrush(COLORREF(0x001D130E));
        let orange_pen = CreatePen(PS_SOLID, 2, COLORREF(0x001673F9));
        SelectObject(hdc, pill_brush);
        SelectObject(hdc, orange_pen);
        let _ = RoundRect(hdc, 19, 17, CURSOR_W - 1, 41, 12, 12);

        // 3. Draw crisp "ORBITER" label
        let font = CreateFontW(
            14,
            0,
            0,
            0,
            FW_BOLD.0 as i32,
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
        let mut label: Vec<u16> = "ORBITER".encode_utf16().collect();
        let mut text_rect = RECT {
            left: 20,
            top: 17,
            right: CURSOR_W - 1,
            bottom: 41,
        };
        DrawTextW(
            hdc,
            &mut label,
            &mut text_rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        SelectObject(hdc, old_font);
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(font);
        let _ = DeleteObject(orange_pen);
        let _ = DeleteObject(pill_brush);
        let _ = DeleteObject(white_pen);
        let _ = DeleteObject(orange_brush);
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
        let _ = GetClientRect(hwnd, &mut rect);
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
