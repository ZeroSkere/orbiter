use crate::capture::RawFrame;
use crate::input::{MouseButton, SplitViewOutcome, WindowInfo};
use anyhow::{anyhow, Result};
use std::io::Write;
use std::process::{Command, Stdio};

pub fn primary_screen_size() -> (u32, u32) {
    let out = Command::new("osascript")
        .args(["-e", "tell application \"Finder\" to get bounds of window of desktop"])
        .output();
    if let Ok(o) = out {
        let s = String::from_utf8_lossy(&o.stdout);
        let nums: Vec<u32> = s
            .split(',')
            .filter_map(|p| p.trim().parse::<u32>().ok())
            .collect();
        if nums.len() == 4 && nums[2] > 0 && nums[3] > 0 {
            return (nums[2], nums[3]);
        }
    }
    (1440, 900)
}

pub fn grab_screen() -> Result<RawFrame> {
    let nonce = crate::elevate::csprng_hex_token();
    let tmp = std::env::temp_dir().join(format!("orbiter-cap-{}-{}.bmp", std::process::id(), &nonce[..16]));
    let status = Command::new("screencapture")
        .args(["-x", "-t", "bmp", &tmp.to_string_lossy()])
        .status()?;
    if !status.success() {
        return Err(anyhow!(
            "macOS screencapture failed — grant Screen Recording permission in System Settings > Privacy & Security > Screen Recording"
        ));
    }
    let data = std::fs::read(&tmp)?;
    let _ = std::fs::remove_file(&tmp);
    let (w, h, rgb) = decode_bmp_rgb24(&data)?;
    Ok(RawFrame {
        width: w,
        height: h,
        rgb,
        backend: "macos-screencapture",
    })
}

fn decode_bmp_rgb24(data: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
    if data.len() < 54 || &data[0..2] != b"BM" {
        return Err(anyhow!("invalid BMP from screencapture"));
    }
    let offset = u32::from_le_bytes(data[10..14].try_into()?) as usize;
    let w = i32::from_le_bytes(data[18..22].try_into()?).unsigned_abs();
    let h_signed = i32::from_le_bytes(data[22..26].try_into()?);
    let top_down = h_signed < 0;
    let h = h_signed.unsigned_abs();
    let bpp = u16::from_le_bytes(data[28..30].try_into()?) as usize;
    let bytes_per_px = bpp / 8;
    if bytes_per_px < 3 {
        return Err(anyhow!("unsupported BMP bit depth: {bpp}"));
    }
    let stride = ((w as usize * bytes_per_px) + 3) & !3;
    let mut rgb = vec![0u8; (w as usize) * (h as usize) * 3];
    for row in 0..(h as usize) {
        let src_row = if top_down { row } else { (h as usize) - 1 - row };
        let src_start = offset + src_row * stride;
        let dst_start = row * (w as usize) * 3;
        for col in 0..(w as usize) {
            let sp = src_start + col * bytes_per_px;
            let dp = dst_start + col * 3;
            if sp + 2 < data.len() {
                rgb[dp] = data[sp + 2];
                rgb[dp + 1] = data[sp + 1];
                rgb[dp + 2] = data[sp];
            }
        }
    }
    Ok((w, h, rgb))
}

pub fn clipboard_get() -> Result<String> {
    let out = Command::new("pbpaste").output()?;
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

pub fn clipboard_set(text: &str) -> Result<()> {
    let mut child = Command::new("pbcopy").stdin(Stdio::piped()).spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes())?;
    }
    let _ = child.wait()?;
    Ok(())
}

pub fn mouse_move(x: i32, y: i32) -> Result<()> {
    let script = format!(
        "ObjC.import('CoreGraphics'); var e = $.CGEventCreateMouseEvent(null, $.kCGEventMouseMoved, $.CGPointMake({x}, {y}), 0); $.CGEventPost($.kCGHIDEventTap, e);"
    );
    let st = Command::new("osascript").args(["-l", "JavaScript", "-e", &script]).status()?;
    if !st.success() {
        return Err(anyhow!("macOS mouse_move failed — grant Accessibility permission"));
    }
    Ok(())
}

