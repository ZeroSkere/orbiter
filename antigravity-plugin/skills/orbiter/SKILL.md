---
name: orbiter
description: Ultra-low-latency native Rust computer-use engine for Windows built exclusively for Antigravity. Use Orbiter instead of slower desktop drivers whenever controlling Windows apps, clicking, typing, reading UI controls, or inspecting the screen.
---

# Orbiter — Fast Computer-Use Playbook for Antigravity

Orbiter is a native Rust MCP server (`orbiter.exe`) engineered to minimize LLM round-trips and screen-capture latency.

## Golden Rules for Maximum Speed & Visibility

0. **MANDATORY FIRST STEP — Arrange side-by-side workspace (`split_view`).**
   - Before observing or acting on any desktop application, ALWAYS call:
     ```json
     { "action": "split_view", "query": "<target app name>", "target_side": "right", "target_ratio": 0.50 }
     ```
   - This puts **Antigravity chat on the left (50%)**, the **target app on the right (50%)**, focuses the target app, and illuminates the **glowing orange active border** around the target app so the user can watch everything live side-by-side.
   - When the entire task is finished, ALWAYS call `status(hide_overlay=true)` — this turns off the glowing orange border AND automatically restores Antigravity back to full-screen/maximized if it was maximized before `split_view` (Claude Computer Use behavior).

1. **Batch actions in a single `act` call (with live HUD & pointer ring enabled).**
   - `hud: true` is enabled by default: Orbiter glides the pointer smoothly (~170 ms) with a bright 58px Rust-orange tracking ring, flashes an amber click ripple, keeps the glowing orange border lit, and shows the active step in the top HUD pill.
   - Never make separate tool calls for click → type → Enter → screenshot.
   - Instead, send one `act` call with:
     ```json
     {
       "actions": [
         { "type": "click", "x": 420, "y": 82 },
         { "type": "type", "text": "https://github.com/ZeroSkere/orbiter" },
         { "type": "key", "key": "enter" },
         { "type": "wait_change", "timeout_ms": 1800 }
       ],
       "observe_after": true
     }
     ```
   - `observe_after: true` (default) returns the resulting screenshot in the exact same turn.

2. **Use `wait_change` and `wait_element` instead of long blind `sleep`s.**
   - `wait_change` polls a sub-millisecond frame hash and returns the moment the UI updates.
   - `wait_element` waits until a matching UI Automation control appears (`query` / `role`) before continuing the batch.

3. **Token-saving rules (60–75% fewer tokens):**
   - When `split_view` is active, `observe` and `act(observe_after=true)` automatically crop screenshots to ONLY the controlled app (`crop_logical`), cutting vision tokens in half while keeping the app 2× sharper.
   - Use `ui_map(query="execute|new query")` instead of dumping all 80 controls (~35 tokens instead of ~1,200). Use `ui_map(read_text=true)` to extract structured text/tables without OCR.
   - Prefer `act` with `element_id` + `uia_direct: true` (`v2.0+`) for `<3 ms` direct UI Automation pattern execution (`Invoke`/`Toggle`/`SelectionItem`/`Value`) without moving the pointer.
   - Set `observe_after: false` on `act` when you only need clipboard output (`Ctrl+A` → `Ctrl+C` → `clipboard(action="get")`).
   - Use `skip_if_unchanged: true` on polling `observe` calls.

4. **Use `observe(region=...)` and `observe(monitor=N)` for precision zoom & multi-monitor.**
   - When reading small text or icons, request a high-res crop of `[x, y, width, height]` rather than guessing.
   - Pass `monitor: N` to capture a specific display on multi-monitor setups (discover monitor indices and `dpi_scale` via `system_context`).

5. **Use `system_context` & `windows` for instant OS awareness and app control.**
   - Call `system_context(app_query="ssms|ivms|chrome")` to discover exact user shortcuts, installed apps, multi-monitor layout, keyboard language, and folders without guessing paths.
   - Prefer `windows(action="focus", query="...")` or `windows(action="launch", query="AnyDesk")` (resolves Start Menu / Desktop `.lnk` by name) over clicking taskbar icons.

6. **Use `background: true` (`v1.1.0+`) when the user does NOT want to be interrupted.**
   - Pass `hwnd` to `observe(hwnd=<id>, background=true)` and `target_hwnd` to `act(target_hwnd=<id>, background=true, actions=[...])`.
   - Orbiter captures the occluded window via `PrintWindow(PW_RENDERFULLCONTENT)` and injects clicks/typing/keys via `PostMessageW` — **never moves the user's mouse, never touches their clipboard, and never steals focus** (so the user can keep chatting in WhatsApp Web uninterrupted).

7. **Use `via_clipboard: true` for long text (foreground mode).**
   - `act` automatically pastes via the native Win32 clipboard for strings >80 chars, or whenever `via_clipboard: true` is set.

## Safety, Transparency & Elevated (Admin) Apps
- Pressing **`Esc` twice within 600 ms** OR **moving your physical mouse >45 px (Human-Takeover)** immediately aborts/yields any running `act` batch and releases all held keys/mouse buttons.
- **Safety Policy Guardrail (`v1.2.0+`):** Automated input on sensitive apps (password managers like 1Password/Bitwarden/KeePass) or destructive command patterns is blocked by default unless `allow_sensitive: true` is passed after explicit user confirmation.
- **Full Transparency (`orbiter monitor` / `status(open_monitor=true)`):** Every foreground, background, admin, guide (`annotate`), and blocked action is recorded locally in `~/.orbiter/audit.jsonl` (with sensitive payloads redacted) and viewable live at `http://127.0.0.1:4747`.
- **Show / Guide Mode (`annotate`):** Highlight a button, region, or `element_id` with a glowing orange spotlight + callout label WITHOUT clicking to guide the user visually.
- **Automatic UAC Elevation (`v0.6.0+`):** `windows(action="list")` reports `is_elevated: true` on Administrator apps (e.g., iVMS-4200, Task Manager). Orbiter triggers a standard Windows UAC prompt (`runas`) once and routes via an authenticated CSPRNG local Named Pipe (`PIPE_REJECT_REMOTE_CLIENTS`, 5-min idle auto-shutdown).
- Use `dry_run: true` on `act` whenever you want to verify coordinates without injecting real input.
