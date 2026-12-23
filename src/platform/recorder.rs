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
        GraphicsCaptureItemType, MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
    },
    window::Window,
};

use super::{audio, diagnostics::diag};
use crate::{
    application::ports::{MonitorCatalog, RecordingBackend, RecordingEngine, RecordingHandle},
    domain::{
        annotation::{AnnotationLayer, AnnotationTool, Stroke},
        capture::{MonitorInfo, Region, WindowTarget},
        recording::{PreviewFrame, RecordingRequest},
    },
};

use windows_sys::Win32::{
    Foundation::{BOOL, LPARAM, POINT, RECT, TRUE},
    Graphics::Gdi::{
        ClientToScreen, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
    },
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON},
        WindowsAndMessaging::{GetCursorPos, IsIconic, SW_RESTORE, ShowWindow},
    },
};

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

#[derive(Clone)]
pub struct RecorderConfig {
    pub monitor_index: usize,
    pub fps: u32,
    pub bitrate: u32,
    pub capture_audio: bool,
    pub output_path: PathBuf,
    /// Zona a grabar; `None` graba la pantalla completa.
    pub region: Option<Region>,
    /// Ventana a grabar; tiene prioridad sobre monitor y zona.
    pub window: Option<WindowTarget>,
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
    /// Mezcla el micrófono predeterminado con el audio del sistema.
    pub capture_microphone: bool,
    /// Nombre del micrófono; `None` = predeterminado.
    pub microphone_device: Option<String>,
    /// Supresión de ruido del micrófono.
    pub noise_suppression: bool,
    /// Dibuja un anillo al hacer clic durante la grabación.
    pub highlight_clicks: bool,
}

/// Estado compartido entre la interfaz, el hilo de captura y el de audio.
pub struct Shared {
    pub stop: AtomicBool,
    /// `true` mientras el hilo de captura está activo.
    pub capture_alive: AtomicBool,
    /// `true` mientras la grabación está en pausa (no se codifican fotogramas).
    pub paused: AtomicBool,
    pub video_frames: AtomicU64,
    /// Pico de audio actual codificado como bits de `f32`.
    pub level: AtomicU32,
    pub error: Mutex<Option<String>>,
    pub encoder: Mutex<Option<VideoEncoder>>,
    pub preview: Mutex<Option<PreviewFrame>>,
    /// Imagen completa de la pantalla (modo captura).
    pub screenshot: Mutex<Option<PreviewFrame>>,
    pub region: Option<Region>,
    /// Título de la ventana capturada, si la hay.
    pub window_title: Option<String>,
    /// Ruta final del video.
    pub output_path: PathBuf,
    /// Ruta temporal mientras se graba; se renombra al finalizar.
    pub temp_path: PathBuf,
    pub started: Instant,
    /// Tiempo acumulado en pausa, para mostrar la duración real grabada y
    /// desplazar los timestamps del video al reanudar.
    pause_total_ns: AtomicU64,
    pause_began: Mutex<Option<Instant>>,
    pub max_duration: Option<Duration>,
    pub max_bytes: Option<u64>,
    pub audio_gain: f32,
    pub capture_audio: bool,
    pub fps: u32,
    pub bitrate: u32,
    pub screenshot_mode: bool,
    pub preview_interval: Duration,
    /// Dibuja un anillo en cada clic.
    pub highlight_clicks: bool,
    /// Origen de la captura en coordenadas de pantalla.
    pub capture_origin: (i32, i32),
    /// Clics detectados: instante y posición de pantalla.
    pub clicks: Mutex<Vec<(Instant, (i32, i32))>>,
    /// Anillos realmente pintados (diagnóstico).
    pub painted_clicks: AtomicU64,
    /// Trazos de anotación que se componen sobre el video.
    pub annotations: Mutex<AnnotationLayer>,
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

    /// Pide pausar la grabación; el hilo de captura deja de enviar fotogramas
    /// y el de audio descarta el sonido entrante manteniendo el reloj.
    pub fn request_pause(&self) {
        if !self.paused.swap(true, Ordering::SeqCst) {
            *self.pause_began.lock().unwrap() = Some(Instant::now());
        }
    }

