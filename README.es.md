<p align="center">
  <img src="assets/orbiter-banner.jpg" alt="Orbiter — Motor de Computer-Use en Rust para Antigravity" width="760">
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="Licencia: MIT"></a>
  <img src="https://img.shields.io/badge/version-v2.0.0-F97316" alt="Versión v2.0.0">
  <img src="https://img.shields.io/badge/Rust-nativo%202.2%20MB-F97316?logo=rust&logoColor=white" alt="Rust 2.2 MB">
  <img src="https://img.shields.io/badge/OS-Windows%20%7C%20macOS%20%7C%20Linux-0078D4" alt="Windows | macOS | Linux">
  <img src="https://img.shields.io/badge/MCP-Stdio%20JSON--RPC%202.0-111827" alt="MCP Stdio">
</p>

<p align="center">
  <b>Motor nativo de computer-use en Rust ultraligero — optimizado para Antigravity, y también compatible con OpenAI Codex CLI y OpenCode.</b>
</p>

<p align="center">
  <a href="README.md">English</a> · <b>Español</b>
</p>

Inspirado en **Claude Computer Use** (rejilla lógica escalada, lotes de acciones en un solo turno, zoom de precisión por región, pantalla dividida adaptable) y **OpenAI Skydive / Freefall** (captura por GPU, detección de cambios en pantalla, UI Automation acotado, barra de comandos por voz/texto, freno de emergencia `Esc × 2` y protección de campos de contraseña) — compilado en un único binario nativo de **2.21 MB** sin Python, Node.js ni Electron.

## Novedades de v2.0 (v1.1 → v2.0)

- **Modo Background Real (`background: true`)**: Captura ventanas cubiertas vía DWM `PrintWindow(PW_RENDERFULLCONTENT)` y envía clics, escritura y scroll con `PostMessageW` **sin mover tu mouse físico, sin tocar tu portapapeles y sin robarte el foco** mientras sigues trabajando en otra app (ej. WhatsApp Web).
- **Panel de Transparencia y Actividad en Vivo (`127.0.0.1:4747`)**: Dashboard web local en Rust puro (`orbiter monitor` o `status(open_monitor=true)`) que transmite en vivo `~/.orbiter/audit.jsonl` con filtros por modo (`background`, `foreground`, `admin`, `annotate`, `fast_cmd`, `blocked`), búsqueda y exportación JSONL.
- **Hardening de Seguridad Zero-Trust**:
  - Helper elevado UAC bajo demanda (`orbiter helper`) para ventanas de Administrador (`iVMS-4200`, Administrador de tareas) protegido con `PIPE_REJECT_REMOTE_CLIENTS`, handshake CSPRNG de 256 bits (`BCryptGenRandom`) y auto-cierre tras 5 min de inactividad.
  - Guardrails para apps sensibles y comandos destructivos + log de auditoría redactado (`IsPassword` nunca se lee).
  - Verificación SHA-256 contra `SHA256SUMS.txt` en todos los instaladores (`install.ps1`, `install.sh`, `bin/install.mjs`).
- **UX inspirada en Skydive y Freefall**:
  - **Herramienta MCP `annotate`**: Resalta y señala elementos en pantalla sin hacer clic para guiar al usuario.
  - **Interrupción Humana (*Human-Takeover*)**: Mover tu mouse físico `>45 px` durante un lote cede el control de inmediato al usuario.
  - **Barra Flotante de Voz y Texto (`orbiter bar`, `Ctrl+Shift+Space`)**: Grabación nativa del micrófono vía WinMM a 16 kHz con detección automática de silencio (VAD, `orbiter voice`), STT híbrido (Gemini Audio API / `whisper-cli` local / `Win+H`), despacho directo a `ConversationService` de Antigravity y **Fast-Cmd local de 0 tokens** (`<1 ms` en ES/EN).
- **Velocidad y Comprensión del SO en v2.0**:
  - **`act(uia_direct=true)`**: Patrones directos de UI Automation (`Invoke`/`Toggle`/`SelectionItem`/`Value`) en `<3 ms` sin mover el puntero.
  - **`ui_map(read_text=true)`**: Extracción estructurada de texto y tablas sin OCR; caché UIA de 900 ms (`0.05 ms` en caché).
  - **Conversión vectorizada DXGI BGRA→RGB + caché delta JPEG** (`0.00 ms` de resize/encode en frames estáticos) + selección multi-monitor (`observe(monitor=N)`).
  - **`system_context` y lanzamiento por nombre**: `dpi_scale` por monitor, distribución de teclado, carpetas del usuario, catálogo cacheado del Menú Inicio/Escritorio y `windows(action="launch", query="AnyDesk")` con resolución de `.lnk` y UAC.
  - **Multiplataforma**: Backends nativos para Windows x64 (`DXGI` + `IUIAutomation`), macOS (`screencapture` + `AXUIElement` + `osascript`) y Linux X11/Wayland.

