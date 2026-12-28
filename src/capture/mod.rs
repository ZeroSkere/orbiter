use anyhow::{anyhow, Result};
use fast_image_resize::{images::Image, PixelType, ResizeAlg, ResizeOptions, Resizer};
use jpeg_encoder::{ColorType, Encoder};
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[cfg(windows)]
use windows::{
    core::Interface,
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::{
                D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
                D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
                D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
            },
            Dxgi::{
                IDXGIAdapter, IDXGIDevice, IDXGIOutput1, IDXGIOutputDuplication,
                DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
            },
            Gdi::{
                BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
                GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
                DIB_RGB_COLORS, SRCCOPY,
            },
        },
        UI::WindowsAndMessaging::{GetSystemMetrics, GetWindowRect, IsIconic, SM_CXSCREEN, SM_CYSCREEN},
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogicalRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SomTag {
    pub id: u32,
    pub rect: LogicalRect,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureMetrics {
    pub backend: String,
    pub capture_ms: f64,
    pub resize_ms: f64,
    pub encode_ms: f64,
    pub total_ms: f64,
    pub jpeg_bytes: usize,
    pub frame_hash: u64,
    pub physical_width: u32,
    pub physical_height: u32,
    pub logical_width: u32,
    pub logical_height: u32,
}

pub struct CaptureResult {
    pub jpeg: Vec<u8>,
    pub metrics: CaptureMetrics,
}

pub struct RawFrame {
    pub width: u32,
    pub height: u32,
    /// Packed RGB24 (`width * height * 3` bytes).
    pub rgb: Vec<u8>,
    pub backend: &'static str,
}

#[cfg(windows)]
struct DxgiState {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    duplication: IDXGIOutputDuplication,
    staging: Option<ID3D11Texture2D>,
    width: u32,
    height: u32,
    output_index: u32,
}

struct CachedJpeg {
    frame_hash: u64,
    region: Option<LogicalRect>,
    quality: u8,
    logical_width: u32,
    logical_height: u32,
    jpeg: Vec<u8>,
}

pub struct CaptureEngine {
    #[cfg(windows)]
    dxgi: Option<DxgiState>,
    last_frame: Option<RawFrame>,
    last_jpeg: Option<CachedJpeg>,
    resizer: Resizer,
    pub max_width: u32,
}

impl CaptureEngine {
    pub fn new(max_width: u32) -> Self {
        #[cfg(windows)]
        let dxgi = init_dxgi(0).ok();
        Self {
            #[cfg(windows)]
            dxgi,
            last_frame: None,
            last_jpeg: None,
            resizer: Resizer::new(),
            max_width: max_width.clamp(640, 2560),
        }
    }

    /// Switches DXGI capture to a specific monitor index (0 = primary, 1 = secondary, ...).
    pub fn select_monitor(&mut self, output_index: u32) -> bool {
        #[cfg(windows)]
        {
            if self.dxgi.as_ref().map(|d| d.output_index) == Some(output_index) {
                return true;
            }
            if let Ok(new_dxgi) = init_dxgi(output_index) {
                self.dxgi = Some(new_dxgi);
                self.last_frame = None;
                self.last_jpeg = None;
                return true;
            }
            false
        }
        #[cfg(not(windows))]
        {
            let _ = output_index;
            false
        }
    }

    pub fn backend_name(&self) -> &'static str {
        #[cfg(windows)]
        {
            if self.dxgi.is_some() {
                return "dxgi";
            }
            return "gdi-bitblt";
        }
        #[cfg(target_os = "macos")]
        {
            return "macos-screencapture";
        }
        #[cfg(target_os = "linux")]
        {
            if crate::platform::linux::is_wayland() {
                return "linux-grim-wayland";
            }
            return "linux-x11-import";
        }
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        {
            "unsupported"
        }
    }

    /// Returns `(physical_w, physical_h, logical_w, logical_h)` for the primary display.
    pub fn screen_dimensions(&self) -> (u32, u32, u32, u32) {
        let (pw, ph) = primary_screen_size();
        let (lw, lh) = compute_logical_size(pw, ph, self.max_width);
        (pw, ph, lw, lh)
    }

    /// Maps logical `(x, y)` in `[0..logical_w, 0..logical_h]` to exact physical screen pixels.
    pub fn logical_to_physical(&self, lx: i32, ly: i32) -> (i32, i32) {
        let (pw, ph, lw, lh) = self.screen_dimensions();
        let px = ((lx as f64 / lw.max(1) as f64) * pw as f64).round() as i32;
        let py = ((ly as f64 / lh.max(1) as f64) * ph as f64).round() as i32;
        (px.clamp(0, pw as i32 - 1), py.clamp(0, ph as i32 - 1))
    }

    /// Maps physical `(x, y)` to logical coordinates.
    pub fn physical_to_logical(&self, px: i32, py: i32) -> (i32, i32) {
        let (pw, ph, lw, lh) = self.screen_dimensions();
        let lx = ((px as f64 / pw.max(1) as f64) * lw as f64).round() as i32;
        let ly = ((py as f64 / ph.max(1) as f64) * lh as f64).round() as i32;
        (lx.clamp(0, lw as i32 - 1), ly.clamp(0, lh as i32 - 1))
    }

    /// Ultra-fast sampled frame hash for change detection (`wait_change`).
    pub fn quick_frame_hash(&mut self) -> Result<u64> {
        self.grab_raw_frame()?;
        let frame = self.last_frame.as_ref().ok_or_else(|| anyhow!("no frame"))?;
        Ok(hash_rgb(&frame.rgb))
    }

    /// Background-safe window capture using `PrintWindow(PW_RENDERFULLCONTENT)` so Orbiter
    /// can observe an occluded window WITHOUT stealing focus or interrupting the user.
    pub fn capture_window_jpeg(
        &mut self,
        hwnd_val: isize,
        quality: u8,
        som_tags: &[SomTag],
    ) -> Result<CaptureResult> {
        let t_total = Instant::now();
        let t_cap = Instant::now();
        let raw = grab_window_frame(hwnd_val)?;
        let capture_ms = t_cap.elapsed().as_secs_f64() * 1000.0;

        let pw = raw.width;
        let ph = raw.height;
        let (lw, lh) = compute_logical_size(pw, ph, self.max_width);
        let frame_hash = hash_rgb(&raw.rgb);
        let q = quality.clamp(40, 95);

        let t_resize = Instant::now();
        let (mut out_rgb, out_w, out_h) = if lw == pw && lh == ph {
            (raw.rgb, pw, ph)
        } else {
            (resize_rgb(&mut self.resizer, &raw.rgb, pw, ph, lw, lh)?, lw, lh)
        };
        if !som_tags.is_empty() {
            draw_som_overlays(&mut out_rgb, out_w, out_h, som_tags);
        }
        let resize_ms = t_resize.elapsed().as_secs_f64() * 1000.0;

        let t_enc = Instant::now();
        let mut jpeg = Vec::with_capacity((out_w * out_h / 6) as usize);
        let encoder = Encoder::new(&mut jpeg, q);
        encoder
            .encode(&out_rgb, out_w as u16, out_h as u16, ColorType::Rgb)
            .map_err(|e| anyhow!("jpeg encode error: {e}"))?;
        let encode_ms = t_enc.elapsed().as_secs_f64() * 1000.0;

        let total_ms = t_total.elapsed().as_secs_f64() * 1000.0;
        Ok(CaptureResult {
            jpeg,
            metrics: CaptureMetrics {
                backend: raw.backend.to_string(),
                capture_ms: round2(capture_ms),
                resize_ms: round2(resize_ms),
                encode_ms: round2(encode_ms),
                total_ms: round2(total_ms),
                jpeg_bytes: 0, // updated below if needed
                frame_hash,
                physical_width: pw,
                physical_height: ph,
                logical_width: out_w,
                logical_height: out_h,
            },
        })
    }

    pub fn quick_window_hash(&self, hwnd_val: isize) -> Result<u64> {
        let raw = grab_window_frame(hwnd_val)?;
        Ok(hash_rgb(&raw.rgb))
    }

    /// Captures the screen (or a logical `region`), optionally draws Set-of-Marks overlays,
    /// resizes via SIMD, and encodes to JPEG.
    pub fn capture_jpeg(
        &mut self,
        region: Option<LogicalRect>,
        quality: u8,
        som_tags: &[SomTag],
    ) -> Result<CaptureResult> {
        let t_total = Instant::now();
        let t_cap = Instant::now();
        self.grab_raw_frame()?;
        let capture_ms = t_cap.elapsed().as_secs_f64() * 1000.0;

        let max_width = self.max_width;
        let raw = self.last_frame.as_ref().ok_or_else(|| anyhow!("no frame"))?;
        let pw = raw.width;
        let ph = raw.height;
        let backend = raw.backend;
        let (lw, lh) = compute_logical_size(pw, ph, max_width);
        let frame_hash = hash_rgb(&raw.rgb);
        let q = quality.clamp(40, 95);

        // Ultra-fast delta cache: skip SIMD resize + JPEG encode when frame_hash & params are unchanged
        if som_tags.is_empty() {
            if let Some(ref c) = self.last_jpeg {
                if c.frame_hash == frame_hash && c.region == region && c.quality == q {
                    let total_ms = t_total.elapsed().as_secs_f64() * 1000.0;
                    return Ok(CaptureResult {
                        jpeg: c.jpeg.clone(),
                        metrics: CaptureMetrics {
                            backend: format!("{backend}-cached"),
                            capture_ms: round2(capture_ms),
                            resize_ms: 0.0,
                            encode_ms: 0.0,
                            total_ms: round2(total_ms),
                            jpeg_bytes: c.jpeg.len(),
                            frame_hash,
                            physical_width: pw,
                            physical_height: ph,
                            logical_width: c.logical_width,
                            logical_height: c.logical_height,
                        },
                    });
                }
            }
        }

        let t_resize = Instant::now();
        let (mut out_rgb, out_w, out_h) = if let Some(reg) = region {
            let rx0 = ((reg.x as f64 / lw.max(1) as f64) * pw as f64).round() as i32;
            let ry0 = ((reg.y as f64 / lh.max(1) as f64) * ph as f64).round() as i32;
            let rx1 = (((reg.x + reg.width) as f64 / lw.max(1) as f64) * pw as f64).round() as i32;
            let ry1 = (((reg.y + reg.height) as f64 / lh.max(1) as f64) * ph as f64).round() as i32;
            let x0 = (rx0.max(0) as u32).min(pw.saturating_sub(1));
            let y0 = (ry0.max(0) as u32).min(ph.saturating_sub(1));
            let cw = ((rx1 - rx0).max(1) as u32).min(pw - x0);
            let ch = ((ry1 - ry0).max(1) as u32).min(ph - y0);
            let cropped = crop_rgb(&raw.rgb, pw, x0, y0, cw, ch);
            let (tw, th) = compute_logical_size(cw, ch, max_width);
            if tw == cw && th == ch {
                (cropped, cw, ch)
            } else {
                (resize_rgb(&mut self.resizer, &cropped, cw, ch, tw, th)?, tw, th)
            }
        } else if lw == pw && lh == ph {
            (raw.rgb.clone(), pw, ph)
        } else {
            (resize_rgb(&mut self.resizer, &raw.rgb, pw, ph, lw, lh)?, lw, lh)
        };

        if !som_tags.is_empty() && region.is_none() {
            draw_som_overlays(&mut out_rgb, out_w, out_h, som_tags);
        }
        let resize_ms = t_resize.elapsed().as_secs_f64() * 1000.0;

        let t_enc = Instant::now();
        let mut jpeg = Vec::with_capacity((out_w * out_h / 6) as usize);
        let encoder = Encoder::new(&mut jpeg, q);
        encoder
            .encode(&out_rgb, out_w as u16, out_h as u16, ColorType::Rgb)
            .map_err(|e| anyhow!("jpeg encode error: {e}"))?;
        let encode_ms = t_enc.elapsed().as_secs_f64() * 1000.0;

        if som_tags.is_empty() {
            self.last_jpeg = Some(CachedJpeg {
                frame_hash,
                region,
                quality: q,
                logical_width: out_w,
                logical_height: out_h,
                jpeg: jpeg.clone(),
            });
        }

        let total_ms = t_total.elapsed().as_secs_f64() * 1000.0;
        let metrics = CaptureMetrics {
            backend: backend.to_string(),
            capture_ms: round2(capture_ms),
            resize_ms: round2(resize_ms),
            encode_ms: round2(encode_ms),
            total_ms: round2(total_ms),
            jpeg_bytes: jpeg.len(),
            frame_hash,
            physical_width: pw,
            physical_height: ph,
            logical_width: out_w,
            logical_height: out_h,
        };

        Ok(CaptureResult { jpeg, metrics })
    }

    fn grab_raw_frame(&mut self) -> Result<()> {
        #[cfg(windows)]
        {
            if let Some(ref mut dxgi) = self.dxgi {
                match grab_dxgi_frame(dxgi) {
                    Ok(Some(frame)) => {
                        self.last_frame = Some(frame);
                        return Ok(());
                    }
                    Ok(None) => {
                        // DXGI_ERROR_WAIT_TIMEOUT: screen unchanged! Reuse cached frame in 0ms if available.
                        if self.last_frame.is_some() {
                            return Ok(());
                        }
                    }
                    Err(e) => {
                        // Access lost (e.g. UAC / display mode change): try re-init once, else fall back to GDI.
                        if e.to_string().contains("ACCESS_LOST") {
                            let idx = dxgi.output_index;
                            self.dxgi = init_dxgi(idx).ok();
                        }
                    }
                }
            }
            let frame = grab_gdi_frame()?;
            self.last_frame = Some(frame);
            Ok(())
        }

        #[cfg(target_os = "macos")]
        {
            let frame = crate::platform::macos::grab_screen()?;
            self.last_frame = Some(frame);
            Ok(())
        }

        #[cfg(target_os = "linux")]
        {
            let frame = crate::platform::linux::grab_screen()?;
            self.last_frame = Some(frame);
            Ok(())
        }

        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        {
            Err(anyhow!("screen capture is not supported on this OS"))
        }
    }
}

