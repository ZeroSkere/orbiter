pub mod policy;

use std::sync::{
    atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering},
    Arc,
};
#[cfg(windows)]
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
use windows::Win32::{
    Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
            KEYEVENTF_KEYUP, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTUP,
            MOUSEINPUT, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_LBUTTON, VK_LCONTROL, VK_LMENU,
            VK_LSHIFT, VK_LWIN, VK_MBUTTON, VK_MENU, VK_RBUTTON, VK_RCONTROL, VK_RMENU, VK_RSHIFT,
            VK_RWIN, VK_SHIFT,
        },
        WindowsAndMessaging::{
            CallNextHookEx, DispatchMessageW, GetMessageW, PostThreadMessageW, SetWindowsHookExW,
            TranslateMessage, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT,
            WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MBUTTONDOWN,
            WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_SYSKEYDOWN,
            WM_XBUTTONDOWN,
        },
    },
};

/// Window within which two distinct Escape presses trigger the emergency kill-switch.
pub const DOUBLE_ESC_WINDOW_MS: u64 = 600;

/// Physical mouse movement (in pixels) while an agent batch is running that triggers
/// immediate Human-Takeover. Small enough to feel instant, large enough to ignore desk jitter.
pub const HUMAN_MOVE_THRESHOLD_PX: i32 = 18;

const TAKEOVER_NONE: u8 = 0;
const TAKEOVER_MOUSE_MOVE: u8 = 1;
const TAKEOVER_MOUSE_CLICK: u8 = 2;
const TAKEOVER_MOUSE_SCROLL: u8 = 3;
const TAKEOVER_KEYBOARD: u8 = 4;

// Global low-level hook state (lock-free atomics for sub-microsecond Windows hook callbacks)
static AGENT_BUSY: AtomicBool = AtomicBool::new(false);
static ABORTED_GLOBAL: AtomicBool = AtomicBool::new(false);
static TAKEOVER_CODE: AtomicU8 = AtomicU8::new(TAKEOVER_NONE);
static PHYS_MOVE_ACCUM: AtomicI32 = AtomicI32::new(0);
static LAST_PHYS_X: AtomicI32 = AtomicI32::new(i32::MIN);
static LAST_PHYS_Y: AtomicI32 = AtomicI32::new(i32::MIN);
#[cfg(windows)]
static HOOK_THREAD_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
#[cfg(windows)]
static LAST_ESC_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
#[cfg(windows)]
static ESC_WAS_DOWN: AtomicBool = AtomicBool::new(false);

/// Returns true if the user has physically intervened (moved mouse, clicked, scrolled, or typed)
/// or triggered the `Esc × 2` kill-switch during the active agent batch.
#[inline]
pub fn is_human_intervening() -> bool {
    ABORTED_GLOBAL.load(Ordering::Relaxed) || TAKEOVER_CODE.load(Ordering::Relaxed) != TAKEOVER_NONE
}

/// Maps internal takeover code to a clear human-readable reason.
pub fn takeover_reason_from_code(code: u8) -> Option<&'static str> {
    match code {
        TAKEOVER_MOUSE_MOVE => Some("physical_mouse_move"),
        TAKEOVER_MOUSE_CLICK => Some("physical_mouse_click"),
        TAKEOVER_MOUSE_SCROLL => Some("physical_mouse_scroll"),
        TAKEOVER_KEYBOARD => Some("physical_keyboard"),
        _ => None,
    }
}

/// Pure helper used by hooks and unit tests to distinguish injected agent events from physical user input.
#[inline]
pub fn is_injected_mouse_flag(flags: u32) -> bool {
    // LLMHF_INJECTED (0x01) | LLMHF_LOWER_IL_INJECTED (0x02)
    (flags & 0x0000_0003) != 0
}

#[inline]
pub fn is_injected_keyboard_flag(flags: u32) -> bool {
    // LLKHF_INJECTED (0x10) | LLKHF_LOWER_IL_INJECTED (0x02)
    (flags & 0x0000_0012) != 0
}

