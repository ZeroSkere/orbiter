pub mod fast_cmd;

use crate::input;
use anyhow::Result;
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

#[cfg(windows)]
use windows::{
    core::w,
    Win32::{
        Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, CreateFontW, CreatePen, CreateRoundRectRgn, CreateSolidBrush, DeleteObject,
            EndPaint, FillRect, RoundRect, SelectObject, SetBkColor, SetBkMode, SetTextColor,
            SetWindowRgn, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_QUALITY, FF_SWISS,
            FW_SEMIBOLD, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, TRANSPARENT,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{
                RegisterHotKey, SetFocus, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_CONTROL,
                MOD_SHIFT, VK_ESCAPE, VK_RETURN, VK_SPACE,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetWindowTextLengthW,
                GetWindowTextW, PostQuitMessage, RegisterClassW, SendMessageW, SetWindowPos,
                SetWindowTextW, ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, ES_AUTOHSCROLL,
                HWND_TOPMOST, MSG, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, WM_COMMAND, WM_CTLCOLOREDIT,
                WM_DESTROY, WM_HOTKEY, WM_KEYDOWN, WM_PAINT, WM_SETFONT, WNDCLASSW, WS_CHILD,
                WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
            },
        },
    },
};

/// Dispatches a text/voice instruction:
/// 1. Tries Freefall-inspired 0-token local fast command bypass (<5 ms) first!
/// 2. Otherwise focuses Antigravity, copies prompt, and submits it cleanly.
pub fn dispatch_instruction(text: &str) -> Result<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok("empty".into());
    }

    if let Some(fast_result) = fast_cmd::try_execute_fast_command(trimmed) {
        return Ok(fast_result);
    }

    // Direct Antigravity ConversationService API dispatch when available (zero clipboard touch!)
    if let (Ok(addr), Ok(csrf)) = (
        std::env::var("ANTIGRAVITY_LS_ADDRESS"),
        std::env::var("ANTIGRAVITY_CSRF_TOKEN"),
    ) {
        if !addr.is_empty() && !csrf.is_empty() {
            let url = format!("http://{addr}/product.v1.ConversationService/CreateConversation");
            let body = serde_json::json!({
                "title": format!("Orbiter: {}", trimmed.chars().take(42).collect::<String>()),
                "model": "flash",
                "prompt": [{ "text": trimmed }]
            })
            .to_string();
            if let Ok(mut child) = std::process::Command::new("curl")
                .args([
                    "-sS",
                    "-X",
                    "POST",
                    "-H",
                    "Content-Type: application/json",
                    "-H",
                    "Connect-Protocol-Version: 1",
                    "-H",
                    &format!("x-antigravity-csrf-token: {csrf}"),
                    "--data-binary",
                    "@-",
                    &url,
                ])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
            {
                if let Some(mut stdin) = child.stdin.take() {
                    use std::io::Write;
                    let _ = stdin.write_all(body.as_bytes());
                }
                if let Ok(st) = child.wait() {
                    if st.success() {
                        return Ok("dispatched directly to Antigravity ConversationService".into());
                    }
                }
            }
        }
    }

    // Copy to clipboard so it is immediately ready & never lost
    let _ = input::clipboard_set(trimmed);

    // Find running Antigravity window and bring it to front
    let wins = input::list_windows();
    if let Some(agy) = wins
        .iter()
        .filter(|w| {
            let p = w.process.to_ascii_lowercase();
            let t = w.title.to_ascii_lowercase();
            p.contains("antigravity") || t.contains("antigravity")
        })
        .max_by_key(|w| w.width * w.height)
    {
        let _ = input::manage_window(Some(agy.hwnd), None, "focus", None);
        std::thread::sleep(std::time::Duration::from_millis(120));
        // Paste into active Antigravity chat composer and submit
        let _ = input::press_hotkey(&["ctrl".into(), "v".into()]);
        std::thread::sleep(std::time::Duration::from_millis(80));
        let _ = input::press_hotkey(&["enter".into()]);
        return Ok(format!("dispatched to {} ({})", agy.title, agy.process));
    }

    Ok("copied to clipboard (Antigravity window not found)".into())
}

#[cfg(windows)]
const BAR_W: i32 = 660;
#[cfg(windows)]
const BAR_H: i32 = 68;
#[cfg(windows)]
const ID_EDIT: usize = 1001;
#[cfg(windows)]
const ID_BTN_MIC: usize = 1002;
#[cfg(windows)]
const ID_BTN_SEND: usize = 1003;
#[cfg(windows)]
const HOTKEY_ID: i32 = 4201;

#[cfg(windows)]
static EDIT_HWND: AtomicIsize = AtomicIsize::new(0);
#[cfg(windows)]
static MIC_BTN_HWND: AtomicIsize = AtomicIsize::new(0);
#[cfg(windows)]
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
#[cfg(windows)]
static DARK_BRUSH: AtomicIsize = AtomicIsize::new(0);
#[cfg(windows)]
static BAR_VISIBLE: AtomicBool = AtomicBool::new(true);
#[cfg(windows)]
static RECORDING_VOICE: AtomicBool = AtomicBool::new(false);

