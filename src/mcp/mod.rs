use crate::capture::{CaptureEngine, LogicalRect};
use crate::elevate::{self, ElevatedBridge};
use crate::input::{self, MouseButton};
use crate::monitor;
use crate::overlay::VisualOverlay;
use crate::safety::{
    policy::{self, AuditEntry},
    KillSwitch,
};
use crate::sysctx::SysCtxCache;
use crate::uia::UiaEngine;
use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::thread;
use std::time::{Duration, Instant};

const PROTOCOL_VERSION: &str = "2024-11-05";

pub struct OrbiterState {
    pub capture: CaptureEngine,
    pub uia: UiaEngine,
    pub kill_switch: KillSwitch,
    pub overlay: VisualOverlay,
    /// On-demand UAC-elevated helper bridge for controlling Administrator windows (e.g., iVMS-4200, Task Manager).
    pub elevated: ElevatedBridge,
    /// Cached OS/environment intelligence (multi-monitor topology, keyboard layout, user app shortcuts).
    pub sysctx: SysCtxCache,
    /// Whether the visual orange border overlay is currently active.
    pub overlay_active: bool,
    /// Physical `[x, y, w, h]` of the target app when `split_view` is active (used to crop screenshots & save ~50% vision tokens).
    pub active_target_rect: Option<[i32; 4]>,
    /// Pre-split window state of the chat window (e.g. Antigravity) so `status(hide_overlay=true)` can restore full-screen automatically.
    pub saved_chat_window: Option<input::WindowSnapshot>,
    pub last_sent_hash: Option<u64>,
}

impl OrbiterState {
    pub fn new(max_width: u32) -> Self {
        input::init_dpi_awareness();
        Self {
            capture: CaptureEngine::new(max_width),
            uia: UiaEngine::new(),
            kill_switch: KillSwitch::start(),
            overlay: VisualOverlay::start(),
            elevated: ElevatedBridge::new(),
            sysctx: SysCtxCache::new(),
            overlay_active: false,
            active_target_rect: None,
            saved_chat_window: None,
            last_sent_hash: None,
        }
    }

    pub fn target_logical_rect(&self) -> Option<LogicalRect> {
        let [px, py, pw, ph] = self.active_target_rect?;
        let (lx0, ly0) = self.capture.physical_to_logical(px, py);
        let (lx1, ly1) = self.capture.physical_to_logical(px + pw, py + ph);
        Some(LogicalRect {
            x: lx0,
            y: ly0,
            width: (lx1 - lx0).max(1),
            height: (ly1 - ly0).max(1),
        })
    }
}

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    #[allow(dead_code)]
    jsonrpc: Option<String>,
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Debug, Serialize)]
struct JsonRpcResponse {
    jsonrpc: &'static str,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<JsonRpcError>,
}

#[derive(Debug, Serialize)]
struct JsonRpcError {
    code: i32,
    message: String,
}

pub fn run_stdio_server(max_width: u32) -> Result<()> {
    let mut state = OrbiterState::new(max_width);
    let stdin = io::stdin();
    let stdout = io::stdout();
    let reader = BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());

    for line in reader.lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let req: JsonRpcRequest = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let err_resp = JsonRpcResponse {
                    jsonrpc: "2.0",
                    id: Value::Null,
                    result: None,
                    error: Some(JsonRpcError {
                        code: -32700,
                        message: format!("Parse error: {e}"),
                    }),
                };
                write_response(&mut writer, &err_resp)?;
                continue;
            }
        };

        // Notifications (no id) do not expect a response
        let Some(id) = req.id else {
            continue;
        };

        let resp = match handle_request(&mut state, &req.method, req.params) {
            Ok(val) => JsonRpcResponse {
                jsonrpc: "2.0",
                id,
                result: Some(val),
                error: None,
            },
            Err(e) => JsonRpcResponse {
                jsonrpc: "2.0",
                id,
                result: None,
                error: Some(JsonRpcError {
                    code: -32603,
                    message: e.to_string(),
                }),
            },
        };
        write_response(&mut writer, &resp)?;
    }

    Ok(())
}

fn write_response(writer: &mut BufWriter<io::StdoutLock<'_>>, resp: &JsonRpcResponse) -> Result<()> {
    serde_json::to_writer(&mut *writer, resp)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    Ok(())
}

