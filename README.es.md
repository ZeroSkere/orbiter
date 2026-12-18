<p align="center">
  <img src="assets/orbiter-banner.jpg" alt="Orbiter — Motor de Computer-Use en Rust para Antigravity" width="760">
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="Licencia: MIT"></a>
  <img src="https://img.shields.io/badge/Rust-nativo%201.9%20MB-F97316?logo=rust&logoColor=white" alt="Rust 1.9 MB">
  <img src="https://img.shields.io/badge/Windows-x64%20DXGI%20%2B%20UIA-0078D4?logo=windows&logoColor=white" alt="Windows x64">
  <img src="https://img.shields.io/badge/MCP-Stdio%20JSON--RPC%202.0-111827" alt="MCP Stdio">
</p>

<p align="center">
  <b>Motor nativo de computer-use en Rust ultraligero — optimizado para Antigravity, y también compatible con OpenAI Codex CLI y OpenCode.</b>
</p>

<p align="center">
  <a href="README.md">English</a> · <b>Español</b>
</p>

Inspirado en **Claude Computer Use** (rejilla lógica escalada, lotes de acciones en un solo turno, zoom de precisión por región) y **OpenAI Skydive / Freefall** (captura por GPU, detección de cambios en pantalla, UI Automation acotado, freno de emergencia `Esc × 2` y protección de campos de contraseña) — compilado en un único ejecutable nativo de Windows de **~1.9 MB** sin Python, Node.js ni Electron.

## Rendimiento Medido y Comparativa de Benchmarks

<p align="center">
  <img src="assets/orbiter-benchmarks-es.svg" alt="Gráfico de Benchmarks de Rendimiento de Orbiter v0.2.0" width="880">
</p>

Medido en el mismo equipo Windows 11 x64 (`1440×900` → `1280×800` JPEG) ejecutando `orbiter bench --runs 10` y `freefall run --provider fake:demo`:

### 1. Benchmark Real Verificado en el Mismo PC (Sin Estimaciones)

Medido cara a cara en el mismo equipo Windows 11 x64 (`1440×900` → `1280×800`, mediana de 10 corridas, cero estimaciones):

| Métrica Medida | **Orbiter v0.2.0 (Rust)** | Freefall v0.2.0 *(mismo PC)* | `cua-driver` *(mismo PC)* |
| :--- | :---: | :---: | :---: |
| **Captura de Pantalla Pura** | **5.29 ms** *(DXGI GPU)* | 47.2 ms *(mss CPU)* | — |
| **Total Captura + Resize + Encode (`1280×800`, q70)** | **26.53 ms** *(grab 5.29 + resize 6.99 + JPEG 13.94)* | 50.9 ms *(grab 47.2 + JPEG 3.7)* | — |
| **Peso de Captura (`1280×800`)** | **78 KB** *(JPEG q70)* | 78 KB *(JPEG q70)* | 459 KB *(PNG)* |
| **UI Automation Acotado (`ui_map`)** | **25.47 ms** mediana *(30.19 ms p95)* | — | — |
| **Peso del Binario / Instalador** | **1.93 MB** *(`.exe` único, sin runtime)* | 62.8 MB *(MSI Windows + Python 3.12)* | — |

> **Reproduce estos datos exactos en tu PC:**
> - Orbiter: `orbiter bench --runs 10 --quality 70`
> - Freefall: `freefall bench capture -n 10`
> - Las herramientas cerradas/solo macOS o Docker (OpenAI Skydive, Claude Computer Use) se excluyen intencionalmente del gráfico de latencia para no incluir estimaciones, y se comparan únicamente en la matriz verificable de arquitectura y capacidades de abajo.

### 2. Benchmark de Consumo de Tokens (Flujo Real en SSMS)

Medido en el mismo flujo real sobre SQL Server Management Studio (`New Query` → pegar SQL → `Execute` → copiar grid de resultados):

| Optimización / Etapa | Driver sin optimizar / paso a paso | **Orbiter v0.4.0** | Ahorro |
| :--- | :---: | :---: | :---: |
| **Búsqueda de controles `ui_map` (SSMS, 77 controles)** | ~1,200 tokens *(árbol completo / JSON)* | **~28 tokens** *(`ui_map(query="execute|new query")` → 2/77, 104 chars)* | **-97%** |
| **Área de captura en `split_view`** | `1280×800` pantalla completa *(incluye el chat)* | **Recorte automático solo a la app** *(0 píxeles del chat de Antigravity)* | **~40–50%** |
| **Peso de captura (`1280×800`)** | 459 KB PNG *(`cua-driver`)* | **78 KB JPEG q70** *(5.9× más ligero)* | **-83% bytes** |
| **Sondeo en pantalla sin cambios (`skip_if_unchanged`)** | ~1,000 tokens de visión *(imagen completa)* | **~5 tokens** *(`{"unchanged":true}`)* | **-99.5%** |
| **Flujo de 8 pasos en SSMS (ejecutar y copiar)** | 6–8 turnos LLM *(reenvía historial en cada turno)* | **1–2 turnos LLM** *(lote `act` + `observe_after: false`)* | **4×–6× menos turnos** |

