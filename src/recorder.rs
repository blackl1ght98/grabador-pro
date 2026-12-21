//! Grabación de pantalla: captura WGC + encoder MP4 (H.264/AAC) integrado,
//! y puente hacia el hilo de audio del sistema.
//!
//! El `VideoEncoder` de la crate se crea dentro del hilo de captura (lo exige
//! el pipeline de Media Foundation) y se comparte con el hilo de audio a
//! través de un mutex, para que ambos escriban en la misma línea de tiempo.
//!
//! Para grabar una zona concreta se captura el monitor completo y se recorta
//! cada fotograma en la GPU antes de enviarlo al encoder (que se configura con
//! el tamaño de la zona).

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow};
use windows_capture::{
    capture::{Context, GraphicsCaptureApiHandler},
    encoder::{
        AudioSettingsBuilder, ContainerSettingsBuilder, VideoEncoder, VideoSettingsBuilder,
        VideoSettingsSubType,
    },
    frame::Frame,
    graphics_capture_api::InternalCaptureControl,
    monitor::Monitor,
    settings::{
        ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
        MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
    },
};

use crate::audio;

/// Ancho máximo de la miniatura que se muestra en la vista previa.
const PREVIEW_WIDTH: usize = 420;
/// Cada cuánto se actualiza la vista previa durante una grabación.
const PREVIEW_INTERVAL: Duration = Duration::from_millis(250);

/// Ruta temporal donde se escribe el MP4 mientras se graba.
fn temp_output_path(final_path: &Path) -> PathBuf {
    let stem = final_path
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("grabacion");
    let extension = final_path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("mp4");
    final_path.with_file_name(format!("{stem}.grabando.{extension}"))
}

/// Zona rectangular de la pantalla, en píxeles físicos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Region {
    /// Ajusta la zona a los límites de la pantalla, con lados pares
    /// (H.264 4:2:0 los necesita).
    pub fn clamp_to(self, screen_width: u32, screen_height: u32) -> Self {
        let x = self.x.min(screen_width.saturating_sub(2)) & !1;
        let y = self.y.min(screen_height.saturating_sub(2)) & !1;
        let max_width = (screen_width - x) & !1;
        let max_height = (screen_height - y) & !1;
        Self {
            x,
            y,
            width: (self.width & !1).clamp(2, max_width.max(2)),
            height: (self.height & !1).clamp(2, max_height.max(2)),
        }
    }
}

#[derive(Clone)]
pub struct RecorderConfig {
    pub monitor_index: usize,
    pub fps: u32,
    pub bitrate: u32,
    pub capture_audio: bool,
    pub output_path: PathBuf,
    /// Zona a grabar; `None` graba la pantalla completa.
    pub region: Option<Region>,
    /// Sesión ligera: captura una sola imagen completa de la pantalla
    /// (sin encoder ni audio) para el selector de zona.
    pub screenshot_mode: bool,
    /// Límite de duración; `None` = sin límite.
    pub max_duration: Option<Duration>,
    /// Límite de tamaño del archivo en bytes; `None` = sin límite.
    pub max_bytes: Option<u64>,
    /// Nombre del dispositivo de salida; `None` = predeterminado.
    pub audio_device: Option<String>,
    /// Ganancia del audio del sistema.
    pub audio_gain: f32,
}