## Rendimiento Medido y Comparativa de Benchmarks

<p align="center">
  <img src="assets/orbiter-benchmarks-es.svg" alt="Gráfico de Benchmarks de Rendimiento de Orbiter" width="880">
</p>

Medido en el mismo equipo Windows 11 x64 (`1440×900` → `1280×800` JPEG) ejecutando `orbiter bench --runs 10 --quality 70` y `freefall bench capture -n 10`:

### 1. Benchmark Real Verificado en el Mismo PC (Sin Estimaciones)

| Métrica Medida | **Orbiter v2.0.0 (Rust)** | Freefall v0.2.0 *(mismo PC)* | `cua-driver` *(mismo PC)* |
| :--- | :---: | :---: | :---: |
| **Captura de Pantalla Pura** | **5.29–14.99 ms** *(DXGI GPU)* | 47.2 ms *(mss CPU)* | — |
| **Resize + JPEG Encode en Frame Estático (Delta)** | **0.00 ms** *(caché delta)* | 3.7 ms *(cada frame)* | — |
| **Total en Frío Captura + Resize + JPEG (`1280×800`, q70)** | **26.53 ms** | 50.9 ms | — |
| **Peso de Captura (`1280×800`)** | **78 KB** *(JPEG q70)* | 78 KB *(JPEG q70)* | 459 KB *(PNG)* |
| **UI Automation Acotado (`ui_map`)** | **0.05 ms** en caché / **25.47 ms** en frío | — | — |
| **Fast-Cmd Local 0-Tokens (`orbiter ask`)** | **0.43 ms** *(0 tokens LLM)* | — | — |
| **Clic / Escritura en Background (`PostMessageW`)** | **0.46 ms** *(0 robo de foco)* | — | — |
| **Peso del Binario / Instalador** | **2.21 MB** *(`.exe` único, sin runtime)* | 62.8 MB *(MSI Windows + Python 3.12)* | — |

> **Reproduce estos datos exactos en tu PC:**
> - Orbiter: `orbiter bench --runs 10 --quality 70`
> - Freefall: `freefall bench capture -n 10`
> - Las herramientas cerradas/solo macOS o Docker (OpenAI Skydive, Claude Computer Use) se excluyen intencionalmente del gráfico de latencia para no incluir estimaciones, y se comparan únicamente en la matriz verificable de arquitectura y capacidades de abajo.

### 2. Benchmark de Consumo de Tokens (Flujo Real en SSMS)

Medido en el mismo flujo real sobre SQL Server Management Studio (`New Query` → pegar SQL → `Execute` → copiar grid de resultados):

| Optimización / Etapa | Driver sin optimizar / paso a paso | **Orbiter v2.0.0** | Ahorro |
| :--- | :---: | :---: | :---: |
| **Búsqueda de controles `ui_map` (SSMS, 77 controles)** | ~1,200 tokens *(árbol completo / JSON)* | **~28 tokens** *(`ui_map(query="execute|new query")` → 2/77, 104 chars)* | **-97%** |
| **Área de captura en `split_view`** | `1280×800` pantalla completa *(incluye el chat)* | **Recorte automático solo a la app** *(0 píxeles del chat de Antigravity)* | **~40–50%** |
| **Peso de captura (`1280×800`)** | 459 KB PNG *(`cua-driver`)* | **78 KB JPEG q70** *(5.9× más ligero)* | **-83% bytes** |
| **Sondeo en pantalla sin cambios (`skip_if_unchanged`)** | ~1,000 tokens de visión *(imagen completa)* | **~5 tokens** *(`{"unchanged":true}`)* | **-99.5%** |
| **Flujo de 8 pasos en SSMS (ejecutar y copiar)** | 6–8 turnos LLM *(reenvía historial en cada turno)* | **1–2 turnos LLM** *(lote `act` + `observe_after: false`)* | **4×–6× menos turnos** |

### 3. Matriz de Velocidad, Seguridad y Efectividad