### 3. Matriz de Velocidad, Seguridad y Efectividad

| Capacidad | **Orbiter v0.2.0** | Claude Computer Use (Ref) | OpenAI Skydive / Freefall | `cua-driver` |
| :--- | :---: | :---: | :---: | :---: |
| Binario nativo compilado en Rust (<2 MB) | ✅ | ❌ | ⚠️ Parcial *(cerebro Python)* | ❌ |
| Captura GPU `DXGI Desktop Duplication` + fallback `BitBlt` | ✅ | ❌ | ❌ *(mss)* | ❌ |
| Batching atómico multi-acción (`act` + `observe_after`) | ✅ | ⚠️ 1 acción/turno | ✅ | ❌ |
| `wait_change` por eventos (sin esperas ciegas) | ✅ | ❌ | ✅ | ❌ |
| Grounding híbrido (`IUIAutomation` + Set-of-Marks `[1]..[N]`) | ✅ | ❌ *(solo píxeles)* | ⚠️ Solo UIA | ⚠️ Árbol completo lento |
| Zoom de precisión por región (`observe(region=...)`) | ✅ | ✅ | ❌ | ⚠️ Herramienta aparte |
| Pantalla dividida automática (`split_view`) | ✅ | ❌ | ❌ | ❌ |
| HUD visual *click-through* + aro suave del puntero | ✅ | ❌ | ⚠️ Solo dibujos en macOS | ⚠️ Overlay pesado |
| Freno de emergencia `Esc × 2` + liberación de teclas | ✅ | ❌ | ✅ | ❌ |
| Protección de campos de contraseña (`IsPassword`) | ✅ | ❌ | ✅ | ❌ |
| Diseñado exclusivamente para Antigravity (Plugin MCP nativo) | ✅ | ❌ | ❌ | ⚠️ Genérico |

## Por qué Orbiter es más rápido que otros drivers de escritorio

1. **Lotes Atómicos de Acciones (`act`)**: Encadena `click → type → key → wait_change` en **una sola llamada MCP** y devuelve la captura JPEG resultante en el mismo turno, eliminando entre 3× y 5× viajes de ida y vuelta al LLM.
2. **Captura GPU + Detección de Cambios**: DirectX (`DXGI Desktop Duplication`) con respaldo automático `BitBlt`, reutilización instantánea de frames estáticos y `wait_change` con hash sub-milisegundo para no perder segundos en esperas ciegas.
3. **Grounding Híbrido (`ui_map` + Set-of-Marks)**: Windows UI Automation acotado escanea los controles interactivos de la ventana activa en ~22 ms y puede dibujar etiquetas `[1]..[N]` directamente sobre la captura (`observe(som=true)`) para hacer clic exacto por `element_id`.
4. **Zoom de Precisión por Región**: `observe(region={x,y,width,height})` devuelve un recorte nítido en alta resolución para leer textos pequeños o barras de herramientas densas.
5. **Pantalla Dividida Automática (`windows(action="split_view")`)**: Coloca la aplicación objetivo a la izquierda (62%) y el chat de Antigravity a la derecha (38%), respetando la barra de tareas de Windows para ver ambos lado a lado.
6. **HUD Visual en Vivo y Aro del Puntero (`hud: true`)**: Movimiento suave del cursor (*ease-out*), aro rastreador naranja Rust con pulso ámbar en cada clic y una píldora HUD *click-through* superior mostrando la acción activa en tiempo real sin robar foco.
7. **Seguridad a Nivel de Hardware**: Pulsar **`Esc` dos veces en menos de 600 ms** cancela de inmediato cualquier lote en ejecución y suelta todas las teclas/botones presionados. `ui_map` nunca lee campos marcados como `IsPassword`.

## Herramientas MCP (6 herramientas compactas)

