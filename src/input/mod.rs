use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

#[cfg(windows)]
use windows::Win32::{
    Foundation::{BOOL, HWND, LPARAM, POINT, RECT, WPARAM},
    System::{
        DataExchange::{
            CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
        },
        Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
        Threading::{
            AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
            PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
    UI::{
        HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
        Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
            KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEEVENTF_ABSOLUTE,
            MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
            MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
            MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, VIRTUAL_KEY, VK_BACK,
            VK_CAPITAL, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F10, VK_F11,
            VK_F12, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_HOME, VK_INSERT,
            VK_LEFT, VK_LWIN, VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT,
            VK_SNAPSHOT, VK_SPACE, VK_TAB, VK_UP,
        },
        WindowsAndMessaging::{
            BringWindowToTop, EnumWindows, GetCursorPos, GetForegroundWindow, GetSystemMetrics,
            GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
            IsIconic, IsWindow, IsWindowVisible, IsZoomed, MoveWindow, PostMessageW,
            SetForegroundWindow,
            SetWindowPos, ShowWindow, SystemParametersInfoW, SM_CXSCREEN, SM_CXVIRTUALSCREEN,
            SM_CYSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SPI_GETWORKAREA,
            SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_MAXIMIZE,
            SW_MINIMIZE, SW_RESTORE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WM_CLOSE,
            WindowFromPoint,
        },
    },
};

const CF_UNICODETEXT: u32 = 13;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub process: String,
    pub pid: u32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub is_foreground: bool,
    pub is_minimized: bool,
    pub is_elevated: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct WindowSnapshot {
    pub hwnd: isize,
    pub was_maximized: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

impl Default for MouseButton {
    fn default() -> Self {
        Self::Left
    }
}

/// Enable Per-Monitor-V2 DPI awareness so all screen & input coordinates are exact physical pixels.
pub fn init_dpi_awareness() {
    #[cfg(windows)]
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Returns current physical cursor position `(x, y)`.
#[cfg(windows)]
pub fn cursor_position() -> (i32, i32) {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    (pt.x, pt.y)
}

#[cfg(not(windows))]
pub fn cursor_position() -> (i32, i32) {
    (0, 0)
}

/// Maps physical `(x, y)` to Win32 absolute virtual desktop coordinates in `[0..65535]`.
#[cfg(windows)]
fn to_virtual_abs(phys_x: i32, phys_y: i32) -> (i32, i32) {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);

        let nx = (((phys_x - vx) as f64 / (vw - 1).max(1) as f64) * 65535.0)
            .clamp(0.0, 65535.0)
            .round() as i32;
        let ny = (((phys_y - vy) as f64 / (vh - 1).max(1) as f64) * 65535.0)
            .clamp(0.0, 65535.0)
            .round() as i32;
        (nx, ny)
    }
}

/// Returns the primary display work area `(x, y, width, height)` excluding the Windows taskbar.
#[cfg(windows)]
pub fn work_area_rect() -> (i32, i32, i32, i32) {
    let mut rect = RECT::default();
    unsafe {
        if SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rect as *mut RECT as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            return (
                rect.left,
                rect.top,
                (rect.right - rect.left).max(320),
                (rect.bottom - rect.top).max(240),
            );
        }
        (
            0,
            0,
            GetSystemMetrics(SM_CXSCREEN).max(640),
            GetSystemMetrics(SM_CYSCREEN).max(480),
        )
    }
}

#[cfg(not(windows))]
pub fn work_area_rect() -> (i32, i32, i32, i32) {
    (0, 0, 1280, 720)
}