fn handle_request(state: &mut OrbiterState, method: &str, params: Value) -> Result<Value> {
    match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {
                "tools": {}
            },
            "serverInfo": {
                "name": "orbiter",
                "version": env!("CARGO_PKG_VERSION")
            },
            "instructions": "Orbiter is an ultra-low-latency native Rust computer-use engine built exclusively for Antigravity. ALWAYS start any desktop app task by calling `windows(action=\"split_view\", query=\"<app>\")` FIRST — this puts Antigravity chat on the left (50%), the target app on the right (50%), focuses the target app, and turns on the glowing orange active border so the user can watch everything side-by-side. ALWAYS finish every task by calling `status(hide_overlay=true)` — this hides the orange border and automatically restores Antigravity back to full-screen/maximized if it was maximized before the task. Prefer batching multi-step interactions inside a single `act` call (with hud=true and observe_after=true). Use `observe(som=true)` or `ui_map` for zero-guesswork element clicking by element_id. Press Esc twice at any time to abort."
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_definitions() })),
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("missing tool name"))?;
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            match dispatch_tool(state, name, args) {
                Ok(content) => Ok(json!({
                    "content": content,
                    "isError": false
                })),
                Err(e) => Ok(json!({
                    "content": [{ "type": "text", "text": format!("error: {e}") }],
                    "isError": true
                })),
            }
        }
        other => Err(anyhow!("method not found: {other}")),
    }
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "observe",
            "description": "Fast GPU/GDI screen capture (scaled to <=1280px logical grid, JPEG) with optional region zoom crop, Set-of-Marks ([1]..[N]) numbered overlay, and foreground UI element map.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "region": {
                        "type": "object",
                        "description": "Optional logical [x,y,width,height] crop for high-resolution zoom inspection.",
                        "properties": {
                            "x": { "type": "integer" },
                            "y": { "type": "integer" },
                            "width": { "type": "integer" },
                            "height": { "type": "integer" }
                        },
                        "required": ["x", "y", "width", "height"]
                    },
                    "quality": { "type": "integer", "description": "JPEG quality 40-95 (default 72 for low token/byte overhead)." },
                    "som": { "type": "boolean", "description": "Draw numbered Set-of-Marks overlays [1]..[N] for interactive controls in the active window (default false)." },
                    "ui_map": { "type": "boolean", "description": "Include compact interactive UI element table in the text response (default false; auto-true when som=true)." },
                    "full_screen": { "type": "boolean", "description": "Capture full screen even when split_view is active (default false: auto-crops to target app to cut vision tokens in half)." },
                    "monitor": { "type": "integer", "description": "Optional 0-based monitor index for multi-monitor DXGI capture (0=primary, 1=secondary, ...)." },
                    "hwnd": { "type": "integer", "description": "Optional target window handle for background PrintWindow capture (captures an occluded window behind other apps without stealing focus!)." },
                    "background": { "type": "boolean", "description": "Capture the specified hwnd in background mode via PrintWindow without interrupting the user's active app (default false; auto-true when hwnd is set)." },
                    "skip_if_unchanged": { "type": "boolean", "description": "Skip sending an image if screen hash is identical to the previous capture (default false)." },
                    "verbose": { "type": "boolean", "description": "Include detailed timing metrics (default false for minimal text tokens)." }
                }
            }
        },
        {
            "name": "act",
            "description": "Execute a fast atomic batch of desktop actions in a single tool call (click, double_click, right_click, move, drag, scroll, type, key, hotkey, wait_change, sleep) and optionally return the post-action screenshot immediately.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "actions": {
                        "type": "array",
                        "description": "Ordered list of actions to execute sequentially.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "type": {
                                    "type": "string",
                                    "enum": ["click", "double_click", "right_click", "move", "drag", "scroll", "type", "key", "hotkey", "wait_change", "wait_element", "sleep"]
                                },
                                "x": { "type": "integer", "description": "Logical X coordinate." },
                                "y": { "type": "integer", "description": "Logical Y coordinate." },
                                "element_id": { "type": "integer", "description": "Element ID from the latest ui_map or observe(som=true)." },
                                "from_x": { "type": "integer" },
                                "from_y": { "type": "integer" },
                                "to_x": { "type": "integer" },
                                "to_y": { "type": "integer" },
                                "dx": { "type": "integer", "description": "Horizontal scroll notches." },
                                "dy": { "type": "integer", "description": "Vertical scroll notches (positive=up, negative=down)." },
                                "text": { "type": "string", "description": "Text to type." },
                                "via_clipboard": { "type": "boolean", "description": "Paste via native clipboard + Ctrl+V for instant bulk text." },
                                "key": { "type": "string", "description": "Single key name (enter, tab, esc, backspace, up, down, f5, a, etc.)." },
                                "keys": { "type": "array", "items": { "type": "string" }, "description": "Hotkey chord (e.g. [\"ctrl\", \"l\"])." },
                                "timeout_ms": { "type": "integer", "description": "Max wait for wait_change/wait_element (default 1500 ms)." },
                                "query": { "type": "string", "description": "For wait_element: case-insensitive UIA substring ('|' OR) to wait for." },
                                "state": { "type": "string", "enum": ["appear", "disappear"], "description": "For wait_element: wait until matching control appears or disappears (default 'appear')." },
                                "ms": { "type": "integer", "description": "Duration for sleep (max 5000 ms)." }
                            },
                            "required": ["type"]
                        }
                    },
                    "observe_after": { "type": "boolean", "description": "Capture and return a post-action screenshot in the same response (default true)." },
                    "som_after": { "type": "boolean", "description": "Include Set-of-Marks overlay on the post-action screenshot (default false)." },
                    "hud": { "type": "boolean", "description": "Show live click-through action HUD pill, custom ORBITER cursor badge, and click ripple animations (default true)." },
                    "fast": { "type": "boolean", "description": "Skip smooth cursor animations & inter-step pacing for raw max speed (default false: smooth watchable animations)." },
                    "uia_direct": { "type": "boolean", "description": "Try ultra-fast (<3ms) direct Windows UI Automation InvokePattern/TogglePattern/ValuePattern for clicks & typing before falling back to mouse/keyboard (default false)." },
                    "background": { "type": "boolean", "description": "Execute actions in TRUE BACKGROUND MODE against target_hwnd via Win32 PostMessageW & PrintWindow — never moves the user's mouse, never touches clipboard, never steals focus from apps like WhatsApp Web!" },
                    "target_hwnd": { "type": "integer", "description": "Target window handle (from windows(action=list)) for background=true execution. Coordinates (x,y) are window-local from observe(hwnd=...)." },
                    "allow_sensitive": { "type": "boolean", "description": "Explicitly override Orbiter's safety policy guardrail after user confirmation (default false)." },
                    "dry_run": { "type": "boolean", "description": "Simulate without injecting real input (default false)." }
                },
                "required": ["actions"]
            }
        },
        {
            "name": "windows",
            "description": "List open windows, arrange side-by-side split_view (target app on one side, Antigravity chat on the other), focus/minimize/maximize/restore/close/move_resize a window, or launch an application (<5ms Win32 API).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["list", "split_view", "focus", "minimize", "maximize", "restore", "close", "move_resize", "launch"]
                    },
                    "hwnd": { "type": "integer", "description": "Window handle from windows(action=list)." },
                    "query": { "type": "string", "description": "Case-insensitive substring matching target window title or process name." },
                    "chat_query": { "type": "string", "description": "For split_view: substring matching the chat window (default 'Antigravity')." },
                    "target_side": { "type": "string", "enum": ["left", "right"], "description": "For split_view: which side to place the target app (default 'right', putting Antigravity chat on the left)." },
                    "target_ratio": { "type": "number", "description": "For split_view: fraction of screen width for target app, 0.35-0.80 (default 0.50)." },
                    "rect": { "type": "array", "items": { "type": "integer" }, "description": "[x, y, width, height] for move_resize." },
                    "command": { "type": "string", "description": "Executable or command to launch (for action=launch)." },
                    "args": { "type": "array", "items": { "type": "string" }, "description": "Arguments for action=launch." }
                },
                "required": ["action"]
            }
        },
        {
            "name": "ui_map",
            "description": "Fast scoped Windows UI Automation scan of interactive controls in the foreground (or target) window. Never reads password fields.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "hwnd": { "type": "integer", "description": "Optional target window handle (defaults to foreground window)." },
                    "query": { "type": "string", "description": "Optional case-insensitive filter (supports '|' OR, e.g. 'execute|new query') to return only matching controls and save ~90% tokens." },
                    "read_text": { "type": "boolean", "description": "Extract structured visible text from editors, data grids (SSMS/Excel), and dialogs via UIA without OCR (redacts passwords; default false)." },
                    "max_elements": { "type": "integer", "description": "Max controls to return (default 80, max 200)." },
                    "max_depth": { "type": "integer", "description": "Max UIA tree depth (default 8, max 12)." }
                }
            }
        },
        {
            "name": "clipboard",
            "description": "Instant native Win32 clipboard read or write.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["get", "set"] },
                    "text": { "type": "string", "description": "Text to copy when action=set." }
                },
                "required": ["action"]
            }
        },
        {
            "name": "system_context",
            "description": "Inspect OS & user environment: all monitors (bounds/work area), active keyboard layout, standard user folders (Desktop/Documents/Downloads), elevation state, and installed apps/shortcuts (pass app_query like 'ssms|ivms|chrome' to resolve exact launch paths instantly).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "app_query": { "type": "string", "description": "Optional case-insensitive filter (supports '|' OR, e.g. 'ssms|ivms|excel') to find user shortcuts and installed apps." },
                    "include_apps": { "type": "boolean", "description": "Include top user apps/shortcuts even without app_query (default false to save tokens)." }
                }
            }
        },
        {
            "name": "annotate",
            "description": "Skydive-style 'Show / Guide' mode: highlight a UI region, coordinate, or element_id with a glowing orange spotlight frame and callout label WITHOUT moving the mouse or clicking.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "label": { "type": "string", "description": "Short guidance label to show above the highlighted region." },
                    "element_id": { "type": "integer", "description": "Optional element_id from latest ui_map." },
                    "x": { "type": "integer", "description": "Logical X coordinate (top-left if width/height given, else center)." },
                    "y": { "type": "integer", "description": "Logical Y coordinate." },
                    "width": { "type": "integer", "description": "Optional logical width of spotlight box (default 120)." },
                    "height": { "type": "integer", "description": "Optional logical height of spotlight box (default 52)." },
                    "duration_ms": { "type": "integer", "description": "How long to display the guide spotlight (default 5000 ms, max 30000 ms)." }
                },
                "required": ["label"]
            }
        },
        {
            "name": "status",
            "description": "Return Orbiter engine health, display resolution/scaling, active window, UIA readiness, and kill-switch state.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "reset_kill_switch": { "type": "boolean", "description": "Clear aborted kill-switch state." },
                    "hide_overlay": { "type": "boolean", "description": "Hide the active orange border frame and HUD immediately, and restore Antigravity to full-screen if it was maximized before split_view." },
                    "restore_chat": { "type": "boolean", "description": "When hide_overlay=true, automatically re-maximize Antigravity if it was maximized before split_view (default true)." },
                    "elevate": { "type": "boolean", "description": "Prompt Windows UAC to start the elevated helper proactively for Administrator windows." },
                    "stop_elevated": { "type": "boolean", "description": "Stop the elevated helper process if running." },
                    "open_monitor": { "type": "boolean", "description": "Launch the local Live Activity & Transparency Panel (http://127.0.0.1:4747) so the user can watch all foreground/background actions." }
                }
            }
        }
    ])
}

