//! Captura del audio del sistema mediante WASAPI en modo loopback
//! (lo que se reproduce por los altavoces, sin micrófono).
//!
//! Se pide a Windows el formato que el encoder espera (48 kHz, estéreo,
//! PCM 16 bits) y su conversión automática se encarga del resto.

use std::{
    collections::VecDeque,
    sync::{Arc, atomic::Ordering},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow};
use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat, initialize_mta};

use crate::recorder::Shared;

const SAMPLE_RATE: u64 = 48_000;
const CHANNELS: usize = 2;
const BYTES_PER_FRAME: usize = CHANNELS * 2; // PCM entrelazado de 16 bits
const CHUNK_FRAMES: usize = 480; // 10 ms
const CHUNK_BYTES: usize = CHUNK_FRAMES * BYTES_PER_FRAME;

pub fn spawn(shared: Arc<Shared>, device_name: Option<String>) -> Result<JoinHandle<()>> {
    thread::Builder::new()
        .name("grabador-audio".into())
        .spawn(move || {
            if let Err(e) = run(shared.clone(), device_name) {
                shared.set_error(format!("Audio del sistema: {e:#}"));
            }
        })
        .map_err(|e| anyhow!("No se pudo iniciar el hilo de audio: {e}"))
}

/// Nombres de los dispositivos de reproducción disponibles para loopback.
pub fn list_render_devices() -> Vec<String> {
    let _ = initialize_mta();
    let Ok(enumerator) = DeviceEnumerator::new() else {
        return Vec::new();
    };
    let Ok(collection) = enumerator.get_device_collection(Direction::Render) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for device in &collection {
        if let Ok(device) = device
            && let Ok(name) = device.get_friendlyname()
        {
            names.push(name);
        }
    }
    names
}

fn run(shared: Arc<Shared>, device_name: Option<String>) -> Result<()> {
    initialize_mta().ok().map_err(|e| anyhow!("COM: {e}"))?;

    let enumerator = DeviceEnumerator::new().map_err(|e| anyhow!("{e}"))?;
    let collection = enumerator
        .get_device_collection(Direction::Render)
        .map_err(|e| anyhow!("{e}"))?;
    let device = match device_name {
        Some(name) => collection
            .get_device_with_name(&name)
            .map_err(|e| anyhow!("dispositivo «{name}» no disponible: {e}"))?,
        None => enumerator
            .get_default_device(Direction::Render)
            .map_err(|e| anyhow!("no hay dispositivo de salida de audio: {e}"))?,
    };
    let mut client = device.get_iaudioclient().map_err(|e| anyhow!("{e}"))?;

    let format = WaveFormat::new(
        16,
        16,
        SampleType::Int,
        SAMPLE_RATE as usize,
        CHANNELS,
        None,
    );
    let (_, min_period) = client.get_device_period().map_err(|e| anyhow!("{e}"))?;

    client
        .initialize_client(
            &format,
            Direction::Capture,
            StreamMode::PollingShared {
                autoconvert: true,
                buffer_duration_hns: min_period,
            },
            None,
        )
        .map_err(|e| anyhow!("no se pudo abrir el loopback: {e}"))?;

    let capture = client
        .get_audiocaptureclient()
        .map_err(|e| anyhow!("{e}"))?;
    client
        .start_stream()
        .map_err(|e| anyhow!("no se pudo iniciar la captura: {e}"))?;

    let started = Instant::now();
    let mut queue: VecDeque<u8> = VecDeque::with_capacity(1 << 20);
    let mut sent_frames: u64 = 0;
    let mut chunk = Vec::with_capacity(CHUNK_BYTES);
    let mut gained = Vec::with_capacity(CHUNK_BYTES);
    let mut last_data = Instant::now();

    while !shared.stop.load(Ordering::Relaxed) {
        // `read_from_device_to_deque` consume un solo paquete; hay que vaciar
        // todos los disponibles o el búfer de WASAPI se desborda y pierde audio.
        let mut read_total = 0usize;
        loop {
            let before = queue.len();
            let _ = capture.read_from_device_to_deque(&mut queue);
            let read = queue.len() - before;
            if read == 0 {
                break;
            }
            read_total += read;
            if read_total > (1 << 22) {
                break;
            }
        }
        if read_total > 0 {
            last_data = Instant::now();
        }

        while queue.len() >= CHUNK_BYTES {
            chunk.clear();
            chunk.extend(queue.drain(..CHUNK_BYTES));
            apply_gain(&chunk, &mut gained, shared.audio_gain);
            push_audio(&shared, &gained);
            sent_frames += CHUNK_FRAMES as u64;
        }

        // Relleno de silencio solo cuando de verdad no suena nada: así la
        // pista conserva la línea de tiempo del video sin cortar el audio.
        let elapsed_frames = started.elapsed().as_millis() as u64 * SAMPLE_RATE / 1000;
        if last_data.elapsed() > Duration::from_millis(250) && elapsed_frames > sent_frames {
            let pad_frames =
                ((elapsed_frames - sent_frames) / CHUNK_FRAMES as u64) * CHUNK_FRAMES as u64;
            if pad_frames > 0 {
                let silence = vec![0u8; pad_frames as usize * BYTES_PER_FRAME];
                push_audio(&shared, &silence);
                sent_frames += pad_frames;
            }
        }

        thread::sleep(Duration::from_millis(5));
    }

    let _ = client.stop_stream();
    Ok(())
}

