//! Захват экрана для демонстрации в Discord.
//!
//! WebView2 не умеет показывать выбор источника, поэтому кадры снимаем сами.
//! Кадры готовит фоновый поток (со сжатием прямо в GDI через StretchBlt),
//! а команда отдаёт странице последний готовый — без ожидания кодирования.
//!
//! Захват разрешён только после `begin_screen_capture()` и автоматически
//! выключается через 10 минут.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const ARM_SECONDS: u64 = 600;

static ARMED_UNTIL: AtomicU64 = AtomicU64::new(0);
static STARTED: Once = Once::new();
static FRAME: Mutex<Option<Vec<u8>>> = Mutex::new(None);
static DIAG: Mutex<Option<(String, String)>> = Mutex::new(None);
static PRODUCED: AtomicU64 = AtomicU64::new(0);

/// Сколько кадров реально подготовлено с момента старта.
pub fn produced() -> u64 {
    PRODUCED.load(Ordering::SeqCst)
}

fn set_diag(backend: &str, error: &str) {
    if let Ok(mut slot) = DIAG.lock() {
        *slot = Some((backend.to_string(), error.to_string()));
    }
}

/// Что реально используется: `dxgi` или `gdi`, и причина отката.
pub fn diag() -> (String, String) {
    DIAG.lock()
        .ok()
        .and_then(|slot| slot.clone())
        .unwrap_or_else(|| ("unknown".into(), String::new()))
}

// Настройки захвата: меняются при старте шаринга из окна настроек.
static MAX_WIDTH: AtomicU32 = AtomicU32::new(1152);
static TARGET_FPS: AtomicU32 = AtomicU32::new(30);
static JPEG_QUALITY: AtomicU32 = AtomicU32::new(62);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn arm(width: u32, fps: u32, quality: u32) {
    MAX_WIDTH.store(width.clamp(640, 1920), Ordering::SeqCst);
    TARGET_FPS.store(fps.clamp(10, 40), Ordering::SeqCst);
    JPEG_QUALITY.store(quality.clamp(40, 90), Ordering::SeqCst);
    ARMED_UNTIL.store(now_ms() + ARM_SECONDS * 1000, Ordering::SeqCst);
    STARTED.call_once(|| {
        std::thread::spawn(worker);
    });
}

pub fn disarm() {
    ARMED_UNTIL.store(0, Ordering::SeqCst);
    if let Ok(mut slot) = FRAME.lock() {
        *slot = None;
    }
}

pub fn is_armed() -> bool {
    ARMED_UNTIL.load(Ordering::SeqCst) > now_ms()
}

/// Последний готовый кадр (JPEG). Копия — чтобы не держать мьютекс при IPC.
pub fn latest() -> Option<Vec<u8>> {
    FRAME.lock().ok().and_then(|guard| guard.clone())
}

fn worker() {
    #[cfg(windows)]
    let mut duplicator = match crate::duplication::Duplicator::new() {
        Some(dup) => {
            set_diag("dxgi", "");
            Some(dup)
        }
        None => {
            set_diag("gdi", "DXGI Desktop Duplication недоступен");
            None
        }
    };

    loop {
        if !is_armed() {
            #[cfg(windows)]
            {
                duplicator = None;
            }
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }

        let fps = TARGET_FPS.load(Ordering::SeqCst).max(5);
        let frame_time = Duration::from_millis(1000 / fps as u64);
        let started = Instant::now();
        let width = MAX_WIDTH.load(Ordering::SeqCst);
        let quality = JPEG_QUALITY.load(Ordering::SeqCst) as u8;
        #[allow(unused_mut)]
        let mut produced = false;

        #[cfg(windows)]
        if let Some(dup) = duplicator.as_mut() {
            match dup.grab() {
                Ok(true) => match encode_bgra(dup.pixels(), dup.width(), dup.height(), width, quality) {
                    Ok(bytes) => {
                        store(bytes);
                        produced = true;
                    }
                    Err(err) => {
                        set_diag("gdi", &format!("encode: {err}"));
                        duplicator = None;
                    }
                },
                // Экран не менялся — кадр не перекодируем, отдаём прежний.
                Ok(false) => produced = true,
                Err(err) => {
                    set_diag("gdi", &format!("grab: {err}"));
                    duplicator = None;
                }
            }
        }

        // Фолбэк на GDI: если GPU-дублирование недоступно.
        if !produced {
            if let Ok(bytes) = grab_jpeg(width, quality) {
                store(bytes);
            }
        }

        let elapsed = started.elapsed();
        if elapsed < frame_time {
            std::thread::sleep(frame_time - elapsed);
        }
    }
}