fn dispatch_tool(state: &mut OrbiterState, name: &str, args: Value) -> Result<Vec<Value>> {
    match name {
        "observe" => tool_observe(state, args),
        "act" => tool_act(state, args),
        "windows" => tool_windows(state, args),
        "ui_map" => tool_ui_map(state, args),
        "clipboard" => tool_clipboard(args),
        "system_context" => tool_system_context(state, args),
        "annotate" => tool_annotate(state, args),
        "status" => tool_status(state, args),
        other => Err(anyhow!("unknown tool: {other}")),
    }
}

fn tool_observe(state: &mut OrbiterState, args: Value) -> Result<Vec<Value>> {
    if let Some(mon) = args.get("monitor").and_then(|v| v.as_u64()) {
        state.capture.select_monitor(mon as u32);
    }
    let quality = args.get("quality").and_then(|v| v.as_u64()).unwrap_or(72) as u8;
    let som = args.get("som").and_then(|v| v.as_bool()).unwrap_or(false);
    let include_ui = args.get("ui_map").and_then(|v| v.as_bool()).unwrap_or(som);
    let bg_hwnd = args.get("hwnd").and_then(|v| v.as_i64()).map(|v| v as isize);
    let background = args
        .get("background")
        .and_then(|v| v.as_bool())
        .unwrap_or(bg_hwnd.is_some());

    // TRUE BACKGROUND MODE: capture an occluded window via PrintWindow without touching focus!
    if background {
        let hwnd = bg_hwnd.ok_or_else(|| anyhow!("background observe requires 'hwnd'"))?;
        let snap = if som || include_ui {
            state.uia.scan(&state.capture, Some(hwnd), 80, 8).ok()
        } else {
            None
        };
        let cap = state.capture.capture_window_jpeg(hwnd, quality, &[])?;
        let mut meta = json!({
            "background": true,
            "hwnd": hwnd,
            "window_logical": [cap.metrics.logical_width, cap.metrics.logical_height],
            "backend": cap.metrics.backend,
            "ms": cap.metrics.total_ms,
        });
        if let Some(ref s) = snap {
            meta["ui_map"] = Value::String(s.compact_text());
        }
        return Ok(vec![
            json!({
                "type": "image",
                "data": B64.encode(&cap.jpeg),
                "mimeType": "image/jpeg"
            }),
            json!({
                "type": "text",
                "text": serde_json::to_string(&meta)?
            }),
        ]);
    }

    let full_screen = args
        .get("full_screen")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let skip_if_unchanged = args
        .get("skip_if_unchanged")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let verbose = args.get("verbose").and_then(|v| v.as_bool()).unwrap_or(false);
    let explicit_region: Option<LogicalRect> = args
        .get("region")
        .filter(|v| !v.is_null())
        .map(|v| serde_json::from_value(v.clone()))
        .transpose()?;

    if skip_if_unchanged && !som && explicit_region.is_none() {
        if let (Some(prev), Ok(cur)) = (state.last_sent_hash, state.capture.quick_frame_hash()) {
            if prev == cur {
                return Ok(vec![json!({
                    "type": "text",
                    "text": "{\"unchanged\":true}"
                })]);
            }
        }
    }

    // Auto-crop to target app during split_view (saves ~50% vision tokens!) unless som=true or full_screen=true
    let region = explicit_region.or_else(|| {
        if !full_screen && !som {
            state.target_logical_rect()
        } else {
            None
        }
    });

    let snap = if som || include_ui {
        state.uia.scan(&state.capture, None, 80, 8).ok()
    } else {
        None
    };

    let som_tags = if som {
        snap.as_ref().map(|s| s.to_som_tags()).unwrap_or_default()
    } else {
        Vec::new()
    };

    let cap = state.capture.capture_jpeg(region, quality, &som_tags)?;
    state.last_sent_hash = Some(cap.metrics.frame_hash);

    let (cx_phys, cy_phys) = input::cursor_position();
    let (cx, cy) = state.capture.physical_to_logical(cx_phys, cy_phys);
    let fg = input::foreground_window_info();

    let mut meta = json!({
        "cursor": [cx, cy],
        "fg": fg.map(|w| format!("{} ({})", w.title, w.process)),
    });
    if let Some(r) = region {
        meta["crop_logical"] = json!([r.x, r.y, r.width, r.height]);
    }
    if verbose {
        meta["metrics"] = serde_json::to_value(&cap.metrics)?;
    }
    if let Some(ref s) = snap {
        meta["ui_map"] = Value::String(s.compact_text());
    }

    Ok(vec![
        json!({
            "type": "image",
            "data": B64.encode(&cap.jpeg),
            "mimeType": "image/jpeg"
        }),
        json!({
            "type": "text",
            "text": serde_json::to_string(&meta)?
        }),
    ])
}

#[derive(Debug, Deserialize)]
struct ActionItem {
    #[serde(rename = "type")]
    kind: String,
    x: Option<i32>,
    y: Option<i32>,
    element_id: Option<u32>,
    from_x: Option<i32>,
    from_y: Option<i32>,
    to_x: Option<i32>,
    to_y: Option<i32>,
    dx: Option<i32>,
    dy: Option<i32>,
    text: Option<String>,
    via_clipboard: Option<bool>,
    key: Option<String>,
    keys: Option<Vec<String>>,
    timeout_ms: Option<u64>,
    query: Option<String>,
    state: Option<String>,
    ms: Option<u64>,
}

