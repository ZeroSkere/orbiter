use crate::input::{self, MouseButton, WindowInfo, WindowSnapshot};
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use std::os::windows::io::FromRawHandle;

#[cfg(windows)]
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ACCESS_DENIED, ERROR_PIPE_CONNECTED, HANDLE, HWND, INVALID_HANDLE_VALUE,
        },
        Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY},
        Storage::FileSystem::PIPE_ACCESS_DUPLEX,
        System::{
            Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT},
            Threading::{
                GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
        UI::{
            Shell::ShellExecuteW,
            WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL},
        },
    },
};

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Returns `true` if the current Orbiter process is already running with Administrator elevation.
#[cfg(windows)]
pub fn is_current_process_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elev = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elev as *mut TOKEN_ELEVATION as *mut core::ffi::c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elev.TokenIsElevated != 0
    }
}

#[cfg(not(windows))]
pub fn is_current_process_elevated() -> bool {
    false
}

/// Returns `true` if the target PID is running with Administrator elevation (or higher integrity
/// than this process, causing Windows UIPI to block non-elevated `SendInput` / `SetWindowPos`).
#[cfg(windows)]
pub fn is_pid_elevated(pid: u32) -> bool {
    if pid == 0 || pid == std::process::id() {
        return is_current_process_elevated();
    }
    unsafe {
        let proc = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(h) => h,
            Err(e) => {
                // Access denied from a non-elevated process typically means elevated/protected target
                return e.code() == ERROR_ACCESS_DENIED.to_hresult();
            }
        };
        let mut token = HANDLE::default();
        let token_res = OpenProcessToken(proc, TOKEN_QUERY, &mut token);
        let _ = CloseHandle(proc);
        match token_res {
            Ok(()) => {
                let mut elev = TOKEN_ELEVATION::default();
                let mut ret_len = 0u32;
                let ok = GetTokenInformation(
                    token,
                    TokenElevation,
                    Some(&mut elev as *mut TOKEN_ELEVATION as *mut core::ffi::c_void),
                    std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                    &mut ret_len,
                )
                .is_ok();
                let _ = CloseHandle(token);
                ok && elev.TokenIsElevated != 0
            }
            Err(e) => e.code() == ERROR_ACCESS_DENIED.to_hresult(),
        }
    }
}

#[cfg(not(windows))]
pub fn is_pid_elevated(_pid: u32) -> bool {
    false
}