/// Reliably brings `hwnd` to the foreground even when called from a background MCP process.
/// Uses `AttachThreadInput` + `BringWindowToTop` + `SetForegroundWindow`, with a brief `Alt` tap fallback.
#[cfg(windows)]
pub fn force_foreground(hwnd: HWND) -> bool {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let fg = GetForegroundWindow();
        if fg == hwnd {
            return true;
        }
        let cur_tid = GetCurrentThreadId();
        let fg_tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let target_tid = GetWindowThreadProcessId(hwnd, None);

        if fg_tid != 0 && fg_tid != cur_tid {
            let _ = AttachThreadInput(cur_tid, fg_tid, true);
        }
        if target_tid != 0 && target_tid != cur_tid {
            let _ = AttachThreadInput(cur_tid, target_tid, true);
        }

        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);

        if target_tid != 0 && target_tid != cur_tid {
            let _ = AttachThreadInput(cur_tid, target_tid, false);
        }
        if fg_tid != 0 && fg_tid != cur_tid {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }

        if GetForegroundWindow() == hwnd {
            return true;
        }

        // Lightweight Alt key tap unlocks Windows foreground lock if AttachThreadInput was blocked
        let alt_tap = [vk_input(VK_MENU, false), vk_input(VK_MENU, true)];
        let _ = send_inputs(&alt_tap);
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        GetForegroundWindow() == hwnd
    }
}

/// Smooth 60 FPS ease-in-out cubic pointer glide (~240-310ms) so the user visibly watches
/// the custom ORBITER cursor glide naturally across the desktop.
#[cfg(windows)]
pub fn mouse_move_smooth<F>(to_x: i32, to_y: i32, mut on_step: F) -> Result<()>
where
    F: FnMut(i32, i32),
{
    let (from_x, from_y) = cursor_position();
    let dist = (((to_x - from_x) as f64).hypot((to_y - from_y) as f64)) as i32;
    if dist < 10 {
        mouse_move(to_x, to_y)?;
        on_step(to_x, to_y);
        return Ok(());
    }

    let steps: u32 = if dist > 350 {
        22
    } else if dist > 140 {
        18
    } else {
        14
    };
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        // Ease-in-out cubic: graceful acceleration and smooth landing
        let eased = if t < 0.5 {
            4.0 * t * t * t
        } else {
            1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
        };
        let cx = from_x + ((to_x - from_x) as f64 * eased).round() as i32;
        let cy = from_y + ((to_y - from_y) as f64 * eased).round() as i32;
        mouse_move(cx, cy)?;
        on_step(cx, cy);
        thread::sleep(Duration::from_millis(14));
    }
    Ok(())
}

#[cfg(windows)]
unsafe fn snap_window_to_rect(hwnd: HWND, rect: [i32; 4]) {
    if IsIconic(hwnd).as_bool() || IsZoomed(hwnd).as_bool() {
        let _ = ShowWindow(hwnd, SW_RESTORE);
        thread::sleep(Duration::from_millis(90));
    }
    let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED;
    let _ = SetWindowPos(hwnd, HWND::default(), rect[0], rect[1], rect[2], rect[3], flags);
    let _ = MoveWindow(hwnd, rect[0], rect[1], rect[2], rect[3], true);

    // Electron/Chromium windows occasionally re-apply their previous bounds right after restore; verify once
    thread::sleep(Duration::from_millis(50));
    let mut actual = RECT::default();
    if GetWindowRect(hwnd, &mut actual).is_ok() {
        let aw = actual.right - actual.left;
        if (aw - rect[2]).abs() > 40 || (actual.left - rect[0]).abs() > 40 {
            if IsZoomed(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                thread::sleep(Duration::from_millis(80));
            }
            let _ = SetWindowPos(hwnd, HWND::default(), rect[0], rect[1], rect[2], rect[3], flags);
            let _ = MoveWindow(hwnd, rect[0], rect[1], rect[2], rect[3], true);
        }
    }
}

