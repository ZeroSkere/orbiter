use crate::input;
use crate::safety::policy::{self, AuditEntry};
use std::time::Instant;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FastAction {
    Scroll(i32),
    Hotkey(&'static [&'static str]),
    SplitApp(String),
}

/// Freefall-inspired 0-token local command bypass (Spanish & English).
/// Matches common desktop/browser commands and executes them in <5 ms without calling an LLM.
pub fn parse_fast_command(raw: &str) -> Option<FastAction> {
    let s = raw.trim().to_ascii_lowercase();
    match s.as_str() {
        "baja" | "bajar" | "scroll down" | "down" => Some(FastAction::Scroll(-5)),
        "sube" | "subir" | "scroll up" | "up" => Some(FastAction::Scroll(5)),
        "siguiente pestaña" | "siguiente pestana" | "next tab" => {
            Some(FastAction::Hotkey(&["ctrl", "tab"]))
        }
        "pestaña anterior" | "pestana anterior" | "prev tab" | "previous tab" => {
            Some(FastAction::Hotkey(&["ctrl", "shift", "tab"]))
        }
        "nueva pestaña" | "nueva pestana" | "new tab" => Some(FastAction::Hotkey(&["ctrl", "t"])),
        "cierra pestaña" | "cerrar pestaña" | "cierra pestana" | "close tab" => {
            Some(FastAction::Hotkey(&["ctrl", "w"]))
        }
        "recarga" | "recargar" | "refresh" | "reload" => Some(FastAction::Hotkey(&["f5"])),
        "zoom +" | "zoom in" | "acerca" | "acercar" => Some(FastAction::Hotkey(&["ctrl", "plus"])),
        "zoom -" | "zoom out" | "aleja" | "alejar" => Some(FastAction::Hotkey(&["ctrl", "minus"])),
        "zoom 0" | "reset zoom" => Some(FastAction::Hotkey(&["ctrl", "0"])),
        "copia" | "copiar" | "copy" => Some(FastAction::Hotkey(&["ctrl", "c"])),
        "pega" | "pegar" | "paste" => Some(FastAction::Hotkey(&["ctrl", "v"])),
        "deshacer" | "undo" => Some(FastAction::Hotkey(&["ctrl", "z"])),
        "atrás" | "atras" | "back" => Some(FastAction::Hotkey(&["alt", "left"])),
        "adelante" | "forward" => Some(FastAction::Hotkey(&["alt", "right"])),
        _ => {
            if let Some(rest) = s.strip_prefix("split ").or_else(|| s.strip_prefix("divide ")) {
                let target = rest.trim();
                if !target.is_empty() {
                    return Some(FastAction::SplitApp(target.to_string()));
                }
            }
            None
        }
    }
}

/// Attempts to execute `text` locally in <5 ms with 0 LLM tokens.
/// Returns `Some(status_msg)` if handled locally, or `None` to fall back to Antigravity/LLM.
pub fn try_execute_fast_command(text: &str) -> Option<String> {
    let action = parse_fast_command(text)?;
    let t0 = Instant::now();
    let fg = input::foreground_window_info()
        .map(|w| format!("{} ({})", w.title, w.process))
        .unwrap_or_else(|| "desktop".into());

    let (label, res) = match &action {
        FastAction::Scroll(dy) => (format!("scroll dy={dy}"), input::mouse_scroll(None, None, 0, *dy)),
        FastAction::Hotkey(keys) => {
            let owned: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
            (format!("hotkey {}", owned.join("+")), input::press_hotkey(&owned))
        }
        FastAction::SplitApp(q) => (
            format!("split_view {q}"),
            input::split_view(None, Some(q), None, "right", 0.50).map(|_| ()),
        ),
    };

    let ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
    let status = if res.is_ok() { "ok" } else { "error" };
    policy::record_audit(&AuditEntry {
        ts_ms: policy::now_epoch_ms(),
        mode: "fast_cmd".into(),
        tool: "fast_cmd".into(),
        action: label.clone(),
        target: fg,
        detail: format!("0-token local bypass: \"{}\" -> {label}", text.trim()),
        status: status.into(),
        ms,
    });

    match res {
        Ok(()) => Some(format!("fast_cmd (0 tokens, {ms:.2}ms): {label}")),
        Err(e) => Some(format!("fast_cmd failed: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_spanish_and_english_fast_commands() {
        assert_eq!(parse_fast_command("baja"), Some(FastAction::Scroll(-5)));
        assert_eq!(parse_fast_command("scroll up"), Some(FastAction::Scroll(5)));
        assert_eq!(
            parse_fast_command("siguiente pestaña"),
            Some(FastAction::Hotkey(&["ctrl", "tab"]))
        );
        assert_eq!(
            parse_fast_command("close tab"),
            Some(FastAction::Hotkey(&["ctrl", "w"]))
        );
        assert_eq!(
            parse_fast_command("split chrome"),
            Some(FastAction::SplitApp("chrome".into()))
        );
        assert_eq!(parse_fast_command("busca ganadores de enero en ssms"), None);
    }
}
