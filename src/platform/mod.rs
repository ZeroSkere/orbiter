#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "linux")]
pub mod linux;

/// Simple PPM (P6 binary RGB24) decoder used by Linux (`grim`/`import`) and cross-platform tests.
#[allow(dead_code)]
pub fn decode_ppm_p6(bytes: &[u8]) -> anyhow::Result<(u32, u32, Vec<u8>)> {
    if !bytes.starts_with(b"P6") {
        return Err(anyhow::anyhow!("not a P6 PPM image"));
    }
    let mut i = 2usize;
    let mut tokens: Vec<u32> = Vec::with_capacity(3);
    while tokens.len() < 3 && i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'#' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let s = std::str::from_utf8(&bytes[start..i])?;
        tokens.push(s.parse()?);
    }
    if tokens.len() < 3 || i >= bytes.len() {
        return Err(anyhow::anyhow!("truncated PPM header"));
    }
    // Skip single whitespace byte after maxval
    i += 1;
    let (w, h) = (tokens[0], tokens[1]);
    let expected = (w as usize) * (h as usize) * 3;
    if bytes.len() < i + expected {
        return Err(anyhow::anyhow!("truncated PPM pixel data"));
    }
    Ok((w, h, bytes[i..i + expected].to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_ppm_p6_parses_rgb24_frame() {
        let mut ppm = b"P6\n# test\n2 1\n255\n".to_vec();
        ppm.extend_from_slice(&[255, 0, 0, 0, 255, 0]);
        let (w, h, rgb) = decode_ppm_p6(&ppm).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(rgb, vec![255, 0, 0, 0, 255, 0]);
    }
}
