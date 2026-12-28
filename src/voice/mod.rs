use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use serde_json::json;
use std::env;
use std::process::{Command, Stdio};

/// Encodes raw 16-bit signed mono PCM samples into a standard WAV container (16 kHz).
pub fn encode_wav_pcm16_mono(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // PCM header size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    wav.extend_from_slice(&1u16.to_le_bytes()); // Mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // Byte rate
    wav.extend_from_slice(&2u16.to_le_bytes()); // Block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // Bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

/// Computes root-mean-square (RMS) energy of a PCM16 chunk for Voice Activity Detection (VAD).
pub fn rms_energy(samples: &[i16]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&s| (s as f64) * (s as f64)).sum();
    (sum / samples.len() as f64).sqrt()
}

/// Returns which STT backend is ready on this machine (`"gemini"`, `"whisper-local"`, or `"win-dictation"`).
pub fn detect_stt_backend() -> &'static str {
    if env::var("GEMINI_API_KEY")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
    {
        return "gemini";
    }
    if Command::new("whisper-cli")
        .arg("--help")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
    {
        return "whisper-local";
    }
    #[cfg(windows)]
    {
        "win-dictation"
    }
    #[cfg(not(windows))]
    {
        "none"
    }
}

/// Transcribes a WAV byte buffer using Gemini Audio API (if `GEMINI_API_KEY` is set)
/// or local `whisper-cli` (offline).
pub fn transcribe_wav(wav_bytes: &[u8]) -> Result<String> {
    if let Ok(api_key) = env::var("GEMINI_API_KEY") {
        let key = api_key.trim();
        if !key.is_empty() {
            return transcribe_via_gemini(key, wav_bytes);
        }
    }
    transcribe_via_whisper_cli(wav_bytes)
}

fn transcribe_via_gemini(api_key: &str, wav_bytes: &[u8]) -> Result<String> {
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent?key={api_key}"
    );
    let body = json!({
        "contents": [{
            "parts": [
                { "text": "Transcribe the user's spoken desktop command accurately in the spoken language (Spanish or English). Return ONLY the plain transcript text, nothing else." },
                { "inline_data": { "mime_type": "audio/wav", "data": B64.encode(wav_bytes) } }
            ]
        }]
    })
    .to_string();

    let mut child = Command::new("curl")
        .args([
            "-sS",
            "-X",
            "POST",
            "-H",
            "Content-Type: application/json",
            "--data-binary",
            "@-",
            &url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        stdin.write_all(body.as_bytes())?;
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err(anyhow!(
            "Gemini STT request failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let resp: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let text = resp["candidates"][0]["content"]["parts"][0]["text"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    if text.is_empty() {
        return Err(anyhow!("Gemini STT returned empty transcript"));
    }
    Ok(text)
}

fn transcribe_via_whisper_cli(wav_bytes: &[u8]) -> Result<String> {
    let nonce = crate::elevate::csprng_hex_token();
    let tmp = env::temp_dir().join(format!("orbiter-stt-{}.wav", &nonce[..16]));
    std::fs::write(&tmp, wav_bytes)?;
    let out = Command::new("whisper-cli")
        .args(["-nt", "-f", &tmp.to_string_lossy()])
        .output();
    let _ = std::fs::remove_file(&tmp);
    let out = out.map_err(|_| {
        anyhow!("No STT backend configured (set GEMINI_API_KEY, install whisper-cli, or use Win+H dictation)")
    })?;
    if !out.status.success() {
        return Err(anyhow!(
            "whisper-cli failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_encoder_produces_valid_riff_header() {
        let samples = vec![0i16, 1000, -1000, 500];
        let wav = encode_wav_pcm16_mono(&samples, 16_000);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(wav.len(), 44 + samples.len() * 2);
        assert!(rms_energy(&samples) > 500.0);
        assert_eq!(rms_energy(&[]), 0.0);
    }
}