fn tool_act(state: &mut OrbiterState, args: Value) -> Result<Vec<Value>> {
    let actions: Vec<ActionItem> = serde_json::from_value(
        args.get("actions")
            .cloned()
            .ok_or_else(|| anyhow!("missing actions array"))?,
    )?;
    let observe_after = args
        .get("observe_after")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let som_after = args
        .get("som_after")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let hud = args.get("hud").and_then(|v| v.as_bool()).unwrap_or(true);
    let fast = args.get("fast").and_then(|v| v.as_bool()).unwrap_or(false);
    let uia_direct = args
        .get("uia_direct")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let target_hwnd = args
        .get("target_hwnd")
        .and_then(|v| v.as_i64())
        .map(|v| v as isize);
    let background = args
        .get("background")
        .and_then(|v| v.as_bool())
        .unwrap_or(target_hwnd.is_some());
    let dry_run = args
        .get("dry_run")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let allow_sensitive = args
        .get("allow_sensitive")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    // Check high-risk safety policy before executing real input
    if !dry_run {
        let target_desc = if let Some(h) = target_hwnd {
            input::resolve_window_public(Some(h), None)
                .map(|w| format!("{} ({})", w.title, w.process))
                .unwrap_or_else(|_| format!("hwnd:{h}"))
        } else {
            input::foreground_window_info()
                .map(|w| format!("{} ({})", w.title, w.process))
                .unwrap_or_else(|| "desktop".into())
        };
        for act in &actions {
            if let Err(reason) =
                policy::check_action_policy(&target_desc, act.text.as_deref(), allow_sensitive)
            {
                policy::record_audit(&AuditEntry {
                    ts_ms: policy::now_epoch_ms(),
                    mode: "blocked".into(),
                    tool: "act".into(),
                    action: act.kind.clone(),
                    target: target_desc,
                    detail: reason.clone(),
                    status: "blocked".into(),
                    ms: 0.0,
                });
                return Err(anyhow!("{reason}"));
            }
        }
    }

    if background {
        let hwnd = target_hwnd
            .ok_or_else(|| anyhow!("background act requires 'target_hwnd' (from windows(action=list))"))?;
        return tool_act_background(state, hwnd, &actions, observe_after, dry_run);
    }

    let animate = hud && !fast;

    state.kill_switch.reset();
    let _batch_guard = if !dry_run {
        Some(state.kill_switch.begin_agent_batch())
    } else {
        None
    };
    let t_batch = Instant::now();
    let mut executed = Vec::with_capacity(actions.len());
    let mut aborted = false;
    let mut yielded_to_user = false;
    let mut takeover_reason: Option<&'static str> = None;
    let mut expected_cursor: Option<(i32, i32)> = None;

    for (idx, act) in actions.iter().enumerate() {
        if state.kill_switch.is_aborted() {
            aborted = true;
            break;
        }
        // Hardware-level Human-Takeover Interrupt: physical mouse move (>=18px), click, scroll, or keyboard
        if !dry_run {
            if let Some(reason) = state.kill_switch.takeover_reason() {
                yielded_to_user = true;
                takeover_reason = Some(reason);
                crate::safety::release_all_inputs();
                break;
            }
            if let Some((ex, ey)) = expected_cursor {
                let (cx, cy) = input::cursor_position();
                if ((cx - ex) as f64).hypot((cy - ey) as f64) > 25.0 {
                    yielded_to_user = true;
                    takeover_reason = Some("cursor_displacement");
                    crate::safety::release_all_inputs();
                    break;
                }
            }
        }

        if hud && !dry_run {
            let label = format_action_hud(idx + 1, actions.len(), act);
            state.overlay.show_action(label);
        }

        let step_desc = execute_single_action(state, act, dry_run, animate, uia_direct)?;
        if !dry_run && state.kill_switch.is_aborted() {
            aborted = true;
            break;
        }
        if !dry_run {
            if let Some(reason) = state.kill_switch.takeover_reason() {
                yielded_to_user = true;
                takeover_reason = Some(reason);
                crate::safety::release_all_inputs();
                break;
            }
        }
        if !dry_run && matches!(act.kind.as_str(), "move" | "click" | "double_click" | "right_click" | "drag") {
            expected_cursor = Some(input::cursor_position());
        }
        executed.push(json!({ "step": idx + 1, "action": act.kind, "detail": step_desc }));
    }

    let batch_ms = (t_batch.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
    let fg_now = input::foreground_window_info();
    let fg_label = fg_now
        .as_ref()
        .map(|w| format!("{} ({})", w.title, w.process))
        .unwrap_or_else(|| "desktop".into());
    let mode_tag = if fg_now.as_ref().map(|w| w.is_elevated).unwrap_or(false) {
        "admin"
    } else {
        "foreground"
    };
    let status_tag = if aborted {
        "aborted"
    } else if yielded_to_user {
        "yielded_to_user"
    } else {
        "ok"
    };
    if !dry_run {
        let summary_actions: Vec<String> = executed
            .iter()
            .filter_map(|e| e.get("detail").and_then(|v| v.as_str()).map(String::from))
            .collect();
        policy::record_audit(&AuditEntry {
            ts_ms: policy::now_epoch_ms(),
            mode: mode_tag.into(),
            tool: "act".into(),
            action: format!("{} step(s)", executed.len()),
            target: fg_label,
            detail: policy::sanitize_detail(&summary_actions.join(" -> "), false),
            status: status_tag.into(),
            ms: batch_ms,
        });
    }

    if yielded_to_user {
        state.overlay.hide();
        state.overlay_active = false;
        let reason_tag = takeover_reason.unwrap_or("physical_input");
        return Ok(vec![json!({
            "type": "text",
            "text": serde_json::to_string(&json!({
                "status": "yielded_to_user",
                "trigger": reason_tag,
                "reason": format!("Human activity detected ({reason_tag}) — yielded control immediately"),
                "executed": executed,
                "batch_ms": batch_ms
            }))?
        })]);
    }

    if aborted {
        state.overlay.hide();
        return Ok(vec![json!({
            "type": "text",
            "text": serde_json::to_string(&json!({
                "status": "aborted_by_user",
                "reason": "Esc pressed twice (kill-switch)",
                "executed": executed,
                "batch_ms": batch_ms
            }))?
        })]);
    }

    if hud && !dry_run {
        state.overlay.show_action("ORBITER  Active");
    }

    if !observe_after {
        return Ok(vec![json!({
            "type": "text",
            "text": serde_json::to_string(&json!({
                "ok": true,
                "steps": executed.len(),
                "ms": batch_ms
            }))?
        })]);
    }

    // Small settle delay when real input occurred so UI paints the latest frame
    if !dry_run && !actions.is_empty() {
        state.uia.invalidate_cache();
        thread::sleep(Duration::from_millis(60));
    }

    let snap = if som_after {
        state.uia.scan(&state.capture, None, 80, 8).ok()
    } else {
        None
    };
    let som_tags = snap.as_ref().map(|s| s.to_som_tags()).unwrap_or_default();
    let crop = if som_after {
        None
    } else {
        state.target_logical_rect()
    };
    let cap = state.capture.capture_jpeg(crop, 72, &som_tags)?;
    state.last_sent_hash = Some(cap.metrics.frame_hash);
    let (cx_phys, cy_phys) = input::cursor_position();
    let (cx, cy) = state.capture.physical_to_logical(cx_phys, cy_phys);
    let fg = input::foreground_window_info();

    let mut summary = json!({
        "ok": true,
        "steps": executed.len(),
        "ms": batch_ms,
        "cursor": [cx, cy],
        "fg": fg.map(|w| format!("{} ({})", w.title, w.process)),
    });
    if let Some(r) = crop {
        summary["crop_logical"] = json!([r.x, r.y, r.width, r.height]);
    }
    if let Some(ref s) = snap {
        summary["ui_map"] = Value::String(s.compact_text());
    }

    Ok(vec![
        json!({
            "type": "image",
            "data": B64.encode(&cap.jpeg),
            "mimeType": "image/jpeg"
        }),
        json!({
            "type": "text",
            "text": serde_json::to_string(&summary)?
        }),
    ])
}

/// Executes a batch of actions against `target_hwnd` in TRUE BACKGROUND MODE:
/// never moves the user's physical mouse, never steals focus, never touches clipboard.
fn tool_act_background(
    state: &mut OrbiterState,
    target_hwnd: isize,
    actions: &[ActionItem],
    observe_after: bool,
    dry_run: bool,
) -> Result<Vec<Value>> {
    let t_batch = Instant::now();
    let mut active_child = input::bg_find_primary_child(target_hwnd);
    let mut executed = Vec::with_capacity(actions.len());

    for (idx, act) in actions.iter().enumerate() {
        let detail = match act.kind.as_str() {
            "click" | "double_click" | "right_click" => {
                let (lx, ly) = resolve_target_xy(state, act)?;
                let (sx, sy) =
                    input::window_logical_to_screen(target_hwnd, lx, ly, state.capture.max_width)?;
                let (btn, clicks) = match act.kind.as_str() {
                    "double_click" => (MouseButton::Left, 2),
                    "right_click" => (MouseButton::Right, 1),
                    _ => (MouseButton::Left, 1),
                };
                if !dry_run {
                    active_child = input::bg_click(target_hwnd, sx, sy, btn, clicks)?;
                }
                format!("bg_{} win=({lx},{ly})", act.kind)
            }
            "type" => {
                let text = act.text.as_deref().ok_or_else(|| anyhow!("type requires text"))?;
                if !dry_run {
                    input::bg_type(active_child, text)?;
                }
                format!("bg_type {} chars", text.len())
            }
            "key" => {
                let k = act.key.as_deref().ok_or_else(|| anyhow!("key requires key"))?;
                if !dry_run {
                    input::bg_key(active_child, k)?;
                }
                format!("bg_key {k}")
            }
            "scroll" => {
                let dy = act.dy.unwrap_or(-3);
                let (lx, ly) = (act.x.unwrap_or(200), act.y.unwrap_or(200));
                let (sx, sy) =
                    input::window_logical_to_screen(target_hwnd, lx, ly, state.capture.max_width)?;
                if !dry_run {
                    input::bg_scroll(target_hwnd, sx, sy, dy)?;
                }
                format!("bg_scroll dy={dy}")
            }
                "wait_element" => {
                let query = act
                    .query
                    .as_deref()
                    .ok_or_else(|| anyhow!("wait_element requires query"))?;
                let want_appear = act.state.as_deref().unwrap_or("appear") != "disappear";
                let timeout = act.timeout_ms.unwrap_or(3000).min(15_000);
                let mut msg = format!("bg_wait_element '{query}' timeout ({timeout}ms)");
                if !dry_run {
                    let terms: Vec<String> = query
                        .split('|')
                        .map(|s| s.trim().to_ascii_lowercase())
                        .filter(|s| !s.is_empty())
                        .collect();
                    let t0 = Instant::now();
                    while t0.elapsed() < Duration::from_millis(timeout) {
                        state.uia.invalidate_cache();
                        if let Ok(snap) = state.uia.scan(&state.capture, Some(target_hwnd), 100, 8) {
                            let found = snap.elements.iter().any(|e| {
                                let nl = e.name.to_ascii_lowercase();
                                let rl = e.role.to_ascii_lowercase();
                                terms.iter().any(|t| nl.contains(t) || rl.contains(t))
                            });
                            if found == want_appear {
                                msg = format!(
                                    "bg_wait_element '{}' {} after {}ms",
                                    query,
                                    if want_appear { "appeared" } else { "disappeared" },
                                    t0.elapsed().as_millis()
                                );
                                break;
                            }
                        }
                        thread::sleep(Duration::from_millis(120));
                    }
                }
                msg
            }
            "sleep" => {
                let ms = act.ms.unwrap_or(100).min(5000);
                if !dry_run {
                    thread::sleep(Duration::from_millis(ms));
                }
                format!("sleep {ms}ms")
            }
            "wait_change" => {
                let timeout = act.timeout_ms.unwrap_or(1500).min(8000);
                if !dry_run {
                    let base = state.capture.quick_window_hash(target_hwnd).unwrap_or(0);
                    let t0 = Instant::now();
                    while t0.elapsed() < Duration::from_millis(timeout) {
                        thread::sleep(Duration::from_millis(50));
                        if let Ok(h) = state.capture.quick_window_hash(target_hwnd) {
                            if h != base {
                                break;
                            }
                        }
                    }
                }
                format!("bg_wait_change ({timeout}ms)")
            }
            other => {
                return Err(anyhow!(
                    "action '{other}' is not supported in background mode (use foreground mode for hardware hotkeys/drags)"
                ));
            }
        };
        executed.push(json!({ "step": idx + 1, "action": act.kind, "detail": detail }));
    }

    let batch_ms = (t_batch.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
    if !dry_run {
        let target_name = input::resolve_window_public(Some(target_hwnd), None)
            .map(|w| format!("{} ({})", w.title, w.process))
            .unwrap_or_else(|_| format!("hwnd:{target_hwnd}"));
        let summary_actions: Vec<String> = executed
            .iter()
            .filter_map(|e| e.get("detail").and_then(|v| v.as_str()).map(String::from))
            .collect();
        policy::record_audit(&AuditEntry {
            ts_ms: policy::now_epoch_ms(),
            mode: "background".into(),
            tool: "act".into(),
            action: format!("{} bg step(s)", executed.len()),
            target: target_name,
            detail: policy::sanitize_detail(&summary_actions.join(" -> "), false),
            status: "ok".into(),
            ms: batch_ms,
        });
    }
    if !dry_run && !actions.is_empty() {
        state.uia.invalidate_cache();
        thread::sleep(Duration::from_millis(60));
    }

    if !observe_after {
        return Ok(vec![json!({
            "type": "text",
            "text": serde_json::to_string(&json!({
                "ok": true,
                "background": true,
                "target_hwnd": target_hwnd,
                "steps": executed.len(),
                "ms": batch_ms
            }))?
        })]);
    }

    let cap = state.capture.capture_window_jpeg(target_hwnd, 72, &[])?;
    let summary = json!({
        "ok": true,
        "background": true,
        "target_hwnd": target_hwnd,
        "steps": executed.len(),
        "ms": batch_ms,
        "window_logical": [cap.metrics.logical_width, cap.metrics.logical_height],
    });
    Ok(vec![
        json!({
            "type": "image",
            "data": B64.encode(&cap.jpeg),
            "mimeType": "image/jpeg"
        }),
        json!({
            "type": "text",
            "text": serde_json::to_string(&summary)?
        }),
    ])
}

fn resolve_target_xy(state: &OrbiterState, act: &ActionItem) -> Result<(i32, i32)> {
    if let Some(eid) = act.element_id {
        let snap = state
            .uia
            .last_snapshot
            .as_ref()
            .ok_or_else(|| anyhow!("no cached ui_map; call ui_map or observe(som=true) first"))?;
        let el = snap
            .find_by_id(eid)
            .ok_or_else(|| anyhow!("element_id {eid} not found in latest ui_map"))?;
        return Ok((el.center_x, el.center_y));
    }
    match (act.x, act.y) {
        (Some(x), Some(y)) => Ok((x, y)),
        _ => Err(anyhow!("action '{}' requires (x, y) or element_id", act.kind)),
    }
}

fn format_action_hud(step: usize, total: usize, act: &ActionItem) -> String {
    let prefix = format!("ORBITER [{step}/{total}]");
    match act.kind.as_str() {
        "click" | "double_click" | "right_click" | "move" => {
            if let Some(id) = act.element_id {
                format!("{prefix}  {} #{}", act.kind, id)
            } else {
                format!(
                    "{prefix}  {} ({},{})",
                    act.kind,
                    act.x.unwrap_or(0),
                    act.y.unwrap_or(0)
                )
            }
        }
        "type" => {
            let preview: String = act
                .text
                .as_deref()
                .unwrap_or("")
                .chars()
                .take(26)
                .collect();
            format!("{prefix}  type \"{preview}\"")
        }
        "key" => format!("{prefix}  key {}", act.key.as_deref().unwrap_or("")),
        "hotkey" => format!(
            "{prefix}  hotkey {}",
            act.keys.as_deref().unwrap_or(&[]).join("+")
        ),
        "scroll" => format!("{prefix}  scroll dy={}", act.dy.unwrap_or(-3)),
        "drag" => format!("{prefix}  drag"),
        "wait_change" => format!("{prefix}  waiting for UI..."),
        other => format!("{prefix}  {other}"),
    }
}

fn execute_single_action(
    state: &mut OrbiterState,
    act: &ActionItem,
    dry_run: bool,
    hud: bool,
    uia_direct: bool,
) -> Result<String> {
    let fg_elevated = !dry_run
        && !elevate::is_current_process_elevated()
        && input::foreground_window_info()
            .map(|w| w.is_elevated)
            .unwrap_or(false);

    match act.kind.as_str() {
        "move" => {
            let (lx, ly) = resolve_target_xy(state, act)?;
            let (px, py) = state.capture.logical_to_physical(lx, ly);
            if !dry_run {
                if uia_direct && act.kind == "click" {
                    if let Ok(pat) = state.uia.invoke_at(px, py) {
                        return Ok(format!("uia_direct({pat}) logical=({lx},{ly})"));
                    }
                }
                let use_elev = fg_elevated || (!elevate::is_current_process_elevated() && input::window_at_point_is_elevated(px, py));
                if use_elev {
                    state.elevated.ensure_connected()?;
                }
                if hud {
                    let ov = state.overlay.clone();
                    if !input::mouse_move_smooth(px, py, |cx, cy| ov.move_ring(cx, cy, false))? {
                        return Ok("interrupted_by_user".into());
                    }
                    if use_elev {
                        state.elevated.mouse_move(px, py)?;
                    }
                } else if use_elev {
                    state.elevated.mouse_move(px, py)?;
                } else {
                    input::mouse_move(px, py)?;
                }
            }
            Ok(format!("move logical=({lx},{ly}) phys=({px},{py})"))
        }
        "click" | "double_click" | "right_click" => {
            let (lx, ly) = resolve_target_xy(state, act)?;
            let (px, py) = state.capture.logical_to_physical(lx, ly);
            let (btn, clicks) = match act.kind.as_str() {
                "double_click" => (MouseButton::Left, 2),
                "right_click" => (MouseButton::Right, 1),
                _ => (MouseButton::Left, 1),
            };
            if !dry_run {
                if uia_direct && act.kind == "click" {
                    if let Ok(pat) = state.uia.invoke_at(px, py) {
                        return Ok(format!("uia_direct({pat}) logical=({lx},{ly})"));
                    }
                }
                let use_elev = fg_elevated
                    || (!elevate::is_current_process_elevated()
                        && input::window_at_point_is_elevated(px, py));
                if use_elev {
                    state.elevated.ensure_connected()?;
                }
                if hud {
                    let ov = state.overlay.clone();
                    if !input::mouse_move_smooth(px, py, |cx, cy| ov.move_ring(cx, cy, false))? {
                        return Ok("interrupted_by_user".into());
                    }
                    state.overlay.move_ring(px, py, true);
                }
                if crate::safety::is_human_intervening() {
                    return Ok("interrupted_by_user".into());
                }
                if use_elev {
                    state.elevated.mouse_click(px, py, btn, clicks)?;
                } else {
                    input::mouse_click(px, py, btn, clicks)?;
                }
                if hud {
                    // Interruptible settle pause so human activity stops the batch right away
                    for _ in 0..10 {
                        if crate::safety::is_human_intervening() {
                            break;
                        }
                        thread::sleep(Duration::from_millis(26));
                    }
                }
            }
            Ok(format!("{} logical=({lx},{ly}) phys=({px},{py})", act.kind))
        }
        "drag" => {
            let (fx, fy) = (
                act.from_x.ok_or_else(|| anyhow!("drag requires from_x"))?,
                act.from_y.ok_or_else(|| anyhow!("drag requires from_y"))?,
            );
            let (tx, ty) = (
                act.to_x.ok_or_else(|| anyhow!("drag requires to_x"))?,
                act.to_y.ok_or_else(|| anyhow!("drag requires to_y"))?,
            );
            let (pfx, pfy) = state.capture.logical_to_physical(fx, fy);
            let (ptx, pty) = state.capture.logical_to_physical(tx, ty);
            if !dry_run {
                let use_elev = fg_elevated
                    || (!elevate::is_current_process_elevated()
                        && (input::window_at_point_is_elevated(pfx, pfy)
                            || input::window_at_point_is_elevated(ptx, pty)));
                if use_elev {
                    state.elevated.ensure_connected()?;
                    state.elevated.mouse_drag(pfx, pfy, ptx, pty, MouseButton::Left, 10)?;
                } else {
                    input::mouse_drag(pfx, pfy, ptx, pty, MouseButton::Left, 10)?;
                }
            }
            Ok(format!("drag ({fx},{fy}) -> ({tx},{ty})"))
        }
        "scroll" => {
            let dx = act.dx.unwrap_or(0);
            let dy = act.dy.unwrap_or(-3);
            let pos = match (act.x, act.y) {
                (Some(x), Some(y)) => {
                    let (px, py) = state.capture.logical_to_physical(x, y);
                    (Some(px), Some(py))
                }
                _ => (None, None),
            };
            if !dry_run {
                let point_elev = match pos {
                    (Some(px), Some(py)) => {
                        !elevate::is_current_process_elevated()
                            && input::window_at_point_is_elevated(px, py)
                    }
                    _ => false,
                };
                if fg_elevated || point_elev {
                    state.elevated.ensure_connected()?;
                    state.elevated.mouse_scroll(pos.0, pos.1, dx, dy)?;
                } else {
                    input::mouse_scroll(pos.0, pos.1, dx, dy)?;
                }
            }
            Ok(format!("scroll dx={dx} dy={dy}"))
        }
        "type" => {
            let text = act.text.as_deref().ok_or_else(|| anyhow!("type requires text"))?;
            let use_clip = act.via_clipboard.unwrap_or(text.len() > 80);
            if !dry_run {
                if uia_direct {
                    if let Ok((lx, ly)) = resolve_target_xy(state, act) {
                        let (px, py) = state.capture.logical_to_physical(lx, ly);
                        if state.uia.set_value_at(px, py, text).is_ok() {
                            return Ok(format!("uia_direct(ValuePattern) {} chars", text.len()));
                        }
                    }
                }
                if fg_elevated {
                    state.elevated.ensure_connected()?;
                }
                if use_clip {
                    input::clipboard_set(text)?;
                    if fg_elevated {
                        state.elevated.press_hotkey(&["ctrl".into(), "v".into()])?;
                    } else {
                        input::press_hotkey(&["ctrl".into(), "v".into()])?;
                    }
                } else if fg_elevated {
                    state.elevated.type_text(text)?;
                } else {
                    input::type_text(text)?;
                }
                if hud {
                    thread::sleep(Duration::from_millis(140));
                }
            }
            Ok(format!("type {} chars (clipboard={use_clip})", text.len()))
        }
        "key" => {
            let k = act.key.as_deref().ok_or_else(|| anyhow!("key requires key"))?;
            if !dry_run {
                if fg_elevated {
                    state.elevated.ensure_connected()?;
                    state.elevated.press_hotkey(&[k.to_string()])?;
                } else {
                    input::press_hotkey(&[k.to_string()])?;
                }
                if hud {
                    thread::sleep(Duration::from_millis(120));
                }
            }
            Ok(format!("key {k}"))
        }
        "hotkey" => {
            let keys = act.keys.as_ref().ok_or_else(|| anyhow!("hotkey requires keys"))?;
            if !dry_run {
                if fg_elevated {
                    state.elevated.ensure_connected()?;
                    state.elevated.press_hotkey(keys)?;
                } else {
                    input::press_hotkey(keys)?;
                }
                if hud {
                    thread::sleep(Duration::from_millis(120));
                }
            }
            Ok(format!("hotkey {}", keys.join("+")))
        }
        "wait_change" => {
            let timeout = act.timeout_ms.unwrap_or(1500).min(8000);
            if dry_run {
                return Ok(format!("wait_change dry_run ({timeout}ms)"));
            }
            let base = state.capture.quick_frame_hash().unwrap_or(0);
            let t0 = Instant::now();
            while t0.elapsed() < Duration::from_millis(timeout) {
                if state.kill_switch.is_aborted() {
                    return Ok("wait_change aborted".into());
                }
                thread::sleep(Duration::from_millis(40));
                if let Ok(h) = state.capture.quick_frame_hash() {
                    if h != base {
                        return Ok(format!(
                            "screen changed after {}ms",
                            t0.elapsed().as_millis()
                        ));
                    }
                }
            }
            Ok(format!("wait_change timeout ({timeout}ms)"))
        }
            "wait_element" => {
                let query = act
                    .query
                    .as_deref()
                    .ok_or_else(|| anyhow!("wait_element requires query"))?;
                let want_appear = act.state.as_deref().unwrap_or("appear") != "disappear";
                let timeout = act.timeout_ms.unwrap_or(3000).min(15_000);
                let mut msg = format!("bg_wait_element '{query}' timeout ({timeout}ms)");
                if !dry_run {
                    let terms: Vec<String> = query
                        .split('|')
                        .map(|s| s.trim().to_ascii_lowercase())
                        .filter(|s| !s.is_empty())
                        .collect();
                    let t0 = Instant::now();
                    while t0.elapsed() < Duration::from_millis(timeout) {
                        if state.kill_switch.is_aborted() {
                            msg = "wait_element aborted".into();
                            break;
                        }
                        state.uia.invalidate_cache();
                        if let Ok(snap) = state.uia.scan(&state.capture, None, 100, 8) {
                            let found = snap.elements.iter().any(|e| {
                                let nl = e.name.to_ascii_lowercase();
                                let rl = e.role.to_ascii_lowercase();
                                terms.iter().any(|t| nl.contains(t) || rl.contains(t))
                            });
                            if found == want_appear {
                                msg = format!(
                                    "wait_element '{}' {} after {}ms",
                                    query,
                                    if want_appear { "appeared" } else { "disappeared" },
                                    t0.elapsed().as_millis()
                                );
                                break;
                            }
                        }
                        thread::sleep(Duration::from_millis(120));
                    }
                }
                Ok(msg)
            }
            "sleep" => {
            let ms = act.ms.unwrap_or(100).min(5000);
            if !dry_run {
                let mut left = ms;
                while left > 0 {
                    if state.kill_switch.is_aborted() {
                        break;
                    }
                    let chunk = left.min(40);
                    thread::sleep(Duration::from_millis(chunk));
                    left -= chunk;
                }
            }
            Ok(format!("sleep {ms}ms"))
        }
        other => Err(anyhow!("unsupported action type: {other}")),
    }
}

fn tool_windows(state: &mut OrbiterState, args: Value) -> Result<Vec<Value>> {
    let action = args
        .get("action")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("missing action"))?;

    let result = match action {
        "list" => json!({ "windows": input::list_windows() }),
        "split_view" => {
            let hwnd = args.get("hwnd").and_then(|v| v.as_i64()).map(|v| v as isize);
            let query = args.get("query").and_then(|v| v.as_str());
            let chat_query = args.get("chat_query").and_then(|v| v.as_str());
            let side = args
                .get("target_side")
                .and_then(|v| v.as_str())
                .unwrap_or("right");
            let ratio = args
                .get("target_ratio")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.50);
            let pre_target = input::resolve_window_public(hwnd, query)?;
            let needs_elev =
                pre_target.is_elevated && !elevate::is_current_process_elevated();
            let outcome = if needs_elev {
                state.elevated.ensure_connected()?;
                state
                    .elevated
                    .split_view(hwnd, query, chat_query, side, ratio)?
            } else {
                input::split_view(hwnd, query, chat_query, side, ratio)?
            };
            if state.saved_chat_window.is_none() {
                state.saved_chat_window = outcome.chat_snapshot;
            }
            // Only auto-crop screenshots when split succeeded; if centered full-monitor, capture full screen!
            state.active_target_rect = if outcome.split_succeeded {
                Some(outcome.border_rect)
            } else {
                None
            };
            state.overlay_active = true;
            state.overlay.show_frame(
                Some(outcome.border_rect),
                format!(
                    "ORBITER{}  Controlling {}",
                    if needs_elev { " [ADMIN]" } else { "" },
                    outcome.target.process
                ),
            );
            let (cx, cy) = input::cursor_position();
            state.overlay.move_ring(cx, cy, false);
            json!({
                "status": "ok",
                "action": "split_view",
                "layout": outcome.layout,
                "split_succeeded": outcome.split_succeeded,
                "elevated_helper_used": needs_elev,
                "target": outcome.target,
                "target_rect": outcome.target_rect,
                "border_rect": outcome.border_rect,
                "chat": outcome.chat,
                "chat_rect": outcome.chat_rect,
                "chat_was_maximized": state.saved_chat_window.map(|s| s.was_maximized).unwrap_or(false)
            })
        }
        "launch" => {
            let cmd_args: Vec<String> = args
                .get("args")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            // Support launching by friendly name (`query: "AnyDesk"`) OR explicit `command`
            let (resolved_cmd, resolved_name) = if let Some(c) = args.get("command").and_then(|v| v.as_str()) {
                (c.to_string(), None)
            } else if let Some(q) = args.get("query").and_then(|v| v.as_str()) {
                if let Some(app) = state.sysctx.resolve_app_path(q) {
                    (app.path, Some(app.name))
                } else {
                    (q.to_string(), None)
                }
            } else {
                return Err(anyhow!("launch requires either 'command' or 'query' (e.g. query='AnyDesk')"));
            };

            if resolved_cmd.to_ascii_lowercase().ends_with(".lnk")
                || resolved_cmd.to_ascii_lowercase().ends_with(".appref-ms")
            {
                let st = elevate::open_shell_target(&resolved_cmd, &cmd_args)?;
                json!({ "status": st, "command": resolved_cmd, "app_name": resolved_name })
            } else {
                match input::launch_app(&resolved_cmd, &cmd_args) {
                    Ok(pid) => json!({ "status": "launched", "command": resolved_cmd, "app_name": resolved_name, "pid": pid }),
                    Err(e) => {
                        let is_740 = e
                            .downcast_ref::<std::io::Error>()
                            .and_then(|ioe| ioe.raw_os_error())
                            == Some(740);
                        if is_740 {
                            if state.elevated.is_active() {
                                let pid = state.elevated.launch_app(&resolved_cmd, &cmd_args)?;
                                json!({ "status": "launched_elevated", "command": resolved_cmd, "pid": pid })
                            } else {
                                elevate::launch_elevated_via_uac(&resolved_cmd, &cmd_args)?;
                                json!({ "status": "launched_elevated_uac", "command": resolved_cmd })
                            }
                        } else {
                            let st = elevate::open_shell_target(&resolved_cmd, &cmd_args)?;
                            json!({ "status": st, "command": resolved_cmd, "app_name": resolved_name })
                        }
                    }
                }
            }
        }
        other => {
            let hwnd = args.get("hwnd").and_then(|v| v.as_i64()).map(|v| v as isize);
            let query = args.get("query").and_then(|v| v.as_str());
            let rect: Option<[i32; 4]> = args
                .get("rect")
                .and_then(|v| serde_json::from_value(v.clone()).ok());
            let pre_target = input::resolve_window_public(hwnd, query)?;
            let needs_elev =
                pre_target.is_elevated && !elevate::is_current_process_elevated();
            let win = if needs_elev {
                state.elevated.ensure_connected()?;
                state.elevated.manage_window(hwnd, query, other, rect)?
            } else {
                input::manage_window(hwnd, query, other, rect)?
            };
            // Dynamically adapt the orange border when the controlled window is resized/maximized/restored/focused
            if state.overlay_active
                && matches!(other, "maximize" | "restore" | "move_resize" | "focus")
            {
                let (wx, wy, ww, wh) = input::work_area_rect();
                let work = [wx, wy, ww, wh];
                let screen = input::full_screen_rect();
                let new_border = if other == "maximize"
                    || (win.width >= ww - 16 && win.height >= wh - 16)
                {
                    if win.width >= screen[2] - 8 && win.height >= screen[3] - 8 {
                        screen
                    } else {
                        work
                    }
                } else {
                    input::clamp_rect_to_bounds([win.x, win.y, win.width, win.height], work)
                };
                state.active_target_rect = if new_border == work || new_border == screen {
                    None
                } else {
                    Some(new_border)
                };
                state.overlay.show_frame(
                    Some(new_border),
                    format!(
                        "ORBITER{}  Controlling {}",
                        if needs_elev { " [ADMIN]" } else { "" },
                        win.process
                    ),
                );
            }
            json!({ "status": "ok", "action": other, "elevated_helper_used": needs_elev, "window": win })
        }
    };

    Ok(vec![json!({
        "type": "text",
        "text": serde_json::to_string(&result)?
    })])
}