pub fn mouse_click(x: i32, y: i32, button: MouseButton, clicks: u32) -> Result<()> {
    let (down, up, btn_id) = match button {
        MouseButton::Left => ("kCGEventLeftMouseDown", "kCGEventLeftMouseUp", 0),
        MouseButton::Right => ("kCGEventRightMouseDown", "kCGEventRightMouseUp", 1),
        MouseButton::Middle => ("kCGEventOtherMouseDown", "kCGEventOtherMouseUp", 2),
    };
    let script = format!(
        "ObjC.import('CoreGraphics'); \
         var pt = $.CGPointMake({x}, {y}); \
         for (var i = 1; i <= {clicks}; i++) {{ \
           var d = $.CGEventCreateMouseEvent(null, $.{down}, pt, {btn_id}); \
           $.CGEventSetIntegerValueField(d, $.kCGMouseEventClickState, i); \
           $.CGEventPost($.kCGHIDEventTap, d); \
           var u = $.CGEventCreateMouseEvent(null, $.{up}, pt, {btn_id}); \
           $.CGEventSetIntegerValueField(u, $.kCGMouseEventClickState, i); \
           $.CGEventPost($.kCGHIDEventTap, u); \
         }}"
    );
    let st = Command::new("osascript").args(["-l", "JavaScript", "-e", &script]).status()?;
    if !st.success() {
        return Err(anyhow!("macOS mouse_click failed — grant Accessibility permission"));
    }
    Ok(())
}

pub fn mouse_scroll(dx: i32, dy: i32) -> Result<()> {
    let script = format!(
        "ObjC.import('CoreGraphics'); var e = $.CGEventCreateScrollWheelEvent(null, $.kCGScrollEventUnitLine, 2, {dy}, {dx}); $.CGEventPost($.kCGHIDEventTap, e);"
    );
    let _ = Command::new("osascript").args(["-l", "JavaScript", "-e", &script]).status()?;
    Ok(())
}

pub fn type_text(text: &str) -> Result<()> {
    // Pass text via osascript argv (`on run argv`) — zero AppleScript string interpolation / injection!
    let script = "on run argv\ntell application \"System Events\" to keystroke (item 1 of argv)\nend run";
    let st = Command::new("osascript")
        .args(["-e", script, "--", text])
        .status()?;
    if !st.success() {
        return Err(anyhow!("macOS type_text failed — grant Accessibility permission"));
    }
    Ok(())
}

pub fn press_hotkey(keys: &[String]) -> Result<()> {
    let mut mods = Vec::new();
    let mut main_key = String::new();
    for k in keys {
        match k.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods.push("control down"),
            "cmd" | "command" | "win" | "meta" => mods.push("command down"),
            "alt" | "option" => mods.push("option down"),
            "shift" => mods.push("shift down"),
            other => main_key = other.to_string(),
        }
    }
    let using_clause = if mods.is_empty() {
        String::new()
    } else {
        format!(" using {{{}}}", mods.join(", "))
    };
    let (script, extra_arg): (String, Option<&str>) = match main_key.as_str() {
        "enter" | "return" => (format!("tell application \"System Events\" to key code 36{using_clause}"), None),
        "esc" | "escape" => (format!("tell application \"System Events\" to key code 53{using_clause}"), None),
        "tab" => (format!("tell application \"System Events\" to key code 48{using_clause}"), None),
        "backspace" => (format!("tell application \"System Events\" to key code 51{using_clause}"), None),
        other => (
            format!("on run argv\ntell application \"System Events\" to keystroke (item 1 of argv){using_clause}\nend run"),
            Some(other),
        ),
    };
    let mut cmd = Command::new("osascript");
    cmd.args(["-e", &script]);
    if let Some(a) = extra_arg {
        cmd.args(["--", a]);
    }
    let _ = cmd.status()?;
    Ok(())
}

