use crate::safety::policy;
use anyhow::Result;
use serde_json::json;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

static MONITOR_RUNNING: AtomicBool = AtomicBool::new(false);

const PANEL_HTML: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8"/>
<meta name="viewport" content="width=device-width,initial-scale=1"/>
<title>ORBITER — Live Activity & Transparency Panel</title>
<style>
  :root {
    --bg: #0b0f19; --card: #111827; --border: #1f2937;
    --orange: #f97316; --amber: #fb923c; --text: #f8fafc; --muted: #94a3b8;
    --green: #22c55e; --red: #ef4444; --blue: #38bdf8; --purple: #a78bfa;
  }
  * { box-sizing: border-box; }
  body { margin: 0; font-family: "Segoe UI", system-ui, -apple-system, sans-serif; background: var(--bg); color: var(--text); }
  header {
    display: flex; align-items: center; justify-content: space-between;
    padding: 14px 24px; border-bottom: 1px solid var(--border); background: #0f172a;
    position: sticky; top: 0; z-index: 10;
  }
  .brand { display: flex; align-items: center; gap: 10px; font-weight: 700; letter-spacing: .04em; }
  .dot { width: 10px; height: 10px; border-radius: 999px; background: var(--orange); box-shadow: 0 0 12px var(--orange); }
  .pill { font-size: 12px; color: var(--muted); background: #1e293b; padding: 4px 10px; border-radius: 999px; border: 1px solid var(--border); }
  main { max-width: 1180px; margin: 0 auto; padding: 20px 24px; }
  .stats { display: grid; grid-template-columns: repeat(auto-fit, minmax(160px, 1fr)); gap: 12px; margin-bottom: 18px; }
  .stat { background: var(--card); border: 1px solid var(--border); border-radius: 10px; padding: 12px 16px; }
  .stat .label { font-size: 11px; text-transform: uppercase; color: var(--muted); letter-spacing: .06em; }
  .stat .val { font-size: 24px; font-weight: 700; margin-top: 4px; }
  .controls { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; margin-bottom: 14px; }
  .btn {
    background: var(--card); color: var(--text); border: 1px solid var(--border);
    padding: 6px 12px; border-radius: 8px; cursor: pointer; font-size: 13px;
  }
  .btn.active { border-color: var(--orange); color: var(--amber); background: rgba(249,115,22,.12); }
  .btn.danger { border-color: rgba(239,68,68,.5); color: #fca5a5; }
  input[type=search] {
    flex: 1; min-width: 220px; background: var(--card); color: var(--text);
    border: 1px solid var(--border); border-radius: 8px; padding: 7px 12px; font-size: 13px;
  }
  table { width: 100%; border-collapse: collapse; background: var(--card); border-radius: 10px; overflow: hidden; border: 1px solid var(--border); }
  th, td { text-align: left; padding: 9px 12px; border-bottom: 1px solid var(--border); font-size: 13px; }
  th { font-size: 11px; text-transform: uppercase; color: var(--muted); background: #0f172a; letter-spacing: .05em; }
  tr:hover td { background: rgba(255,255,255,.02); }
  .badge { display: inline-block; padding: 2px 8px; border-radius: 999px; font-size: 11px; font-weight: 600; text-transform: uppercase; }
  .m-background { background: rgba(56,189,248,.16); color: var(--blue); }
  .m-foreground { background: rgba(249,115,22,.16); color: var(--amber); }
  .m-admin { background: rgba(167,139,250,.18); color: var(--purple); }
  .m-annotate { background: rgba(34,197,94,.16); color: var(--green); }
  .m-fast_cmd { background: rgba(250,204,21,.16); color: #facc15; }
  .m-blocked { background: rgba(239,68,68,.2); color: #fca5a5; }
  .st-ok { color: var(--green); font-weight: 600; }
  .st-blocked, .st-aborted, .st-error { color: var(--red); font-weight: 600; }
  .st-yielded_to_user { color: #facc15; font-weight: 600; }
  .mono { font-family: Consolas, ui-monospace, monospace; font-size: 12px; }
  .empty { text-align: center; padding: 36px; color: var(--muted); }
</style>
</head>
<body>
<header>
  <div class="brand"><span class="dot"></span> ORBITER — Live Activity &amp; Transparency Panel</div>
  <div class="pill" id="logPath">Local only (127.0.0.1) · Passwords redacted</div>
</header>
<main>
  <div class="stats">
    <div class="stat"><div class="label">Total Recorded</div><div class="val" id="sTotal">0</div></div>
    <div class="stat"><div class="label">Background Actions</div><div class="val" style="color:var(--blue)" id="sBg">0</div></div>
    <div class="stat"><div class="label">Admin / UAC</div><div class="val" style="color:var(--purple)" id="sAdmin">0</div></div>
    <div class="stat"><div class="label">0-Token Fast Cmds</div><div class="val" style="color:#facc15" id="sFast">0</div></div>
    <div class="stat"><div class="label">Blocked by Policy</div><div class="val" style="color:var(--red)" id="sBlocked">0</div></div>
  </div>
  <div class="controls">
    <button class="btn active" data-mode="all">All</button>
    <button class="btn" data-mode="background">Background</button>
    <button class="btn" data-mode="foreground">Foreground</button>
    <button class="btn" data-mode="admin">Admin</button>
    <button class="btn" data-mode="annotate">Guide</button>
    <button class="btn" data-mode="fast_cmd">Fast Cmd</button>
    <button class="btn" data-mode="blocked">Blocked</button>
    <input type="search" id="q" placeholder="Filter by app, tool, or action..."/>
    <button class="btn" id="btnExport">Export JSONL</button>
    <button class="btn danger" id="btnClear">Clear Log</button>
  </div>
  <table>
    <thead><tr><th>Time</th><th>Mode</th><th>Tool / Action</th><th>Target Window</th><th>Detail</th><th>Latency</th><th>Status</th></tr></thead>
    <tbody id="rows"><tr><td colspan="7" class="empty">Waiting for Orbiter actions...</td></tr></tbody>
  </table>
</main>
<script>
let mode = "all", lastEvents = [];
document.querySelectorAll(".btn[data-mode]").forEach(b => b.onclick = () => {
  document.querySelectorAll(".btn[data-mode]").forEach(x => x.classList.remove("active"));
  b.classList.add("active"); mode = b.dataset.mode; render();
});
document.getElementById("q").oninput = render;
document.getElementById("btnClear").onclick = async () => {
  await fetch("/api/clear", { method: "POST" }); poll();
};
document.getElementById("btnExport").onclick = () => {
  const blob = new Blob([lastEvents.map(e => JSON.stringify(e)).join("\n") + "\n"], { type: "application/x-ndjson" });
  const a = document.createElement("a"); a.href = URL.createObjectURL(blob); a.download = "orbiter-audit.jsonl"; a.click();
};
function esc(s){ return String(s||"").replace(/[&<>"']/g, c => ({"&":"&amp;","<":"&lt;",">":"&gt;","\"":"&quot;","'":"&#39;"}[c])); }
function fmtTime(ms){ const d = new Date(Number(ms)); return d.toTimeString().slice(0,8) + "." + String(d.getMilliseconds()).padStart(3,"0"); }
function render(){
  const q = document.getElementById("q").value.trim().toLowerCase();
  const filtered = lastEvents.filter(e => {
    if (mode !== "all" && e.mode !== mode) return false;
    if (!q) return true;
    return `${e.tool} ${e.action} ${e.target} ${e.detail} ${e.status}`.toLowerCase().includes(q);
  });
  const tb = document.getElementById("rows");
  if (!filtered.length) { tb.innerHTML = '<tr><td colspan="7" class="empty">No matching recorded actions.</td></tr>'; return; }
  tb.innerHTML = filtered.map(e => `<tr>
    <td class="mono">${fmtTime(e.ts_ms)}</td>
    <td><span class="badge m-${esc(e.mode)}">${esc(e.mode)}</span></td>
    <td class="mono"><b>${esc(e.tool)}</b> · ${esc(e.action)}</td>
    <td>${esc(e.target)}</td>
    <td class="mono">${esc(e.detail)}</td>
    <td class="mono">${Number(e.ms||0).toFixed(1)} ms</td>
    <td class="st-${esc(e.status)}">${esc(e.status)}</td>
  </tr>`).join("");
}
async function poll(){
  try {
    const r = await fetch("/api/events"); const d = await r.json();
    lastEvents = d.events || [];
    document.getElementById("logPath").textContent = "Audit log: " + (d.log_path || "~/.orbiter/audit.jsonl");
    document.getElementById("sTotal").textContent = lastEvents.length;
    document.getElementById("sBg").textContent = lastEvents.filter(e => e.mode === "background").length;
    document.getElementById("sAdmin").textContent = lastEvents.filter(e => e.mode === "admin").length;
    document.getElementById("sFast").textContent = lastEvents.filter(e => e.mode === "fast_cmd").length;
    document.getElementById("sBlocked").textContent = lastEvents.filter(e => e.mode === "blocked" || e.status === "blocked").length;
    render();
  } catch {}
}
poll(); setInterval(poll, 1000);
</script>
</body>
</html>
"##;

/// Starts the local transparency monitor server in a background thread (idempotent)
/// and returns its `http://127.0.0.1:<port>` URL.
pub fn ensure_monitor_background(port: u16, open_browser: bool) -> Result<String> {
    let url = format!("http://127.0.0.1:{port}");
    if !MONITOR_RUNNING.swap(true, Ordering::SeqCst) {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        thread::Builder::new()
            .name("orbiter-monitor".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let _ = handle_client(stream);
                }
                MONITOR_RUNNING.store(false, Ordering::SeqCst);
            })?;
    }
    if open_browser {
        open_url(&url);
    }
    Ok(url)
}

/// Runs the local transparency panel server in the foreground (`orbiter monitor`).
pub fn run_monitor_foreground(port: u16, open_browser: bool) -> Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let url = format!("http://127.0.0.1:{port}");
    println!("Orbiter Activity & Transparency Panel running at {url}");
    println!("Audit log: {}", policy::audit_log_path().display());
    if open_browser {
        open_url(&url);
    }
    for stream in listener.incoming().flatten() {
        let _ = handle_client(stream);
    }
    Ok(())
}

fn open_url(url: &str) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

fn handle_client(mut stream: TcpStream) -> Result<()> {
    let mut buf = [0u8; 4096];
    let n = stream.read(&mut buf)?;
    if n == 0 {
        return Ok(());
    }
    let req = String::from_utf8_lossy(&buf[..n]);
    let first_line = req.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let path = parts.next().unwrap_or("/");

    let (status, content_type, body) = match (method, path) {
        ("GET", "/") | ("GET", "/index.html") => (
            "200 OK",
            "text/html; charset=utf-8",
            PANEL_HTML.to_string(),
        ),
        ("GET", "/api/events") => {
            let events = policy::read_recent_audit(250);
            let payload = json!({
                "log_path": policy::audit_log_path().to_string_lossy(),
                "count": events.len(),
                "events": events,
            });
            ("200 OK", "application/json; charset=utf-8", payload.to_string())
        }
        ("POST", "/api/clear") => {
            let _ = policy::clear_audit_log();
            ("200 OK", "application/json; charset=utf-8", "{\"ok\":true}".into())
        }
        _ => ("404 Not Found", "text/plain; charset=utf-8", "Not Found".into()),
    };

    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(resp.as_bytes())?;
    stream.flush()?;
    Ok(())
}
