<p align="center">
  <img src="assets/orbiter-banner.jpg" alt="Orbiter — Rust Computer-Use MCP Engine for Antigravity" width="760">
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
  <img src="https://img.shields.io/badge/version-v2.0.0-F97316" alt="Version v2.0.0">
  <img src="https://img.shields.io/badge/Rust-native%202.2%20MB-F97316?logo=rust&logoColor=white" alt="Rust 2.2 MB">
  <img src="https://img.shields.io/badge/OS-Windows%20%7C%20macOS%20%7C%20Linux-0078D4" alt="Windows | macOS | Linux">
  <img src="https://img.shields.io/badge/MCP-Stdio%20JSON--RPC%202.0-111827" alt="MCP Stdio">
</p>

<p align="center">
  <b>Ultra-lightweight native Rust computer-use MCP engine — built &amp; optimized for Antigravity, also compatible with OpenAI Codex CLI &amp; OpenCode.</b>
</p>

<p align="center">
  <b>English</b> · <a href="README.es.md">Español</a>
</p>

Inspired by **Claude Computer Use** (scaled logical grid, batched action loops, precision region zoom, adaptive split-view) and **OpenAI Skydive / Freefall** (GPU capture, frame change detection, scoped UI Automation, `Esc × 2` hardware kill-switch, voice/text command bar, password field protection) — compiled into a single **2.21 MB** native binary with **zero Python, Node.js, or Electron overhead**.

## What's New in v2.0 (v1.1 → v2.0)

- **True Background Mode (`background: true`)**: Capture occluded windows via DWM `PrintWindow(PW_RENDERFULLCONTENT)` and send clicks/typing/scrolls via Win32 `PostMessageW` **without moving your physical mouse, touching your clipboard, or stealing focus** while you keep working in another app.
- **Live Activity & Transparency Panel (`127.0.0.1:4747`)**: Built-in Rust local web dashboard (`orbiter monitor` or `status(open_monitor=true)`) live-streaming `~/.orbiter/audit.jsonl` with mode filters (`background`, `foreground`, `admin`, `annotate`, `fast_cmd`, `blocked`), search, and JSONL export.
- **Zero-Trust Security Hardening**:
  - On-demand Windows UAC elevated helper (`orbiter helper`) for Administrator windows (`iVMS-4200`, Task Manager) protected by `PIPE_REJECT_REMOTE_CLIENTS`, 256-bit `BCryptGenRandom` CSPRNG handshake, and 5-minute idle auto-exit.
  - Sensitive-app & destructive-command guardrails + redacted JSONL audit trail (`IsPassword` never read).
  - SHA-256 verification against `SHA256SUMS.txt` in all installers (`install.ps1`, `install.sh`, `bin/install.mjs`).
- **Skydive & Freefall UX**:
  - **`annotate` MCP tool**: Show / guide spotlight callouts on screen without clicking.
  - **Human-Takeover Interrupt**: Moving your physical mouse `>45 px` during an action batch immediately yields control back to you.
  - **Floating Voice & Text Command Bar (`orbiter bar`, `Ctrl+Shift+Space`)**: Native WinMM 16 kHz microphone capture with automatic VAD silence detection (`orbiter voice`), hybrid STT (Gemini Audio API / local `whisper-cli` / `Win+H`), direct Antigravity `ConversationService` dispatch, and **0-token local Fast-Cmd bypass** (`<1 ms` ES/EN).