/// Side-by-side split screen: by default places Antigravity chat on the LEFT (50%)
/// and the target application on the RIGHT (50%), respecting the Windows taskbar.
/// Also returns a snapshot of the chat window's pre-split maximized state so Orbiter
/// can restore it to full-screen automatically when the task finishes.
#[cfg(windows)]
pub fn split_view(
    target_hwnd: Option<isize>,
    target_query: Option<&str>,
    chat_query: Option<&str>,
    target_side: &str,
    target_ratio: f64,
) -> Result<(
    WindowInfo,
    Option<WindowInfo>,
    [i32; 4],
    [i32; 4],
    Option<WindowSnapshot>,
)> {
    let (wx, wy, ww, wh) = work_area_rect();
    let ratio = target_ratio.clamp(0.35, 0.80);
    let target_w = ((ww as f64) * ratio).round() as i32;
    let chat_w = ww - target_w;

    let (target_rect, chat_rect) = if target_side.eq_ignore_ascii_case("left") {
        ([wx, wy, target_w, wh], [wx + target_w, wy, chat_w, wh])
    } else {
        ([wx + chat_w, wy, target_w, wh], [wx, wy, chat_w, wh])
    };

    let target = resolve_window(target_hwnd, target_query)?;
    let chat_q = chat_query.unwrap_or("Antigravity").to_ascii_lowercase();
    let all_wins = list_windows();
    // Prefer foreground Antigravity window if multiple exist, otherwise largest visible Antigravity window
    let chat = all_wins
        .iter()
        .filter(|w| {
            w.hwnd != target.hwnd
                && (w.process.to_ascii_lowercase().contains(&chat_q)
                    || w.title.to_ascii_lowercase().contains(&chat_q))
        })
        .max_by_key(|w| (w.is_foreground as i32, w.width * w.height))
        .cloned();

    // Capture whether the chat window was maximized / full-screen BEFORE splitting
    let chat_snapshot = chat.as_ref().map(|c| {
        let chwnd = HWND(c.hwnd as *mut core::ffi::c_void);
        let zoomed = unsafe { IsZoomed(chwnd).as_bool() };
        let fills_work_area = c.width >= ww - 16 && c.height >= wh - 16;
        WindowSnapshot {
            hwnd: c.hwnd,
            was_maximized: zoomed || fills_work_area,
        }
    });

    unsafe {
        if let Some(ref c) = chat {
            let chwnd = HWND(c.hwnd as *mut core::ffi::c_void);
            snap_window_to_rect(chwnd, chat_rect);
        }

        let thwnd = HWND(target.hwnd as *mut core::ffi::c_void);
        snap_window_to_rect(thwnd, target_rect);
        force_foreground(thwnd);
    }

    let fg = unsafe { GetForegroundWindow() };
    let updated_target = window_info_from_hwnd(HWND(target.hwnd as *mut core::ffi::c_void), fg)
        .unwrap_or(target);
    let updated_chat = chat.map(|c| {
        window_info_from_hwnd(HWND(c.hwnd as *mut core::ffi::c_void), fg).unwrap_or(c)
    });

    Ok((
        updated_target,
        updated_chat,
        target_rect,
        chat_rect,
        chat_snapshot,
    ))
}

/// If the chat window (e.g. Antigravity) was maximized/full-screen before `split_view`,
/// restores it back to maximized and focuses it cleanly when the task finishes.
#[cfg(windows)]
pub fn restore_chat_if_maximized(snap: WindowSnapshot) -> bool {
    if !snap.was_maximized {
        return false;
    }
    unsafe {
        let hwnd = HWND(snap.hwnd as *mut core::ffi::c_void);
        if !IsWindow(hwnd).as_bool() {
            return false;
        }
        let _ = ShowWindow(hwnd, SW_MAXIMIZE);
        force_foreground(hwnd);
        thread::sleep(Duration::from_millis(60));
        if !IsZoomed(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_MAXIMIZE);
        }
        true
    }
}

#[cfg(windows)]
pub fn mouse_move(phys_x: i32, phys_y: i32) -> Result<()> {
    let (dx, dy) = to_virtual_abs(phys_x, phys_y);
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    send_inputs(&[input])
}

#[cfg(windows)]
pub fn mouse_click(phys_x: i32, phys_y: i32, button: MouseButton, clicks: u32) -> Result<()> {
    let (dx, dy) = to_virtual_abs(phys_x, phys_y);
    let (down_flag, up_flag) = match button {
        MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    };

    let move_input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    send_inputs(&[move_input])?;

    for i in 0..clicks.max(1) {
        let pair = [
            INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx,
                        dy,
                        mouseData: 0,
                        dwFlags: down_flag | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx,
                        dy,
                        mouseData: 0,
                        dwFlags: up_flag | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
        ];
        send_inputs(&pair)?;
        if i + 1 < clicks {
            thread::sleep(Duration::from_millis(35));
        }
    }
    Ok(())
}

