use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use serde_json::json;
use std::env;
use std::process::{Command, Stdio};

#[cfg(windows)]
mod win_mic {
    use super::{encode_wav_pcm16_mono, rms_energy};
    use anyhow::{anyhow, Result};
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    const WAVE_FORMAT_PCM: u16 = 1;
    const WAVE_MAPPER: u32 = 0xFFFF_FFFF;
    const CALLBACK_NULL: u32 = 0;
    const WHDR_DONE: u32 = 0x0000_0001;
    const MMSYSERR_NOERROR: u32 = 0;

    #[repr(C)]
    struct WaveFormatEx {
        w_format_tag: u16,
        n_channels: u16,
        n_samples_per_sec: u32,
        n_avg_bytes_per_sec: u32,
        n_block_align: u16,
        w_bits_per_sample: u16,
        cb_size: u16,
    }

    #[repr(C)]
    struct WaveHdr {
        lp_data: *mut u8,
        dw_buffer_length: u32,
        dw_bytes_recorded: u32,
        dw_user: usize,
        dw_flags: u32,
        dw_loops: u32,
        lp_next: *mut WaveHdr,
        reserved: usize,
    }

    #[link(name = "winmm")]
    extern "system" {
        fn waveInOpen(
            phwi: *mut *mut c_void,
            u_device_id: u32,
            pwfx: *const WaveFormatEx,
            dw_callback: usize,
            dw_instance: usize,
            fdw_open: u32,
        ) -> u32;
        fn waveInPrepareHeader(hwi: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveInUnprepareHeader(hwi: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveInAddBuffer(hwi: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveInStart(hwi: *mut c_void) -> u32;
        fn waveInStop(hwi: *mut c_void) -> u32;
        fn waveInReset(hwi: *mut c_void) -> u32;
        fn waveInClose(hwi: *mut c_void) -> u32;
    }

    /// Records 16 kHz mono 16-bit PCM directly from the default Windows microphone via WinMM,
    /// stopping automatically after `silence_ms` of silence once speech is detected or at `max_secs`.
    pub fn record_mic_wav(max_secs: f32, silence_ms: u32) -> Result<Vec<u8>> {
        let sample_rate: u32 = 16_000;
        let max_dur = Duration::from_secs_f32(max_secs.clamp(1.0, 30.0));
        let silence_limit = Duration::from_millis(silence_ms.clamp(400, 5000) as u64);

        let fmt = WaveFormatEx {
            w_format_tag: WAVE_FORMAT_PCM,
            n_channels: 1,
            n_samples_per_sec: sample_rate,
            n_avg_bytes_per_sec: sample_rate * 2,
            n_block_align: 2,
            w_bits_per_sample: 16,
            cb_size: 0,
        };

        let mut hwi: *mut c_void = std::ptr::null_mut();
        let rc = unsafe {
            waveInOpen(
                &mut hwi,
                WAVE_MAPPER,
                &fmt,
                0,
                0,
                CALLBACK_NULL,
            )
        };
        if rc != MMSYSERR_NOERROR || hwi.is_null() {
            return Err(anyhow!("Failed to open Windows microphone (winmm error {rc})"));
        }

        // 4 ring buffers of 100 ms each (1600 samples = 3200 bytes)
        const CHUNK_SAMPLES: usize = 1600;
        const CHUNK_BYTES: usize = CHUNK_SAMPLES * 2;
        const NUM_BUFS: usize = 4;

        let mut raw_bufs: Vec<Vec<u8>> = (0..NUM_BUFS).map(|_| vec![0u8; CHUNK_BYTES]).collect();
        let mut headers: Vec<WaveHdr> = raw_bufs
            .iter_mut()
            .map(|b| WaveHdr {
                lp_data: b.as_mut_ptr(),
                dw_buffer_length: CHUNK_BYTES as u32,
                dw_bytes_recorded: 0,
                dw_user: 0,
                dw_flags: 0,
                dw_loops: 0,
                lp_next: std::ptr::null_mut(),
                reserved: 0,
            })
            .collect();

        let hdr_size = std::mem::size_of::<WaveHdr>() as u32;
        unsafe {
            for hdr in headers.iter_mut() {
                if waveInPrepareHeader(hwi, hdr, hdr_size) != MMSYSERR_NOERROR
                    || waveInAddBuffer(hwi, hdr, hdr_size) != MMSYSERR_NOERROR
                {
                    let _ = waveInClose(hwi);
                    return Err(anyhow!("Failed to prepare microphone capture buffer"));
                }
            }
            if waveInStart(hwi) != MMSYSERR_NOERROR {
                let _ = waveInReset(hwi);
                for hdr in headers.iter_mut() {
                    let _ = waveInUnprepareHeader(hwi, hdr, hdr_size);
                }
                let _ = waveInClose(hwi);
                return Err(anyhow!("Failed to start microphone capture"));
            }
        }

        let start = Instant::now();
        let mut all_samples: Vec<i16> = Vec::with_capacity((sample_rate as f32 * max_secs) as usize);
        let mut heard_speech = false;
        let mut last_voice = Instant::now();
        const SPEECH_RMS_THRESHOLD: f64 = 350.0;

        'capture: while start.elapsed() < max_dur {
            let mut processed_any = false;
            for i in 0..NUM_BUFS {
                let flags = unsafe { std::ptr::read_volatile(&headers[i].dw_flags) };
                if (flags & WHDR_DONE) != 0 {
                    processed_any = true;
                    let recorded = (headers[i].dw_bytes_recorded as usize).min(CHUNK_BYTES);
                    let mut chunk = Vec::with_capacity(recorded / 2);
                    for pair in raw_bufs[i][..recorded].chunks_exact(2) {
                        chunk.push(i16::from_le_bytes([pair[0], pair[1]]));
                    }
                    let rms = rms_energy(&chunk);
                    if rms >= SPEECH_RMS_THRESHOLD {
                        heard_speech = true;
                        last_voice = Instant::now();
                    }
                    all_samples.extend_from_slice(&chunk);

                    if heard_speech && last_voice.elapsed() >= silence_limit {
                        break 'capture;
                    }

                    // Re-queue buffer for continuous capture
                    headers[i].dw_flags &= !WHDR_DONE;
                    headers[i].dw_bytes_recorded = 0;
                    unsafe {
                        let _ = waveInAddBuffer(hwi, &mut headers[i], hdr_size);
                    }
                }
            }
            if !processed_any {
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        unsafe {
            let _ = waveInStop(hwi);
            let _ = waveInReset(hwi);
            for hdr in headers.iter_mut() {
                let _ = waveInUnprepareHeader(hwi, hdr, hdr_size);
            }
            let _ = waveInClose(hwi);
        }

        if all_samples.is_empty() {
            return Err(anyhow!("No audio captured from microphone"));
        }

        Ok(encode_wav_pcm16_mono(&all_samples, sample_rate))
    }
}

/// Records audio from the default system microphone with VAD silence detection and returns a 16 kHz mono WAV buffer.
pub fn record_mic_wav(max_secs: f32, silence_ms: u32) -> Result<Vec<u8>> {
    #[cfg(windows)]
    {
        win_mic::record_mic_wav(max_secs, silence_ms)
    }
    #[cfg(not(windows))]
    {
        let _ = silence_ms;
        let secs = max_secs.clamp(1.0, 30.0).ceil() as u32;
        let nonce = crate::elevate::csprng_hex_token();
        let tmp = env::temp_dir().join(format!("orbiter-mic-{}.wav", &nonce[..16]));
        let tmp_str = tmp.to_string_lossy().to_string();
        // Try SoX `rec` (macOS/Linux) then ALSA `arecord` (Linux)
        let ok = Command::new("rec")
            .args(["-q", "-r", "16000", "-c", "1", "-b", "16", &tmp_str, "trim", "0", &secs.to_string()])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
            || Command::new("arecord")
                .args(["-q", "-f", "S16_LE", "-r", "16000", "-c", "1", "-d", &secs.to_string(), &tmp_str])
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
        if !ok {
            let _ = std::fs::remove_file(&tmp);
            return Err(anyhow!("Install `sox` (`rec`) or `alsa-utils` (`arecord`) to record from microphone"));
        }
        let bytes = std::fs::read(&tmp)?;
        let _ = std::fs::remove_file(&tmp);
        Ok(bytes)
    }
}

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