    pub fn request_resume(&self) {
        if self.paused.swap(false, Ordering::SeqCst)
            && let Some(began) = self.pause_began.lock().unwrap().take()
        {
            self.pause_total_ns
                .fetch_add(began.elapsed().as_nanos() as u64, Ordering::SeqCst);
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    /// Desplazamiento acumulado de la pausa en unidades de 100 ns (las del
    /// timestamp de video), para que el MP4 no contenga el tiempo pausado.
    pub fn pause_shift_100ns(&self) -> i64 {
        (self.pause_total_ns.load(Ordering::Relaxed) / 100) as i64
    }

    /// Tiempo grabado sin contar las pausas.
    pub fn active_elapsed(&self) -> Duration {
        let mut paused = Duration::from_nanos(self.pause_total_ns.load(Ordering::Relaxed));
        if let Some(began) = *self.pause_began.lock().unwrap() {
            paused += began.elapsed();
        }
        self.started.elapsed().saturating_sub(paused)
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
    /// Dibuja los anillos de los clics recientes sobre el búfer actual.
    fn paint_clicks(&mut self, width: u32, height: u32) {
        if !self.shared.highlight_clicks {
            return;
        }
        let clicks = self.shared.clicks.lock().unwrap();
        let recent = clicks
            .iter()
            .filter(|(when, _)| when.elapsed() < Duration::from_millis(500))
            .count();
        self.shared
            .painted_clicks
            .fetch_add(recent as u64, Ordering::Relaxed);
        draw_clicks(
            &mut self.flip_buffer,
            width,
            height,
            self.shared.capture_origin,
            clicks.as_slice(),
        );
    }

    /// Dibuja los trazos de anotación activos sobre el búfer actual.
    fn paint_annotations(&mut self, width: u32, height: u32) {
        let layer = self.shared.annotations.lock().unwrap();
        if !layer.enabled || layer.strokes.is_empty() {
            return;
        }
        for stroke in &layer.strokes {
            draw_stroke(&mut self.flip_buffer, width, height, stroke);
        }
    }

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
    /// Crea el encoder con el tamaño real del primer fotograma: así la captura
    /// de ventanas o de zonas usa exactamente el tamaño que entrega Windows.
    fn ensure_encoder(&self, frame: &Frame) -> bool {
        if self.shared.screenshot_mode || self.shared.encoder.lock().unwrap().is_some() {
            return true;
        }
        let (width, height) = match self.shared.region {
            Some(region) => (region.width, region.height),
            None => (frame.width(), frame.height()),
        };
        if width < 2 || height < 2 {
            self.shared
                .set_error(format!("Tamaño de captura no válido: {width}×{height}"));
            return false;
        }

        let video = VideoSettingsBuilder::new(width, height)
            .sub_type(VideoSettingsSubType::H264)
            .bitrate(self.shared.bitrate)
            .frame_rate(self.shared.fps);
        let audio = if self.shared.capture_audio {
            AudioSettingsBuilder::new()
        } else {
            AudioSettingsBuilder::new().disabled(true)
        };

        match VideoEncoder::new(
            video,
            audio,
            ContainerSettingsBuilder::new(),
            &self.shared.temp_path,
        ) {
            Ok(encoder) => {
                *self.shared.encoder.lock().unwrap() = Some(encoder);
                diag!(
                    "Encoder MP4 creado: {width}×{height} · {} fps",
                    self.shared.fps
                );
                true
            }
            Err(error) => {
                self.shared
                    .set_error(format!("No se pudo crear el encoder de video: {error}"));
                false
            }
        }
    }
}

impl GraphicsCaptureApiHandler for CaptureHandler {
    type Flags = HandlerFlags;
    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let shared = ctx.flags.shared;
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

        // En pausa no se envían fotogramas al encoder: el hilo de audio sigue
        // el reloj con silencio y el video queda alineado al reanudar.
        if self.shared.is_paused() {
            return Ok(());
        }

        if !self.ensure_encoder(frame) {
            self.finalize(capture_control);
            return Ok(());
        }

        let preview_due = self.last_preview.elapsed() >= self.shared.preview_interval;
        let annotating = self.shared.annotations.lock().unwrap().enabled;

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
            self.paint_clicks(width, height);
            if annotating {
                self.paint_annotations(width, height);
            }

            let mut slot = self.shared.encoder.lock().unwrap();
            if let Some(encoder) = slot.as_mut()
                && let Err(e) = encoder.send_frame_buffer(
                    &self.flip_buffer,
                    timestamp.saturating_sub(self.shared.pause_shift_100ns()),
                )
            {
                drop(slot);
                self.shared
                    .set_error(format!("Error al codificar el video: {e}"));
                self.finalize(capture_control);
            }
        } else {
            let shift = self.shared.pause_shift_100ns();
            if shift > 0 || self.shared.highlight_clicks || annotating {
                // Después de una pausa el video se corta igual que el audio:
                // el timestamp se desplaza y se envía por la ruta de búfer,
                // que permite fijarlo.
                let timestamp = match frame.timestamp() {
                    Ok(time) => time.Duration,
                    Err(e) => {
                        self.shared
                            .set_error(format!("No se pudo leer el tiempo del fotograma: {e}"));
                        self.finalize(capture_control);
                        return Ok(());
                    }
                };
                let Ok(buffer) = frame.buffer() else {
                    self.shared
                        .set_error("No se pudo leer el fotograma capturado".to_owned());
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
                self.paint_clicks(width, height);
                if annotating {
                    self.paint_annotations(width, height);
                }

                let mut slot = self.shared.encoder.lock().unwrap();
                if let Some(encoder) = slot.as_mut()
                    && let Err(e) = encoder
                        .send_frame_buffer(&self.flip_buffer, timestamp.saturating_sub(shift))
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
    click_thread: Option<JoinHandle<()>>,
}

impl Recorder {
    pub fn start(config: RecorderConfig) -> Result<Self> {
        // Ventana concreta o monitor completo.
        let window = match &config.window {
            Some(target) => Some(resolve_window(target)?),
            None => None,
        };
        let monitor = if window.is_none() {
            Some(
                Monitor::from_index(config.monitor_index + 1)
                    .map_err(|e| anyhow!("No se pudo abrir la pantalla seleccionada: {e}"))?,
            )
        } else {
            None
        };
        let (width, height) = match (&monitor, &window) {
            (Some(monitor), _) => (
                monitor
                    .width()
                    .map_err(|e| anyhow!("No se pudo leer el tamaño de la pantalla: {e}"))?,
                monitor
                    .height()
                    .map_err(|e| anyhow!("No se pudo leer el tamaño de la pantalla: {e}"))?,
            ),
            (_, Some(window)) => (
                window.width().unwrap_or(1920).max(2) as u32,
                window.height().unwrap_or(1080).max(2) as u32,
            ),
            _ => (1920, 1080),
        };
        // La zona solo tiene sentido sobre un monitor; la ventana se graba entera.
        let region = if window.is_some() {
            None
        } else {
            config.region.map(|region| region.clamp_to(width, height))
        };
        // Origen de lo capturado en coordenadas de pantalla (para dibujar los
        // clics en el sitio correcto).
        let capture_origin = if let Some(window) = &window {
            let mut point = POINT { x: 0, y: 0 };
            unsafe { ClientToScreen(window.as_raw_hwnd() as _, &mut point) };
            (point.x, point.y)
        } else {
            let (origin_x, origin_y) = monitor_rect(config.monitor_index)
                .map(|(x, y, _, _)| (x, y))
                .unwrap_or((0, 0));
            match region {
                Some(region) => (origin_x + region.x as i32, origin_y + region.y as i32),
                None => (origin_x, origin_y),
            }
        };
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
            paused: AtomicBool::new(false),
            video_frames: AtomicU64::new(0),
            level: AtomicU32::new(0.0f32.to_bits()),
            error: Mutex::new(None),
            encoder: Mutex::new(None),
            preview: Mutex::new(None),
            screenshot: Mutex::new(None),
            region,
            window_title: config.window.as_ref().map(|window| window.title.clone()),
            output_path: config.output_path.clone(),
            temp_path,
            started: Instant::now(),
            pause_total_ns: AtomicU64::new(0),
            pause_began: Mutex::new(None),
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
            highlight_clicks: config.highlight_clicks && !config.screenshot_mode,
            capture_origin,
            clicks: Mutex::new(Vec::new()),
            painted_clicks: AtomicU64::new(0),
            annotations: Mutex::new(AnnotationLayer::default()),
        });

        diag!(
            "Grabación solicitada: monitor={:?} · ventana={:?} · {}×{} · región={:?} · fps={} · bitrate={} · audio={} · micro={} · salida={}",
            config.monitor_index,
            config.window.as_ref().map(|window| window.title.as_str()),
            width,
            height,
            region,
            config.fps,
            config.bitrate,
            config.capture_audio,
            config.capture_microphone,
            config.output_path.display()
        );

        let capture_thread = {
            let shared = shared.clone();
            let fps = config.fps;
            thread::Builder::new()
                .name("grabador-video".into())
                .spawn(move || {
                    shared.capture_alive.store(true, Ordering::Relaxed);
                    let result = if let Some(window) = window {
                        capture_window(window, shared.clone(), fps)
                    } else if let Some(monitor) = monitor {
                        capture_monitor(monitor, shared.clone(), fps)
                    } else {
                        Err("No hay destino de captura".to_owned())
                    };
                    if let Err(e) = result {
                        diag!("Captura detenida con error: {e}");
                        shared.set_error(format!("La captura de pantalla falló: {e}"));
                    }
                    shared.capture_alive.store(false, Ordering::Relaxed);
                })
                .map_err(|e| anyhow!("No se pudo iniciar el hilo de captura: {e}"))?
        };

        // Detector de clics para el resaltado (sondeo ligero del botón izquierdo).
        let click_thread = if shared.highlight_clicks {
            let shared = shared.clone();
            Some(
                thread::Builder::new()
                    .name("grabador-clics".into())
                    .spawn(move || {
                        let mut was_down = false;
                        while !shared.stop.load(Ordering::Relaxed) {
                            let down = unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } < 0;
                            if down && !was_down {
                                let mut point = POINT { x: 0, y: 0 };
                                if unsafe { GetCursorPos(&mut point) } != 0 {
                                    let mut clicks = shared.clicks.lock().unwrap();
                                    clicks.push((Instant::now(), (point.x, point.y)));
                                    if clicks.len() > 32 {
                                        let extra = clicks.len() - 32;
                                        clicks.drain(..extra);
                                    }
                                }
                            }
                            was_down = down;
                            thread::sleep(Duration::from_millis(8));
                        }
                    })
                    .map_err(|error| anyhow!("No se pudo iniciar el detector de clics: {error}"))?,
            )
        } else {
            None
        };

        let audio_thread = if config.capture_audio && !config.screenshot_mode {
            Some(audio::spawn(
                shared.clone(),
                config.audio_device.clone(),
                config.capture_microphone,
                config.microphone_device.clone(),
                config.noise_suppression,
            )?)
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
                                .is_some_and(|limit| shared.active_elapsed() >= limit);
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
            click_thread,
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
        diag!(
            "Anotaciones: {} trazos · {} marcadores de clic",
            self.shared.annotations.lock().unwrap().strokes.len(),
            self.shared.clicks.lock().unwrap().len()
        );
        if let Some(thread) = self.watchdog_thread.take() {
            let _ = thread.join();
        }
        if let Some(thread) = self.capture_thread.take() {
            let _ = thread.join();
        }
        if let Some(thread) = self.click_thread.take() {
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
            (true, warning) => {
                diag!(
                    "Grabación finalizada: {} · advertencia={:?}",
                    final_path.display(),
                    warning
                );
                Ok((final_path, warning))
            }
            (false, Some(err)) => {
                diag!("Grabación fallida: {err}");
                Err(anyhow!(err))
            }
            (false, None) => {
                diag!("Grabación fallida: no se creó ningún archivo de video");
                Err(anyhow!("No se creó ningún archivo de video"))
            }
        }
    }
}

/// Localiza la ventana elegida: por handle si sigue viva o por título exacto.
fn resolve_window(target: &WindowTarget) -> Result<Window> {
    let mut window = Window::from_raw_hwnd(target.hwnd as *mut std::ffi::c_void);
    if !window.is_valid() {
        window = Window::from_name(&target.title)
            .map_err(|_| anyhow!("La ventana «{}» ya no está abierta", target.title))?;
    }
    // Una ventana minimizada no entrega fotogramas a WGC: se restaura.
    unsafe {
        let raw = window.as_raw_hwnd();
        if IsIconic(raw as _) != 0 {
            ShowWindow(raw as _, SW_RESTORE);
        }
    }
    Ok(window)
}

fn capture_settings<T: TryInto<GraphicsCaptureItemType>>(
    item: T,
    shared: Arc<Shared>,
    fps: u32,
) -> Settings<HandlerFlags, T> {
    Settings::new(
        item,
        CursorCaptureSettings::WithCursor,
        DrawBorderSettings::WithoutBorder,
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Custom(Duration::from_millis(1000 / fps.max(1) as u64)),
        DirtyRegionSettings::Default,
        ColorFormat::Bgra8,
        HandlerFlags { shared },
    )
}

fn capture_monitor(
    monitor: Monitor,
    shared: Arc<Shared>,
    fps: u32,
) -> std::result::Result<(), String> {
    CaptureHandler::start(capture_settings(monitor, shared, fps)).map_err(|e| e.to_string())
}

fn capture_window(
    window: Window,
    shared: Arc<Shared>,
    fps: u32,
) -> std::result::Result<(), String> {
    CaptureHandler::start(capture_settings(window, shared, fps)).map_err(|e| e.to_string())
}

impl Drop for Recorder {
    fn drop(&mut self) {
        // Si la interfaz descarta la sesión, al menos detenemos la captura.
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

/// Adaptador de las pantallas del sistema al puerto de la UI.
pub struct WindowsMonitors;

impl MonitorCatalog for WindowsMonitors {
    fn list(&self) -> Vec<MonitorInfo> {
        let mut list = Vec::new();
        if let Ok(monitors) = Monitor::enumerate() {
            for (index, monitor) in monitors.iter().enumerate() {
                list.push(MonitorInfo {
                    name: monitor
                        .name()
                        .unwrap_or_else(|_| format!("Pantalla {}", index + 1)),
                    width: monitor.width().unwrap_or(1920),
                    height: monitor.height().unwrap_or(1080),
                });
            }
        }
        if list.is_empty() {
            list.push(MonitorInfo {
                name: "Pantalla principal".to_owned(),
                width: 1920,
                height: 1080,
            });
        }
        list
    }
}

impl Recorder {
    /// Sesión ligera que captura una sola imagen de un monitor.
    pub fn start_screenshot(monitor_index: usize) -> Result<Self> {
        Self::start(RecorderConfig {
            monitor_index,
            fps: 30,
            bitrate: 0,
            capture_audio: false,
            output_path: std::env::temp_dir().join("grabador-captura.mp4"),
            region: None,
            window: None,
            screenshot_mode: true,
            max_duration: None,
            max_bytes: None,
            audio_device: None,
            audio_gain: 1.0,
            capture_microphone: false,
            microphone_device: None,
            noise_suppression: false,
            highlight_clicks: false,
        })
    }
}

impl From<&RecordingRequest> for RecorderConfig {
    fn from(request: &RecordingRequest) -> Self {
        Self {
            monitor_index: request.monitor_index,
            fps: request.fps,
            bitrate: request.bitrate,
            capture_audio: request.capture_audio,
            output_path: request.output_path.clone(),
            region: request.region,
            window: request.window.clone(),
            screenshot_mode: false,
            max_duration: request.max_duration,
            max_bytes: request.max_bytes,
            audio_device: request.audio_device.clone(),
            audio_gain: request.audio_gain,
            capture_microphone: request.capture_microphone,
            microphone_device: request.microphone_device.clone(),
            noise_suppression: request.noise_suppression,
            highlight_clicks: request.highlight_clicks,
        }
    }
}

/// Adaptador del estado compartido al puerto que consume la UI.
impl RecordingBackend for Shared {
    fn request_stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    fn request_pause(&self) {
        Shared::request_pause(self);
    }

    fn request_resume(&self) {
        Shared::request_resume(self);
    }

    fn is_paused(&self) -> bool {
        Shared::is_paused(self)
    }

    fn is_alive(&self) -> bool {
        self.capture_alive.load(Ordering::Relaxed)
    }

    fn active_elapsed(&self) -> Duration {
        Shared::active_elapsed(self)
    }

    fn level(&self) -> f32 {
        Shared::level(self)
    }

    fn video_frames(&self) -> u64 {
        self.video_frames.load(Ordering::Relaxed)
    }

    fn temp_size(&self) -> u64 {
        std::fs::metadata(&self.temp_path)
            .map(|metadata| metadata.len())
            .unwrap_or(0)
    }

    fn window_title(&self) -> Option<String> {
        self.window_title.clone()
    }

    fn region(&self) -> Option<Region> {
        self.region
    }

    fn error(&self) -> Option<String> {
        self.error.lock().unwrap().clone()
    }

    fn take_preview(&self) -> Option<PreviewFrame> {
        self.preview.lock().unwrap().take()
    }

    fn take_screenshot(&self) -> Option<PreviewFrame> {
        self.screenshot.lock().unwrap().take()
    }
}

/// Motor de captura real de Windows.
pub struct WindowsRecordingEngine;

impl RecordingEngine for WindowsRecordingEngine {
    fn start(&self, request: &RecordingRequest) -> Result<Box<dyn RecordingHandle>> {
        Ok(Box::new(Recorder::start(RecorderConfig::from(request))?))
    }

    fn start_screenshot(&self, monitor_index: usize) -> Result<Box<dyn RecordingHandle>> {
        Ok(Box::new(Recorder::start_screenshot(monitor_index)?))
    }
}

impl RecordingHandle for Recorder {
    fn backend(&self) -> Arc<dyn RecordingBackend> {
        self.shared().clone()
    }

    fn finish(self: Box<Self>) -> Result<(PathBuf, Option<String>)> {
        (*self).wait()
    }
}

/// Rectángulo (x, y, ancho, alto) del monitor indicado, en coordenadas de pantalla.
fn monitor_rect(index: usize) -> Option<(i32, i32, i32, i32)> {
    unsafe extern "system" fn callback(
        hmonitor: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let list = unsafe { &mut *(data as *mut Vec<(i32, i32, i32, i32)>) };
        let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if unsafe { GetMonitorInfoW(hmonitor, &mut info) } != 0 {
            list.push((
                info.rcMonitor.left,
                info.rcMonitor.top,
                info.rcMonitor.right - info.rcMonitor.left,
                info.rcMonitor.bottom - info.rcMonitor.top,
            ));
        }
        TRUE
    }

    let mut list: Vec<(i32, i32, i32, i32)> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(callback),
            &mut list as *mut _ as LPARAM,
        );
    }
    list.get(index).copied()
}

/// Pinta anillos expansivos en los clics de los últimos 500 ms.
fn draw_clicks(
    buffer: &mut [u8],
    width: u32,
    height: u32,
    origin: (i32, i32),
    clicks: &[(Instant, (i32, i32))],
) {
    const LIFETIME: Duration = Duration::from_millis(500);
    const COLOR: [u8; 3] = [255, 70, 84];
    let now = Instant::now();
    for (when, (x, y)) in clicks {
        let elapsed = now.saturating_duration_since(*when);
        if elapsed > LIFETIME {
            continue;
        }
        let local_x = *x - origin.0;
        let local_y = *y - origin.1;
        if local_x < 0 || local_y < 0 || local_x >= width as i32 || local_y >= height as i32 {
            continue;
        }
        let progress = elapsed.as_secs_f32() / LIFETIME.as_secs_f32();
        let center_x = local_x as f32;
        // El búfer llega de abajo a arriba.
        let center_y = (height as i32 - 1 - local_y) as f32;
        let radius = 8.0 + 34.0 * progress;
        let thickness = 4.0 - 2.0 * progress;
        let alpha = (1.0 - progress) * 0.85;
        let extent = radius + thickness + 1.0;
        let min_x = ((center_x - extent) as i32).max(0) as u32;
        let max_x = ((center_x + extent) as i32).min(width as i32 - 1) as u32;
        let min_y = ((center_y - extent) as i32).max(0) as u32;
        let max_y = ((center_y + extent) as i32).min(height as i32 - 1) as u32;
        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let dx = px as f32 - center_x;
                let dy = py as f32 - center_y;
                let distance = (dx * dx + dy * dy).sqrt();
                if (distance - radius).abs() > thickness {
                    continue;
                }
                let index = ((py * width + px) * 4) as usize;
                if index + 3 > buffer.len() {
                    continue;
                }
                // El búfer es BGRA: se escribe el color en ese orden.
                for (channel, value) in COLOR.iter().rev().enumerate() {
                    let base = buffer[index + channel] as f32;
                    buffer[index + channel] = (base * (1.0 - alpha) + *value as f32 * alpha) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dibuja_anillo_de_clic() {
        let width = 200u32;
        let height = 120u32;
        let mut buffer = vec![0u8; (width * height * 4) as usize];
        // Clic en (100, 60) hace 250 ms: a mitad de vida el anillo es visible.
        let clicks = [(Instant::now() - Duration::from_millis(250), (100, 60))];
        draw_clicks(&mut buffer, width, height, (0, 0), &clicks);

        let mut red = 0;
        for y in 0..height {
            for x in 0..width {
                let index = ((y * width + x) * 4) as usize;
                if buffer[index + 2] > 100 {
                    red += 1;
                }
            }
        }
        assert!(red > 50, "píxeles del anillo: {red}");

        // El centro no se pinta: es un anillo, no un disco. La fila está
        // espejada porque el búfer llega de abajo a arriba.
        let center = ((height as usize - 1 - 60) * width as usize + 100) * 4;
        assert_eq!(buffer[center + 2], 0);

        // Un clic viejo ya no se dibuja.
        let mut old = vec![0u8; (width * height * 4) as usize];
        let clicks = [(Instant::now() - Duration::from_millis(900), (100, 60))];
        draw_clicks(&mut old, width, height, (0, 0), &clicks);
        assert!(old.iter().all(|byte| *byte == 0));
    }
}

/// Dibuja un trazo de anotación sobre el búfer BGRA (de abajo a arriba).
pub(crate) fn draw_stroke(buffer: &mut [u8], width: u32, height: u32, stroke: &Stroke) {
    // El texto se ancla con un solo punto; el resto necesita dos.
    let minimum = if stroke.tool == AnnotationTool::Text {
        1
    } else {
        2
    };
    if stroke.points.len() < minimum {
        return;
    }
    let to_px = |(x, y): (f32, f32)| (x * width as f32, y * height as f32);
    let thickness = (width as f32 * stroke.width).max(2.0);
    match stroke.tool {
        AnnotationTool::Pen => {
            for pair in stroke.points.windows(2) {
                draw_segment(
                    buffer,
                    width,
                    height,
                    to_px(pair[0]),
                    to_px(pair[1]),
                    thickness,
                    stroke.color,
                );
            }
        }
        AnnotationTool::Rectangle => {
            let from = to_px(stroke.points[0]);
            let to = to_px(*stroke.points.last().unwrap());
            let corners = [
                (from.0.min(to.0), from.1.min(to.1)),
                (from.0.max(to.0), from.1.min(to.1)),
                (from.0.max(to.0), from.1.max(to.1)),
                (from.0.min(to.0), from.1.max(to.1)),
            ];
            for index in 0..4 {
                draw_segment(
                    buffer,
                    width,
                    height,
                    corners[index],
                    corners[(index + 1) % 4],
                    thickness,
                    stroke.color,
                );
            }
        }
        AnnotationTool::Arrow => {
            let from = to_px(stroke.points[0]);
            let to = to_px(*stroke.points.last().unwrap());
            draw_segment(buffer, width, height, from, to, thickness, stroke.color);
            // Cabeza de la flecha.
            let dx = to.0 - from.0;
            let dy = to.1 - from.1;
            let length = (dx * dx + dy * dy).sqrt().max(1.0);
            let direction = (dx / length, dy / length);
            let head = (thickness * 4.0).max(12.0);
            for angle in [2.6f32, -2.6] {
                let (sin, cos) = angle.sin_cos();
                let end = (
                    to.0 + (direction.0 * cos - direction.1 * sin) * head,
                    to.1 + (direction.0 * sin + direction.1 * cos) * head,
                );
                draw_segment(buffer, width, height, to, end, thickness, stroke.color);
            }
        }
        AnnotationTool::Pixelate => {
            let from = to_px(stroke.points[0]);
            let to = to_px(*stroke.points.last().unwrap());
            pixelate_rect(buffer, width, height, from, to);
        }
        AnnotationTool::Spotlight => {
            let from = to_px(stroke.points[0]);
            let to = to_px(*stroke.points.last().unwrap());
            spotlight(buffer, width, height, from, to);
        }
        AnnotationTool::Text => {
            if let Some(text) = &stroke.text {
                super::text::draw_text(
                    buffer,
                    width,
                    height,
                    stroke.points[0],
                    text,
                    stroke.width,
                    stroke.color,
                );
            }
        }
    }
}

/// Pinta un segmento grueso con mezcla alfa.
fn draw_segment(
    buffer: &mut [u8],
    width: u32,
    height: u32,
    from: (f32, f32),
    to: (f32, f32),
    thickness: f32,
    color: [u8; 3],
) {
    const ALPHA: f32 = 0.85;
    let min_x = (from.0.min(to.0) - thickness).max(0.0) as u32;
    let max_x = (from.0.max(to.0) + thickness).min(width as f32 - 1.0) as u32;
    let min_y = (from.1.min(to.1) - thickness).max(0.0) as u32;
    let max_y = (from.1.max(to.1) + thickness).min(height as f32 - 1.0) as u32;
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let length_sq = (dx * dx + dy * dy).max(0.0001);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let px = x as f32;
            let py = y as f32;
            let t = (((px - from.0) * dx + (py - from.1) * dy) / length_sq).clamp(0.0, 1.0);
            let nearest_x = from.0 + dx * t;
            let nearest_y = from.1 + dy * t;
            let distance = ((px - nearest_x).powi(2) + (py - nearest_y).powi(2)).sqrt();
            if distance > thickness {
                continue;
            }
            // El búfer llega de abajo a arriba.
            let buffer_y = height - 1 - y;
            let index = ((buffer_y * width + x) * 4) as usize;
            if index + 3 > buffer.len() {
                continue;
            }
            // BGRA: el color se escribe en orden inverso.
            for (channel, value) in color.iter().rev().enumerate() {
                let base = buffer[index + channel] as f32;
                buffer[index + channel] = (base * (1.0 - ALPHA) + *value as f32 * ALPHA) as u8;
            }
        }
    }
}

#[cfg(test)]
mod annotation_tests {
    use super::*;

    #[test]
    fn dibuja_trazo_de_anotacion() {
        let width = 100u32;
        let height = 100u32;
        let mut buffer = vec![0u8; (width * height * 4) as usize];
        let stroke = Stroke {
            tool: AnnotationTool::Pen,
            color: [255, 0, 0],
            width: 0.05,
            points: vec![(0.2, 0.5), (0.8, 0.5)],
            text: None,
        };
        draw_stroke(&mut buffer, width, height, &stroke);
        // Línea horizontal en y=50 de la imagen: fila 49 del búfer invertido.
        let index = ((49 * width + 50) * 4) as usize;
        assert!(buffer[index + 2] > 100, "rojo en el centro de la línea");
        // Lejos de la línea no se pinta nada.
        let far = ((10 * width + 50) * 4) as usize;
        assert_eq!(buffer[far + 2], 0);
    }
}

/// Pixelado (mosaico) del rectángulo indicado.
fn pixelate_rect(buffer: &mut [u8], width: u32, height: u32, from: (f32, f32), to: (f32, f32)) {
    let block = (width / 120).max(8) as i32;
    let left = from.0.min(to.0).max(0.0) as i32;
    let right = from.0.max(to.0).min(width as f32 - 1.0) as i32;
    let top = from.1.min(to.1).max(0.0) as i32;
    let bottom = from.1.max(to.1).min(height as f32 - 1.0) as i32;
    let mut y = top;
    while y <= bottom {
        let mut x = left;
        while x <= right {
            let block_w = block.min(right - x + 1);
            let block_h = block.min(bottom - y + 1);
            let mut sum = [0u32; 3];
            let mut count = 0u32;
            for py in y..y + block_h {
                let buffer_y = (height as i32 - 1 - py) as usize;
                for px in x..x + block_w {
                    let index = (buffer_y * width as usize + px as usize) * 4;
                    for channel in 0..3 {
                        sum[channel] += buffer[index + channel] as u32;
                    }
                    count += 1;
                }
            }
            let count = count.max(1);
            let average = [
                (sum[0] / count) as u8,
                (sum[1] / count) as u8,
                (sum[2] / count) as u8,
            ];
            for py in y..y + block_h {
                let buffer_y = (height as i32 - 1 - py) as usize;
                for px in x..x + block_w {
                    let index = (buffer_y * width as usize + px as usize) * 4;
                    buffer[index..index + 3].copy_from_slice(&average);
                }
            }
            x += block;
        }
        y += block;
    }
}

/// Oscurece todo salvo una elipse (foco).
fn spotlight(buffer: &mut [u8], width: u32, height: u32, from: (f32, f32), to: (f32, f32)) {
    let center_x = (from.0 + to.0) / 2.0;
    let center_y = (from.1 + to.1) / 2.0;
    let radius_x = ((to.0 - from.0).abs() / 2.0).max(8.0);
    let radius_y = ((to.1 - from.1).abs() / 2.0).max(8.0);
    const DARKEN: f32 = 0.45;
    for y in 0..height as usize {
        let image_y = height as usize - 1 - y;
        let dy = (image_y as f32 - center_y) / radius_y;
        let row = y * width as usize * 4;
        for x in 0..width as usize {
            let dx = (x as f32 - center_x) / radius_x;
            if dx * dx + dy * dy <= 1.0 {
                continue;
            }
            let index = row + x * 4;
            for channel in 0..3 {
                buffer[index + channel] = (buffer[index + channel] as f32 * DARKEN) as u8;
            }
        }
    }
}