/// Miniatura RGBA reducida para la vista previa de la interfaz.
pub struct PreviewFrame {
    pub rgba: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

/// Estado compartido entre la interfaz, el hilo de captura y el de audio.
pub struct Shared {
    pub stop: AtomicBool,
    /// `true` mientras el hilo de captura está activo.
    pub capture_alive: AtomicBool,
    pub video_frames: AtomicU64,
    /// Pico de audio actual codificado como bits de `f32`.
    pub level: AtomicU32,
    pub error: Mutex<Option<String>>,
    pub encoder: Mutex<Option<VideoEncoder>>,
    pub preview: Mutex<Option<PreviewFrame>>,
    /// Imagen completa de la pantalla (modo captura).
    pub screenshot: Mutex<Option<PreviewFrame>>,
    pub size: (u32, u32),
    pub region: Option<Region>,
    /// Ruta final del video.
    pub output_path: PathBuf,
    /// Ruta temporal mientras se graba; se renombra al finalizar.
    pub temp_path: PathBuf,
    pub started: Instant,
    pub max_duration: Option<Duration>,
    pub max_bytes: Option<u64>,
    pub audio_gain: f32,
    pub capture_audio: bool,
    pub fps: u32,
    pub bitrate: u32,
    pub screenshot_mode: bool,
    pub preview_interval: Duration,
}

impl Shared {
    pub fn set_error(&self, message: impl Into<String>) {
        let mut slot = self.error.lock().unwrap();
        if slot.is_none() {
            *slot = Some(message.into());
        }
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }
}

struct HandlerFlags {
    shared: Arc<Shared>,
}

struct CaptureHandler {
    shared: Arc<Shared>,
    last_preview: Instant,
    /// Reutilizados para no asignar memoria en cada fotograma.
    raw_buffer: Vec<u8>,
    flip_buffer: Vec<u8>,
}

/// Publica una miniatura RGBA de la vista previa a partir de datos BGRA8.
fn publish_preview(shared: &Shared, data: &[u8], width: usize, height: usize) {
    if width == 0 || height == 0 || data.len() < width * height * 4 {
        return;
    }
    let step = ((width as f32 / PREVIEW_WIDTH as f32).ceil() as usize).max(1);
    let target_w = width.div_ceil(step);
    let target_h = height.div_ceil(step);
    let mut rgba = Vec::with_capacity(target_w * target_h * 4);
    for y in (0..height).step_by(step) {
        for x in (0..width).step_by(step) {
            let i = (y * width + x) * 4;
            // La captura llega en BGRA8; la interfaz espera RGBA.
            rgba.extend_from_slice(&[data[i + 2], data[i + 1], data[i], 255]);
        }
    }
    *shared.preview.lock().unwrap() = Some(PreviewFrame {
        rgba,
        width: target_w,
        height: target_h,
    });
}

/// Invierte las filas (las muestras de Media Foundation son de abajo a arriba).
fn flip_rows(data: &[u8], width: u32, height: u32, out: &mut Vec<u8>) {
    let row = width as usize * 4;
    out.clear();
    out.reserve(data.len());
    for y in (0..height as usize).rev() {
        out.extend_from_slice(&data[y * row..(y + 1) * row]);
    }
}

impl CaptureHandler {
    /// Cierra el encoder y detiene la captura. Se usa tanto al parar como
    /// ante un error irrecuperable.
    fn finalize(&self, capture_control: InternalCaptureControl) {
        let encoder = self.shared.encoder.lock().unwrap().take();
        if let Some(encoder) = encoder
            && let Err(e) = encoder.finish()
        {
            self.shared
                .set_error(format!("No se pudo finalizar el video: {e}"));
        }
        capture_control.stop();
    }
}

impl GraphicsCaptureApiHandler for CaptureHandler {
    type Flags = HandlerFlags;
    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let shared = ctx.flags.shared;

        if !shared.screenshot_mode {
            let (width, height) = match shared.region {
                Some(region) => (region.width, region.height),
                None => shared.size,
            };

            let video = VideoSettingsBuilder::new(width, height)
                .sub_type(VideoSettingsSubType::H264)
                .bitrate(shared.bitrate)
                .frame_rate(shared.fps);
            let audio = if shared.capture_audio {
                AudioSettingsBuilder::new()
            } else {
                AudioSettingsBuilder::new().disabled(true)
            };

            let encoder = VideoEncoder::new(
                video,
                audio,
                ContainerSettingsBuilder::new(),
                &shared.temp_path,
            )?;
            *shared.encoder.lock().unwrap() = Some(encoder);
        }

        Ok(Self {
            shared,
            last_preview: Instant::now()
                .checked_sub(PREVIEW_INTERVAL)
                .unwrap_or_else(Instant::now),
            raw_buffer: Vec::new(),
            flip_buffer: Vec::new(),
        })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        capture_control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        self.shared.video_frames.fetch_add(1, Ordering::Relaxed);

        if self.shared.stop.load(Ordering::Relaxed) {
            self.finalize(capture_control);
            return Ok(());
        }

        // Modo captura: guarda una sola imagen completa y no codifica nada.
        if self.shared.screenshot_mode {
            if self.shared.screenshot.lock().unwrap().is_none()
                && let Ok(buffer) = frame.buffer()
            {
                let (width, height) = (buffer.width() as usize, buffer.height() as usize);
                let data = buffer.as_nopadding_buffer(&mut self.raw_buffer);
                let mut rgba = Vec::with_capacity(width * height * 4);
                for pixel in data.chunks_exact(4) {
                    rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
                }
                *self.shared.screenshot.lock().unwrap() = Some(PreviewFrame {
                    rgba,
                    width,
                    height,
                });
            }
            return Ok(());
        }