fn tool_ui_map(state: &mut OrbiterState, args: Value) -> Result<Vec<Value>> {
    let hwnd = args.get("hwnd").and_then(|v| v.as_i64()).map(|v| v as isize);
    let query = args.get("query").and_then(|v| v.as_str());
    let read_text = args
        .get("read_text")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if read_text {
        let text = state.uia.read_window_text(hwnd, 4000)?;
        return Ok(vec![json!({
            "type": "text",
            "text": text
        })]);
    }
    let max_elements = args
        .get("max_elements")
        .and_then(|v| v.as_u64())
        .unwrap_or(80) as usize;
    let max_depth = args.get("max_depth").and_then(|v| v.as_u64()).unwrap_or(8) as usize;

    let snap = state.uia.scan(&state.capture, hwnd, max_elements, max_depth)?;
    let compact = if let Some(q) = query {
        let terms: Vec<String> = q
            .split('|')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        let mut lines = Vec::new();
        for e in &snap.elements {
            let nl = e.name.to_ascii_lowercase();
            let rl = e.role.to_ascii_lowercase();
            if terms.is_empty() || terms.iter().any(|t| nl.contains(t) || rl.contains(t)) {
                lines.push(format!(
                    "#{} {} {:?} @ ({},{})",
                    e.id, e.role, e.name, e.center_x, e.center_y
                ));
            }
        }
        format!(
            "ui_map filtered ({}/{} in {:.1}ms):\n{}",
            lines.len(),
            snap.elements.len(),
            snap.scan_ms,
            lines.join("\n")
        )
    } else {
        snap.compact_text()
    };

    Ok(vec![json!({
        "type": "text",
        "text": compact
    })])
}

