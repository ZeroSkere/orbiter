mod bar;
mod capture;
mod elevate;
mod input;
mod mcp;
mod monitor;
mod overlay;
mod platform;
mod safety;
mod sysctx;
mod uia;
mod voice;

use anyhow::{anyhow, Result};
use std::env;
use std::fs;
use std::path::PathBuf;

fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut max_width: u32 = 1280;
    let mut cmd: Option<String> = None;
    let mut rest: Vec<String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--max-width" => {
                i += 1;
                max_width = args
                    .get(i)
                    .ok_or_else(|| anyhow!("--max-width requires a value"))?
                    .parse()?;
            }
            "-V" | "--version" => {
                println!("orbiter {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "-h" | "--help" if cmd.is_none() => {
                print_help();
                return Ok(());
            }
            other if cmd.is_none() && !other.starts_with('-') => {
                cmd = Some(other.to_string());
            }
            other => rest.push(other.to_string()),
        }
        i += 1;
    }

    match cmd.as_deref().unwrap_or("mcp") {
        "mcp" => mcp::run_stdio_server(max_width),
        "doctor" => run_doctor(max_width),
        "bench" => {
            let mut runs = 10usize;
            let mut quality = 78u8;
            let mut j = 0;
            while j < rest.len() {
                match rest[j].as_str() {
                    "--runs" => {
                        j += 1;
                        if let Some(v) = rest.get(j) {
                            runs = v.parse()?;
                        }
                    }
                    "--quality" => {
                        j += 1;
                        if let Some(v) = rest.get(j) {
                            quality = v.parse()?;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            run_bench(max_width, runs, quality)
        }
        "snap" => {
            let mut out = PathBuf::from("orbiter-snap.jpg");
            let mut som = false;
            let mut quality = 78u8;
            let mut j = 0;
            while j < rest.len() {
                match rest[j].as_str() {
                    "--out" => {
                        j += 1;
                        if let Some(v) = rest.get(j) {
                            out = PathBuf::from(v);
                        }
                    }
                    "--som" => som = true,
                    "--quality" => {
                        j += 1;
                        if let Some(v) = rest.get(j) {
                            quality = v.parse()?;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            run_snap(max_width, out, som, quality)
        }
        "ui-map" => run_ui_map(max_width),
        "bar" => {
            let start_voice = rest.iter().any(|a| a == "--voice");
            bar::run_command_bar(start_voice)
        }
        "monitor" => {
            let mut port: u16 = 4747;
            let no_open = rest.iter().any(|a| a == "--no-open");
            let mut j = 0;
            while j < rest.len() {
                if rest[j] == "--port" {
                    j += 1;
                    if let Some(v) = rest.get(j) {
                        port = v.parse()?;
                    }
                }
                j += 1;
            }
            monitor::run_monitor_foreground(port, !no_open)
        }
        "ask" => {
            let prompt = rest.join(" ");
            if prompt.trim().is_empty() {
                return Err(anyhow!("ask requires an instruction: orbiter ask \"open chrome\""));
            }
            let status = bar::dispatch_instruction(&prompt)?;
            println!("{status}");
            Ok(())
        }
        "voice" => {
            let mut max_secs: f32 = 10.0;
            let auto_run = rest.iter().any(|a| a == "--run");
            let mut j = 0;
            while j < rest.len() {
                if rest[j] == "--max-secs" {
                    j += 1;
                    if let Some(v) = rest.get(j) {
                        max_secs = v.parse()?;
                    }
                }
                j += 1;
            }
            eprintln!("Listening via {} (speak now, stops automatically on silence)...", voice::detect_stt_backend());
            let wav = voice::record_mic_wav(max_secs, 1200)?;
            let transcript = voice::transcribe_wav(&wav)?;
            println!("{transcript}");
            if auto_run && !transcript.trim().is_empty() {
                let status = bar::dispatch_instruction(&transcript)?;
                eprintln!("-> {status}");
            }
            Ok(())
        }
        "transcribe" => {
            let wav_path = rest
                .first()
                .ok_or_else(|| anyhow!("transcribe requires a WAV file path: orbiter transcribe audio.wav"))?;
            let bytes = fs::read(wav_path)?;
            let transcript = voice::transcribe_wav(&bytes)?;
            println!("{transcript}");
            Ok(())
        }
        "context" => {
            let mut app_query: Option<String> = None;
            let mut include_apps = false;
            let mut j = 0;
            while j < rest.len() {
                match rest[j].as_str() {
                    "--apps" => {
                        j += 1;
                        if let Some(v) = rest.get(j) {
                            app_query = Some(v.clone());
                        } else {
                            include_apps = true;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            let mut cache = sysctx::SysCtxCache::new();
            let ctx = cache.snapshot(app_query.as_deref(), include_apps);
            println!("{}", serde_json::to_string_pretty(&ctx)?);
            Ok(())
        }
        "helper" => {
            let mut pipe: Option<String> = None;
            let mut j = 0;
            while j < rest.len() {
                if rest[j] == "--pipe" {
                    j += 1;
                    pipe = rest.get(j).cloned();
                }
                j += 1;
            }
            let pipe_name = pipe.ok_or_else(|| anyhow!("helper requires --pipe <name>"))?;
            elevate::run_helper_server(&pipe_name)
        }
        other => Err(anyhow!("unknown command '{other}'. Run `orbiter --help`.")),
    }
}

fn print_help() {
    println!(
        "orbiter {} — Ultra-lightweight native Rust computer-use MCP engine for Antigravity\n\n\
Usage: orbiter [--max-width N] <COMMAND>\n\n\
Commands:\n  \
mcp      Start Stdio MCP server (default)\n  \
bar        Launch floating Skydive-style Voice & Text Command Bar (Ctrl+Shift+Space) [--voice]\n  \
monitor    Open live Activity & Transparency Panel showing all foreground/background actions [--port 4747]\n  \
voice      Record from default mic with VAD silence detection and transcribe [--max-secs 10] [--run]\n  \
transcribe Transcribe a WAV file via Gemini Audio API or local whisper-cli\n  \
ask        Send a one-shot instruction (0-token local fast-cmd or dispatch to Antigravity)\n  \
context  Inspect OS monitors, keyboard layout, folders, and installed apps [--apps query]\n  \
doctor   Check display, capture backend, UI Automation, and kill-switch\n  \
bench    Benchmark capture, SIMD resize, JPEG encode, and UI Automation [--runs N] [--quality Q]\n  \
snap     Save a screenshot JPEG [--out path] [--som] [--quality Q]\n  \
ui-map   Print compact interactive UI Automation map of the foreground window",
        env!("CARGO_PKG_VERSION")
    );
}

fn run_doctor(max_width: u32) -> Result<()> {
    let mut state = mcp::OrbiterState::new(max_width);
    let (pw, ph, lw, lh) = state.capture.screen_dimensions();
    let (cx, cy) = input::cursor_position();
    let fg = input::foreground_window_info();

    println!("Orbiter {} doctor", env!("CARGO_PKG_VERSION"));
    println!("  Display:         {}x{} physical -> {}x{} logical", pw, ph, lw, lh);
    println!("  Cursor:          ({}, {}) physical", cx, cy);
    println!("  Capture backend: {}", state.capture.backend_name());
    println!(
        "  UI Automation:   {}",
        if state.uia.is_ready() { "ok" } else { "unavailable" }
    );
    println!("  Kill-switch:     armed (press Esc twice within 600ms)");
    if let Some(w) = fg {
        println!("  Active window:   {} ({})", w.title, w.process);
    }

    match state.capture.capture_jpeg(None, 78, &[]) {
        Ok(cap) => {
            println!(
                "  Capture test:    OK ({} KB JPEG in {:.2} ms: grab={:.2}ms resize={:.2}ms enc={:.2}ms)",
                cap.metrics.jpeg_bytes / 1024,
                cap.metrics.total_ms,
                cap.metrics.capture_ms,
                cap.metrics.resize_ms,
                cap.metrics.encode_ms
            );
        }
        Err(e) => println!("  Capture test:    FAILED ({e})"),
    }

    match state.uia.scan(&state.capture, None, 80, 8) {
        Ok(snap) => println!(
            "  UI Map test:     OK ({} interactive elements in {:.2} ms)",
            snap.elements.len(),
            snap.scan_ms
        ),
        Err(e) => println!("  UI Map test:     FAILED ({e})"),
    }

    Ok(())
}

fn run_bench(max_width: u32, runs: usize, quality: u8) -> Result<()> {
    let mut state = mcp::OrbiterState::new(max_width);
    let runs = runs.max(3);

    // Warm up DXGI/UIA once
    let _ = state.capture.capture_jpeg(None, quality, &[])?;
    let _ = state.uia.scan(&state.capture, None, 80, 8).ok();

    let mut grab_ms = Vec::with_capacity(runs);
    let mut resize_ms = Vec::with_capacity(runs);
    let mut encode_ms = Vec::with_capacity(runs);
    let mut total_ms = Vec::with_capacity(runs);
    let mut uia_ms = Vec::with_capacity(runs);
    let mut last_kb = 0usize;

    for _ in 0..runs {
        let cap = state.capture.capture_jpeg(None, quality, &[])?;
        grab_ms.push(cap.metrics.capture_ms);
        resize_ms.push(cap.metrics.resize_ms);
        encode_ms.push(cap.metrics.encode_ms);
        total_ms.push(cap.metrics.total_ms);
        last_kb = cap.metrics.jpeg_bytes / 1024;

        if let Ok(snap) = state.uia.scan(&state.capture, None, 80, 8) {
            uia_ms.push(snap.scan_ms);
        }
    }

    println!(
        "Orbiter {} benchmark ({} runs, backend={}, jpeg={} KB):",
        env!("CARGO_PKG_VERSION"),
        runs,
        state.capture.backend_name(),
        last_kb
    );
    println!("  capture grab:  median={:.2}ms  p95={:.2}ms", percentile(&mut grab_ms, 50.0), percentile(&mut grab_ms, 95.0));
    println!("  SIMD resize:   median={:.2}ms  p95={:.2}ms", percentile(&mut resize_ms, 50.0), percentile(&mut resize_ms, 95.0));
    println!("  JPEG encode:   median={:.2}ms  p95={:.2}ms", percentile(&mut encode_ms, 50.0), percentile(&mut encode_ms, 95.0));
    println!("  total observe: median={:.2}ms  p95={:.2}ms", percentile(&mut total_ms, 50.0), percentile(&mut total_ms, 95.0));
    if !uia_ms.is_empty() {
        println!("  scoped ui_map: median={:.2}ms  p95={:.2}ms", percentile(&mut uia_ms, 50.0), percentile(&mut uia_ms, 95.0));
    }

    Ok(())
}

fn run_snap(max_width: u32, out: PathBuf, som: bool, quality: u8) -> Result<()> {
    let mut state = mcp::OrbiterState::new(max_width);
    let tags = if som {
        state
            .uia
            .scan(&state.capture, None, 80, 8)
            .map(|s| s.to_som_tags())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let cap = state.capture.capture_jpeg(None, quality, &tags)?;
    fs::write(&out, &cap.jpeg)?;
    println!(
        "Saved {} ({} KB, {}x{}, {:.2}ms, som_tags={})",
        out.display(),
        cap.metrics.jpeg_bytes / 1024,
        cap.metrics.logical_width,
        cap.metrics.logical_height,
        cap.metrics.total_ms,
        tags.len()
    );
    Ok(())
}

fn run_ui_map(max_width: u32) -> Result<()> {
    let mut state = mcp::OrbiterState::new(max_width);
    let snap = state.uia.scan(&state.capture, None, 80, 8)?;
    println!("{}", snap.compact_text());
    Ok(())
}

fn percentile(vals: &mut [f64], p: f64) -> f64 {
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let idx = ((p / 100.0) * (vals.len().saturating_sub(1) as f64)).round() as usize;
    vals[idx.min(vals.len() - 1)]
}