/// RAII guard that marks an agent foreground action batch as active and automatically
/// disarms Human-Takeover tracking when the batch finishes or exits early.
pub struct AgentBatchGuard;

impl Drop for AgentBatchGuard {
    fn drop(&mut self) {
        AGENT_BUSY.store(false, Ordering::SeqCst);
    }
}

/// Hardware-level safety kill-switch + low-level physical Human-Takeover detector.
/// - Pressing `Esc` twice within 600 ms immediately aborts any running batch.
/// - Physically moving the mouse (>=18 px), clicking, scrolling, or typing while an agent batch
///   is active immediately yields control back to the user with zero false positives from
///   Orbiter's own injected `SendInput` events.
#[derive(Clone)]
pub struct KillSwitch {
    aborted: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
}

impl KillSwitch {
    pub fn start() -> Self {
        let aborted = Arc::new(AtomicBool::new(false));
        let running = Arc::new(AtomicBool::new(true));

        #[cfg(windows)]
        {
            let aborted_bg = Arc::clone(&aborted);
            let running_bg = Arc::clone(&running);
            thread::Builder::new()
                .name("orbiter-input-guard".into())
                .spawn(move || {
                    run_windows_input_guard(aborted_bg, running_bg);
                })
                .ok();
        }

        Self { aborted, running }
    }

    pub fn is_aborted(&self) -> bool {
        self.aborted.load(Ordering::SeqCst) || ABORTED_GLOBAL.load(Ordering::SeqCst)
    }

    pub fn reset(&self) {
        self.aborted.store(false, Ordering::SeqCst);
        ABORTED_GLOBAL.store(false, Ordering::SeqCst);
        TAKEOVER_CODE.store(TAKEOVER_NONE, Ordering::SeqCst);
        PHYS_MOVE_ACCUM.store(0, Ordering::SeqCst);
        LAST_PHYS_X.store(i32::MIN, Ordering::SeqCst);
        LAST_PHYS_Y.store(i32::MIN, Ordering::SeqCst);
    }

    /// Marks the start of a foreground agent batch so physical human mouse/keyboard activity
    /// is detected in <1 ms via low-level Windows hooks.
    pub fn begin_agent_batch(&self) -> AgentBatchGuard {
        TAKEOVER_CODE.store(TAKEOVER_NONE, Ordering::SeqCst);
        PHYS_MOVE_ACCUM.store(0, Ordering::SeqCst);
        LAST_PHYS_X.store(i32::MIN, Ordering::SeqCst);
        LAST_PHYS_Y.store(i32::MIN, Ordering::SeqCst);
        AGENT_BUSY.store(true, Ordering::SeqCst);
        AgentBatchGuard
    }

    pub fn takeover_reason(&self) -> Option<&'static str> {
        takeover_reason_from_code(TAKEOVER_CODE.load(Ordering::SeqCst))
    }

    #[allow(dead_code)]
    pub fn trigger(&self) {
        self.aborted.store(true, Ordering::SeqCst);
        ABORTED_GLOBAL.store(true, Ordering::SeqCst);
        release_all_inputs();
    }
}

impl Drop for KillSwitch {
    fn drop(&mut self) {
        if Arc::strong_count(&self.running) == 1 {
            self.running.store(false, Ordering::Relaxed);
            AGENT_BUSY.store(false, Ordering::SeqCst);
            #[cfg(windows)]
            {
                let tid = HOOK_THREAD_ID.load(Ordering::SeqCst);
                if tid != 0 {
                    unsafe {
                        let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                    }
                }
            }
        }
    }
}