fn tool_clipboard(args: Value) -> Result<Vec<Value>> {
    let action = args
        .get("action")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("missing action"))?;

    let result = match action {
        "get" => json!({ "text": input::clipboard_get()? }),
        "set" => {
            let text = args
                .get("text")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("clipboard set requires text"))?;
            input::clipboard_set(text)?;
            json!({ "status": "ok", "chars": text.len() })
        }
        other => return Err(anyhow!("unknown clipboard action: {other}")),
    };

    Ok(vec![json!({
        "type": "text",
        "text": serde_json::to_string(&result)?
    })])
}

fn tool_system_context(state: &mut OrbiterState, args: Value) -> Result<Vec<Value>> {
    let app_query = args.get("app_query").and_then(|v| v.as_str());
    let include_apps = args
        .get("include_apps")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let ctx = state.sysctx.snapshot(app_query, include_apps);
    Ok(vec![json!({
        "type": "text",
        "text": serde_json::to_string(&ctx)?
    })])
}

fn tool_annotate(state: &mut OrbiterState, args: Value) -> Result<Vec<Value>> {
    let label = args
        .get("label")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("annotate requires label"))?;
    let duration_ms = args
        .get("duration_ms")
        .and_then(|v| v.as_u64())
        .unwrap_or(5000);

    let (lx, ly, lw, lh) = if let Some(eid) = args.get("element_id").and_then(|v| v.as_u64()) {
        let snap = state
            .uia
            .last_snapshot
            .as_ref()
            .ok_or_else(|| anyhow!("no cached ui_map; call ui_map or observe(som=true) first"))?;
        let el = snap
            .find_by_id(eid as u32)
            .ok_or_else(|| anyhow!("element_id {eid} not found"))?;
        (el.rect.x, el.rect.y, el.rect.width.max(40), el.rect.height.max(28))
    } else {
        let x = args.get("x").and_then(|v| v.as_i64()).unwrap_or(400) as i32;
        let y = args.get("y").and_then(|v| v.as_i64()).unwrap_or(300) as i32;
        let w = args.get("width").and_then(|v| v.as_i64()).unwrap_or(140) as i32;
        let h = args.get("height").and_then(|v| v.as_i64()).unwrap_or(56) as i32;
        (x, y, w, h)
    };

    let (px0, py0) = state.capture.logical_to_physical(lx, ly);
    let (px1, py1) = state.capture.logical_to_physical(lx + lw, ly + lh);
    let rect = [px0, py0, (px1 - px0).max(24), (py1 - py0).max(24)];

    state.overlay.annotate(rect, label, duration_ms);
    let fg_label = input::foreground_window_info()
        .map(|w| format!("{} ({})", w.title, w.process))
        .unwrap_or_else(|| "desktop".into());
    policy::record_audit(&AuditEntry {
        ts_ms: policy::now_epoch_ms(),
        mode: "annotate".into(),
        tool: "annotate".into(),
        action: format!("guide ({lx},{ly} {lw}x{lh})"),
        target: fg_label,
        detail: policy::sanitize_detail(label, false),
        status: "ok".into(),
        ms: 0.2,
    });

    Ok(vec![json!({
        "type": "text",
        "text": serde_json::to_string(&json!({
            "status": "ok",
            "mode": "annotate",
            "rect_physical": rect,
            "label": label,
            "duration_ms": duration_ms
        }))?
    })])
}