/// Launches the native floating Skydive-style Voice & Text Command Bar.
/// Toggle anytime with `Ctrl+Shift+Space`. Click `Mic` (or press `Win+H`) for live voice dictation,
/// press `Enter` to dispatch straight to Antigravity, or `Esc` to hide.
#[cfg(windows)]
pub fn run_command_bar(start_voice: bool) -> Result<()> {
    input::init_dpi_awareness();
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let class_name = w!("OrbiterCommandBarV1");
        let _ = RegisterClassW(&WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(bar_wnd_proc),
            hInstance: hinst,
            lpszClassName: class_name,
            ..Default::default()
        });

        let (wx, wy, ww, wh) = input::work_area_rect();
        let x = wx + (ww - BAR_W) / 2;
        let y = wy + (wh / 5).max(80);

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name,
            w!("Orbiter Command Bar"),
            WS_POPUP | WS_VISIBLE,
            x,
            y,
            BAR_W,
            BAR_H,
            HWND::default(),
            None,
            hinst,
            None,
        )?;
        MAIN_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
        let dark_brush = CreateSolidBrush(COLORREF(0x002A170F)); // #0F172A
        DARK_BRUSH.store(dark_brush.0 as isize, Ordering::SeqCst);

        let rgn = CreateRoundRectRgn(0, 0, BAR_W + 1, BAR_H + 1, 18, 18);
        let _ = SetWindowRgn(hwnd, rgn, true);

        let font = CreateFontW(
            20,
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
            w!("Segoe UI"),
        );

        let edit = CreateWindowExW(
            Default::default(),
            w!("EDIT"),
            w!(""),
            WS_CHILD | WS_VISIBLE | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            54,
            20,
            BAR_W - 216,
            28,
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU(ID_EDIT as *mut core::ffi::c_void),
            hinst,
            None,
        )?;
        EDIT_HWND.store(edit.0 as isize, Ordering::SeqCst);
        SendMessageW(edit, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));

        let btn_mic = CreateWindowExW(
            Default::default(),
            w!("BUTTON"),
            w!("Mic"),
            WS_CHILD | WS_VISIBLE,
            BAR_W - 152,
            16,
            64,
            36,
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU(ID_BTN_MIC as *mut core::ffi::c_void),
            hinst,
            None,
        )?;
        MIC_BTN_HWND.store(btn_mic.0 as isize, Ordering::SeqCst);
        SendMessageW(btn_mic, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));

        let btn_send = CreateWindowExW(
            Default::default(),
            w!("BUTTON"),
            w!("Run"),
            WS_CHILD | WS_VISIBLE,
            BAR_W - 80,
            16,
            64,
            36,
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU(ID_BTN_SEND as *mut core::ffi::c_void),
            hinst,
            None,
        )?;
        SendMessageW(btn_send, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));

        // Global hotkey: Ctrl+Shift+Space toggles the command bar from anywhere
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_ID,
            HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0),
            VK_SPACE.0 as u32,
        );

        let _ = ShowWindow(hwnd, SW_SHOW);
        input::force_foreground(hwnd);
        let _ = SetFocus(edit);
        BAR_VISIBLE.store(true, Ordering::SeqCst);

        println!("Orbiter Command Bar running (Ctrl+Shift+Space to toggle, Mic / Win+H for voice, Enter to run, Esc to hide)");

        if start_voice {
            std::thread::sleep(std::time::Duration::from_millis(120));
            trigger_voice_capture();
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            // Handle Enter and Escape even when the child EDIT control has keyboard focus
            if msg.message == WM_KEYDOWN {
                let vk = msg.wParam.0 as u16;
                if vk == VK_RETURN.0 {
                    submit_and_hide();
                    continue;
                } else if vk == VK_ESCAPE.0 {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    BAR_VISIBLE.store(false, Ordering::SeqCst);
                    continue;
                }
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
        let _ = DeleteObject(font);
        let _ = DeleteObject(dark_brush);
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn run_command_bar(_start_voice: bool) -> Result<()> {
    use std::io::{self, Write};
    println!("Orbiter Command Bar (CLI mode) — type an instruction and press Enter (empty to quit):");
    loop {
        print!("orbiter> ");
        let _ = io::stdout().flush();
        let mut line = String::new();
        if io::stdin().read_line(&mut line)? == 0 {
            break;
        }
        let t = line.trim();
        if t.is_empty() {
            break;
        }
        let status = dispatch_instruction(t)?;
        println!("  -> {status}");
    }
    Ok(())
}

#[cfg(windows)]
unsafe fn trigger_voice_capture() {
    let backend = crate::voice::detect_stt_backend();
    if backend == "win-dictation" || backend == "none" {
        let _ = input::press_hotkey(&["win".into(), "h".into()]);
        return;
    }
    if RECORDING_VOICE.swap(true, Ordering::SeqCst) {
        return;
    }
    let mic_ptr = MIC_BTN_HWND.load(Ordering::SeqCst);
    if mic_ptr != 0 {
        let _ = SetWindowTextW(HWND(mic_ptr as *mut core::ffi::c_void), w!("Rec..."));
    }
    std::thread::spawn(move || {
        let transcript = crate::voice::record_mic_wav(10.0, 1200)
            .and_then(|wav| crate::voice::transcribe_wav(&wav));
        unsafe {
            if let Ok(text) = transcript {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    let edit_ptr = EDIT_HWND.load(Ordering::SeqCst);
                    if edit_ptr != 0 {
                        let wide: Vec<u16> = trimmed.encode_utf16().chain(std::iter::once(0)).collect();
                        let _ = SetWindowTextW(
                            HWND(edit_ptr as *mut core::ffi::c_void),
                            windows::core::PCWSTR(wide.as_ptr()),
                        );
                    }
                }
            }
            let mic_ptr = MIC_BTN_HWND.load(Ordering::SeqCst);
            if mic_ptr != 0 {
                let _ = SetWindowTextW(HWND(mic_ptr as *mut core::ffi::c_void), w!("Mic"));
            }
        }
        RECORDING_VOICE.store(false, Ordering::SeqCst);
    });
}

#[cfg(windows)]
unsafe fn submit_and_hide() {
    let edit_ptr = EDIT_HWND.load(Ordering::SeqCst);
    if edit_ptr == 0 {
        return;
    }
    let edit_hwnd = HWND(edit_ptr as *mut core::ffi::c_void);
    let main_hwnd = HWND(MAIN_HWND.load(Ordering::SeqCst) as *mut core::ffi::c_void);
    let len = GetWindowTextLengthW(edit_hwnd);
    let mut buf = vec![0u16; (len + 1).max(1) as usize];
    let copied = GetWindowTextW(edit_hwnd, &mut buf);
    let text = String::from_utf16_lossy(&buf[..copied as usize]);
    let _ = SetWindowTextW(edit_hwnd, w!(""));
    let _ = ShowWindow(main_hwnd, SW_HIDE);
    BAR_VISIBLE.store(false, Ordering::SeqCst);

    if !text.trim().is_empty() {
        let _ = dispatch_instruction(&text);
    }
}

#[cfg(windows)]
unsafe extern "system" fn bar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_HOTKEY if wparam.0 as i32 == HOTKEY_ID => {
            if BAR_VISIBLE.load(Ordering::SeqCst) {
                let _ = ShowWindow(hwnd, SW_HIDE);
                BAR_VISIBLE.store(false, Ordering::SeqCst);
            } else {
                let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_SHOWWINDOW | windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE);
                let _ = ShowWindow(hwnd, SW_SHOW);
                input::force_foreground(hwnd);
                let edit_hwnd = HWND(EDIT_HWND.load(Ordering::SeqCst) as *mut core::ffi::c_void);
                let _ = SetFocus(edit_hwnd);
                BAR_VISIBLE.store(true, Ordering::SeqCst);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            if id == ID_BTN_SEND {
                submit_and_hide();
                return LRESULT(0);
            }
            if id == ID_BTN_MIC {
                let edit_hwnd = HWND(EDIT_HWND.load(Ordering::SeqCst) as *mut core::ffi::c_void);
                let _ = SetFocus(edit_hwnd);
                trigger_voice_capture();
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CTLCOLOREDIT => {
            let hdc = windows::Win32::Graphics::Gdi::HDC(wparam.0 as *mut core::ffi::c_void);
            SetTextColor(hdc, COLORREF(0x00F8FAFC)); // near-white
            SetBkColor(hdc, COLORREF(0x002A170F)); // #0F172A
            LRESULT(DARK_BRUSH.load(Ordering::SeqCst))
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let bg = CreateSolidBrush(COLORREF(0x002A170F));
            let rc = windows::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: BAR_W,
                bottom: BAR_H,
            };
            let _ = FillRect(hdc, &rc, bg);

            // Glowing Rust-orange border
            let pen = CreatePen(PS_SOLID, 2, COLORREF(0x001673F9)); // #F97316 BGR
            let old_pen = SelectObject(hdc, pen);
            let old_brush = SelectObject(hdc, bg);
            let _ = RoundRect(hdc, 1, 1, BAR_W - 1, BAR_H - 1, 18, 18);

            // Orange Orbiter indicator dot on the left
            let dot_brush = CreateSolidBrush(COLORREF(0x001673F9));
            let _ = SelectObject(hdc, dot_brush);
            let _ = windows::Win32::Graphics::Gdi::Ellipse(hdc, 20, 26, 36, 42);

            SetBkMode(hdc, TRANSPARENT);
            let _ = SelectObject(hdc, old_brush);
            let _ = SelectObject(hdc, old_pen);
            let _ = DeleteObject(dot_brush);
            let _ = DeleteObject(pen);
            let _ = DeleteObject(bg);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
