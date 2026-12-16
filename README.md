<p align="center">
  <img src="assets/orbiter-banner.jpg" alt="Orbiter — Rust Computer-Use MCP Engine for Antigravity" width="760">
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
  <img src="https://img.shields.io/badge/Rust-native%201.8%20MB-F97316?logo=rust&logoColor=white" alt="Rust 1.8 MB">
  <img src="https://img.shields.io/badge/Windows-x64%20DXGI%20%2B%20UIA-0078D4?logo=windows&logoColor=white" alt="Windows x64">
  <img src="https://img.shields.io/badge/MCP-Stdio%20JSON--RPC%202.0-111827" alt="MCP Stdio">
</p>

<p align="center">
  <b>Ultra-lightweight native Rust computer-use MCP engine built exclusively for Antigravity.</b>
</p>

<p align="center">
  <b>English</b> · <a href="README.es.md">Español</a>
</p>

Inspired by **Claude Computer Use** (scaled logical grid, batched action loops, precision region zoom) and **OpenAI Skydive / Freefall** (GPU capture, frame change detection, scoped UI Automation, `Esc × 2` hardware kill-switch, password field protection) — compiled into a single **~1.8 MB** Windows executable with **zero Python, Node.js, or Electron overhead**.

## Measured Performance (Windows x64, 1440×900 → 1280×800 JPEG)

Measured with `orbiter bench --runs 10`:

| Stage | Median | p95 |
| :--- | ---: | ---: |
| GPU screen grab (`DXGI Desktop Duplication`) | **5.08 ms** | 5.25 ms |
| SIMD resize (`fast_image_resize`) | **7.58 ms** | 7.90 ms |
| JPEG encode (`jpeg-encoder`, ~88 KB) | **14.40 ms** | 15.43 ms |
| **Total `observe` (grab + resize + JPEG)** | **27.05 ms** | **28.36 ms** |
| Scoped `ui_map` (`IUIAutomation`, active window) | **21.69 ms** | 22.18 ms |
| Binary size (`target/release/orbiter.exe`) | **1.8 MB** | — |

## Why Orbiter is Faster than Generic Desktop Drivers

1. **Atomic Batched Actions (`act`)**: Chain `click → type → key → wait_change` in **one** MCP tool call and receive the post-action JPEG screenshot in the exact same turn — eliminating 3–5× LLM round-trips.
2. **GPU Capture + Change Detection**: DirectX (`DXGI Desktop Duplication`) with automatic `BitBlt` fallback, zero-copy static-frame reuse, and `wait_change` sub-millisecond frame hashing so the agent never wastes seconds on blind sleeps.
3. **Hybrid Grounding (`ui_map` + Set-of-Marks)**: Scoped Windows UI Automation scans interactive controls in the foreground window in ~22 ms and can render `[1]..[N]` badges directly onto the JPEG (`observe(som=true)`) for zero-guesswork `element_id` clicks.
4. **Precision Region Zoom**: `observe(region={x,y,width,height})` returns a crisp high-res crop for reading small text or dense UI toolbars.
5. **Side-by-Side Split View (`windows(action="split_view")`)**: Automatically places the target application on the left (62%) and the Antigravity chat on the right (38%), respecting the Windows taskbar so you can watch both side-by-side.
6. **Live Visual Agent HUD & Pointer Ring (`hud: true`)**: Smooth ease-out pointer glide, glowing Rust-orange cursor ring with amber click halo, and a click-through top HUD pill showing the active step in real time without stealing focus.
7. **Hardware-Level Safety**: Pressing **`Esc` twice within 600 ms** immediately aborts any running action batch and releases all held keys and mouse buttons. `ui_map` never reads `IsPassword` fields.

## MCP Tools (6 Compact Tools)

- `observe` — Fast GPU/GDI JPEG capture (full screen or `region` zoom, optional `som: true` and `ui_map: true`).
- `act` — Atomic batch of `click`, `double_click`, `right_click`, `move`, `drag`, `scroll`, `type`, `key`, `hotkey`, `wait_change`, `sleep` (supports `element_id`, `dry_run`, and `observe_after`).
- `windows` — Instant Win32 window listing, `split_view` (app + Antigravity side-by-side), `focus`, `minimize`, `maximize`, `restore`, `close`, `move_resize`, and `launch`.
- `ui_map` — Scoped interactive UI Automation snapshot of the foreground (or target) window.
- `clipboard` — Native Win32 UTF-16 clipboard `get` / `set`.
- `status` — Display scaling, capture backend, UIA readiness, and kill-switch state.

## Install as an Antigravity Plugin

1. Build `orbiter.exe` (or download from [Releases](https://github.com/ZeroSkere/orbiter/releases)):
   ```powershell
   cargo build --release
   ```
2. Copy `antigravity-plugin/` and `target/release/orbiter.exe` into `~/.gemini/config/plugins/orbiter/` and point `mcp_config.json` to your `orbiter.exe` path:
   ```json
   {
     "mcpServers": {
       "orbiter": {
         "command": "C:/Users/<YOU>/.gemini/config/plugins/orbiter/bin/orbiter.exe",
         "args": ["mcp", "--max-width", "1280"]
       }
     }
   }
   ```

## CLI Usage

```powershell
orbiter doctor                 # Check DXGI/GDI capture, DPI, UIA, kill-switch
orbiter bench --runs 10        # Measure real capture/resize/encode/UIA latency
orbiter snap --out shot.jpg --som  # Save screenshot with Set-of-Marks badges
orbiter ui-map                 # Print interactive controls of active window
orbiter mcp                    # Start Stdio MCP server (default)
```

## License

MIT — see [LICENSE](LICENSE).
