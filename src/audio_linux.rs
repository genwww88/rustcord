//! Захват системного звука на Linux (PulseAudio / PipeWire через pulse-simple).
//!
//! Пишем монитор устройства вывода (то, что играет на ПК) в очередь i16.
//! API совпадает с Windows-реализацией, чтобы странице было всё равно.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::Duration;

use libpulse_binding::sample::{Format, Spec};
use libpulse_binding::stream::Direction;
use libpulse_simple_binding::Simple;

const SAMPLE_RATE: u32 = 48_000;
const CHANNELS: u16 = 2;
const MAX_SAMPLES: usize = 48_000 * 2 * 2;

static RUNNING: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
static FORMAT: Mutex<Option<(u32, u16)>> = Mutex::new(None);
static QUEUE: Mutex<VecDeque<i16>> = Mutex::new(VecDeque::new());
static PACKETS: AtomicU64 = AtomicU64::new(0);
static SAMPLES: AtomicU64 = AtomicU64::new(0);
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

fn note_error(message: &str) {
    if let Ok(mut slot) = LAST_ERROR.lock() {
        *slot = Some(message.to_string());
    }
}

pub fn diag() -> (u64, u64, String) {
    (
        PACKETS.load(Ordering::SeqCst),
        SAMPLES.load(Ordering::SeqCst),
        LAST_ERROR.lock().ok().and_then(|slot| slot.clone()).unwrap_or_default(),
    )
}

fn push_bytes(bytes: &[u8]) {
    if let Ok(mut queue) = QUEUE.lock() {
        for chunk in bytes.chunks_exact(2) {
            let sample = i16::from_le_bytes([chunk[0], chunk[1]]);
            queue.push_back(sample);
        }
        while queue.len() > MAX_SAMPLES {
            queue.pop_front();
        }
    }
}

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
        let spec = Spec {
            format: Format::S16le,
            rate: SAMPLE_RATE,
            channels: CHANNELS as u8,
        };

        let simple = Simple::new(
            None,
            "Rustcord",
            Direction::Record,
            Some("@DEFAULT_MONITOR@"),
            "screen share audio",
            &spec,
            None,
            None,
        );

        match simple {
            Ok(simple) => {
                RUNNING.store(true, Ordering::SeqCst);
                if let Ok(mut slot) = FORMAT.lock() {
                    *slot = Some((SAMPLE_RATE, CHANNELS));
                }
                let _ = sender.send(Ok((SAMPLE_RATE, CHANNELS)));

                let mut buffer = vec![0u8; 8192];
                while !STOP.load(Ordering::SeqCst) {
                    match simple.read(&mut buffer) {
                        Ok(()) => {
                            push_bytes(&buffer);
                            PACKETS.fetch_add(1, Ordering::SeqCst);
                            SAMPLES.fetch_add((buffer.len() / 2) as u64, Ordering::SeqCst);
                        }
                        Err(err) => {
                            note_error(&format!("pulse read: {err}"));
                            break;
                        }
                    }
                }
            }
            Err(err) => {
                note_error(&format!("pulse open: {err}"));
                let _ = sender.send(Err(format!(
                    "не удалось открыть монитор вывода (@DEFAULT_MONITOR@): {err}"
                )));
            }
        }

        RUNNING.store(false, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(50));
    });

    receiver
        .recv_timeout(Duration::from_secs(3))
        .map_err(|_| "не удалось запустить захват звука".to_string())?
}

pub fn stop() {
    STOP.store(true, Ordering::SeqCst);
    if let Ok(mut queue) = QUEUE.lock() {
        queue.clear();
    }
}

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
