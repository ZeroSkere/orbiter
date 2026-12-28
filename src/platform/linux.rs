use crate::capture::RawFrame;
use crate::input::{MouseButton, SplitViewOutcome, WindowInfo};
use crate::platform::decode_ppm_p6;
use anyhow::{anyhow, Result};
use std::io::Write;
use std::process::{Command, Stdio};

pub fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}

pub fn primary_screen_size() -> (u32, u32) {
    if let Ok(out) = Command::new("xdpyinfo").output() {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if let Some(rest) = line.trim().strip_prefix("dimensions:") {
                if let Some(dim) = rest.split_whitespace().next() {
                    let parts: Vec<u32> = dim.split('x').filter_map(|p| p.parse().ok()).collect();
                    if parts.len() == 2 {
                        return (parts[0], parts[1]);
                    }
                }
            }
        }
    }
    (1920, 1080)
}

pub fn grab_screen() -> Result<RawFrame> {
    if is_wayland() {
        let out = Command::new("grim").args(["-t", "ppm", "-"]).output()?;
        if out.status.success() {
            let (w, h, rgb) = decode_ppm_p6(&out.stdout)?;
            return Ok(RawFrame {
                width: w,
                height: h,
                rgb,
                backend: "linux-grim-wayland",
            });
        }
        return Err(anyhow!(
            "Wayland capture failed — install 'grim' (e.g. sudo apt install grim)"
        ));
    }

    // X11: try ImageMagick `import` to stdout PPM
    if let Ok(out) = Command::new("import")
        .args(["-window", "root", "ppm:-"])
        .output()
    {
        if out.status.success() {
            let (w, h, rgb) = decode_ppm_p6(&out.stdout)?;
            return Ok(RawFrame {
                width: w,
                height: h,
                rgb,
                backend: "linux-x11-import",
            });
        }
    }

    Err(anyhow!(
        "Linux capture requires 'grim' (Wayland) or 'import' (X11 ImageMagick)"
    ))
}

pub fn clipboard_get() -> Result<String> {
    let out = if is_wayland() {
        Command::new("wl-paste").arg("--no-newline").output()?
    } else {
        Command::new("xclip").args(["-o", "-selection", "clipboard"]).output()?
    };
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

pub fn clipboard_set(text: &str) -> Result<()> {
    let mut child = if is_wayland() {
        Command::new("wl-copy").stdin(Stdio::piped()).spawn()?
    } else {
        Command::new("xclip")
            .args(["-i", "-selection", "clipboard"])
            .stdin(Stdio::piped())
            .spawn()?
    };
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes())?;
    }
    let _ = child.wait()?;
    Ok(())
}

pub fn mouse_move(x: i32, y: i32) -> Result<()> {
    if is_wayland() {
        let _ = Command::new("ydotool")
            .args(["mousemove", "--absolute", "-x", &x.to_string(), "-y", &y.to_string()])
            .status()?;
    } else {
        let _ = Command::new("xdotool")
            .args(["mousemove", "--sync", &x.to_string(), &y.to_string()])
            .status()?;
    }
    Ok(())
}

pub fn mouse_click(x: i32, y: i32, button: MouseButton, clicks: u32) -> Result<()> {
    mouse_move(x, y)?;
    let btn = match button {
        MouseButton::Left => "1",
        MouseButton::Middle => "2",
        MouseButton::Right => "3",
    };
    if is_wayland() {
        let code = match button {
            MouseButton::Left => "0xC0",
            MouseButton::Right => "0xC1",
            MouseButton::Middle => "0xC2",
        };
        for _ in 0..clicks.max(1) {
            let _ = Command::new("ydotool").args(["click", code]).status()?;
        }
    } else {
        let _ = Command::new("xdotool")
            .args(["click", "--repeat", &clicks.max(1).to_string(), btn])
            .status()?;
    }
    Ok(())
}

pub fn mouse_scroll(dy: i32) -> Result<()> {
    let btn = if dy >= 0 { "4" } else { "5" };
    let count = dy.unsigned_abs().max(1).to_string();
    if !is_wayland() {
        let _ = Command::new("xdotool")
            .args(["click", "--repeat", &count, btn])
            .status()?;
    }
    Ok(())
}

pub fn type_text(text: &str) -> Result<()> {
    if is_wayland() {
        let _ = Command::new("wtype").arg(text).status()?;
    } else {
        let _ = Command::new("xdotool")
            .args(["type", "--delay", "0", "--clearmodifiers", text])
            .status()?;
    }
    Ok(())
}

