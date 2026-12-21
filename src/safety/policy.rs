use serde::{Deserialize, Serialize};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Sensitive process/title substrings that trigger Orbiter's safety guardrail
/// unless the caller explicitly sets `allow_sensitive: true` after user approval.
const SENSITIVE_APP_PATTERNS: &[&str] = &[
    "1password",
    "bitwarden",
    "keepass",
    "lastpass",
    "dashlane",
    "enpass",
    "proton pass",
    "windows security",
    "credential manager",
    "administrador de credenciales",
];

const SENSITIVE_TEXT_PATTERNS: &[&str] = &[
    "rm -rf /",
    "format c:",
    "del /f /s /q c:\\",
    "drop database",
    "truncate table",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub ts_ms: u128,
    pub mode: String, // "foreground" | "background" | "admin" | "annotate" | "fast_cmd" | "blocked"
    pub tool: String,
    pub action: String,
    pub target: String,
    pub detail: String,
    pub status: String, // "ok" | "blocked" | "yielded_to_user" | "aborted" | "error"
    pub ms: f64,
}

/// Evaluates whether an action targeting `target_desc` or typing `typed_text`
/// hits Orbiter's high-risk safety policy.
pub fn check_action_policy(
    target_desc: &str,
    typed_text: Option<&str>,
    allow_sensitive: bool,
) -> Result<(), String> {
    if allow_sensitive {
        return Ok(());
    }
    let tl = target_desc.to_ascii_lowercase();
    for pat in SENSITIVE_APP_PATTERNS {
        if tl.contains(pat) {
            return Err(format!(
                "Safety policy blocked automated input on sensitive app '{target_desc}' (matched '{pat}'). Ask the user to confirm or pass allow_sensitive=true."
            ));
        }
    }
    if let Some(txt) = typed_text {
        let xl = txt.to_ascii_lowercase();
        for pat in SENSITIVE_TEXT_PATTERNS {
            if xl.contains(pat) {
                return Err(format!(
                    "Safety policy blocked potentially destructive command pattern '{pat}'. Ask the user to confirm or pass allow_sensitive=true."
                ));
            }
        }
    }
    Ok(())
}

/// Redacts potentially sensitive typed payloads before writing to the audit log.
pub fn sanitize_detail(detail: &str, is_sensitive_context: bool) -> String {
    if is_sensitive_context {
        return "[REDACTED]".to_string();
    }
    let trimmed = detail.trim();
    if trimmed.len() > 160 {
        format!("{}...", &trimmed[..157])
    } else {
        trimmed.to_string()
    }
}

pub fn audit_log_path() -> PathBuf {
    let home = env::var_os("USERPROFILE")
        .or_else(|| env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".orbiter").join("audit.jsonl")
}

pub fn now_epoch_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// Appends a structured JSONL entry to `~/.orbiter/audit.jsonl` (best-effort, never fails a tool).
pub fn record_audit(entry: &AuditEntry) {
    let path = audit_log_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        if let Ok(line) = serde_json::to_string(entry) {
            let _ = writeln!(file, "{line}");
        }
    }
}

/// Reads the most recent `limit` audit entries (newest first) from `~/.orbiter/audit.jsonl`.
pub fn read_recent_audit(limit: usize) -> Vec<AuditEntry> {
    let path = audit_log_path();
    let Ok(content) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let mut entries: Vec<AuditEntry> = content
        .lines()
        .filter_map(|line| serde_json::from_str::<AuditEntry>(line).ok())
        .collect();
    entries.reverse();
    entries.truncate(limit);
    entries
}

pub fn clear_audit_log() -> std::io::Result<()> {
    let path = audit_log_path();
    if path.exists() {
        fs::write(&path, "")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_password_manager_by_default() {
        assert!(check_action_policy("Bitwarden (Bitwarden.exe)", None, false).is_err());
        assert!(check_action_policy("1Password - Vault", None, false).is_err());
        assert!(check_action_policy("Bitwarden (Bitwarden.exe)", None, true).is_ok());
    }

    #[test]
    fn blocks_destructive_typed_commands_by_default() {
        assert!(check_action_policy("PowerShell", Some("DROP DATABASE VAD10;"), false).is_err());
        assert!(check_action_policy("PowerShell", Some("SELECT 1;"), false).is_ok());
    }

    #[test]
    fn redacts_sensitive_details() {
        assert_eq!(sanitize_detail("secret123", true), "[REDACTED]");
        assert_eq!(sanitize_detail("click (100,200)", false), "click (100,200)");
    }
}