#[cfg(windows)]
pub fn mouse_drag(
    from_x: i32,
    from_y: i32,
    to_x: i32,
    to_y: i32,
    button: MouseButton,
    steps: u32,
) -> Result<()> {
    let (down_flag, up_flag) = match button {
        MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    };

    mouse_move(from_x, from_y)?;
    let (sx, sy) = to_virtual_abs(from_x, from_y);
    send_inputs(&[INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: sx,
                dy: sy,
                mouseData: 0,
                dwFlags: down_flag | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }])?;

    let steps = steps.clamp(2, 30);
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let cx = from_x + ((to_x - from_x) as f64 * t).round() as i32;
        let cy = from_y + ((to_y - from_y) as f64 * t).round() as i32;
        mouse_move(cx, cy)?;
        thread::sleep(Duration::from_millis(6));
    }

    let (ex, ey) = to_virtual_abs(to_x, to_y);
    send_inputs(&[INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: ex,
                dy: ey,
                mouseData: 0,
                dwFlags: up_flag | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }])?;
    Ok(())
}

#[cfg(windows)]
pub fn mouse_scroll(phys_x: Option<i32>, phys_y: Option<i32>, dx: i32, dy: i32) -> Result<()> {
    if let (Some(x), Some(y)) = (phys_x, phys_y) {
        mouse_move(x, y)?;
    }

    let mut inputs = Vec::new();
    if dy != 0 {
        inputs.push(INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: (dy * 120) as u32,
                    dwFlags: MOUSEEVENTF_WHEEL,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        });
    }
    if dx != 0 {
        inputs.push(INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: (dx * 120) as u32,
                    dwFlags: MOUSEEVENTF_HWHEEL,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        });
    }
    if !inputs.is_empty() {
        send_inputs(&inputs)?;
    }
    Ok(())
}

/// Instant Unicode text injection in a single batched `SendInput` call.
#[cfg(windows)]
pub fn type_text(text: &str) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut inputs = Vec::with_capacity(units.len() * 2);

    for code in units {
        if code == b'\n' as u16 {
            inputs.push(vk_input(VK_RETURN, false));
            inputs.push(vk_input(VK_RETURN, true));
            continue;
        }
        if code == b'\r' as u16 {
            continue;
        }
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0),
                    wScan: code,
                    dwFlags: KEYEVENTF_UNICODE,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        });
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0),
                    wScan: code,
                    dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        });
    }

    send_inputs(&inputs)
}

#[cfg(windows)]
pub fn press_hotkey(keys: &[String]) -> Result<()> {
    if keys.is_empty() {
        return Err(anyhow!("hotkey requires at least one key"));
    }
    let mut vks = Vec::with_capacity(keys.len());
    for k in keys {
        vks.push(parse_vk(k)?);
    }

    let mut inputs = Vec::with_capacity(vks.len() * 2);
    for &vk in &vks {
        inputs.push(vk_input(vk, false));
    }
    for &vk in vks.iter().rev() {
        inputs.push(vk_input(vk, true));
    }
    send_inputs(&inputs)
}