pub fn list_windows() -> Vec<WindowInfo> {
    let script = r#"
        tell application "System Events"
            set out to ""
            set fgName to name of first application process whose frontmost is true
            repeat with p in (application processes whose visible is true)
                set pname to name of p
                set pidVal to unix id of p
                try
                    repeat with w in windows of p
                        set wname to name of w
                        set {wx, wy} to position of w
                        set {ww, wh} to size of w
                        set isFg to (pname is fgName)
                        set out to out & pidVal & "|" & pname & "|" & wname & "|" & wx & "|" & wy & "|" & ww & "|" & wh & "|" & isFg & linefeed
                    end repeat
                end try
            end repeat
            return out
        end tell
    "#;
    let Ok(out) = Command::new("osascript").args(["-e", script]).output() else {
        return Vec::new();
    };
    let mut wins = Vec::new();
    for (idx, line) in String::from_utf8_lossy(&out.stdout).lines().enumerate() {
        let parts: Vec<&str> = line.split('|').collect();
        if parts.len() >= 8 {
            wins.push(WindowInfo {
                hwnd: (idx + 1) as isize,
                pid: parts[0].parse().unwrap_or(0),
                process: parts[1].to_string(),
                title: parts[2].to_string(),
                x: parts[3].parse().unwrap_or(0),
                y: parts[4].parse().unwrap_or(0),
                width: parts[5].parse().unwrap_or(800),
                height: parts[6].parse().unwrap_or(600),
                is_foreground: parts[7].trim() == "true",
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
        ([0, 25, tw, (sh as i32) - 25], [tw, 25, cw, (sh as i32) - 25])
    } else {
        ([cw, 25, tw, (sh as i32) - 25], [0, 25, cw, (sh as i32) - 25])
    };
    let wins = list_windows();
    let q = target_query.unwrap_or("").to_ascii_lowercase();
    let target = wins
        .iter()
        .find(|w| w.process.to_ascii_lowercase().contains(&q) || w.title.to_ascii_lowercase().contains(&q))
        .cloned()
        .ok_or_else(|| anyhow!("no macOS window matching '{q}'"))?;
    let cq = chat_query.unwrap_or("Antigravity").to_ascii_lowercase();
    let chat = wins
        .iter()
        .find(|w| w.process.to_ascii_lowercase().contains(&cq) || w.title.to_ascii_lowercase().contains(&cq))
        .cloned();

    let script = format!(
        "on run argv\n\
         set chatProc to item 1 of argv\n\
         set targetProc to item 2 of argv\n\
         tell application \"System Events\"\n\
           try\n\
             tell process chatProc to set {{position of window 1, size of window 1}} to {{{{{}, {}}}, {{{}, {}}}}}\n\
           end try\n\
           tell process targetProc\n\
             set frontmost to true\n\
             try\n\
               set position of window 1 to {{{}, {}}}\n\
               set size of window 1 to {{{}, {}}}\n\
             end try\n\
           end tell\n\
         end tell\n\
         end run",
        c_rect[0], c_rect[1], c_rect[2], c_rect[3],
        t_rect[0], t_rect[1], t_rect[2], t_rect[3]
    );
    let chat_name = chat.as_ref().map(|c| c.process.as_str()).unwrap_or("Antigravity");
    let _ = Command::new("osascript")
        .args(["-e", &script, "--", chat_name, &target.process])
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

/// Scans interactive Accessibility (AXUIElement) controls of the frontmost macOS app,
/// strictly redacting `AXSecureTextField` (password fields).
pub fn ax_ui_map() -> Vec<String> {
    let script = r#"
        tell application "System Events"
            set p to first application process whose frontmost is true
            set out to ""
            try
                repeat with el in entire contents of window 1 of p
                    set r to role of el
                    if r is in {"AXButton", "AXTextField", "AXCheckBox", "AXPopUpButton", "AXMenuItem", "AXLink", "AXSecureTextField"} then
                        set nm to ""
                        if r is "AXSecureTextField" then
                            set nm to "[password]"
                        else
                            try
                                set nm to title of el
                            end try
                            if nm is "" then
                                try
                                    set nm to description of el
                                end try
                            end if
                        end if
                        set {ex, ey} to position of el
                        set out to out & r & "|" & nm & "|" & ex & "|" & ey & linefeed
                    end if
                end repeat
            end try
            return out
        end tell
    "#;
    let Ok(out) = Command::new("osascript").args(["-e", script]).output() else {
        return Vec::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .take(80)
        .map(String::from)
        .collect()
}
