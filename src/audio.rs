//! Захват системного звука (WASAPI loopback) для демонстрации экрана.
//!
//! WebView2 не умеет отдавать звук системы в `getDisplayMedia`, поэтому
//! снимаем его сами с устройства воспроизведения и отдаём странице кусками
//! PCM i16. Страница проигрывает их через Web Audio в тот же MediaStream,
//! который Discord отправляет в канал.

#![cfg(windows)]

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::Duration;

use windows::core::GUID;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDevice, IMMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};

const CLSID_MMDEVICE_ENUMERATOR: GUID = GUID::from_u128(0xBCDE0395_E52F_467C_8E3D_C4579291692E);
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00AA00389B71);

static RUNNING: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
static FORMAT: Mutex<Option<(u32, u16)>> = Mutex::new(None);
static QUEUE: Mutex<VecDeque<i16>> = Mutex::new(VecDeque::new());
static PACKETS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SAMPLES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

fn note_error(message: &str) {
    if let Ok(mut slot) = LAST_ERROR.lock() {
        *slot = Some(message.to_string());
    }
}

/// Диагностика: (пакетов, сэмплов, последняя ошибка).
pub fn diag() -> (u64, u64, String) {
    (
        PACKETS.load(Ordering::SeqCst),
        SAMPLES.load(Ordering::SeqCst),
        LAST_ERROR.lock().ok().and_then(|slot| slot.clone()).unwrap_or_default(),
    )
}

/// Около двух секунд стерео 48 кГц — запас на случай подвисаний страницы.
const MAX_SAMPLES: usize = 48_000 * 2 * 2;

pub fn start() -> Result<(u32, u16), String> {
    if RUNNING.load(Ordering::SeqCst) {
        if let Ok(format) = FORMAT.lock() {
            if let Some(format) = *format {
                return Ok(format);
            }
        }
    }

    STOP.store(false, Ordering::SeqCst);
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        if let Err(err) = unsafe { capture_loop(&sender) } {
            let _ = sender.send(Err(err));
        }
        RUNNING.store(false, Ordering::SeqCst);
    });

    receiver
        .recv_timeout(Duration::from_secs(2))
        .map_err(|_| "не удалось запустить захват звука".to_string())?
}

pub fn stop() {
    STOP.store(true, Ordering::SeqCst);
    if let Ok(mut queue) = QUEUE.lock() {
        queue.clear();
    }
}

/// Забирает накопленные сэмплы как little-endian i16.
pub fn pull(max_bytes: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(max_bytes.min(64 * 1024));
    if let Ok(mut queue) = QUEUE.lock() {
        let take = (max_bytes / 2).min(queue.len());
        for _ in 0..take {
            if let Some(sample) = queue.pop_front() {
                out.extend_from_slice(&sample.to_le_bytes());
            }
        }
    }
    out
}

unsafe fn is_float(format: *const WAVEFORMATEX) -> bool {
    let tag = (*format).wFormatTag as u32;
    if tag == 3 {
        return true;
    }
    if tag == 0xFFFE {
        let extended = format as *const WAVEFORMATEXTENSIBLE;
        let subformat = std::ptr::addr_of!((*extended).SubFormat).read_unaligned();
        return subformat == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
    }
    false
}

fn push_i16(samples: &[i16]) {
    if let Ok(mut queue) = QUEUE.lock() {
        queue.extend(samples.iter().copied());
        while queue.len() > MAX_SAMPLES {
            queue.pop_front();
        }
    }
}

fn push_float(samples: &[f32]) {
    if let Ok(mut queue) = QUEUE.lock() {
        queue.extend(samples.iter().map(|value| (value.clamp(-1.0, 1.0) * 32767.0) as i16));
        while queue.len() > MAX_SAMPLES {
            queue.pop_front();
        }
    }
}

unsafe fn capture_loop(sender: &mpsc::Sender<Result<(u32, u16), String>>) -> Result<(), String> {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

    // Поток захвата звука важнее рендера игры: без буста приоритета
    // пакеты loopback теряются под нагрузкой (щелчки/провалы).
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
        };
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }

    let enumerator: IMMDeviceEnumerator =
        CoCreateInstance(&CLSID_MMDEVICE_ENUMERATOR, None, CLSCTX_ALL)
            .map_err(|e| format!("перечислитель устройств: {e}"))?;
    let device: IMMDevice = enumerator
        .GetDefaultAudioEndpoint(eRender, eConsole)
        .map_err(|e| format!("устройство вывода: {e}"))?;
    let client: IAudioClient = device
        .Activate(CLSCTX_ALL, None)
        .map_err(|e| format!("активация клиента: {e}"))?;

    let format_ptr = client.GetMixFormat().map_err(|e| format!("формат микшера: {e}"))?;
    let format = *format_ptr;
    let sample_rate = format.nSamplesPerSec;
    let channels = format.nChannels;
    let float = is_float(format_ptr);

    let init = client.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK,
        600_000, // буфер 60 мс — запас на подвисания под нагрузкой
        0,
        format_ptr,
        None,
    );
    CoTaskMemFree(Some(format_ptr as *const _));
    init.map_err(|e| format!("инициализация: {e}"))?;

    let capture: IAudioCaptureClient = client.GetService().map_err(|e| format!("сервис захвата: {e}"))?;
    client.Start().map_err(|e| format!("старт: {e}"))?;

    RUNNING.store(true, Ordering::SeqCst);
    if let Ok(mut slot) = FORMAT.lock() {
        *slot = Some((sample_rate, channels));
    }
    let _ = sender.send(Ok((sample_rate, channels)));

    while !STOP.load(Ordering::SeqCst) {
        let packet_result = capture.GetNextPacketSize();
        let mut packet = match packet_result {
            Ok(size) => size,
            Err(err) => {
                note_error(&format!("GetNextPacketSize: {err}"));
                0
            }
        };
        while packet > 0 {
            let mut data: *mut u8 = std::ptr::null_mut();
            let mut frames = 0u32;
            let mut flags = 0u32;

            if let Err(err) = capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None) {
                note_error(&format!("GetBuffer: {err}"));
                break;
            }

            let samples = frames as usize * channels as usize;
            PACKETS.fetch_add(1, Ordering::SeqCst);
            SAMPLES.fetch_add(samples as u64, Ordering::SeqCst);

            if data.is_null() || flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0 {
                push_i16(&vec![0i16; samples]);
            } else if float {
                push_float(std::slice::from_raw_parts(data as *const f32, samples));
            } else {
                push_i16(std::slice::from_raw_parts(data as *const i16, samples));
            }

            let _ = capture.ReleaseBuffer(frames);
            packet = capture.GetNextPacketSize().unwrap_or(0);
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    let _ = client.Stop();
    Ok(())
}