- **v2.0 Speed & OS Intelligence**:
  - **`act(uia_direct=true)`**: Direct UI Automation `Invoke`/`Toggle`/`SelectionItem`/`Value` patterns in `<3 ms` without cursor motion.
  - **`ui_map(read_text=true)`**: Structured text & grid extraction without OCR; 900 ms UIA cache (`0.05 ms` cached).
  - **Vectorized DXGI BGRA→RGB + delta JPEG frame cache** (`0.00 ms` resize/encode on static frames) + multi-monitor selection (`observe(monitor=N)`).
  - **`system_context` & launch-by-name**: Per-monitor `dpi_scale`, keyboard layout, user folders, cached Start Menu/Desktop app catalog, and `windows(action="launch", query="AnyDesk")` with `.lnk` & UAC fallback.
  - **Cross-Platform**: Native Windows x64 (`DXGI` + `IUIAutomation`), macOS (`screencapture` + `AXUIElement` + `osascript`), and Linux X11/Wayland backends.

## Measured Performance & Benchmark Comparison

<p align="center">
  <img src="assets/orbiter-benchmarks-en.svg" alt="Orbiter Performance Benchmarks Chart" width="880">
</p>

Measured on the same Windows 11 x64 machine (`1440×900` primary display → `1280×800` JPEG) via `orbiter bench --runs 10 --quality 70` and `freefall bench capture -n 10`:

### 1. Verified Same-Host Benchmark (100% Real Measurements)

| Measured Metric | **Orbiter v2.0.0 (Rust)** | Freefall v0.2.0 *(same PC)* | `cua-driver` *(same PC)* |
| :--- | :---: | :---: | :---: |
| **Raw Screen Grab** | **5.29–14.99 ms** *(DXGI GPU)* | 47.2 ms *(mss CPU)* | — |
| **Delta Frame Resize + JPEG Encode (static)** | **0.00 ms** *(delta cache)* | 3.7 ms *(every frame)* | — |
| **Full Cold Capture + Resize + JPEG (`1280×800`, q70)** | **26.53 ms** | 50.9 ms | — |
| **Screenshot Payload (`1280×800`)** | **78 KB** *(JPEG q70)* | 78 KB *(JPEG q70)* | 459 KB *(PNG)* |
| **Scoped UI Automation (`ui_map`)** | **0.05 ms** cached / **25.47 ms** cold | — | — |
| **0-Token Local Fast-Cmd (`orbiter ask`)** | **0.43 ms** *(0 LLM tokens)* | — | — |
| **Background Click/Type (`PostMessageW`)** | **0.46 ms** *(0 focus steal)* | — | — |
| **Binary / Installer Footprint** | **2.21 MB** *(single `.exe`, no runtime)* | 62.8 MB *(Windows MSI + Python 3.12)* | — |

> **Reproduce these exact numbers on your machine:**
> - Orbiter: `orbiter bench --runs 10 --quality 70`
> - Freefall: `freefall bench capture -n 10`
> - Closed/macOS-only or Docker-only tools (OpenAI Skydive, Claude Computer Use reference) are intentionally excluded from the latency chart and compared only in the verifiable architecture matrix below.

### 2. Token Consumption Benchmark (Real SSMS Workflow)

Measured on the same live SQL Server Management Studio workflow (`New Query` → paste SQL → `Execute` → copy results grid):

| Optimization / Stage | Unoptimized / Single-Step Driver | **Orbiter v2.0.0** | Savings |
| :--- | :---: | :---: | :---: |
| **`ui_map` control lookup (SSMS, 77 controls)** | ~1,200 tokens *(full tree / JSON)* | **~28 tokens** *(`ui_map(query="execute|new query")` → 2/77, 104 chars)* | **-97%** |
| **Screenshot area in `split_view`** | `1280×800` full screen *(includes chat window)* | **Target-only auto-crop** *(0 pixels wasted on Antigravity chat)* | **~40–50%** |
| **Screenshot payload (`1280×800`)** | 459 KB PNG *(`cua-driver`)* | **78 KB JPEG q70** *(5.9× lighter)* | **-83% bytes** |
| **Static screen poll (`skip_if_unchanged: true`)** | ~1,000 vision tokens *(full image)* | **~5 tokens** *(`{"unchanged":true}`)* | **-99.5%** |
| **8-step SSMS query & copy workflow** | 6–8 LLM turns *(re-sends full context each turn)* | **1–2 LLM turns** *(atomic `act` batch + `observe_after: false`)* | **4×–6× fewer turns** |

