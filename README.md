<p align="center">
  <img src="assets/orbiter-banner.jpg" alt="Orbiter — Rust Computer-Use MCP Engine for Antigravity" width="760">
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
  <img src="https://img.shields.io/badge/Rust-native%201.9%20MB-F97316?logo=rust&logoColor=white" alt="Rust 1.9 MB">
  <img src="https://img.shields.io/badge/Windows-x64%20DXGI%20%2B%20UIA-0078D4?logo=windows&logoColor=white" alt="Windows x64">
  <img src="https://img.shields.io/badge/MCP-Stdio%20JSON--RPC%202.0-111827" alt="MCP Stdio">
</p>

<p align="center">
  <b>Ultra-lightweight native Rust computer-use MCP engine — built &amp; optimized for Antigravity, also compatible with OpenAI Codex CLI &amp; OpenCode.</b>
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

### 1. Verified Same-Host Benchmark (100% Real Measurements)

Measured head-to-head on the same Windows 11 x64 host (`1440×900` → `1280×800`, 10-run medians, zero estimates):

| Measured Metric | **Orbiter v0.2.0 (Rust)** | Freefall v0.2.0 *(same PC)* | `cua-driver` *(same PC)* |
| :--- | :---: | :---: | :---: |
| **Raw Screen Grab** | **5.29 ms** *(DXGI GPU)* | 47.2 ms *(mss CPU)* | — |
| **Total Capture + Resize + Encode (`1280×800`, q70)** | **26.53 ms** *(grab 5.29 + resize 6.99 + JPEG 13.94)* | 50.9 ms *(grab 47.2 + JPEG 3.7)* | — |
| **Screenshot Payload (`1280×800`)** | **78 KB** *(JPEG q70)* | 78 KB *(JPEG q70)* | 459 KB *(PNG)* |
| **Scoped UI Automation (`ui_map`)** | **25.47 ms** median *(30.19 ms p95)* | — | — |
| **Binary / Installer Footprint** | **1.93 MB** *(single `.exe`, no runtime)* | 62.8 MB *(Windows MSI + Python 3.12)* | — |

> **Reproduce these exact numbers on your machine:**
> - Orbiter: `orbiter bench --runs 10 --quality 70`
> - Freefall: `freefall bench capture -n 10`
> - Closed/macOS-only or Docker-only tools (OpenAI Skydive, Claude Computer Use reference) are intentionally excluded from the latency chart and compared only in the verifiable architecture matrix below.

### 2. Token Consumption Benchmark (Real SSMS Workflow)

Measured on the same live SQL Server Management Studio workflow (`New Query` → paste SQL → `Execute` → copy results grid):

| Optimization / Stage | Unoptimized / Single-Step Driver | **Orbiter v0.4.0** | Savings |
| :--- | :---: | :---: | :---: |
| **`ui_map` control lookup (SSMS, 77 controls)** | ~1,200 tokens *(full tree / JSON)* | **~28 tokens** *(`ui_map(query="execute|new query")` → 2/77, 104 chars)* | **-97%** |
| **Screenshot area in `split_view`** | `1280×800` full screen *(includes chat window)* | **Target-only auto-crop** *(0 pixels wasted on Antigravity chat)* | **~40–50%** |
| **Screenshot payload (`1280×800`)** | 459 KB PNG *(`cua-driver`)* | **78 KB JPEG q70** *(5.9× lighter)* | **-83% bytes** |
| **Static screen poll (`skip_if_unchanged: true`)** | ~1,000 vision tokens *(full image)* | **~5 tokens** *(`{"unchanged":true}`)* | **-99.5%** |
| **8-step SSMS query & copy workflow** | 6–8 LLM turns *(re-sends full context each turn)* | **1–2 LLM turns** *(atomic `act` batch + `observe_after: false`)* | **4×–6× fewer turns** |

### 3. Speed, Safety & Effectiveness Matrix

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

## Quick Install by Agent (10 Seconds — No Rust or Admin Required)

Orbiter is **designed and optimized for Antigravity**, and works natively over Stdio MCP with **OpenAI Codex CLI** and **OpenCode**.

---

### 1. Antigravity *(Recommended & Optimized)*
Includes the native plugin (`~/.gemini/config/plugins/orbiter/`), auto 50/50 `split_view`, `SKILL.md` batching playbook, and target-only token cropping.

**One-line install:**
```powershell
irm https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.ps1 | iex
```
*(or with Node.js 18+: `npx -y github:ZeroSkere/orbiter`)*

**Or paste this prompt directly into Antigravity:**
> ```text
> Install Orbiter (https://github.com/ZeroSkere/orbiter) as my Windows computer-use MCP plugin by running:
> irm https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.ps1 | iex
> Then verify it with orbiter doctor and tell me when to reload MCP Servers.
> ```