fn apply_gain(input: &[u8], output: &mut Vec<u8>, gain: f32) {
    output.clear();
    output.reserve(input.len());
    for sample in input.chunks_exact(2) {
        let value = i16::from_le_bytes([sample[0], sample[1]]);
        let scaled = (value as f32 * gain).clamp(-32768.0, 32767.0) as i16;
        output.extend_from_slice(&scaled.to_le_bytes());
    }
}

fn push_audio(shared: &Shared, bytes: &[u8]) {
    let peak = bytes
        .chunks_exact(2)
        .map(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() as f32 / 32768.0)
        .fold(0.0f32, f32::max);
    let previous = shared.level();
    shared
        .level
        .store(peak.max(previous * 0.9).to_bits(), Ordering::Relaxed);

    if let Some(encoder) = shared.encoder.lock().unwrap().as_mut() {
        let _ = encoder.send_audio_buffer(bytes, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ganancia_escala_muestras() {
        let input = [0u8, 0x40, 0x00, 0x80]; // +16384, -32768
        let mut output = Vec::new();
        apply_gain(&input, &mut output, 0.5);
        let a = i16::from_le_bytes([output[0], output[1]]);
        let b = i16::from_le_bytes([output[2], output[3]]);
        assert!((a - 8192).abs() <= 1);
        assert_eq!(b, -16384);
    }
}

/// Comprobación rápida del loopback para el autodiagnóstico.
pub fn probe() -> Result<String> {
    initialize_mta().ok().map_err(|e| anyhow!("COM: {e}"))?;
    let enumerator = DeviceEnumerator::new().map_err(|e| anyhow!("{e}"))?;
    let device = enumerator
        .get_default_device(Direction::Render)
        .map_err(|e| anyhow!("no hay dispositivo de salida de audio: {e}"))?;
    let mut client = device.get_iaudioclient().map_err(|e| anyhow!("{e}"))?;
    let format = WaveFormat::new(
        16,
        16,
        SampleType::Int,
        SAMPLE_RATE as usize,
        CHANNELS,
        None,
    );
    let (_, min_period) = client.get_device_period().map_err(|e| anyhow!("{e}"))?;
    client
        .initialize_client(
            &format,
            Direction::Capture,
            StreamMode::PollingShared {
                autoconvert: true,
                buffer_duration_hns: min_period,
            },
            None,
        )
        .map_err(|e| anyhow!("no se pudo abrir el loopback: {e}"))?;
    let capture = client
        .get_audiocaptureclient()
        .map_err(|e| anyhow!("{e}"))?;
    client.start_stream().map_err(|e| anyhow!("{e}"))?;
    let mut queue = VecDeque::new();
    thread::sleep(Duration::from_millis(200));
    let _ = capture.read_from_device_to_deque(&mut queue);
    let _ = client.stop_stream();
    Ok(format!(
        "loopback WASAPI OK (48 kHz · 2 canales · 16 bits) · {} bytes leídos en 200 ms",
        queue.len()
    ))
}