#[cfg(windows)]
fn run_windows_input_guard(aborted: Arc<AtomicBool>, running: Arc<AtomicBool>) {
    unsafe {
        let tid = windows::Win32::System::Threading::GetCurrentThreadId();
        HOOK_THREAD_ID.store(tid, Ordering::SeqCst);
        let hmod: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();

        let kb_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), hmod, 0).ok();
        let ms_hook = SetWindowsHookExW(WH_MOUSE_LL, Some(ll_mouse_proc), hmod, 0).ok();

        if kb_hook.is_some() || ms_hook.is_some() {
            let mut msg = MSG::default();
            while running.load(Ordering::Relaxed)
                && GetMessageW(&mut msg, windows::Win32::Foundation::HWND::default(), 0, 0)
                    .as_bool()
            {
                if ABORTED_GLOBAL.load(Ordering::Relaxed) {
                    aborted.store(true, Ordering::SeqCst);
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if let Some(h) = kb_hook {
                let _ = UnhookWindowsHookEx(h);
            }
            if let Some(h) = ms_hook {
                let _ = UnhookWindowsHookEx(h);
            }
            HOOK_THREAD_ID.store(0, Ordering::SeqCst);
            return;
        }
    }

    // Fallback polling loop if hooks could not be installed
    let mut was_down = false;
    let mut last_press: Option<Instant> = None;
    while running.load(Ordering::Relaxed) {
        let is_down = unsafe { (GetAsyncKeyState(VK_ESCAPE.0 as i32) as u16 & 0x8000) != 0 };
        if is_down && !was_down {
            let now = Instant::now();
            if detect_double_tap(last_press, now, DOUBLE_ESC_WINDOW_MS) {
                aborted.store(true, Ordering::SeqCst);
                ABORTED_GLOBAL.store(true, Ordering::SeqCst);
                release_all_inputs();
                last_press = None;
            } else {
                last_press = Some(now);
            }
        }
        was_down = is_down;
        thread::sleep(Duration::from_millis(18));
    }
}

