//! Captura del audio del sistema mediante WASAPI en modo loopback
//! (lo que se reproduce por los altavoces) y, opcionalmente, del micrófono.
//!
//! Se pide a Windows el formato que el encoder espera (48 kHz, estéreo,
//! PCM 16 bits) y su conversión automática se encarga del resto.

use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow};
use wasapi::{
    AudioCaptureClient, AudioClient, DeviceEnumerator, Direction, Role, SampleType, StreamMode,
    WaveFormat, initialize_mta,
};

use super::{diagnostics::diag, recorder::Shared};

const SAMPLE_RATE: u64 = 48_000;
const CHANNELS: usize = 2;
const BYTES_PER_FRAME: usize = CHANNELS * 2; // PCM entrelazado de 16 bits
const CHUNK_FRAMES: usize = 480; // 10 ms
const CHUNK_BYTES: usize = CHUNK_FRAMES * BYTES_PER_FRAME;
/// Tope de la cola del micrófono para no crecer sin límite si hay desfase.
const MIC_QUEUE_LIMIT: usize = SAMPLE_RATE as usize * BYTES_PER_FRAME;

pub fn spawn(
    shared: Arc<Shared>,
    device_name: Option<String>,
    microphone: bool,
    microphone_device: Option<String>,
    noise_suppression: bool,
) -> Result<JoinHandle<()>> {
    thread::Builder::new()
        .name("grabador-audio".into())
        .spawn(move || {
            if let Err(e) = run(
                shared.clone(),
                device_name,
                microphone,
                microphone_device,
                noise_suppression,
            ) {
                diag!("Audio del sistema: {e:#}");
                shared.set_error(format!("Audio del sistema: {e:#}"));
            }
        })
        .map_err(|e| anyhow!("No se pudo iniciar el hilo de audio: {e}"))
}

/// Nombres de los dispositivos de reproducción disponibles para loopback.
pub fn list_render_devices() -> Vec<String> {
    list_devices(Direction::Render)
}

/// Nombres de los dispositivos de captura (micrófonos) disponibles.
pub fn list_capture_devices() -> Vec<String> {
    list_devices(Direction::Capture)
}