pub fn compute_logical_size(pw: u32, ph: u32, max_width: u32) -> (u32, u32) {
    if pw <= max_width || pw == 0 || ph == 0 {
        return (pw.max(1), ph.max(1));
    }
    let scale = max_width as f64 / pw as f64;
    let lw = max_width;
    let lh = ((ph as f64 * scale).round() as u32).max(1);
    (lw, lh)
}

#[cfg(windows)]
fn primary_screen_size() -> (u32, u32) {
    unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN).max(1) as u32;
        let h = GetSystemMetrics(SM_CYSCREEN).max(1) as u32;
        (w, h)
    }
}

#[cfg(target_os = "macos")]
fn primary_screen_size() -> (u32, u32) {
    crate::platform::macos::primary_screen_size()
}

#[cfg(target_os = "linux")]
fn primary_screen_size() -> (u32, u32) {
    crate::platform::linux::primary_screen_size()
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn primary_screen_size() -> (u32, u32) {
    (1280, 720)
}

#[cfg(windows)]
fn init_dxgi(output_index: u32) -> Result<DxgiState> {
    unsafe {
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let device = device.ok_or_else(|| anyhow!("D3D11 device is None"))?;
        let context = context.ok_or_else(|| anyhow!("D3D11 context is None"))?;

        let dxgi_device: IDXGIDevice = device.cast()?;
        let adapter: IDXGIAdapter = dxgi_device.GetAdapter()?;
        let output = adapter.EnumOutputs(output_index)?;
        let output1: IDXGIOutput1 = output.cast()?;
        let duplication = output1.DuplicateOutput(&device)?;
        let desc = output.GetDesc()?;
        let width = (desc.DesktopCoordinates.right - desc.DesktopCoordinates.left).max(1) as u32;
        let height = (desc.DesktopCoordinates.bottom - desc.DesktopCoordinates.top).max(1) as u32;

        Ok(DxgiState {
            device,
            context,
            duplication,
            staging: None,
            width,
            height,
            output_index,
        })
    }
}

#[cfg(windows)]
fn grab_dxgi_frame(state: &mut DxgiState) -> Result<Option<RawFrame>> {
    unsafe {
        let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;
        let hr = state.duplication.AcquireNextFrame(16, &mut frame_info, &mut resource);
        if let Err(err) = hr {
            if err.code() == DXGI_ERROR_WAIT_TIMEOUT {
                return Ok(None);
            }
            if err.code() == DXGI_ERROR_ACCESS_LOST {
                return Err(anyhow!("DXGI_ERROR_ACCESS_LOST"));
            }
            return Err(err.into());
        }

        let res = (|| -> Result<RawFrame> {
            let res = resource.ok_or_else(|| anyhow!("DXGI resource is None"))?;
            let tex: ID3D11Texture2D = res.cast()?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut desc);

            let needs_staging = match &state.staging {
                None => true,
                Some(_) => state.width != desc.Width || state.height != desc.Height,
            };
            if needs_staging {
                let mut sdesc = desc;
                sdesc.Usage = D3D11_USAGE_STAGING;
                sdesc.BindFlags = 0;
                sdesc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                sdesc.MiscFlags = 0;
                let mut staging = None;
                state.device.CreateTexture2D(&sdesc, None, Some(&mut staging))?;
                state.staging = staging;
                state.width = desc.Width;
                state.height = desc.Height;
            }

            let staging = state.staging.as_ref().unwrap();
            state.context.CopyResource(staging, &tex);

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            state.context.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;

            let w = desc.Width as usize;
            let h = desc.Height as usize;
            let pitch = mapped.RowPitch as usize;
            let src = std::slice::from_raw_parts(mapped.pData as *const u8, pitch * h);

            let mut rgb = vec![0u8; w * h * 3];
            for y in 0..h {
                let row = &src[y * pitch..y * pitch + w * 4];
                let dst_row = &mut rgb[y * w * 3..(y + 1) * w * 3];
                for (px, out) in row.chunks_exact(4).zip(dst_row.chunks_exact_mut(3)) {
                    out[0] = px[2]; // R
                    out[1] = px[1]; // G
                    out[2] = px[0]; // B
                }
            }

            state.context.Unmap(staging, 0);

            Ok(RawFrame {
                width: desc.Width,
                height: desc.Height,
                rgb,
                backend: "dxgi",
            })
        })();

        let _ = state.duplication.ReleaseFrame();
        res.map(Some)
    }
}