        let preview_due = self.last_preview.elapsed() >= self.shared.preview_interval;

        if let Some(region) = self.shared.region {
            // Ruta con recorte: copiamos solo la zona a CPU y la enviamos como
            // búfer BGRA al encoder.
            let timestamp = match frame.timestamp() {
                Ok(time) => time.Duration,
                Err(e) => {
                    self.shared
                        .set_error(format!("No se pudo leer el tiempo del fotograma: {e}"));
                    self.finalize(capture_control);
                    return Ok(());
                }
            };
            let cropped = frame.buffer_crop(
                region.x,
                region.y,
                region.x + region.width,
                region.y + region.height,
            );
            let Ok(buffer) = cropped else {
                self.shared
                    .set_error("No se pudo recortar la zona seleccionada".to_owned());
                self.finalize(capture_control);
                return Ok(());
            };
            let (width, height) = (buffer.width(), buffer.height());
            let data = buffer.as_nopadding_buffer(&mut self.raw_buffer);
            if preview_due {
                self.last_preview = Instant::now();
                publish_preview(&self.shared, data, width as usize, height as usize);
            }
            flip_rows(data, width, height, &mut self.flip_buffer);

            let mut slot = self.shared.encoder.lock().unwrap();
            if let Some(encoder) = slot.as_mut()
                && let Err(e) = encoder.send_frame_buffer(&self.flip_buffer, timestamp)
            {
                drop(slot);
                self.shared
                    .set_error(format!("Error al codificar el video: {e}"));
                self.finalize(capture_control);
            }
        } else {
            if preview_due {
                self.last_preview = Instant::now();
                if let Ok(buffer) = frame.buffer() {
                    let (width, height) = (buffer.width() as usize, buffer.height() as usize);
                    let data = buffer.as_nopadding_buffer(&mut self.raw_buffer);
                    publish_preview(&self.shared, data, width, height);
                }
            }

            let mut slot = self.shared.encoder.lock().unwrap();
            if let Some(encoder) = slot.as_mut()
                && let Err(e) = encoder.send_frame(frame)
            {
                drop(slot);
                self.shared
                    .set_error(format!("Error al codificar el video: {e}"));
                self.finalize(capture_control);
            }
        }

        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        self.shared.stop.store(true, Ordering::Relaxed);
        Ok(())
    }
}

/// Sesión de grabación activa.
pub struct Recorder {
    shared: Arc<Shared>,
    capture_thread: Option<JoinHandle<()>>,
    audio_thread: Option<JoinHandle<()>>,
    watchdog_thread: Option<JoinHandle<()>>,
}