fn list_devices(direction: Direction) -> Vec<String> {
    let _ = initialize_mta();
    let Ok(enumerator) = DeviceEnumerator::new() else {
        return Vec::new();
    };
    let Ok(collection) = enumerator.get_device_collection(direction) else {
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

/// Implementación WASAPI del catálogo de dispositivos.
pub struct WasapiAudioDevices;

impl crate::application::ports::AudioDeviceCatalog for WasapiAudioDevices {
    fn render_devices(&self) -> Vec<String> {
        list_render_devices()
    }

    fn capture_devices(&self) -> Vec<String> {
        list_capture_devices()
    }
}

fn stream_format() -> WaveFormat {
    WaveFormat::new(
        16,
        16,
        SampleType::Int,
        SAMPLE_RATE as usize,
        CHANNELS,
        None,
    )
}

fn run(
    shared: Arc<Shared>,
    device_name: Option<String>,
    microphone: bool,
    microphone_device: Option<String>,
    noise_suppression: bool,
) -> Result<()> {
    initialize_mta().ok().map_err(|e| anyhow!("COM: {e}"))?;

    let enumerator = DeviceEnumerator::new().map_err(|e| anyhow!("{e}"))?;
    let default_render = || {
        enumerator
            .get_default_device(Direction::Render)
            .map_err(|e| anyhow!("no hay dispositivo de salida de audio: {e}"))
    };
    let device = match &device_name {
        Some(name) => {
            let collection = enumerator
                .get_device_collection(Direction::Render)
                .map_err(|e| anyhow!("{e}"))?;
            match collection.get_device_with_name(name) {
                Ok(device) => device,
                Err(e) => {
                    // Los auriculares Bluetooth van y vienen: mejor seguir
                    // grabando con el predeterminado que fallar.
                    diag!(
                        "Dispositivo de salida «{name}» no disponible ({e}); se usa el predeterminado"
                    );
                    default_render()?
                }
            }
        }
        None => default_render()?,
    };
    let mut client = device.get_iaudioclient().map_err(|e| anyhow!("{e}"))?;

    let format = stream_format();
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

    // Micrófono opcional: si falla, se graba igualmente el audio del sistema.
    let mut mic = if microphone {
        match open_microphone(microphone_device.as_deref()) {
            Ok((mic_client, mic_capture)) => {
                diag!("Micrófono abierto para mezclar en la grabación");
                Some((mic_client, mic_capture))
            }
            Err(error) => {
                diag!("Micrófono no disponible: {error:#}");
                None
            }
        }
    } else {
        None
    };

    let mut queue: VecDeque<u8> = VecDeque::with_capacity(1 << 20);
    let mut mic_queue: VecDeque<u8> = VecDeque::with_capacity(1 << 20);
    let mut sent_frames: u64 = 0;
    let mut chunk = Vec::with_capacity(CHUNK_BYTES);
    let mut gained = Vec::with_capacity(CHUNK_BYTES);
    let mut last_data = Instant::now();
    let mut was_paused = false;
    let mut mic_processor = mic.is_some().then(|| MicProcessor::new(noise_suppression));

    while !shared.stop.load(Ordering::Relaxed) {
        let paused = shared.is_paused();
        if paused != was_paused {
            if paused {
                diag!("Grabación en pausa");
            } else {
                diag!("Grabación reanudada");
                // Tras la pausa no rellenamos silencio de inmediato: damos
                // margen a que lleguen los paquetes reales de WASAPI.
                last_data = Instant::now();
            }
            was_paused = paused;
        }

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
        if let Some((_, mic_capture)) = &mut mic {
            let _ = mic_capture.read_from_device_to_deque(&mut mic_queue);
            if mic_queue.len() > MIC_QUEUE_LIMIT {
                let excess = mic_queue.len() - MIC_QUEUE_LIMIT;
                mic_queue.drain(..excess);
            }
        }

        if paused {
            // En pausa se descarta el sonido: ni el video ni el audio avanzan,
            // así el MP4 no contiene el tiempo pausado.
            queue.clear();
            mic_queue.clear();
        } else {
            while queue.len() >= CHUNK_BYTES {
                chunk.clear();
                chunk.extend(queue.drain(..CHUNK_BYTES));
                if mic.is_some() {
                    mix_into(&mut chunk, &mut mic_queue, &mut mic_processor);
                }
                apply_gain(&chunk, &mut gained, shared.audio_gain);
                push_audio(&shared, &gained);
                sent_frames += CHUNK_FRAMES as u64;
            }

            // Relleno de silencio solo cuando de verdad no suena nada: así la
            // pista conserva la línea de tiempo del video sin cortar el audio.
            // El micrófono sí se mezcla durante el silencio del sistema.
            if last_data.elapsed() > Duration::from_millis(250) {
                let mic_target = if mic.is_some() {
                    Some(&mut mic_queue)
                } else {
                    None
                };
                pad_to_clock(
                    &shared,
                    &mut sent_frames,
                    &mut gained,
                    mic_target,
                    &mut mic_processor,
                );
            }
        }

        thread::sleep(Duration::from_millis(5));
    }

    // Relleno final: completa la pista de audio hasta el último instante.
    if !shared.is_paused() {
        pad_to_clock(
            &shared,
            &mut sent_frames,
            &mut gained,
            None,
            &mut mic_processor,
        );
    }

    let _ = client.stop_stream();
    if let Some((mic_client, _)) = &mic {
        let _ = mic_client.stop_stream();
    }
    Ok(())
}

/// Abre un micrófono con el mismo formato que el encoder. Si el nombre ya no
/// existe (auriculares desconectados), usa el dispositivo predeterminado.
fn open_microphone(device_name: Option<&str>) -> Result<(AudioClient, AudioCaptureClient)> {
    let enumerator = DeviceEnumerator::new().map_err(|e| anyhow!("{e}"))?;
    let default_capture = || {
        // El rol de comunicaciones es el que Windows asigna al micrófono de
        // los auriculares inalámbricos.
        enumerator
            .get_default_device_for_role(Direction::Capture, Role::Communications)
            .map_err(|e| anyhow!("no hay micrófono: {e}"))
    };
    let device = match device_name {
        Some(name) => {
            let collection = enumerator
                .get_device_collection(Direction::Capture)
                .map_err(|e| anyhow!("{e}"))?;
            match collection.get_device_with_name(name) {
                Ok(device) => device,
                Err(error) => {
                    diag!("Micrófono «{name}» no disponible ({error}); se usa el predeterminado");
                    default_capture()?
                }
            }
        }
        None => default_capture()?,
    };
    let mut client = device.get_iaudioclient().map_err(|e| anyhow!("{e}"))?;
    let (_, min_period) = client.get_device_period().map_err(|e| anyhow!("{e}"))?;
    client
        .initialize_client(
            &stream_format(),
            Direction::Capture,
            StreamMode::PollingShared {
                autoconvert: true,
                buffer_duration_hns: min_period,
            },
            None,
        )
        .map_err(|e| anyhow!("no se pudo abrir el micrófono: {e}"))?;
    let capture = client
        .get_audiocaptureclient()
        .map_err(|e| anyhow!("{e}"))?;
    client
        .start_stream()
        .map_err(|e| anyhow!("no se pudo iniciar el micrófono: {e}"))?;
    Ok((client, capture))
}

/// Monitor ligero del micrófono para la interfaz: mide el nivel en vivo
/// mientras se configuran los ajustes, sin grabar nada.
pub struct MicMonitor {
    stop: Arc<AtomicBool>,
    level: Arc<AtomicU32>,
    error: Arc<std::sync::Mutex<Option<String>>>,
    thread: Option<JoinHandle<()>>,
}

impl MicMonitor {
    /// Abre el micrófono indicado (o el predeterminado) y empieza a medir.
    pub fn start(device_name: Option<String>) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let level = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let error = Arc::new(std::sync::Mutex::new(None));
        let (stop_thread, level_thread, error_thread) =
            (stop.clone(), level.clone(), error.clone());
        let thread = thread::Builder::new()
            .name("grabador-micro-nivel".into())
            .spawn(move || {
                if let Err(e) = monitor_microphone(&stop_thread, &level_thread, device_name) {
                    diag!("Monitor de micrófono: {e:#}");
                    *error_thread.lock().unwrap() = Some(format!("{e:#}"));
                }
            })
            .map_err(|e| anyhow!("No se pudo iniciar el monitor del micrófono: {e}"))?;
        Ok(Self {
            stop,
            level,
            error,
            thread: Some(thread),
        })
    }

    /// Pico suavizado actual (0.0–1.0).
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    /// Error si el micrófono no se pudo abrir.
    pub fn error(&self) -> Option<String> {
        self.error.lock().unwrap().clone()
    }
}

impl Drop for MicMonitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl crate::application::ports::MicLevelMonitor for MicMonitor {
    fn level(&self) -> f32 {
        MicMonitor::level(self)
    }

    fn error(&self) -> Option<String> {
        MicMonitor::error(self)
    }
}

impl crate::application::ports::MicLevelService for WasapiAudioDevices {
    fn start(
        &self,
        device: Option<String>,
    ) -> Result<Box<dyn crate::application::ports::MicLevelMonitor>> {
        Ok(Box::new(MicMonitor::start(device)?))
    }
}

fn monitor_microphone(
    stop: &AtomicBool,
    level: &AtomicU32,
    device_name: Option<String>,
) -> Result<()> {
    initialize_mta().ok().map_err(|e| anyhow!("COM: {e}"))?;
    let (client, capture) = open_microphone(device_name.as_deref())?;
    let mut queue: VecDeque<u8> = VecDeque::new();
    let mut smooth = 0.0f32;
    while !stop.load(Ordering::Relaxed) {
        let mut read_total = 0usize;
        loop {
            let before = queue.len();
            let _ = capture.read_from_device_to_deque(&mut queue);
            let read = queue.len() - before;
            if read == 0 {
                break;
            }
            read_total += read;
            if read_total > (1 << 20) {
                break;
            }
        }
        let data = queue.make_contiguous();
        let peak = peak_level(data);
        queue.clear();
        smooth = peak.max(smooth * 0.82);
        level.store(smooth.to_bits(), Ordering::Relaxed);
        thread::sleep(Duration::from_millis(15));
    }
    let _ = client.stop_stream();
    Ok(())
}

/// Escribe silencio (mezclando micrófono si se indica) hasta alcanzar el
/// reloj activo de la grabación, en trozos de como mucho 10 ms.
fn pad_to_clock(
    shared: &Shared,
    sent_frames: &mut u64,
    gained: &mut Vec<u8>,
    mut mic_queue: Option<&mut VecDeque<u8>>,
    processor: &mut Option<MicProcessor>,
) {
    let elapsed_frames = shared.active_elapsed().as_millis() as u64 * SAMPLE_RATE / 1000;
    while elapsed_frames > *sent_frames {
        let frames = ((elapsed_frames - *sent_frames) as usize).min(CHUNK_FRAMES);
        let mut silence = vec![0u8; frames * BYTES_PER_FRAME];
        if let Some(mic) = mic_queue.as_deref_mut() {
            mix_into(&mut silence, mic, processor);
        }
        apply_gain(&silence, gained, shared.audio_gain);
        push_audio(shared, gained);
        *sent_frames += frames as u64;
    }
}

/// Pico absoluto (0.0–1.0) de una tira PCM de 16 bits.
fn peak_level(data: &[u8]) -> f32 {
    data.chunks_exact(2)
        .map(|sample| i16::from_le_bytes([sample[0], sample[1]]).unsigned_abs() as f32 / 32768.0)
        .fold(0.0f32, f32::max)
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

/// Suma el micrófono sobre el audio del sistema con saturación, aplicando
/// antes la limpieza de ruido si está activa.
fn mix_into(samples: &mut [u8], extra: &mut VecDeque<u8>, processor: &mut Option<MicProcessor>) {
    for sample in samples.chunks_exact_mut(2) {
        let base = i16::from_le_bytes([sample[0], sample[1]]) as i32;
        let mic = if extra.len() >= 2 {
            let low = extra.pop_front().unwrap_or(0);
            let high = extra.pop_front().unwrap_or(0);
            i16::from_le_bytes([low, high])
        } else {
            0
        };
        let mic = match processor {
            Some(processor) => processor.process(mic),
            None => mic,
        };
        let mixed = (base + mic as i32).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        sample.copy_from_slice(&mixed.to_le_bytes());
    }
}

/// Limpieza del micrófono: paso alto contra retumbos, puerta de ruido y
/// normalización suave para acercar la voz al nivel del sistema.
struct MicProcessor {
    enabled: bool,
    previous_input: f32,
    previous_output: f32,
    envelope: f32,
    gate: f32,
}

impl MicProcessor {
    fn new(enabled: bool) -> Self {
        Self {
            enabled,
            previous_input: 0.0,
            previous_output: 0.0,
            envelope: 0.0,
            gate: 0.0,
        }
    }

    fn process(&mut self, sample: i16) -> i16 {
        if !self.enabled {
            return sample;
        }
        let input = sample as f32;
        // Paso alto de un polo (~80 Hz a 48 kHz).
        let filtered = input - self.previous_input + 0.995 * self.previous_output;
        self.previous_input = input;
        self.previous_output = filtered;

        let magnitude = filtered.abs();
        self.envelope = if magnitude > self.envelope {
            magnitude
        } else {
            self.envelope * 0.9995
        };

        // Puerta: cierra el fondo cuando no hay voz y la abre con ataque suave.
        let target = if self.envelope > 300.0 { 1.0 } else { 0.0 };
        self.gate += (target - self.gate) * 0.003;
        let gated = filtered * self.gate;

        // Normalización suave: comprime los picos sin saturar.
        ((gated / 12_000.0).tanh() * 22_000.0).clamp(-32768.0, 32767.0) as i16
    }
}

fn push_audio(shared: &Shared, bytes: &[u8]) {
    let peak = peak_level(bytes);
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

    #[test]
    fn pico_detecta_sonido() {
        let mut data = Vec::new();
        for value in [0i16, 100, -300, 16_384, -32_768] {
            data.extend_from_slice(&value.to_le_bytes());
        }
        assert!((peak_level(&data) - 1.0).abs() < f32::EPSILON);
        let quiet = 1000i16.to_le_bytes();
        assert!((peak_level(&quiet) - 1000.0 / 32768.0).abs() < 0.001);
        assert_eq!(peak_level(&[]), 0.0);
    }

    #[test]
    fn mezcla_suma_con_saturacion() {
        let mut base = Vec::new();
        base.extend_from_slice(&10_000i16.to_le_bytes());
        base.extend_from_slice(&(-30_000i16).to_le_bytes());
        let mut mic = VecDeque::new();
        mic.extend(20_000i16.to_le_bytes());
        mic.extend((-20_000i16).to_le_bytes());
        mix_into(&mut base, &mut mic, &mut None);
        assert_eq!(i16::from_le_bytes([base[0], base[1]]), 30_000);
        assert_eq!(i16::from_le_bytes([base[2], base[3]]), i16::MIN);
        assert!(mic.is_empty());
    }

    #[test]
    fn supresion_de_ruido() {
        let mut processor = MicProcessor::new(true);
        // Ruido de fondo: la puerta lo deja casi a cero.
        let mut quiet = 0i16;
        for _ in 0..9600 {
            quiet = quiet.max(processor.process(40).abs());
        }
        assert!(quiet < 300, "ruido de fondo: {quiet}");
        // Voz: un tono de 440 Hz debe pasar claramente.
        let mut loud = 0i16;
        for i in 0..9600 {
            let t = i as f32 / 48_000.0;
            let sample = ((t * 440.0 * std::f32::consts::TAU).sin() * 12_000.0) as i16;
            loud = loud.max(processor.process(sample).abs());
        }
        assert!(loud > 3_000, "voz: {loud}");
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
    let format = stream_format();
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