fn tool_status(state: &mut OrbiterState, args: Value) -> Result<Vec<Value>> {
    if args
        .get("reset_kill_switch")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        state.kill_switch.reset();
    }
    let mut chat_restored = false;
    if args
        .get("hide_overlay")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        let restore_chat = args
            .get("restore_chat")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        state.overlay.hide();
        state.overlay_active = false;
        state.active_target_rect = None;
        if let Some(snap) = state.saved_chat_window.take() {
            if restore_chat {
                chat_restored = input::restore_chat_if_maximized(snap);
            }
        }
    }

    if args
        .get("elevate")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        state.elevated.ensure_connected()?;
    }
    if args
        .get("stop_elevated")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        state.elevated.disconnect();
    }

    let mut monitor_url: Option<String> = None;
    if args
        .get("open_monitor")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        monitor_url = Some(monitor::ensure_monitor_background(4747, true)?);
    }

    let (pw, ph, lw, lh) = state.capture.screen_dimensions();
    let (cx_phys, cy_phys) = input::cursor_position();
    let (cx, cy) = state.capture.physical_to_logical(cx_phys, cy_phys);
    let fg = input::foreground_window_info();

    let status = json!({
        "engine": "orbiter",
        "version": env!("CARGO_PKG_VERSION"),
        "capture_backend": state.capture.backend_name(),
        "uia_ready": state.uia.is_ready(),
        "kill_switch_aborted": state.kill_switch.is_aborted(),
        "process_elevated": elevate::is_current_process_elevated(),
        "elevated_helper_active": state.elevated.is_active(),
        "chat_restored": chat_restored,
        "audit_log": policy::audit_log_path().to_string_lossy(),
        "monitor_url": monitor_url,
        "stt_backend": crate::voice::detect_stt_backend(),
        "display": {
            "physical": [pw, ph],
            "logical": [lw, lh],
            "max_width": state.capture.max_width
        },
        "cursor_logical": [cx, cy],
        "foreground": fg
    });

    Ok(vec![json!({
        "type": "text",
        "text": serde_json::to_string_pretty(&status)?
    })])
}