### 3. Speed, Safety & Effectiveness Matrix

| Capability | **Orbiter v2.0.0** | Claude Computer Use (Ref) | OpenAI Skydive / Freefall | `cua-driver` |
| :--- | :---: | :---: | :---: | :---: |
| Native compiled Rust binary (2.21 MB) | ✅ | ❌ | ⚠️ Partial *(Python brain)* | ❌ |
| GPU Desktop Duplication (`DXGI`) + delta cache | ✅ | ❌ | ❌ *(mss)* | ❌ |
| True Background Mode (`PrintWindow` + `PostMessageW`) | ✅ | ❌ | ❌ | ❌ |
| Live Activity & Transparency Panel (`127.0.0.1:4747`) | ✅ | ❌ | ❌ | ❌ |
| Atomic multi-action batching (`act` + `uia_direct` + `wait_element`) | ✅ | ⚠️ Single tool/turn | ✅ | ❌ |
| Hybrid Grounding (`IUIAutomation` + Set-of-Marks + `read_text`) | ✅ | ❌ *(pixels only)* | ⚠️ UIA only | ⚠️ Slow full tree |
| Adaptive Split View + Full-Screen Auto-Restore | ✅ | ❌ | ❌ | ❌ |
| Live Click-Through HUD + `annotate` Spotlight + Pointer Ring | ✅ | ❌ | ⚠️ macOS drawings only | ⚠️ Heavy overlay |
| Floating Voice & Text Command Bar + Native Mic VAD | ✅ | ❌ | ✅ | ❌ |
| On-Demand Zero-Trust UAC Helper + `Esc × 2` + Human Takeover | ✅ | ❌ | ⚠️ Partial | ❌ |
| Password Field (`IsPassword` / `AXSecureTextField`) Privacy Guard | ✅ | ❌ | ✅ | ❌ |
| Built & Optimized for Antigravity (+ Codex CLI & OpenCode) | ✅ | ❌ | ❌ | ⚠️ Generic |

## MCP Tools (8 Compact Tools)

- `observe` — Fast GPU/GDI JPEG capture (full screen, multi-monitor `monitor: N`, `region` zoom, `background: true` for occluded windows, `som: true`, `skip_if_unchanged: true`).
- `act` — Atomic batch of `click`, `double_click`, `right_click`, `move`, `drag`, `scroll`, `type`, `key`, `hotkey`, `wait_change`, `wait_element`, `sleep` (supports `element_id`, `uia_direct: true`, `background: true`, `dry_run`, and `observe_after`).
- `annotate` — Non-destructive visual spotlight/callout on screen to guide the user without clicking.
- `windows` — Instant Win32/OS window listing (`is_elevated` flag), adaptive `split_view` (auto-restores maximized Antigravity when done), `focus`, `minimize`, `maximize`, `restore`, `close`, `move_resize`, and `launch` (supports app names via `query`).
- `ui_map` — Scoped interactive UI Automation snapshot (cached 900 ms, `query` regex filter, `read_text: true` structured text extraction without OCR).
- `system_context` — Monitors with per-monitor `dpi_scale`, keyboard layout, user folders, and cached Desktop/Start Menu app catalog.
- `clipboard` — Native UTF-16 clipboard `get` / `set`.
- `status` — Display scaling, capture backend, UIA readiness, kill-switch state, `hide_overlay: true`, and `open_monitor: true` (launches Transparency Panel).

## Quick Install by Agent (10 Seconds — No Rust or Admin Required)

Orbiter is **designed and optimized for Antigravity**, and works natively over Stdio MCP with **OpenAI Codex CLI** and **OpenCode** on **Windows, macOS, and Linux**.

---