#[cfg(windows)]
unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let msg = wparam.0 as u32;
        let is_keydown = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_injected = is_injected_keyboard_flag(info.flags.0);

        if !is_injected {
            if info.vkCode == VK_ESCAPE.0 as u32 {
                if is_keydown {
                    if !ESC_WAS_DOWN.swap(true, Ordering::Relaxed) {
                        let now_ms = info.time as u64;
                        let prev_ms = LAST_ESC_MS.swap(now_ms, Ordering::SeqCst);
                        if prev_ms != 0 && now_ms.saturating_sub(prev_ms) <= DOUBLE_ESC_WINDOW_MS {
                            ABORTED_GLOBAL.store(true, Ordering::SeqCst);
                            LAST_ESC_MS.store(0, Ordering::SeqCst);
                            // Release only actually held keys on a background thread (never inside LL hook)
                            thread::spawn(release_all_inputs);
                        }
                    }
                } else {
                    ESC_WAS_DOWN.store(false, Ordering::Relaxed);
                }
            } else if is_keydown && AGENT_BUSY.load(Ordering::Relaxed) {
                let _ = TAKEOVER_CODE.compare_exchange(
                    TAKEOVER_NONE,
                    TAKEOVER_KEYBOARD,
                    Ordering::SeqCst,
                    Ordering::Relaxed,
                );
            }
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

#[cfg(windows)]
unsafe extern "system" fn ll_mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && AGENT_BUSY.load(Ordering::Relaxed) {
        let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        if !is_injected_mouse_flag(info.flags) {
            let msg = wparam.0 as u32;
            match msg {
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => {
                    let _ = TAKEOVER_CODE.compare_exchange(
                        TAKEOVER_NONE,
                        TAKEOVER_MOUSE_CLICK,
                        Ordering::SeqCst,
                        Ordering::Relaxed,
                    );
                }
                WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                    let _ = TAKEOVER_CODE.compare_exchange(
                        TAKEOVER_NONE,
                        TAKEOVER_MOUSE_SCROLL,
                        Ordering::SeqCst,
                        Ordering::Relaxed,
                    );
                }
                WM_MOUSEMOVE => {
                    let x = info.pt.x;
                    let y = info.pt.y;
                    let px = LAST_PHYS_X.swap(x, Ordering::Relaxed);
                    let py = LAST_PHYS_Y.swap(y, Ordering::Relaxed);
                    if px != i32::MIN && py != i32::MIN {
                        let step = (x - px).abs() + (y - py).abs();
                        // Ignore impossible teleports (>500px single sample) and tiny 1px noise
                        if step > 0 && step < 500 {
                            let total = PHYS_MOVE_ACCUM.fetch_add(step, Ordering::Relaxed) + step;
                            if total >= HUMAN_MOVE_THRESHOLD_PX {
                                let _ = TAKEOVER_CODE.compare_exchange(
                                    TAKEOVER_NONE,
                                    TAKEOVER_MOUSE_MOVE,
                                    Ordering::SeqCst,
                                    Ordering::Relaxed,
                                );
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

pub fn detect_double_tap(previous: Option<Instant>, now: Instant, window_ms: u64) -> bool {
    match previous {
        Some(prev) => now.saturating_duration_since(prev) <= Duration::from_millis(window_ms),
        None => false,
    }
}

/// Releases ONLY modifier keys and mouse buttons that are currently pressed down.
/// Never sends phantom `MOUSEEVENTF_RIGHTUP` when the right button is not held
/// (sending an unheld `RIGHTUP` triggers Windows/Chrome context menus!).
#[cfg(windows)]
pub fn release_all_inputs() {
    let keys: [VIRTUAL_KEY; 11] = [
        VK_SHIFT,
        VK_LSHIFT,
        VK_RSHIFT,
        VK_CONTROL,
        VK_LCONTROL,
        VK_RCONTROL,
        VK_MENU,
        VK_LMENU,
        VK_RMENU,
        VK_LWIN,
        VK_RWIN,
    ];

    let mut inputs: Vec<INPUT> = Vec::new();
    for vk in keys {
        let is_down = unsafe { (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0 };
        if is_down {
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
        }
    }

    let mouse_buttons = [
        (VK_LBUTTON, MOUSEEVENTF_LEFTUP),
        (VK_RBUTTON, MOUSEEVENTF_RIGHTUP),
        (VK_MBUTTON, MOUSEEVENTF_MIDDLEUP),
    ];
    for (vk, up_flag) in mouse_buttons {
        let is_down = unsafe { (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0 };
        if is_down {
            inputs.push(INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: 0,
                        dwFlags: up_flag,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
        }
    }

    if !inputs.is_empty() {
        unsafe {
            SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

#[cfg(not(windows))]
pub fn release_all_inputs() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_tap_triggers_within_window() {
        let t0 = Instant::now();
        let t1 = t0 + Duration::from_millis(250);
        assert!(detect_double_tap(Some(t0), t1, DOUBLE_ESC_WINDOW_MS));
    }

    #[test]
    fn double_tap_ignores_slow_presses() {
        let t0 = Instant::now();
        let t1 = t0 + Duration::from_millis(DOUBLE_ESC_WINDOW_MS + 100);
        assert!(!detect_double_tap(Some(t0), t1, DOUBLE_ESC_WINDOW_MS));
        assert!(!detect_double_tap(None, t0, DOUBLE_ESC_WINDOW_MS));
    }

    #[test]
    fn distinguishes_injected_vs_physical_flags() {
        assert!(!is_injected_mouse_flag(0));
        assert!(is_injected_mouse_flag(0x01));
        assert!(is_injected_mouse_flag(0x02));
        assert!(!is_injected_keyboard_flag(0));
        assert!(is_injected_keyboard_flag(0x10));
        assert!(is_injected_keyboard_flag(0x02));
        assert_eq!(takeover_reason_from_code(TAKEOVER_NONE), None);
        assert_eq!(
            takeover_reason_from_code(TAKEOVER_MOUSE_MOVE),
            Some("physical_mouse_move")
        );
        assert_eq!(
            takeover_reason_from_code(TAKEOVER_KEYBOARD),
            Some("physical_keyboard")
        );
    }
}