- `observe` — Captura rápida JPEG por GPU/GDI (pantalla completa o zoom de `region`, con opciones `som: true` y `ui_map: true`).
- `act` — Lote atómico de `click`, `double_click`, `right_click`, `move`, `drag`, `scroll`, `type`, `key`, `hotkey`, `wait_change`, `sleep` (soporta `element_id`, `hud`, `dry_run` y `observe_after`).
- `windows` — Gestión instantánea Win32: `list`, `split_view` (app + Antigravity lado a lado), `focus`, `minimize`, `maximize`, `restore`, `close`, `move_resize` y `launch`.
- `ui_map` — Mapa compacto de controles interactivos de la ventana activa (o `hwnd` indicado) vía UI Automation.
- `clipboard` — Lectura y escritura nativa Win32 UTF-16 (`get` / `set`).
- `status` — Resolución/escala de pantalla, backend de captura, estado de UIA y del freno de emergencia.

## Instalación Rápida por Agente (10 segundos — Sin Rust ni Admin)

Orbiter está **diseñado y optimizado para Antigravity**, y funciona de forma nativa por MCP Stdio con **OpenAI Codex CLI** y **OpenCode**.

---

### 1. Antigravity *(Recomendado y Optimizado)*
Incluye el plugin nativo (`~/.gemini/config/plugins/orbiter/`), `split_view` automático 50/50, `SKILL.md` con batching y recorte automático para ahorrar tokens.

**Instalación en 1 línea:**
```powershell
irm https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.ps1 | iex
```
*(o con Node.js 18+: `npx -y github:ZeroSkere/orbiter`)*

**O pega este prompt directo en Antigravity:**
> ```text
> Instala Orbiter (https://github.com/ZeroSkere/orbiter) como mi plugin MCP de computer-use en Windows ejecutando:
> irm https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.ps1 | iex
> Luego verifícalo con orbiter doctor y avísame para recargar los MCP Servers.
> ```

Al terminar, abre un chat nuevo (o recarga en **Additional Options (...) > MCP Servers**).

---

### 2. OpenAI Codex CLI *(Modelos GPT-5 / o3 / codex)*
Descarga `orbiter.exe` y registra automáticamente `[mcp_servers.orbiter]` en `~/.codex/config.toml`.

**Instalación en 1 línea:**
```bash
npx -y github:ZeroSkere/orbiter --codex
```
*(o ejecuta `irm https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.ps1 | iex`, que auto-detecta `~/.codex`)*

**O pega este prompt directo en Codex CLI:**
> ```text
> Instala Orbiter (https://github.com/ZeroSkere/orbiter) como mi servidor MCP de computer-use en Windows ejecutando:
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
Descarga `orbiter.exe` y registra automáticamente `mcp.orbiter` en `~/.config/opencode/opencode.json`.

**Instalación en 1 línea:**
```bash
npx -y github:ZeroSkere/orbiter --opencode
```
*(o ejecuta `irm https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.ps1 | iex`, que auto-detecta `~/.config/opencode`)*

**O pega este prompt directo en OpenCode:**
> ```text
> Instala Orbiter (https://github.com/ZeroSkere/orbiter) como mi servidor MCP de computer-use en Windows ejecutando:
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

1. Compila `orbiter.exe` (o descárgalo desde [Releases](https://github.com/ZeroSkere/orbiter/releases)):
   ```powershell
   cargo build --release
   ```
2. Copia `antigravity-plugin/` y `target/release/orbiter.exe` en `~/.gemini/config/plugins/orbiter/` y apunta `mcp_config.json` a la ruta de tu `orbiter.exe`.

</details>

## Uso desde la CLI

```powershell
orbiter doctor                      # Verifica captura DXGI/GDI, DPI, UIA y freno Esc x2
orbiter bench --runs 10             # Mide latencia real de captura, resize, JPEG y UIA
orbiter snap --out shot.jpg --som   # Guarda una captura con etiquetas Set-of-Marks
orbiter ui-map                      # Muestra los controles interactivos de la ventana activa
orbiter mcp                         # Inicia el servidor MCP por Stdio (por defecto)
```

## Ecosistema Orbiter

**Orbiter** es el **Motor Nativo de Computer-Use** en Rust de ultra baja latencia (pantalla, mouse, teclado y UI Automation). Combínalo con [**Orbiter Harness**](https://github.com/ZeroSkere/orbiter-harness) para el stack completo de ingeniería autónoma:

- **[Orbiter](https://github.com/ZeroSkere/orbiter)** — Motor MCP nativo de Computer-Use en Rust (`DXGI`, `IUIAutomation`, Set-of-Marks, freno `Esc × 2`).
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