Then open a new chat (or reload **Additional Options (...) > MCP Servers**).

---

### 2. OpenAI Codex CLI *(GPT-5 / o3 / codex models)*
Automatically downloads `orbiter.exe` and registers `[mcp_servers.orbiter]` in `~/.codex/config.toml`.

**One-line install:**
```bash
npx -y github:ZeroSkere/orbiter --codex
```
*(or run `irm https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.ps1 | iex`, which auto-detects `~/.codex`)*

**Or paste this prompt directly into Codex CLI:**
> ```text
> Install Orbiter (https://github.com/ZeroSkere/orbiter) as my Windows computer-use MCP server by running:
> npx -y github:ZeroSkere/orbiter --codex
> Verify ~/.codex/config.toml has [mcp_servers.orbiter] and run orbiter doctor.
> ```

<details>
<summary>Manual ~/.codex/config.toml snippet</summary>

```toml
[mcp_servers.orbiter]
command = "C:/Users/<YOU>/.gemini/config/plugins/orbiter/bin/orbiter.exe"
args = ["mcp", "--max-width", "1280"]
```

*(Tip: in Codex CLI, pass `chat_query: "WindowsTerminal"` or `"Code"` to `split_view` to snap your terminal/editor on the left and the target app on the right.)*

</details>

---

### 3. OpenCode *(Any model configured in OpenCode)*
Automatically downloads `orbiter.exe` and registers `mcp.orbiter` in `~/.config/opencode/opencode.json`.

**One-line install:**
```bash
npx -y github:ZeroSkere/orbiter --opencode
```
*(or run `irm https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.ps1 | iex`, which auto-detects `~/.config/opencode`)*

**Or paste this prompt directly into OpenCode:**
> ```text
> Install Orbiter (https://github.com/ZeroSkere/orbiter) as my Windows computer-use MCP server by running:
> npx -y github:ZeroSkere/orbiter --opencode
> Verify ~/.config/opencode/opencode.json has mcp.orbiter enabled and run orbiter doctor.
> ```

<details>
<summary>Manual ~/.config/opencode/opencode.json snippet</summary>

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "orbiter": {
      "type": "local",
      "command": [
        "C:/Users/<YOU>/.gemini/config/plugins/orbiter/bin/orbiter.exe",
        "mcp",
        "--max-width",
        "1280"
      ],
      "enabled": true
    }
  }
}
```

</details>

---

<details>
<summary>Build from Source (Rust)</summary>

1. Build `orbiter.exe` (or download from [Releases](https://github.com/ZeroSkere/orbiter/releases)):
   ```powershell
   cargo build --release
   ```
2. Copy `antigravity-plugin/` and `target/release/orbiter.exe` into `~/.gemini/config/plugins/orbiter/` and point `mcp_config.json` to your `orbiter.exe` path.

</details>

## CLI Usage

```powershell
orbiter doctor                 # Check DXGI/GDI capture, DPI, UIA, kill-switch
orbiter bench --runs 10        # Measure real capture/resize/encode/UIA latency
orbiter snap --out shot.jpg --som  # Save screenshot with Set-of-Marks badges
orbiter ui-map                 # Print interactive controls of active window
orbiter mcp                    # Start Stdio MCP server (default)
```

## Orbiter Ecosystem

**Orbiter** is the ultra-low-latency native Rust **Computer-Use Engine** (OS screen, mouse, keyboard, and Windows UI Automation). Pair it with [**Orbiter Harness**](https://github.com/ZeroSkere/orbiter-harness) for the full autonomous engineering stack:

- **[Orbiter](https://github.com/ZeroSkere/orbiter)** — Native Rust Computer-Use MCP Engine (`DXGI`, `IUIAutomation`, Set-of-Marks, `Esc × 2` kill-switch).
- **[Orbiter Harness](https://github.com/ZeroSkere/orbiter-harness)** — Autonomous Coding-Agent CLI (`orbiter`, `orbiter code`, `orbiter loop --until`), Multi-Subscription Desktop Harness with Windows System Tray, isolated `git worktree` swarms, and Chrome Extension with live on-page animation.

Install **Orbiter Harness** (Windows / macOS / Linux):
```powershell
# Windows (PowerShell)
irm https://raw.githubusercontent.com/ZeroSkere/orbiter-harness/main/install.ps1 | iex
```
```sh
# macOS & Linux
curl -fsSL https://raw.githubusercontent.com/ZeroSkere/orbiter-harness/main/install.sh | sh
```

## License

MIT — see [LICENSE](LICENSE).