#[cfg(windows)]
fn grab_gdi_frame() -> Result<RawFrame> {
    unsafe {
        let (w, h) = primary_screen_size();
        let hdc_screen = GetDC(HWND::default());
        if hdc_screen.is_invalid() {
            return Err(anyhow!("GetDC failed"));
        }
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        let hbm = CreateCompatibleBitmap(hdc_screen, w as i32, h as i32);
        let old = SelectObject(hdc_mem, hbm);

        let blt_ok = BitBlt(hdc_mem, 0, 0, w as i32, h as i32, hdc_screen, 0, 0, SRCCOPY);

        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w as i32;
        bmi.bmiHeader.biHeight = -(h as i32); // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;

        let mut bgra = vec![0u8; (w * h * 4) as usize];
        let lines = if blt_ok.is_ok() {
            GetDIBits(
                hdc_mem,
                hbm,
                0,
                h,
                Some(bgra.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };

        SelectObject(hdc_mem, old);
        let _ = DeleteObject(hbm);
        let _ = DeleteDC(hdc_mem);
        ReleaseDC(HWND::default(), hdc_screen);

        if lines == 0 {
            return Err(anyhow!("GDI BitBlt/GetDIBits failed"));
        }

        let mut rgb = vec![0u8; (w * h * 3) as usize];
        for (chunk, dst) in bgra.chunks_exact(4).zip(rgb.chunks_exact_mut(3)) {
            dst[0] = chunk[2];
            dst[1] = chunk[1];
            dst[2] = chunk[0];
        }

        Ok(RawFrame {
            width: w,
            height: h,
            rgb,
            backend: "gdi-bitblt",
        })
    }
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn PrintWindow(hwnd: *mut core::ffi::c_void, hdc_blt: *mut core::ffi::c_void, flags: u32) -> i32;
}

/// Captures a specific window (`hwnd_val`) directly from DWM offscreen composition
/// via `PrintWindow(PW_RENDERFULLCONTENT)` — works even when the window is behind other apps!
#[cfg(windows)]
fn grab_window_frame(hwnd_val: isize) -> Result<RawFrame> {
    unsafe {
        let hwnd = HWND(hwnd_val as *mut core::ffi::c_void);
        if IsIconic(hwnd).as_bool() {
            return Err(anyhow!(
                "target window hwnd {hwnd_val} is minimized (Windows stops rendering minimized surfaces; restore it behind your active window to use background mode)"
            ));
        }
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect)
            .map_err(|e| anyhow!("GetWindowRect failed for hwnd {hwnd_val}: {e}"))?;
        let w = (rect.right - rect.left).max(1) as u32;
        let h = (rect.bottom - rect.top).max(1) as u32;

        let hdc_screen = GetDC(HWND::default());
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        let hbm = CreateCompatibleBitmap(hdc_screen, w as i32, h as i32);
        let old = SelectObject(hdc_mem, hbm);

        // PW_RENDERFULLCONTENT (2) captures DWM/Chromium/WPF/Win32 even when occluded
        let mut ok = PrintWindow(hwnd.0, hdc_mem.0, 2) != 0;
        if !ok {
            ok = PrintWindow(hwnd.0, hdc_mem.0, 0) != 0;
        }

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bgra = vec![0u8; (w * h * 4) as usize];
        let lines = if ok {
            GetDIBits(
                hdc_mem,
                hbm,
                0,
                h,
                Some(bgra.as_mut_ptr() as *mut core::ffi::c_void),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };

        SelectObject(hdc_mem, old);
        let _ = DeleteObject(hbm);
        let _ = DeleteDC(hdc_mem);
        ReleaseDC(HWND::default(), hdc_screen);

        if lines == 0 {
            return Err(anyhow!("PrintWindow/GetDIBits failed for hwnd {hwnd_val}"));
        }

        let mut rgb = vec![0u8; (w * h * 3) as usize];
        for (chunk, dst) in bgra.chunks_exact(4).zip(rgb.chunks_exact_mut(3)) {
            dst[0] = chunk[2];
            dst[1] = chunk[1];
            dst[2] = chunk[0];
        }

        Ok(RawFrame {
            width: w,
            height: h,
            rgb,
            backend: "printwindow-bg",
        })
    }
}

#[cfg(not(windows))]
fn grab_window_frame(_hwnd_val: isize) -> Result<RawFrame> {
    Err(anyhow!("background PrintWindow capture is currently Windows-only"))
}

fn crop_rgb(rgb: &[u8], src_w: u32, x0: u32, y0: u32, cw: u32, ch: u32) -> Vec<u8> {
    let mut out = vec![0u8; (cw * ch * 3) as usize];
    let stride = (src_w * 3) as usize;
    let row_bytes = (cw * 3) as usize;
    for y in 0..ch {
        let src_start = ((y0 + y) as usize) * stride + (x0 as usize) * 3;
        let dst_start = (y as usize) * row_bytes;
        out[dst_start..dst_start + row_bytes]
            .copy_from_slice(&rgb[src_start..src_start + row_bytes]);
    }
    out
}

fn resize_rgb(
    resizer: &mut Resizer,
    src_rgb: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> Result<Vec<u8>> {
    let mut src_buf = src_rgb.to_vec();
    let src_img = Image::from_slice_u8(src_w, src_h, &mut src_buf, PixelType::U8x3)
        .map_err(|e| anyhow!("resize src image error: {e}"))?;
    let mut dst_img = Image::new(dst_w, dst_h, PixelType::U8x3);
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(
        fast_image_resize::FilterType::Bilinear,
    ));
    resizer
        .resize(&src_img, &mut dst_img, Some(&options))
        .map_err(|e| anyhow!("resize error: {e}"))?;
    Ok(dst_img.into_vec())
}

/// Fast FNV-1a sampled hash across RGB pixels (~0.3 ms on 1080p) for `wait_change`.
pub fn hash_rgb(rgb: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    let step = (rgb.len() / 4096).max(3);
    let mut i = 0;
    while i < rgb.len() {
        // Quantize low 3 bits to ignore subtle subpixel/dither noise
        let b = (rgb[i] >> 3) as u64;
        hash ^= b;
        hash = hash.wrapping_mul(0x100000001b3);
        i += step;
    }
    hash
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Draws crisp Set-of-Marks bounding boxes and numbered badges `[1]..[N]` directly on RGB buffer.
pub fn draw_som_overlays(rgb: &mut [u8], width: u32, height: u32, tags: &[SomTag]) {
    for tag in tags {
        let r = tag.rect;
        draw_rect_outline(rgb, width, height, r.x, r.y, r.width, r.height, [255, 64, 64]);

        let label = tag.id.to_string();
        let pad_x = 3i32;
        let pad_y = 2i32;
        let char_w = 6i32;
        let badge_w = (label.len() as i32) * char_w + pad_x * 2;
        let badge_h = 11i32;
        let bx = r.x.clamp(0, (width as i32 - badge_w).max(0));
        let by = (r.y - badge_h).max(0).min((height as i32 - badge_h).max(0));

        fill_rect(rgb, width, height, bx, by, badge_w, badge_h, [20, 20, 24]);
        draw_rect_outline(rgb, width, height, bx, by, badge_w, badge_h, [255, 210, 40]);

        for (idx, ch) in label.chars().enumerate() {
            draw_digit_5x7(
                rgb,
                width,
                height,
                bx + pad_x + (idx as i32) * char_w,
                by + pad_y,
                ch,
                [255, 245, 160],
            );
        }
    }
}

fn set_px(rgb: &mut [u8], w: u32, h: u32, x: i32, y: i32, color: [u8; 3]) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return;
    }
    let idx = ((y as u32 * w + x as u32) * 3) as usize;
    if idx + 2 < rgb.len() {
        rgb[idx] = color[0];
        rgb[idx + 1] = color[1];
        rgb[idx + 2] = color[2];
    }
}

fn fill_rect(rgb: &mut [u8], w: u32, h: u32, x: i32, y: i32, rw: i32, rh: i32, color: [u8; 3]) {
    for yy in y..(y + rh) {
        for xx in x..(x + rw) {
            set_px(rgb, w, h, xx, yy, color);
        }
    }
}

fn draw_rect_outline(
    rgb: &mut [u8],
    w: u32,
    h: u32,
    x: i32,
    y: i32,
    rw: i32,
    rh: i32,
    color: [u8; 3],
) {
    if rw <= 1 || rh <= 1 {
        return;
    }
    for xx in x..(x + rw) {
        set_px(rgb, w, h, xx, y, color);
        set_px(rgb, w, h, xx, y + rh - 1, color);
    }
    for yy in y..(y + rh) {
        set_px(rgb, w, h, x, yy, color);
        set_px(rgb, w, h, x + rw - 1, yy, color);
    }
}

fn draw_digit_5x7(rgb: &mut [u8], w: u32, h: u32, x: i32, y: i32, ch: char, color: [u8; 3]) {
    let glyph: [u8; 7] = match ch {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        _ => [0; 7],
    };
    for (row, bits) in glyph.iter().enumerate() {
        for col in 0..5 {
            if (bits >> (4 - col)) & 1 == 1 {
                set_px(rgb, w, h, x + col, y + row as i32, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logical_size_scales_down_proportionally() {
        assert_eq!(compute_logical_size(1920, 1080, 1280), (1280, 720));
        assert_eq!(compute_logical_size(1440, 900, 1280), (1280, 800));
        assert_eq!(compute_logical_size(1024, 768, 1280), (1024, 768));
    }

    #[test]
    fn hash_detects_pixel_change() {
        let a = vec![100u8; 128 * 128 * 3];
        let mut b = a.clone();
        assert_eq!(hash_rgb(&a), hash_rgb(&b));
        b[0] = 240;
        assert_ne!(hash_rgb(&a), hash_rgb(&b));
    }
}