impl Recorder {
    pub fn start(config: RecorderConfig) -> Result<Self> {
        let monitor = Monitor::from_index(config.monitor_index + 1)
            .map_err(|e| anyhow!("No se pudo abrir la pantalla seleccionada: {e}"))?;
        let width = monitor
            .width()
            .map_err(|e| anyhow!("No se pudo leer el tamaño de la pantalla: {e}"))?;
        let height = monitor
            .height()
            .map_err(|e| anyhow!("No se pudo leer el tamaño de la pantalla: {e}"))?;
        let region = config.region.map(|region| region.clamp_to(width, height));
        let temp_path = if config.screenshot_mode {
            config.output_path.clone()
        } else {
            temp_output_path(&config.output_path)
        };

        if !config.screenshot_mode
            && let Some(parent) = config.output_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }

        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            capture_alive: AtomicBool::new(false),
            video_frames: AtomicU64::new(0),
            level: AtomicU32::new(0.0f32.to_bits()),
            error: Mutex::new(None),
            encoder: Mutex::new(None),
            preview: Mutex::new(None),
            screenshot: Mutex::new(None),
            size: (width, height),
            region,
            output_path: config.output_path.clone(),
            temp_path,
            started: Instant::now(),
            max_duration: config.max_duration,
            max_bytes: config.max_bytes,
            audio_gain: config.audio_gain,
            capture_audio: config.capture_audio,
            fps: config.fps,
            bitrate: config.bitrate,
            screenshot_mode: config.screenshot_mode,
            preview_interval: if config.screenshot_mode {
                Duration::from_secs(3600)
            } else {
                PREVIEW_INTERVAL
            },
        });

        let capture_thread = {
            let shared = shared.clone();
            let fps = config.fps;
            thread::Builder::new()
                .name("grabador-video".into())
                .spawn(move || {
                    shared.capture_alive.store(true, Ordering::Relaxed);
                    let settings = Settings::new(
                        monitor,
                        CursorCaptureSettings::WithCursor,
                        DrawBorderSettings::WithoutBorder,
                        SecondaryWindowSettings::Default,
                        MinimumUpdateIntervalSettings::Custom(Duration::from_millis(
                            1000 / fps.max(1) as u64,
                        )),
                        DirtyRegionSettings::Default,
                        ColorFormat::Bgra8,
                        HandlerFlags {
                            shared: shared.clone(),
                        },
                    );
                    if let Err(e) = CaptureHandler::start(settings) {
                        shared.set_error(format!("La captura de pantalla falló: {e}"));
                    }
                    shared.capture_alive.store(false, Ordering::Relaxed);
                })
                .map_err(|e| anyhow!("No se pudo iniciar el hilo de captura: {e}"))?
        };

        let audio_thread = if config.capture_audio && !config.screenshot_mode {
            Some(audio::spawn(shared.clone(), config.audio_device.clone())?)
        } else {
            None
        };

        let watchdog_thread = if config.screenshot_mode {
            None
        } else {
            let shared = shared.clone();
            Some(
                thread::Builder::new()
                    .name("grabador-limites".into())
                    .spawn(move || {
                        loop {
                            if shared.stop.load(Ordering::Relaxed) {
                                break;
                            }
                            let time_exceeded = shared
                                .max_duration
                                .is_some_and(|limit| shared.started.elapsed() >= limit);
                            let size_exceeded = shared.max_bytes.is_some_and(|limit| {
                                std::fs::metadata(&shared.temp_path)
                                    .map(|metadata| metadata.len() >= limit)
                                    .unwrap_or(false)
                            });
                            if time_exceeded || size_exceeded {
                                shared.stop.store(true, Ordering::Relaxed);
                                break;
                            }
                            thread::sleep(Duration::from_millis(250));
                        }
                    })
                    .map_err(|error| {
                        anyhow!("No se pudo iniciar el control de límites: {error}")
                    })?,
            )
        };

        Ok(Self {
            shared,
            capture_thread: Some(capture_thread),
            audio_thread,
            watchdog_thread,
        })
    }

    pub fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }

    /// Pide detener la grabación; la siguiente actualización de pantalla
    /// cierra el encoder.
    pub fn request_stop(&self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }

    /// Espera a que ambos hilos terminen y devuelve la ruta del video junto a
    /// una advertencia opcional.
    pub fn wait(mut self) -> Result<(PathBuf, Option<String>)> {
        self.request_stop();
        if let Some(thread) = self.watchdog_thread.take() {
            let _ = thread.join();
        }
        if let Some(thread) = self.capture_thread.take() {
            let _ = thread.join();
        }
        if let Some(thread) = self.audio_thread.take() {
            let _ = thread.join();
        }

        let mut warning = self.shared.error.lock().unwrap().clone();
        let final_path = self.shared.output_path.clone();
        let temp_path = self.shared.temp_path.clone();
        if self.shared.screenshot_mode {
            return Ok((final_path, warning));
        }

        // El encoder escribió en un temporal: solo lo promocionamos al nombre
        // definitivo cuando ha terminado correctamente.
        if std::fs::metadata(&temp_path)
            .map(|metadata| metadata.len() > 0)
            .unwrap_or(false)
        {
            if final_path.exists() && std::fs::remove_file(&final_path).is_err() {
                warning = Some(
                    warning.unwrap_or_else(|| "No se pudo reemplazar el video anterior".to_owned()),
                );
            }
            if let Err(error) = std::fs::rename(&temp_path, &final_path) {
                warning = Some(format!("No se pudo guardar el video final: {error}"));
            }
        }

        let has_file = std::fs::metadata(&final_path)
            .map(|metadata| metadata.len() > 0)
            .unwrap_or(false);

        match (has_file, warning) {
            (true, warning) => Ok((final_path, warning)),
            (false, Some(err)) => Err(anyhow!(err)),
            (false, None) => Err(anyhow!("No se creó ningún archivo de video")),
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        // Si la interfaz descarta la sesión, al menos detenemos la captura.
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}
