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

## Measured Performance & Benchmark Comparison

<p align="center">
  <img src="assets/orbiter-benchmarks-en.svg" alt="Orbiter v0.2.0 Performance Benchmarks Chart" width="880">
</p>

Measured on the same Windows 11 x64 machine (`1440×900` primary display → `1280×800` JPEG) via `orbiter bench --runs 10` and `freefall run --provider fake:demo`:

### 1. Latency & Footprint Benchmark

| Metric | **Orbiter v0.2.0 (Rust)** | Freefall v0.2.0 *(same host)* | `cua-driver` *(typical)* | Python / Docker Ref *(typical)* |
| :--- | :---: | :---: | :---: | :---: |
| **Runtime / Footprint** | **1.9 MB single `.exe`** (no runtime) | 62.8 MB MSI (Python 3.12 + client) | Node/Python service + deps | Docker + Xvfb + Python (~1+ GB) |
| **Screen Grab** | **5.08 ms** *(DXGI GPU)* | 46.0 ms *(mss)* | 40–120 ms | 80–250 ms |
| **Resize + JPEG Encode** | **21.98 ms** *(SIMD + pure Rust)* | 79.0 ms *(encode only)* | 60–180 ms *(often PNG)* | 90–250 ms *(PNG)* |
| **Total `observe` (full frame)** | **27.05 ms** median / **28.36 ms** p95 | ~125 ms *(obs 547 ms first frame)* | 150–400 ms | 250–600 ms |
| **UI Control Discovery** | **21.69 ms** *(scoped UIA)* | Scoped UIA | 300–2,000 ms *(full tree)* | Vision-only *(no UIA)* |
| **4-Step Action Sequence** *(click → type → key → wait)* | **1 LLM turn** *(atomic `act` batch)* | 1–2 turns *(own planner loop)* | 4–5 LLM turns *(~15–25 s)* | 4–5 LLM turns *(~15–25 s)* |
| **Extra LLM API Key Needed** | **None** *(driven directly by Antigravity)* | Required *(OpenRouter/OpenAI/etc.)* | None *(MCP)* | Required |

> **Methodology:** Orbiter and Freefall numbers were measured directly on the same Windows x64 host (`orbiter bench --runs 10` and `freefall.cli run --provider fake:demo`). Ranges for `cua-driver` and Python/Docker reference stacks reflect typical published/observed architecture overhead. Reproduce locally anytime with `orbiter bench --runs 20`.

### 2. Speed, Safety & Effectiveness Matrix

| Capability | **Orbiter v0.2.0** | Claude Computer Use (Ref) | OpenAI Skydive / Freefall | `cua-driver` |
| :--- | :---: | :---: | :---: | :---: |
| Native compiled Rust binary (<2 MB) | ✅ | ❌ | ⚠️ Partial *(Python brain)* | ❌ |
| GPU Desktop Duplication (`DXGI`) + `BitBlt` fallback | ✅ | ❌ | ❌ *(mss)* | ❌ |
| Atomic multi-action batching (`act` + `observe_after`) | ✅ | ⚠️ Single tool/turn | ✅ | ❌ |
| Event-driven `wait_change` (no blind sleeps) | ✅ | ❌ | ✅ | ❌ |
| Hybrid Grounding (`IUIAutomation` + Set-of-Marks `[1]..[N]`) | ✅ | ❌ *(pixels only)* | ⚠️ UIA only | ⚠️ Slow full tree |
| Precision Region Zoom (`observe(region=...)`) | ✅ | ✅ | ❌ | ⚠️ Separate tool |
| Auto Side-by-Side Split View (`split_view`) | ✅ | ❌ | ❌ | ❌ |
| Live Click-Through HUD + Smooth Pointer Ring | ✅ | ❌ | ⚠️ macOS drawings only | ⚠️ Heavy overlay |
| Hardware `Esc × 2` Kill-Switch + Input Release | ✅ | ❌ | ✅ | ❌ |
| Password Field (`IsPassword`) Privacy Guard | ✅ | ❌ | ✅ | ❌ |
| Built Exclusively for Antigravity (Native MCP Plugin) | ✅ | ❌ | ❌ | ⚠️ Generic |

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

## Quick Install (10 Seconds — No Rust or Admin Required)

Pick whichever method you prefer:

### Option 1 — One-line PowerShell (Windows)
```powershell
irm https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.ps1 | iex
```

### Option 2 — One-line `npx` (Node.js 18+)
```bash
npx -y github:ZeroSkere/orbiter
```

### Option 3 — Copy & Paste into Antigravity
Just paste this prompt directly into any Antigravity chat:

> ```text
> Install Orbiter (https://github.com/ZeroSkere/orbiter) as my Windows computer-use MCP plugin by running:
> irm https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.ps1 | iex
> Then verify it with orbiter doctor and let me know when it's ready.
> ```

After installing, open a new Antigravity chat (or reload **Additional Options (...) > MCP Servers**) and `orbiter` will be active automatically.

<details>
<summary>Manual / Build from Source</summary>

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

</details>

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