| Capacidad | **Orbiter v2.0.0** | Claude Computer Use (Ref) | OpenAI Skydive / Freefall | `cua-driver` |
| :--- | :---: | :---: | :---: | :---: |
| Binario nativo compilado en Rust (2.21 MB) | ✅ | ❌ | ⚠️ Parcial *(cerebro Python)* | ❌ |
| Captura GPU `DXGI Desktop Duplication` + caché delta | ✅ | ❌ | ❌ *(mss)* | ❌ |
| Modo Background real (`PrintWindow` + `PostMessageW`) | ✅ | ❌ | ❌ | ❌ |
| Panel de Transparencia en vivo (`127.0.0.1:4747`) | ✅ | ❌ | ❌ | ❌ |
| Batching atómico multi-acción (`act` + `uia_direct` + `wait_element`) | ✅ | ⚠️ 1 acción/turno | ✅ | ❌ |
| Grounding híbrido (`IUIAutomation` + Set-of-Marks + `read_text`) | ✅ | ❌ *(solo píxeles)* | ⚠️ Solo UIA | ⚠️ Árbol completo lento |
| Pantalla dividida adaptable + restauración automática | ✅ | ❌ | ❌ | ❌ |
| HUD *click-through* + `annotate` + aro del puntero | ✅ | ❌ | ⚠️ Solo dibujos en macOS | ⚠️ Overlay pesado |
| Barra flotante de Voz/Texto + grabación nativa VAD | ✅ | ❌ | ✅ | ❌ |
| Helper UAC Zero-Trust + `Esc × 2` + Human Takeover | ✅ | ❌ | ⚠️ Parcial | ❌ |
| Protección de contraseñas (`IsPassword` / `AXSecureTextField`) | ✅ | ❌ | ✅ | ❌ |
| Optimizado para Antigravity (+ Codex CLI y OpenCode) | ✅ | ❌ | ❌ | ⚠️ Genérico |

## Herramientas MCP (8 herramientas compactas)

- `observe` — Captura rápida JPEG por GPU/GDI (pantalla completa, multi-monitor `monitor: N`, zoom de `region`, `background: true` para ventanas cubiertas, `som: true` y `skip_if_unchanged: true`).
- `act` — Lote atómico de `click`, `double_click`, `right_click`, `move`, `drag`, `scroll`, `type`, `key`, `hotkey`, `wait_change`, `wait_element`, `sleep` (soporta `element_id`, `uia_direct: true`, `background: true`, `dry_run` y `observe_after`).
- `annotate` — Señalador visual no destructivo en pantalla para guiar al usuario sin hacer clic.
- `windows` — Gestión instantánea Win32/SO: `list` (con `is_elevated`), `split_view` adaptable (restaura Antigravity maximizado al terminar), `focus`, `minimize`, `maximize`, `restore`, `close`, `move_resize` y `launch` (por nombre con `query`).
- `ui_map` — Mapa compacto de controles interactivos vía UI Automation (caché 900 ms, filtro regex `query`, `read_text: true` para leer texto estructurado sin OCR).
- `system_context` — Monitores con `dpi_scale`, distribución de teclado, carpetas del usuario y catálogo cacheado de apps instaladas.
- `clipboard` — Lectura y escritura nativa UTF-16 (`get` / `set`).
- `status` — Resolución/escala de pantalla, backend de captura, estado de UIA, freno de emergencia, `hide_overlay: true` y `open_monitor: true` (abre el Panel de Transparencia).

## Instalación Rápida por Agente (10 segundos — Sin Rust ni Admin)

Orbiter está **diseñado y optimizado para Antigravity**, y funciona de forma nativa por MCP Stdio con **OpenAI Codex CLI** y **OpenCode** en **Windows, macOS y Linux**.

---

### 1. Antigravity *(Recomendado y Optimizado)*
Incluye el plugin nativo (`~/.gemini/config/plugins/orbiter/`), `split_view` adaptable, `SKILL.md` con batching, verificación SHA-256 y recorte automático para ahorrar tokens.

**Instalación en 1 línea (Windows PowerShell):**
```powershell
irm https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.ps1 | iex
```
**Instalación en 1 línea (macOS y Linux):**
```sh
curl -fsSL https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.sh | sh
```
*(o multiplataforma con Node.js 18+: `npx -y github:ZeroSkere/orbiter`)*

**O pega este prompt directo en Antigravity:**
> ```text
> Instala Orbiter (https://github.com/ZeroSkere/orbiter) como mi plugin MCP de computer-use ejecutando:
> irm https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.ps1 | iex
> Luego verifícalo con orbiter doctor y avísame para recargar los MCP Servers.
> ```

Al terminar, abre un chat nuevo (o recarga en **Additional Options (...) > MCP Servers**).

---

### 2. OpenAI Codex CLI *(Modelos GPT-5 / o3 / codex)*
Descarga `orbiter` y registra automáticamente `[mcp_servers.orbiter]` en `~/.codex/config.toml`.

**Instalación en 1 línea:**
```bash
npx -y github:ZeroSkere/orbiter --codex
```
*(o ejecuta `install.ps1` / `install.sh`, que auto-detectan `~/.codex`)*

**O pega este prompt directo en Codex CLI:**
> ```text
> Instala Orbiter (https://github.com/ZeroSkere/orbiter) como mi servidor MCP de computer-use ejecutando:
> npx -y github:ZeroSkere/orbiter --codex
> Verifica que ~/.codex/config.toml tenga [mcp_servers.orbiter] y corre orbiter doctor.
> ```

