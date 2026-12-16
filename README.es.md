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
  <b>Motor nativo de computer-use en Rust ultraligero, creado exclusivamente para Antigravity.</b>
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

### 1. Benchmark de Latencia y Peso

| Métrica | **Orbiter v0.2.0 (Rust)** | Freefall v0.2.0 *(mismo equipo)* | `cua-driver` *(típico)* | Referencia Python / Docker *(típico)* |
| :--- | :---: | :---: | :---: | :---: |
| **Peso / Runtime** | **1.9 MB `.exe` único** (sin runtime) | 62.8 MB MSI (Python 3.12 + cliente) | Servicio Node/Python + deps | Docker + Xvfb + Python (~1+ GB) |
| **Captura de pantalla** | **5.08 ms** *(DXGI GPU)* | 46.0 ms *(mss)* | 40–120 ms | 80–250 ms |
| **Escalado + JPEG** | **21.98 ms** *(SIMD + Rust puro)* | 79.0 ms *(solo compresión)* | 60–180 ms *(suele ser PNG)* | 90–250 ms *(PNG)* |
| **Total `observe` (frame completo)** | **27.05 ms** mediana / **28.36 ms** p95 | ~125 ms *(obs 547 ms 1er frame)* | 150–400 ms | 250–600 ms |
| **Lectura de controles UI** | **21.69 ms** *(UIA acotado)* | UIA acotado | 300–2,000 ms *(árbol completo)* | Solo visión *(sin UIA)* |
| **Secuencia de 4 acciones** *(clic → escribir → tecla → esperar)* | **1 turno LLM** *(lote atómico `act`)* | 1–2 turnos *(loop propio)* | 4–5 turnos LLM *(~15–25 s)* | 4–5 turnos LLM *(~15–25 s)* |
| **API Key extra requerida** | **Ninguna** *(dirigido directo por Antigravity)* | Requerida *(OpenRouter/OpenAI/etc.)* | Ninguna *(MCP)* | Requerida |

> **Metodología:** Las cifras de Orbiter y Freefall fueron medidas directamente en el mismo equipo Windows x64 (`orbiter bench --runs 10` y `freefall.cli run --provider fake:demo`). Los rangos de `cua-driver` y stacks de referencia Python/Docker reflejan la latencia típica de su arquitectura. Puedes reproducir los datos en tu equipo con `orbiter bench --runs 20`.

### 2. Matriz de Velocidad, Seguridad y Efectividad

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

## Instalación Rápida (10 segundos — Sin Rust ni permisos de administrador)

Elige la opción que prefieras:

### Opción 1 — Una línea en PowerShell (Windows)
```powershell
irm https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.ps1 | iex
```

### Opción 2 — Una línea con `npx` (Node.js 18+)
```bash
npx -y github:ZeroSkere/orbiter
```

### Opción 3 — Copiar y pegar en Antigravity
Solo pega este prompt directamente en cualquier chat de Antigravity:

> ```text
> Instala Orbiter (https://github.com/ZeroSkere/orbiter) como mi plugin MCP de computer-use en Windows ejecutando:
> irm https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.ps1 | iex
> Luego verifícalo con orbiter doctor y avísame cuando quede listo.
> ```

Al terminar, abre un chat nuevo en Antigravity (o recarga en **Additional Options (...) > MCP Servers**) y `orbiter` quedará activo automáticamente.

<details>
<summary>Instalación Manual / Compilar desde el código fuente</summary>

1. Compila `orbiter.exe` (o descárgalo desde [Releases](https://github.com/ZeroSkere/orbiter/releases)):
   ```powershell
   cargo build --release
   ```
2. Copia `antigravity-plugin/` y `target/release/orbiter.exe` en `~/.gemini/config/plugins/orbiter/` y apunta `mcp_config.json` a la ruta de tu `orbiter.exe`:
   ```json
   {
     "mcpServers": {
       "orbiter": {
         "command": "C:/Users/<TU_USUARIO>/.gemini/config/plugins/orbiter/bin/orbiter.exe",
         "args": ["mcp", "--max-width", "1280"]
       }
     }
   }
   ```

</details>

## Uso desde la CLI

```powershell
orbiter doctor                      # Verifica captura DXGI/GDI, DPI, UIA y freno Esc x2
orbiter bench --runs 10             # Mide latencia real de captura, resize, JPEG y UIA
orbiter snap --out shot.jpg --som   # Guarda una captura con etiquetas Set-of-Marks
orbiter ui-map                      # Muestra los controles interactivos de la ventana activa
orbiter mcp                         # Inicia el servidor MCP por Stdio (por defecto)
```

## Licencia

MIT — ver [LICENSE](LICENSE).