#[cfg(windows)]
fn vk_input(vk: VIRTUAL_KEY, key_up: bool) -> INPUT {
    let mut flags = if key_up {
        KEYEVENTF_KEYUP
    } else {
        Default::default()
    };
    if is_extended_vk(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

#[cfg(windows)]
fn is_extended_vk(vk: VIRTUAL_KEY) -> bool {
    matches!(
        vk,
        VK_INSERT | VK_DELETE | VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_LEFT | VK_UP | VK_RIGHT | VK_DOWN | VK_LWIN
    )
}

#[cfg(windows)]
pub fn parse_vk(name: &str) -> Result<VIRTUAL_KEY> {
    let k = name.trim().to_ascii_lowercase();
    let vk = match k.as_str() {
        "enter" | "return" => VK_RETURN,
        "tab" => VK_TAB,
        "esc" | "escape" => VK_ESCAPE,
        "space" | " " => VK_SPACE,
        "backspace" | "bksp" => VK_BACK,
        "delete" | "del" => VK_DELETE,
        "insert" | "ins" => VK_INSERT,
        "up" | "arrowup" => VK_UP,
        "down" | "arrowdown" => VK_DOWN,
        "left" | "arrowleft" => VK_LEFT,
        "right" | "arrowright" => VK_RIGHT,
        "home" => VK_HOME,
        "end" => VK_END,
        "pageup" | "pgup" => VK_PRIOR,
        "pagedown" | "pgdn" => VK_NEXT,
        "ctrl" | "control" => VK_CONTROL,
        "alt" | "menu" => VK_MENU,
        "shift" => VK_SHIFT,
        "win" | "meta" | "super" | "cmd" => VK_LWIN,
        "capslock" => VK_CAPITAL,
        "printscreen" | "prtsc" => VK_SNAPSHOT,
        "f1" => VK_F1,
        "f2" => VK_F2,
        "f3" => VK_F3,
        "f4" => VK_F4,
        "f5" => VK_F5,
        "f6" => VK_F6,
        "f7" => VK_F7,
        "f8" => VK_F8,
        "f9" => VK_F9,
        "f10" => VK_F10,
        "f11" => VK_F11,
        "f12" => VK_F12,
        s if s.len() == 1 => {
            let b = s.as_bytes()[0];
            if b.is_ascii_lowercase() {
                VIRTUAL_KEY((b - b'a' + 0x41) as u16)
            } else if b.is_ascii_digit() {
                VIRTUAL_KEY(b as u16)
            } else {
                return Err(anyhow!("unsupported key name: {name}"));
            }
        }
        _ => return Err(anyhow!("unsupported key name: {name}")),
    };
    Ok(vk)
}

#[cfg(windows)]
fn send_inputs(inputs: &[INPUT]) -> Result<()> {
    if inputs.is_empty() {
        return Ok(());
    }
    let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent == 0 {
        return Err(anyhow!(
            "SendInput returned 0 (target window may be elevated / UIPI protected)"
        ));
    }
    Ok(())
}

/// Native Win32 clipboard read (UTF-16).
#[cfg(windows)]
pub fn clipboard_get() -> Result<String> {
    unsafe {
        open_clipboard_retry()?;
        let result = (|| -> Result<String> {
            let handle = GetClipboardData(CF_UNICODETEXT)?;
            let ptr = GlobalLock(windows::Win32::Foundation::HGLOBAL(handle.0)) as *const u16;
            if ptr.is_null() {
                return Ok(String::new());
            }
            let mut len = 0usize;
            while *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let text = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(windows::Win32::Foundation::HGLOBAL(handle.0));
            Ok(text)
        })();
        let _ = CloseClipboard();
        result
    }
}

/// Native Win32 clipboard write (UTF-16).
#[cfg(windows)]
pub fn clipboard_set(text: &str) -> Result<()> {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let byte_len = wide.len() * std::mem::size_of::<u16>();

    unsafe {
        open_clipboard_retry()?;
        let result = (|| -> Result<()> {
            EmptyClipboard()?;
            let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len)?;
            let ptr = GlobalLock(hmem) as *mut u16;
            if ptr.is_null() {
                return Err(anyhow!("GlobalLock failed"));
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(hmem);
            SetClipboardData(
                CF_UNICODETEXT,
                windows::Win32::Foundation::HANDLE(hmem.0),
            )?;
            Ok(())
        })();
        let _ = CloseClipboard();
        result
    }
}

#[cfg(windows)]
unsafe fn open_clipboard_retry() -> Result<()> {
    for _ in 0..8 {
        if OpenClipboard(HWND::default()).is_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(12));
    }
    Err(anyhow!("failed to open Windows clipboard (locked by another app)"))
}

#[cfg(windows)]
pub fn foreground_window_info() -> Option<WindowInfo> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return None;
    }
    window_info_from_hwnd(hwnd, hwnd)
}

#[cfg(windows)]
pub fn list_windows() -> Vec<WindowInfo> {
    struct Ctx {
        fg: HWND,
        out: Vec<WindowInfo>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        if IsWindowVisible(hwnd).as_bool() {
            if let Some(info) = window_info_from_hwnd(hwnd, ctx.fg) {
                if !info.title.is_empty() && info.width > 0 && info.height > 0 {
                    ctx.out.push(info);
                }
            }
        }
        BOOL(1)
    }

    let fg = unsafe { GetForegroundWindow() };
    let mut ctx = Ctx { fg, out: Vec::new() };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.out
}