<details>
<summary>Configuración manual para ~/.codex/config.toml</summary>

```toml
[mcp_servers.orbiter]
command = "C:/Users/<TU_USUARIO>/.gemini/config/plugins/orbiter/bin/orbiter.exe"
args = ["mcp", "--max-width", "1280"]
```

*(Tip: en Codex CLI puedes pasar `chat_query: "WindowsTerminal"` o `"Code"` en `split_view` para fijar tu terminal/editor a la izquierda y la app objetivo a la derecha.)*

</details>

---

### 3. OpenCode *(Cualquier modelo configurado en OpenCode)*
Descarga `orbiter` y registra automáticamente `mcp.orbiter` en `~/.config/opencode/opencode.json`.

**Instalación en 1 línea:**
```bash
npx -y github:ZeroSkere/orbiter --opencode
```
*(o ejecuta `install.ps1` / `install.sh`, que auto-detectan `~/.config/opencode`)*

**O pega este prompt directo en OpenCode:**
> ```text
> Instala Orbiter (https://github.com/ZeroSkere/orbiter) como mi servidor MCP de computer-use ejecutando:
> npx -y github:ZeroSkere/orbiter --opencode
> Verifica que ~/.config/opencode/opencode.json tenga mcp.orbiter habilitado y corre orbiter doctor.
> ```

<details>
<summary>Configuración manual para ~/.config/opencode/opencode.json</summary>

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "orbiter": {
      "type": "local",
      "command": [
        "C:/Users/<TU_USUARIO>/.gemini/config/plugins/orbiter/bin/orbiter.exe",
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
<summary>Compilar desde el código fuente (Rust)</summary>

1. Compila `orbiter` (o descárgalo desde [Releases](https://github.com/ZeroSkere/orbiter/releases)):
   ```powershell
   cargo build --release
   ```
2. Copia `antigravity-plugin/` y `target/release/orbiter.exe` (o `orbiter`) en `~/.gemini/config/plugins/orbiter/` y apunta `mcp_config.json` a la ruta de tu binario.

</details>

## Uso desde la CLI

```powershell
orbiter mcp                           # Inicia el servidor MCP por Stdio (por defecto)
orbiter bar [--voice]                 # Barra flotante de Voz y Texto (Ctrl+Shift+Space)
orbiter monitor [--port 4747]         # Abre el Panel de Transparencia en vivo (127.0.0.1:4747)
orbiter voice [--max-secs 10] [--run] # Graba del micrófono con VAD, transcribe y opcionalmente ejecuta
orbiter transcribe audio.wav          # Transcribe WAV vía Gemini Audio API o whisper-cli local
orbiter ask "abre notepad"            # Fast-cmd local de 0 tokens o despacho a Antigravity
orbiter context --apps "chrome|code"  # Inspecciona monitores/DPI, teclado, carpetas y apps
orbiter doctor                        # Verifica captura DXGI/GDI, DPI, UIA y freno Esc x2
orbiter bench --runs 10 --quality 70  # Mide latencia real de captura, resize, JPEG y UIA
orbiter snap --out shot.jpg --som     # Guarda una captura con etiquetas Set-of-Marks
orbiter ui-map                        # Muestra los controles interactivos de la ventana activa
```

## Ecosistema Orbiter

**Orbiter** es el **Motor Nativo de Computer-Use** en Rust de ultra baja latencia (pantalla, mouse, teclado, voz, modo background y UI Automation). Combínalo con [**Orbiter Harness**](https://github.com/ZeroSkere/orbiter-harness) para el stack completo de ingeniería autónoma:

- **[Orbiter](https://github.com/ZeroSkere/orbiter)** — Motor MCP nativo de Computer-Use en Rust (`DXGI`, `IUIAutomation`, Modo Background, Panel de Transparencia, Barra de Voz, freno `Esc × 2`).
- **[Orbiter Harness](https://github.com/ZeroSkere/orbiter-harness)** — Agente de Código Autónomo en CLI (`orbiter`, `orbiter code`, `orbiter loop --until`), Harness de Escritorio Multi-Suscripción en bandeja del sistema, enjambres en `git worktree` y extensión de Chrome con animación en vivo.

Instala **Orbiter Harness** (Windows / macOS / Linux):
```powershell
# Windows (PowerShell)
irm https://raw.githubusercontent.com/ZeroSkere/orbiter-harness/main/install.ps1 | iex
```
```sh
# macOS y Linux
curl -fsSL https://raw.githubusercontent.com/ZeroSkere/orbiter-harness/main/install.sh | sh
```

## Licencia

MIT — ver [LICENSE](LICENSE).