fn store(bytes: Vec<u8>) {
    if let Ok(mut slot) = FRAME.lock() {
        *slot = Some(bytes);
        PRODUCED.fetch_add(1, Ordering::SeqCst);
    }
}

/// Кодирует готовый RGB-буфер в JPEG.
pub(crate) fn encode_rgb(
    rgb: &[u8],
    width: u32,
    height: u32,
    quality: u8,
) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let encoder = jpeg_encoder::Encoder::new(&mut out, quality.clamp(10, 95));
    encoder
        .encode(rgb, width as u16, height as u16, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// BGRA → RGB с масштабированием «в один проход»: без промежуточной копии
/// полного кадра и без тяжёлой фильтрации — это заметно быстрее для видео.
fn encode_bgra(
    bgra: &[u8],
    source_width: u32,
    source_height: u32,
    target_width: u32,
    quality: u8,
) -> Result<Vec<u8>, String> {
    if source_width == 0 || source_height == 0 {
        return Err("пустой кадр".into());
    }

    let (width, height) = if target_width > 0 && source_width > target_width {
        let scaled = ((source_height as u64 * target_width as u64) / source_width as u64).max(1);
        (target_width, scaled as u32)
    } else {
        (source_width, source_height)
    };

    let mut rgb = vec![0u8; (width as usize) * (height as usize) * 3];

    if width == source_width && height == source_height {
        for (index, chunk) in bgra.chunks_exact(4).enumerate() {
            let out = index * 3;
            rgb[out] = chunk[2];
            rgb[out + 1] = chunk[1];
            rgb[out + 2] = chunk[0];
        }
    } else {
        let source_stride = source_width as usize * 4;
        let target_stride = width as usize * 3;
        let xs: Vec<usize> = (0..width as usize)
            .map(|x| x * source_width as usize / width as usize)
            .collect();

        let source = bgra.as_ptr();
        let target = rgb.as_mut_ptr();

        for y in 0..height as usize {
            let source_y = y * source_height as usize / height as usize;
            let source_row = source_y * source_stride;
            let mut to = y * target_stride;
            for &source_x in &xs {
                // Индексы гарантированно в границах: xs < source_width, y < height.
                unsafe {
                    let from = source.add(source_row + source_x * 4);
                    *target.add(to) = *from.add(2);
                    *target.add(to + 1) = *from.add(1);
                    *target.add(to + 2) = *from;
                }
                to += 3;
            }
        }
    }

    encode_rgb(&rgb, width, height, quality)
}

pub fn grab_jpeg(max_width: u32, quality: u8) -> Result<Vec<u8>, String> {
    imp::grab_jpeg(max_width, quality)
}

/// Разбивка времени по этапам: снятие, конвертация BGRA→RGB, JPEG.
pub fn bench_stages(max_width: u32, quality: u8) -> Result<[f32; 3], String> {
    imp::bench_stages(max_width, quality)
}

/// Сколько занимает одно GPU-снятие кадра (только DXGI, без кодирования).
#[cfg(windows)]
pub fn bench_grab(frames: u32) -> Result<f32, String> {
    let mut duplicator =
        crate::duplication::Duplicator::new().ok_or("DXGI Desktop Duplication недоступен")?;
    let mut total = 0f32;
    let frames = frames.clamp(1, 60);
    for _ in 0..frames {
        let started = Instant::now();
        duplicator.grab()?;
        total += started.elapsed().as_secs_f32() * 1000.0;
        std::thread::sleep(Duration::from_millis(16));
    }
    Ok(total / frames as f32)
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
        ReleaseDC, SelectObject, SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, COLORONCOLOR, DIB_RGB_COLORS, SRCCOPY,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

    pub fn grab_jpeg(max_width: u32, quality: u8) -> Result<Vec<u8>, String> {
        unsafe {
            let screen_width = GetSystemMetrics(SM_CXSCREEN).max(1) as u32;
            let screen_height = GetSystemMetrics(SM_CYSCREEN).max(1) as u32;

            // Сразу снимаем в нужном размере: так дорогой ресайз делает GDI,
            // а нам остаётся только конвертировать пиксели и закодировать JPEG.
            let (width, height) = if max_width > 0 && screen_width > max_width {
                let scaled = ((screen_height as u64 * max_width as u64) / screen_width as u64).max(1);
                (max_width, scaled as u32)
            } else {
                (screen_width, screen_height)
            };

            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return Err("GetDC вернул NULL".into());
            }

            let memory_dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, width as i32, height as i32);
            let previous = SelectObject(memory_dc, bitmap);

            SetStretchBltMode(memory_dc, COLORONCOLOR);
            let copied = StretchBlt(
                memory_dc,
                0,
                0,
                width as i32,
                height as i32,
                screen,
                0,
                0,
                screen_width as i32,
                screen_height as i32,
                SRCCOPY,
            ) != 0;

            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = width as i32;
            // Отрицательная высота — строки сверху вниз, без переворота.
            info.bmiHeader.biHeight = -(height as i32);
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;

            let mut pixels = vec![0u8; (width * height * 4) as usize];
            let lines = GetDIBits(
                memory_dc,
                bitmap,
                0,
                height,
                pixels.as_mut_ptr() as *mut c_void,
                &mut info,
                DIB_RGB_COLORS,
            );

            SelectObject(memory_dc, previous);
            DeleteObject(bitmap);
            DeleteDC(memory_dc);
            ReleaseDC(std::ptr::null_mut(), screen);

            if !copied || lines == 0 {
                return Err("не удалось снять экран (StretchBlt/GetDIBits)".into());
            }

            // BGRA -> RGB
            let mut rgb = Vec::with_capacity((width * height * 3) as usize);
            for chunk in pixels.chunks_exact(4) {
                rgb.push(chunk[2]);
                rgb.push(chunk[1]);
                rgb.push(chunk[0]);
            }

            let image = image::RgbImage::from_raw(width, height, rgb)
                .ok_or("не удалось собрать изображение")?;

            let mut out = Vec::new();
            let mut encoder =
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(10, 95));
            encoder.encode_image(&image).map_err(|e| e.to_string())?;
            Ok(out)
        }
    }

    /// Не используется, но оставлен для отладки: 1:1 без масштабирования.
    #[allow(dead_code)]
    pub fn grab_full(max_width: u32, quality: u8) -> Result<Vec<u8>, String> {
        let _ = BitBlt;
        grab_jpeg(max_width, quality)
    }

    pub fn bench_stages(max_width: u32, quality: u8) -> Result<[f32; 3], String> {
        use std::time::Instant;

        unsafe {
            let screen_width = GetSystemMetrics(SM_CXSCREEN).max(1) as u32;
            let screen_height = GetSystemMetrics(SM_CYSCREEN).max(1) as u32;
            let (width, height) = if max_width > 0 && screen_width > max_width {
                let scaled = ((screen_height as u64 * max_width as u64) / screen_width as u64).max(1);
                (max_width, scaled as u32)
            } else {
                (screen_width, screen_height)
            };

            let capture_started = Instant::now();
            let screen = GetDC(std::ptr::null_mut());
            let memory_dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, width as i32, height as i32);
            let previous = SelectObject(memory_dc, bitmap);
            SetStretchBltMode(memory_dc, COLORONCOLOR);
            StretchBlt(
                memory_dc,
                0,
                0,
                width as i32,
                height as i32,
                screen,
                0,
                0,
                screen_width as i32,
                screen_height as i32,
                SRCCOPY,
            );

            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = width as i32;
            info.bmiHeader.biHeight = -(height as i32);
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;

            let mut pixels = vec![0u8; (width * height * 4) as usize];
            GetDIBits(
                memory_dc,
                bitmap,
                0,
                height,
                pixels.as_mut_ptr() as *mut c_void,
                &mut info,
                DIB_RGB_COLORS,
            );

            SelectObject(memory_dc, previous);
            DeleteObject(bitmap);
            DeleteDC(memory_dc);
            ReleaseDC(std::ptr::null_mut(), screen);
            let capture_ms = capture_started.elapsed().as_secs_f32() * 1000.0;

            let convert_started = Instant::now();
            let mut rgb = Vec::with_capacity((width * height * 3) as usize);
            for chunk in pixels.chunks_exact(4) {
                rgb.push(chunk[2]);
                rgb.push(chunk[1]);
                rgb.push(chunk[0]);
            }
            let convert_ms = convert_started.elapsed().as_secs_f32() * 1000.0;

            let encode_started = Instant::now();
            let image = image::RgbImage::from_raw(width, height, rgb)
                .ok_or("не удалось собрать изображение")?;
            let mut out = Vec::new();
            let mut encoder =
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(10, 95));
            encoder.encode_image(&image).map_err(|e| e.to_string())?;
            let encode_ms = encode_started.elapsed().as_secs_f32() * 1000.0;

            Ok([capture_ms, convert_ms, encode_ms])
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use x11::xlib;

    pub fn grab_jpeg(max_width: u32, quality: u8) -> Result<Vec<u8>, String> {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            grab_wayland(max_width, quality)
        } else {
            grab_x11(max_width, quality)
        }
    }

    /// Hyprland/wlroots: снимаем кадр через `grim` (PPM в stdout).
    fn grab_wayland(max_width: u32, quality: u8) -> Result<Vec<u8>, String> {
        let mut child = Command::new("grim")
            .args(["-t", "ppm", "-"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "для Wayland установите grim: pacman -S grim".to_string())?;

        let mut output = Vec::new();
        if let Some(mut stdout) = child.stdout.take() {
            stdout
                .read_to_end(&mut output)
                .map_err(|e| format!("не удалось прочитать кадр grim: {e}"))?;
        }
        let status = child.wait().map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("grim не смог снять экран (проверьте сессию Hyprland)".into());
        }

        let (width, height, pixels) = parse_ppm(&output)?;
        let (target_w, target_h) = target_size(width, height, max_width);
        let rgb = scale_rgb_nearest(pixels, width, height, target_w, target_h);
        super::encode_rgb(&rgb, target_w, target_h, quality)
    }

    fn parse_ppm(data: &[u8]) -> Result<(u32, u32, &[u8]), String> {
        let mut pos = 0usize;
        let magic = next_token(data, &mut pos).ok_or("пустой ответ grim")?;
        if magic != "P6" {
            return Err(format!("неожиданный формат кадра: {magic}"));
        }
        let width: u32 = next_token(data, &mut pos)
            .ok_or("нет ширины")?
            .parse()
            .map_err(|_| "битая ширина")?;
        let height: u32 = next_token(data, &mut pos)
            .ok_or("нет высоты")?
            .parse()
            .map_err(|_| "битая высота")?;
        let maxval: u32 = next_token(data, &mut pos)
            .ok_or("нет maxval")?
            .parse()
            .map_err(|_| "битый maxval")?;
        if maxval != 255 {
            return Err("неподдерживаемый PPM (maxval != 255)".into());
        }
        if pos < data.len() {
            pos += 1;
        }
        let needed = (width as usize) * (height as usize) * 3;
        if data.len() < pos + needed {
            return Err("кадр grim обрезан".into());
        }
        Ok((width, height, &data[pos..pos + needed]))
    }

    fn next_token<'a>(data: &'a [u8], pos: &mut usize) -> Option<String> {
        while *pos < data.len() {
            let byte = data[*pos];
            if byte == b'#' {
                while *pos < data.len() && data[*pos] != b'\n' {
                    *pos += 1;
                }
            } else if byte.is_ascii_whitespace() {
                *pos += 1;
            } else {
                break;
            }
        }
        let start = *pos;
        while *pos < data.len() && !data[*pos].is_ascii_whitespace() {
            *pos += 1;
        }
        if start == *pos {
            None
        } else {
            Some(String::from_utf8_lossy(&data[start..*pos]).to_string())
        }
    }

    fn target_size(width: u32, height: u32, max_width: u32) -> (u32, u32) {
        if max_width > 0 && width > max_width {
            let scaled = ((height as u64 * max_width as u64) / width as u64).max(1);
            (max_width, scaled as u32)
        } else {
            (width, height)
        }
    }

    fn scale_rgb_nearest(
        source: &[u8],
        width: u32,
        height: u32,
        target_w: u32,
        target_h: u32,
    ) -> Vec<u8> {
        if target_w == width && target_h == height {
            return source.to_vec();
        }
        let mut out = vec![0u8; (target_w as usize) * (target_h as usize) * 3];
        let xs: Vec<usize> = (0..target_w as usize)
            .map(|x| x * width as usize / target_w as usize)
            .collect();
        for y in 0..target_h as usize {
            let source_y = y * height as usize / target_h as usize;
            let row = source_y * (width as usize) * 3;
            let mut to = y * (target_w as usize) * 3;
            for &source_x in &xs {
                let from = row + source_x * 3;
                out[to] = source[from];
                out[to + 1] = source[from + 1];
                out[to + 2] = source[from + 2];
                to += 3;
            }
        }
        out
    }

    fn grab_x11(max_width: u32, quality: u8) -> Result<Vec<u8>, String> {
        unsafe {
            let display = xlib::XOpenDisplay(std::ptr::null());
            if display.is_null() {
                return Err("не удалось открыть X11 display".into());
            }

            let screen = xlib::XDefaultScreen(display);
            let root = xlib::XRootWindow(display, screen);
            let width = xlib::XDisplayWidth(display, screen) as u32;
            let height = xlib::XDisplayHeight(display, screen) as u32;

            let image = xlib::XGetImage(
                display,
                root,
                0,
                0,
                width,
                height,
                !0u64 as std::os::raw::c_ulong,
                xlib::ZPixmap,
            );
            if image.is_null() {
                xlib::XCloseDisplay(display);
                return Err("XGetImage вернул NULL".into());
            }

            let img = &*image;
            if img.bits_per_pixel != 32 {
                xlib::XDestroyImage(image);
                xlib::XCloseDisplay(display);
                return Err(format!(
                    "неподдерживаемая глубина цвета: {} bpp",
                    img.bits_per_pixel
                ));
            }

            let source = std::slice::from_raw_parts(
                img.data as *const u8,
                (img.bytes_per_line as usize) * (img.height as usize),
            );

            let (target_w, target_h) = if max_width > 0 && width > max_width {
                let scaled = ((height as u64 * max_width as u64) / width as u64).max(1);
                (max_width, scaled as u32)
            } else {
                (width, height)
            };

            let mut rgb = vec![0u8; (target_w as usize) * (target_h as usize) * 3];
            let stride = img.bytes_per_line as usize;
            let xs: Vec<usize> = (0..target_w as usize)
                .map(|x| x * width as usize / target_w as usize)
                .collect();

            for y in 0..target_h as usize {
                let source_y = y * height as usize / target_h as usize;
                let row = source_y * stride;
                let mut to = y * (target_w as usize) * 3;
                for &source_x in &xs {
                    let from = row + source_x * 4;
                    rgb[to] = source[from + 2];
                    rgb[to + 1] = source[from + 1];
                    rgb[to + 2] = source[from];
                    to += 3;
                }
            }

            xlib::XDestroyImage(image);
            xlib::XCloseDisplay(display);

            super::encode_rgb(&rgb, target_w, target_h, quality)
        }
    }

    pub fn bench_stages(_max_width: u32, _quality: u8) -> Result<[f32; 3], String> {
        Err("диагностика этапов реализована только для Windows".into())
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub fn grab_jpeg(_max_width: u32, _quality: u8) -> Result<Vec<u8>, String> {
        Err("захват экрана реализован только для Windows".into())
    }

    pub fn bench_stages(_max_width: u32, _quality: u8) -> Result<[f32; 3], String> {
        Err("захват экрана реализован только для Windows".into())
    }
}
