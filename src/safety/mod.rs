pub mod policy;

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
#[cfg(windows)]
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
    KEYEVENTF_KEYUP, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTUP, MOUSEINPUT,
    VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU,
    VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
};

/// Window within which two distinct Escape presses trigger the emergency kill-switch.
pub const DOUBLE_ESC_WINDOW_MS: u64 = 600;

/// Hardware-level safety kill-switch: pressing `Esc` twice within 600 ms
/// immediately aborts any running action batch and releases held inputs.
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
                .name("orbiter-killswitch".into())
                .spawn(move || {
                    let mut was_down = false;
                    let mut last_press: Option<Instant> = None;

                    while running_bg.load(Ordering::Relaxed) {
                        let is_down = unsafe { (GetAsyncKeyState(VK_ESCAPE.0 as i32) as u16 & 0x8000) != 0 };
                        if is_down && !was_down {
                            let now = Instant::now();
                            if detect_double_tap(last_press, now, DOUBLE_ESC_WINDOW_MS) {
                                aborted_bg.store(true, Ordering::SeqCst);
                                release_all_inputs();
                                last_press = None;
                            } else {
                                last_press = Some(now);
                            }
                        }
                        was_down = is_down;
                        thread::sleep(Duration::from_millis(18));
                    }
                })
                .ok();
        }

        Self { aborted, running }
    }

    pub fn is_aborted(&self) -> bool {
        self.aborted.load(Ordering::SeqCst)
    }

    pub fn reset(&self) {
        self.aborted.store(false, Ordering::SeqCst);
    }

    #[allow(dead_code)]
    pub fn trigger(&self) {
        self.aborted.store(true, Ordering::SeqCst);
        release_all_inputs();
    }
}

impl Drop for KillSwitch {
    fn drop(&mut self) {
        // Only stop background thread when last clone drops
        if Arc::strong_count(&self.running) == 1 {
            self.running.store(false, Ordering::Relaxed);
        }
    }
}

pub fn detect_double_tap(previous: Option<Instant>, now: Instant, window_ms: u64) -> bool {
    match previous {
        Some(prev) => now.saturating_duration_since(prev) <= Duration::from_millis(window_ms),
        None => false,
    }
}

/// Releases all modifier keys and mouse buttons so an aborted batch never leaves stuck keys.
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

    let mut inputs: Vec<INPUT> = Vec::with_capacity(keys.len() + 3);
    for vk in keys {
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

    for flags in [MOUSEEVENTF_LEFTUP, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_MIDDLEUP] {
        inputs.push(INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        });
    }

    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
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
}