### 1. Antigravity *(Recommended & Optimized)*
Includes the native plugin (`~/.gemini/config/plugins/orbiter/`), adaptive `split_view`, `SKILL.md` batching playbook, SHA-256 verification, and target-only token cropping.

**One-line install (Windows PowerShell):**
```powershell
irm https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.ps1 | iex
```
**One-line install (macOS & Linux):**
```sh
curl -fsSL https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.sh | sh
```
*(or cross-platform with Node.js 18+: `npx -y github:ZeroSkere/orbiter`)*

**Or paste this prompt directly into Antigravity:**
> ```text
> Install Orbiter (https://github.com/ZeroSkere/orbiter) as my computer-use MCP plugin by running:
> irm https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.ps1 | iex
> Then verify it with orbiter doctor and tell me when to reload MCP Servers.
> ```

Then open a new chat (or reload **Additional Options (...) > MCP Servers**).

---

### 2. OpenAI Codex CLI *(GPT-5 / o3 / codex models)*
Automatically downloads `orbiter` and registers `[mcp_servers.orbiter]` in `~/.codex/config.toml`.

**One-line install:**
```bash
npx -y github:ZeroSkere/orbiter --codex
```
*(or run `install.ps1` / `install.sh`, which auto-detect `~/.codex`)*

**Or paste this prompt directly into Codex CLI:**
> ```text
> Install Orbiter (https://github.com/ZeroSkere/orbiter) as my computer-use MCP server by running:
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
Automatically downloads `orbiter` and registers `mcp.orbiter` in `~/.config/opencode/opencode.json`.

**One-line install:**
```bash
npx -y github:ZeroSkere/orbiter --opencode
```
*(or run `install.ps1` / `install.sh`, which auto-detect `~/.config/opencode`)*

**Or paste this prompt directly into OpenCode:**
> ```text
> Install Orbiter (https://github.com/ZeroSkere/orbiter) as my computer-use MCP server by running:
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

1. Build `orbiter` (or download from [Releases](https://github.com/ZeroSkere/orbiter/releases)):
   ```powershell
   cargo build --release
   ```
2. Copy `antigravity-plugin/` and `target/release/orbiter.exe` (or `orbiter`) into `~/.gemini/config/plugins/orbiter/` and point `mcp_config.json` to your binary path.

</details>

## CLI Usage

```powershell
orbiter mcp                           # Start Stdio MCP server (default)
orbiter bar [--voice]                 # Floating Skydive-style Voice & Text Bar (Ctrl+Shift+Space)
orbiter monitor [--port 4747]         # Open live Activity & Transparency Panel (127.0.0.1:4747)
orbiter voice [--max-secs 10] [--run] # Record from mic with VAD, transcribe & optionally run
orbiter transcribe audio.wav          # Transcribe WAV via Gemini Audio API or local whisper-cli
orbiter ask "open notepad"            # 0-token local fast-cmd or dispatch to Antigravity
orbiter context --apps "chrome|code"  # Inspect monitors/DPI, layout, folders & app catalog
orbiter doctor                        # Check DXGI/GDI capture, DPI, UIA, kill-switch
orbiter bench --runs 10 --quality 70  # Measure real capture/resize/encode/UIA latency
orbiter snap --out shot.jpg --som     # Save screenshot with Set-of-Marks badges
orbiter ui-map                        # Print interactive controls of active window
```

## Orbiter Ecosystem

**Orbiter** is the ultra-low-latency native Rust **Computer-Use Engine** (OS screen, mouse, keyboard, voice, background mode, and UI Automation). Pair it with [**Orbiter Harness**](https://github.com/ZeroSkere/orbiter-harness) for the full autonomous engineering stack:

- **[Orbiter](https://github.com/ZeroSkere/orbiter)** — Native Rust Computer-Use MCP Engine (`DXGI`, `IUIAutomation`, Background Mode, Transparency Panel, Voice Bar, `Esc × 2` kill-switch).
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