#[cfg(windows)]
fn window_info_from_hwnd(hwnd: HWND, fg: HWND) -> Option<WindowInfo> {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return None;
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        let title = String::from_utf16_lossy(&buf[..copied as usize]).trim().to_string();

        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return None;
        }

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let process = process_name_for_pid(pid).unwrap_or_default();

        Some(WindowInfo {
            hwnd: hwnd.0 as isize,
            title,
            process,
            pid,
            x: rect.left,
            y: rect.top,
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
            is_foreground: hwnd == fg,
            is_minimized: IsIconic(hwnd).as_bool(),
            is_elevated: crate::elevate::is_pid_elevated(pid),
        })
    }
}

/// Returns `true` if the window directly under physical screen point `(phys_x, phys_y)`
/// belongs to an Administrator-elevated process (requiring UAC helper to receive input).
#[cfg(windows)]
pub fn window_at_point_is_elevated(phys_x: i32, phys_y: i32) -> bool {
    unsafe {
        let hwnd = WindowFromPoint(POINT { x: phys_x, y: phys_y });
        if hwnd.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        crate::elevate::is_pid_elevated(pid)
    }
}

#[cfg(windows)]
pub fn resolve_window_public(hwnd_val: Option<isize>, query: Option<&str>) -> Result<WindowInfo> {
    resolve_window(hwnd_val, query)
}

#[cfg(windows)]
fn process_name_for_pid(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 260];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(handle);
        if !ok {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..size as usize]);
        full.rsplit('\\').next().map(|s| s.to_string())
    }
}

#[allow(dead_code)]
#[cfg(windows)]
pub fn focus_window(hwnd_val: Option<isize>, query: Option<&str>) -> Result<WindowInfo> {
    let target = resolve_window(hwnd_val, query)?;
    let hwnd = HWND(target.hwnd as *mut core::ffi::c_void);
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
    Ok(target)
}

#[cfg(windows)]
pub fn manage_window(
    hwnd_val: Option<isize>,
    query: Option<&str>,
    action: &str,
    rect: Option<[i32; 4]>,
) -> Result<WindowInfo> {
    let target = resolve_window(hwnd_val, query)?;
    let hwnd = HWND(target.hwnd as *mut core::ffi::c_void);
    unsafe {
        match action {
            "focus" => {
                force_foreground(hwnd);
            }
            "minimize" => {
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
            }
            "maximize" => {
                let _ = ShowWindow(hwnd, SW_MAXIMIZE);
            }
            "restore" => {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            "close" => {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            "move_resize" => {
                let [x, y, w, h] = rect.ok_or_else(|| anyhow!("move_resize requires rect [x,y,w,h]"))?;
                SetWindowPos(hwnd, HWND::default(), x, y, w, h, SWP_NOZORDER)?;
            }
            other => return Err(anyhow!("unknown window action: {other}")),
        }
    }
    let updated = window_info_from_hwnd(hwnd, unsafe { GetForegroundWindow() }).unwrap_or(target);
    Ok(updated)
}

#[cfg(windows)]
fn resolve_window(hwnd_val: Option<isize>, query: Option<&str>) -> Result<WindowInfo> {
    let wins = list_windows();
    if let Some(h) = hwnd_val {
        if let Some(w) = wins.into_iter().find(|w| w.hwnd == h) {
            return Ok(w);
        }
        return Err(anyhow!("window hwnd {h} not found"));
    }
    if let Some(q) = query {
        let ql = q.to_ascii_lowercase();
        if let Some(w) = wins
            .into_iter()
            .find(|w| w.title.to_ascii_lowercase().contains(&ql) || w.process.to_ascii_lowercase().contains(&ql))
        {
            return Ok(w);
        }
        return Err(anyhow!("no visible window matching '{q}'"));
    }
    Err(anyhow!("provide either hwnd or query"))
}

pub fn launch_app(command: &str, args: &[String]) -> Result<u32> {
    let child = Command::new(command)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(child.id())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_common_vks() {
        assert_eq!(parse_vk("enter").unwrap(), VK_RETURN);
        assert_eq!(parse_vk("Ctrl").unwrap(), VK_CONTROL);
        assert_eq!(parse_vk("a").unwrap(), VIRTUAL_KEY(0x41));
        assert_eq!(parse_vk("5").unwrap(), VIRTUAL_KEY(b'5' as u16));
        assert!(parse_vk("nonexistent_key").is_err());
    }
}