/// Launch an executable via Windows UAC (`ShellExecuteW` with `"runas"` verb).
/// Shows the standard Windows UAC consent prompt to the user.
#[cfg(windows)]
pub fn launch_elevated_via_uac(command: &str, args: &[String]) -> Result<()> {
    let verb = to_wide("runas");
    let file = to_wide(command);
    let params_str = args
        .iter()
        .map(|a| {
            if a.contains(' ') {
                format!("\"{}\"", a.replace('"', "\\\""))
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let params = to_wide(&params_str);
    let rc = unsafe {
        ShellExecuteW(
            HWND::default(),
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            if params_str.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(params.as_ptr())
            },
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = rc.0 as isize;
    if code <= 32 {
        return Err(anyhow!(
            "UAC elevation declined or failed while launching '{command}' (ShellExecuteW code {code})"
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn launch_elevated_via_uac(_command: &str, _args: &[String]) -> Result<()> {
    Err(anyhow!("UAC elevation is only supported on Windows"))
}

struct PipeConn {
    reader: BufReader<File>,
    writer: BufWriter<File>,
}

/// Persistent bridge from the non-elevated MCP server to an on-demand UAC-elevated
/// `orbiter.exe helper` process over a private local Named Pipe.
pub struct ElevatedBridge {
    conn: Option<PipeConn>,
}

impl ElevatedBridge {
    pub fn new() -> Self {
        Self { conn: None }
    }

    pub fn is_active(&self) -> bool {
        self.conn.is_some()
    }

    pub fn disconnect(&mut self) {
        if let Some(mut c) = self.conn.take() {
            let _ = writeln!(c.writer, "{{\"op\":\"shutdown\"}}");
            let _ = c.writer.flush();
        }
    }

    /// Ensures the elevated helper is running and connected.
    /// If not yet running, prompts the user ONCE via standard Windows UAC (`runas`).
    #[cfg(windows)]
    pub fn ensure_connected(&mut self) -> Result<()> {
        if is_current_process_elevated() {
            return Ok(());
        }
        if self.conn.is_some() {
            if self.call(json!({ "op": "ping" })).is_ok() {
                return Ok(());
            }
            self.conn = None;
        }

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pipe_name = format!(r"\\.\pipe\orbiter-uac-{}-{nanos}", std::process::id());
        let pipe_w = to_wide(&pipe_name);

        let raw_handle = unsafe {
            CreateNamedPipeW(
                PCWSTR(pipe_w.as_ptr()),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                65536,
                65536,
                0,
                None,
            )
        };
        if raw_handle == INVALID_HANDLE_VALUE || raw_handle.is_invalid() {
            return Err(anyhow!("CreateNamedPipeW failed for elevated helper"));
        }

        let exe = std::env::current_exe()?;
        let exe_str = exe.to_string_lossy().to_string();
        let verb = to_wide("runas");
        let file_w = to_wide(&exe_str);
        let args_str = format!("helper --pipe \"{pipe_name}\"");
        let args_w = to_wide(&args_str);

        // Start ConnectNamedPipe in a background thread BEFORE ShellExecuteW returns so
        // the elevated child can connect immediately as soon as the user accepts UAC.
        let handle_usize = raw_handle.0 as usize;
        let (tx, rx) = mpsc::channel::<Result<()>>();
        thread::spawn(move || {
            let h = HANDLE(handle_usize as *mut core::ffi::c_void);
            let res = unsafe { ConnectNamedPipe(h, None) };
            let ok = match res {
                Ok(()) => Ok(()),
                Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => Ok(()),
                Err(e) => Err(anyhow!("ConnectNamedPipe failed: {e}")),
            };
            let _ = tx.send(ok);
        });

        let rc = unsafe {
            ShellExecuteW(
                HWND::default(),
                PCWSTR(verb.as_ptr()),
                PCWSTR(file_w.as_ptr()),
                PCWSTR(args_w.as_ptr()),
                PCWSTR::null(),
                SW_HIDE,
            )
        };
        let code = rc.0 as isize;
        if code <= 32 {
            // User declined UAC (or launch failed); close the pipe handle to unblock listener thread.
            unsafe {
                let _ = CloseHandle(raw_handle);
            }
            return Err(anyhow!(
                "UAC elevation was declined by the user (code {code}). Please accept the Windows Administrator prompt so Orbiter can control elevated apps."
            ));
        }

        // Wait up to 12 seconds for the newly-elevated helper process to connect
        match rx.recv_timeout(Duration::from_secs(12)) {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                unsafe {
                    let _ = CloseHandle(raw_handle);
                }
                return Err(e);
            }
            Err(_) => {
                unsafe {
                    let _ = CloseHandle(raw_handle);
                }
                return Err(anyhow!(
                    "Timed out waiting for elevated Orbiter helper to connect after UAC approval."
                ));
            }
        }

        let file = unsafe { File::from_raw_handle(raw_handle.0) };
        let file_w_clone = file.try_clone()?;
        self.conn = Some(PipeConn {
            reader: BufReader::new(file),
            writer: BufWriter::new(file_w_clone),
        });
        Ok(())
    }

    #[cfg(not(windows))]
    pub fn ensure_connected(&mut self) -> Result<()> {
        Err(anyhow!("Elevated helper is only supported on Windows"))
    }

    pub fn call(&mut self, req: Value) -> Result<Value> {
        let conn = self
            .conn
            .as_mut()
            .ok_or_else(|| anyhow!("elevated helper is not connected"))?;
        serde_json::to_writer(&mut conn.writer, &req)?;
        conn.writer.write_all(b"\n")?;
        conn.writer.flush()?;

        let mut line = String::new();
        let n = conn.reader.read_line(&mut line)?;
        if n == 0 {
            self.conn = None;
            return Err(anyhow!("elevated helper disconnected"));
        }
        let resp: Value = serde_json::from_str(line.trim())?;
        if resp.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
            Ok(resp)
        } else {
            let msg = resp
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown elevated helper error");
            Err(anyhow!("{msg}"))
        }
    }

    pub fn mouse_move(&mut self, x: i32, y: i32) -> Result<()> {
        self.call(json!({ "op": "mouse_move", "x": x, "y": y }))?;
        Ok(())
    }

    pub fn mouse_click(&mut self, x: i32, y: i32, button: MouseButton, clicks: u32) -> Result<()> {
        self.call(json!({
            "op": "mouse_click",
            "x": x,
            "y": y,
            "button": button,
            "clicks": clicks
        }))?;
        Ok(())
    }

    pub fn mouse_drag(
        &mut self,
        from_x: i32,
        from_y: i32,
        to_x: i32,
        to_y: i32,
        button: MouseButton,
        steps: u32,
    ) -> Result<()> {
        self.call(json!({
            "op": "mouse_drag",
            "from_x": from_x,
            "from_y": from_y,
            "to_x": to_x,
            "to_y": to_y,
            "button": button,
            "steps": steps
        }))?;
        Ok(())
    }

    pub fn mouse_scroll(&mut self, x: Option<i32>, y: Option<i32>, dx: i32, dy: i32) -> Result<()> {
        self.call(json!({
            "op": "mouse_scroll",
            "x": x,
            "y": y,
            "dx": dx,
            "dy": dy
        }))?;
        Ok(())
    }

    pub fn type_text(&mut self, text: &str) -> Result<()> {
        self.call(json!({ "op": "type_text", "text": text }))?;
        Ok(())
    }

    pub fn press_hotkey(&mut self, keys: &[String]) -> Result<()> {
        self.call(json!({ "op": "press_hotkey", "keys": keys }))?;
        Ok(())
    }

    pub fn manage_window(
        &mut self,
        hwnd: Option<isize>,
        query: Option<&str>,
        action: &str,
        rect: Option<[i32; 4]>,
    ) -> Result<WindowInfo> {
        let resp = self.call(json!({
            "op": "manage_window",
            "hwnd": hwnd,
            "query": query,
            "action": action,
            "rect": rect
        }))?;
        let win: WindowInfo = serde_json::from_value(
            resp.get("window")
                .cloned()
                .ok_or_else(|| anyhow!("missing window in helper response"))?,
        )?;
        Ok(win)
    }

    pub fn split_view(
        &mut self,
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
        let resp = self.call(json!({
            "op": "split_view",
            "target_hwnd": target_hwnd,
            "target_query": target_query,
            "chat_query": chat_query,
            "target_side": target_side,
            "target_ratio": target_ratio
        }))?;
        let target: WindowInfo = serde_json::from_value(resp["target"].clone())?;
        let chat: Option<WindowInfo> = serde_json::from_value(resp["chat"].clone())?;
        let target_rect: [i32; 4] = serde_json::from_value(resp["target_rect"].clone())?;
        let chat_rect: [i32; 4] = serde_json::from_value(resp["chat_rect"].clone())?;
        let snap: Option<WindowSnapshot> = serde_json::from_value(resp["chat_snapshot"].clone())?;
        Ok((target, chat, target_rect, chat_rect, snap))
    }

    pub fn launch_app(&mut self, command: &str, args: &[String]) -> Result<u32> {
        let resp = self.call(json!({
            "op": "launch_app",
            "command": command,
            "args": args
        }))?;
        Ok(resp.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32)
    }
}

impl Drop for ElevatedBridge {
    fn drop(&mut self) {
        self.disconnect();
    }
}

#[derive(Debug, Deserialize, Serialize)]
struct HelperReq {
    op: String,
    #[serde(flatten)]
    extra: Value,
}

/// Runs inside the UAC-elevated `orbiter.exe helper --pipe <pipe>` process.
/// Exits automatically when the parent MCP server disconnects or exits.
pub fn run_helper_server(pipe_name: &str) -> Result<()> {
    input::init_dpi_awareness();

    let mut file_opt = None;
    for _ in 0..40 {
        match OpenOptions::new().read(true).write(true).open(pipe_name) {
            Ok(f) => {
                file_opt = Some(f);
                break;
            }
            Err(_) => thread::sleep(Duration::from_millis(50)),
        }
    }
    let file = file_opt.ok_or_else(|| anyhow!("helper failed to connect to pipe {pipe_name}"))?;
    let file_w = file.try_clone()?;
    let mut reader = BufReader::new(file);
    let mut writer = BufWriter::new(file_w);

    let mut line = String::new();
    loop {
        line.clear();
        let n = match reader.read_line(&mut line) {
            Ok(n) => n,
            Err(_) => break,
        };
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: HelperReq = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let _ = writeln!(writer, "{}", json!({ "ok": false, "error": e.to_string() }));
                let _ = writer.flush();
                continue;
            }
        };

        if req.op == "shutdown" {
            let _ = writeln!(writer, "{{\"ok\":true}}");
            let _ = writer.flush();
            break;
        }

        let resp = match handle_helper_op(&req.op, &req.extra) {
            Ok(mut v) => {
                if let Some(obj) = v.as_object_mut() {
                    obj.insert("ok".into(), Value::Bool(true));
                }
                v
            }
            Err(e) => json!({ "ok": false, "error": e.to_string() }),
        };

        if writeln!(writer, "{resp}").is_err() || writer.flush().is_err() {
            break;
        }
    }

    Ok(())
}

fn handle_helper_op(op: &str, args: &Value) -> Result<Value> {
    match op {
        "ping" => Ok(json!({ "elevated": is_current_process_elevated() })),
        "mouse_move" => {
            let x = args["x"].as_i64().ok_or_else(|| anyhow!("missing x"))? as i32;
            let y = args["y"].as_i64().ok_or_else(|| anyhow!("missing y"))? as i32;
            input::mouse_move(x, y)?;
            Ok(json!({}))
        }
        "mouse_click" => {
            let x = args["x"].as_i64().ok_or_else(|| anyhow!("missing x"))? as i32;
            let y = args["y"].as_i64().ok_or_else(|| anyhow!("missing y"))? as i32;
            let btn: MouseButton = serde_json::from_value(args["button"].clone()).unwrap_or_default();
            let clicks = args["clicks"].as_u64().unwrap_or(1) as u32;
            input::mouse_click(x, y, btn, clicks)?;
            Ok(json!({}))
        }
        "mouse_drag" => {
            let fx = args["from_x"].as_i64().ok_or_else(|| anyhow!("missing from_x"))? as i32;
            let fy = args["from_y"].as_i64().ok_or_else(|| anyhow!("missing from_y"))? as i32;
            let tx = args["to_x"].as_i64().ok_or_else(|| anyhow!("missing to_x"))? as i32;
            let ty = args["to_y"].as_i64().ok_or_else(|| anyhow!("missing to_y"))? as i32;
            let btn: MouseButton = serde_json::from_value(args["button"].clone()).unwrap_or_default();
            let steps = args["steps"].as_u64().unwrap_or(10) as u32;
            input::mouse_drag(fx, fy, tx, ty, btn, steps)?;
            Ok(json!({}))
        }
        "mouse_scroll" => {
            let x = args.get("x").and_then(|v| v.as_i64()).map(|v| v as i32);
            let y = args.get("y").and_then(|v| v.as_i64()).map(|v| v as i32);
            let dx = args["dx"].as_i64().unwrap_or(0) as i32;
            let dy = args["dy"].as_i64().unwrap_or(-3) as i32;
            input::mouse_scroll(x, y, dx, dy)?;
            Ok(json!({}))
        }
        "type_text" => {
            let text = args["text"].as_str().ok_or_else(|| anyhow!("missing text"))?;
            input::type_text(text)?;
            Ok(json!({}))
        }
        "press_hotkey" => {
            let keys: Vec<String> = serde_json::from_value(args["keys"].clone())?;
            input::press_hotkey(&keys)?;
            Ok(json!({}))
        }
        "manage_window" => {
            let hwnd = args.get("hwnd").and_then(|v| v.as_i64()).map(|v| v as isize);
            let query = args.get("query").and_then(|v| v.as_str());
            let action = args["action"]
                .as_str()
                .ok_or_else(|| anyhow!("missing action"))?;
            let rect: Option<[i32; 4]> = args
                .get("rect")
                .and_then(|v| serde_json::from_value(v.clone()).ok());
            let win = input::manage_window(hwnd, query, action, rect)?;
            Ok(json!({ "window": win }))
        }
        "split_view" => {
            let target_hwnd = args
                .get("target_hwnd")
                .and_then(|v| v.as_i64())
                .map(|v| v as isize);
            let target_query = args.get("target_query").and_then(|v| v.as_str());
            let chat_query = args.get("chat_query").and_then(|v| v.as_str());
            let target_side = args
                .get("target_side")
                .and_then(|v| v.as_str())
                .unwrap_or("right");
            let target_ratio = args
                .get("target_ratio")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.50);
            let (target, chat, target_rect, chat_rect, chat_snapshot) = input::split_view(
                target_hwnd,
                target_query,
                chat_query,
                target_side,
                target_ratio,
            )?;
            Ok(json!({
                "target": target,
                "chat": chat,
                "target_rect": target_rect,
                "chat_rect": chat_rect,
                "chat_snapshot": chat_snapshot
            }))
        }
        "launch_app" => {
            let cmd = args["command"]
                .as_str()
                .ok_or_else(|| anyhow!("missing command"))?;
            let cmd_args: Vec<String> = args
                .get("args")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let pid = input::launch_app(cmd, &cmd_args)?;
            Ok(json!({ "pid": pid }))
        }
        other => Err(anyhow!("unknown helper op: {other}")),
    }
}
