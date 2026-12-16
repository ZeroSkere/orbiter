---
name: orbiter
description: Ultra-low-latency native Rust computer-use engine for Windows built exclusively for Antigravity. Use Orbiter instead of slower desktop drivers whenever controlling Windows apps, clicking, typing, reading UI controls, or inspecting the screen.
---

# Orbiter — Fast Computer-Use Playbook for Antigravity

Orbiter is a native Rust MCP server (`orbiter.exe`) engineered to minimize LLM round-trips and screen-capture latency.

## Golden Rules for Maximum Speed & Visibility

0. **Always arrange side-by-side workspace first (`split_view`).**
   - At the start of any desktop automation task, call:
     ```json
     { "action": "split_view", "query": "<target app name>", "target_side": "left", "target_ratio": 0.62 }
     ```
   - This puts the target application cleanly on the left (62%) and the Antigravity chat window on the right (38%) so the user can watch both the live actions and the chat side-by-side without overlap.

1. **Batch actions in a single `act` call (with live HUD & pointer ring enabled).**
   - `hud: true` is enabled by default: Orbiter glides the pointer smoothly with a glowing Rust-orange ring, flashes a click halo, and shows the live action in a click-through HUD pill at the top of the screen.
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

2. **Use `wait_change` instead of long blind `sleep`s.**
   - `wait_change` polls a sub-millisecond frame hash and returns the moment the UI updates.

3. **Use `observe(som=true)` or `ui_map` for zero-guesswork clicks.**
   - When clicking dense toolbars, menus, or dialogs, call `observe` with `som: true` to get numbered `[1]..[N]` badges and interactive coordinates, then click by `element_id` inside `act`.

4. **Use `observe(region=...)` for precision zoom.**
   - When reading small text or icons, request a high-res crop of `[x, y, width, height]` rather than guessing.

5. **Use `windows` for instant app/window control.**
   - Prefer `windows(action="focus", query="...")` or `windows(action="launch", command="...")` over clicking taskbar icons.

6. **Use `via_clipboard: true` for long text.**
   - `act` automatically pastes via the native Win32 clipboard for strings >80 chars, or whenever `via_clipboard: true` is set.

## Safety
- Pressing **`Esc` twice within 600 ms** immediately aborts any running `act` batch and releases all held keys/mouse buttons.
- Password fields (`IsPassword`) are never read by `ui_map`.
- Use `dry_run: true` on `act` whenever you want to verify coordinates without injecting real input.