pub fn press_hotkey(keys: &[String]) -> Result<()> {
    let mapped: Vec<String> = keys
        .iter()
        .map(|k| match k.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => "ctrl".into(),
            "alt" => "alt".into(),
            "shift" => "shift".into(),
            "win" | "super" | "meta" => "super".into(),
            "enter" | "return" => "Return".into(),
            "esc" | "escape" => "Escape".into(),
            "tab" => "Tab".into(),
            "backspace" => "BackSpace".into(),
            other => other.to_string(),
        })
        .collect();
    if !is_wayland() {
        let _ = Command::new("xdotool")
            .args(["key", "--clearmodifiers", &mapped.join("+")])
            .status()?;
    }
    Ok(())
}

pub fn list_windows() -> Vec<WindowInfo> {
    let Ok(out) = Command::new("wmctrl").args(["-l", "-G", "-p"]).output() else {
        return Vec::new();
    };
    let mut wins = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 9 {
            let hwnd = isize::from_str_radix(cols[0].trim_start_matches("0x"), 16).unwrap_or(0);
            let pid = cols[2].parse().unwrap_or(0);
            let x = cols[3].parse().unwrap_or(0);
            let y = cols[4].parse().unwrap_or(0);
            let width = cols[5].parse().unwrap_or(0);
            let height = cols[6].parse().unwrap_or(0);
            let title = cols[8..].join(" ");
            wins.push(WindowInfo {
                hwnd,
                title,
                process: format!("pid:{pid}"),
                pid,
                x,
                y,
                width,
                height,
                is_foreground: false,
                is_minimized: false,
                is_elevated: false,
            });
        }
    }
    wins
}

pub fn split_view(
    target_query: Option<&str>,
    chat_query: Option<&str>,
    target_side: &str,
    target_ratio: f64,
) -> Result<SplitViewOutcome> {
    let (sw, sh) = primary_screen_size();
    let ratio = target_ratio.clamp(0.35, 0.80);
    let tw = ((sw as f64) * ratio).round() as i32;
    let cw = (sw as i32) - tw;
    let (t_rect, c_rect) = if target_side.eq_ignore_ascii_case("left") {
        ([0, 0, tw, sh as i32], [tw, 0, cw, sh as i32])
    } else {
        ([cw, 0, tw, sh as i32], [0, 0, cw, sh as i32])
    };
    let wins = list_windows();
    let q = target_query.unwrap_or("").to_ascii_lowercase();
    let target = wins
        .iter()
        .find(|w| w.title.to_ascii_lowercase().contains(&q))
        .cloned()
        .ok_or_else(|| anyhow!("no Linux window matching '{q}' (requires wmctrl)"))?;
    let cq = chat_query.unwrap_or("Antigravity").to_ascii_lowercase();
    let chat = wins
        .iter()
        .find(|w| w.title.to_ascii_lowercase().contains(&cq))
        .cloned();

    if let Some(ref c) = chat {
        let _ = Command::new("wmctrl")
            .args([
                "-i",
                "-r",
                &format!("0x{:x}", c.hwnd),
                "-e",
                &format!("0,{},{},{},{}", c_rect[0], c_rect[1], c_rect[2], c_rect[3]),
            ])
            .status();
    }
    let _ = Command::new("wmctrl")
        .args([
            "-i",
            "-r",
            &format!("0x{:x}", target.hwnd),
            "-e",
            &format!("0,{},{},{},{}", t_rect[0], t_rect[1], t_rect[2], t_rect[3]),
        ])
        .status();
    let _ = Command::new("wmctrl")
        .args(["-i", "-a", &format!("0x{:x}", target.hwnd)])
        .status();

    Ok(SplitViewOutcome {
        target,
        chat,
        target_rect: t_rect,
        chat_rect: c_rect,
        border_rect: t_rect,
        split_succeeded: true,
        layout: "split".into(),
        chat_snapshot: None,
    })
}

/// Checks which Linux desktop automation tools are installed for `orbiter doctor`.
pub fn doctor_summary() -> String {
    let session = if is_wayland() { "wayland" } else { "x11" };
    let has = |bin: &str| {
        Command::new("which")
            .arg(bin)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    };
    if is_wayland() {
        format!(
            "session={session} grim={} ydotool={} wtype={} wl-copy={}",
            has("grim"),
            has("ydotool"),
            has("wtype"),
            has("wl-copy")
        )
    } else {
        format!(
            "session={session} import={} xdotool={} wmctrl={} xclip={}",
            has("import"),
            has("xdotool"),
            has("wmctrl"),
            has("xclip")
        )
    }
}
