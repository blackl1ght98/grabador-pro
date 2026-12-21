//! Interfaz principal de Grabador Pro.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError},
    },
    time::{Duration, Instant, SystemTime},
};

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Rect, RichText, Rounding, Sense, Stroke,
};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use windows_capture::monitor::Monitor;
use windows_sys::Win32::{
    Foundation::{BOOL, HWND, LPARAM, TRUE},
    UI::WindowsAndMessaging::{
        EnumWindows, FindWindowW, GetWindowTextW, GetWindowThreadProcessId,
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    },
};

use crate::{
    config::{Config, Shortcut},
    recorder::{Recorder, RecorderConfig, Region, Shared},
    screenshot, theme,
    updater::{self, Release},
    widgets,
};

const COUNTDOWN: Duration = Duration::from_secs(3);

/// Título (invisible) de la ventana flotante del HUD; se usa para localizarla
/// con Win32 y excluirla de la captura.
const HUD_TITLE: &str = "Grabador Pro HUD";

pub struct App {
    monitors: Vec<MonitorInfo>,
    monitor_index: usize,
    fps: u32,
    quality: Quality,
    capture_audio: bool,
    output_dir: PathBuf,
    /// Zona elegida (píxeles físicos del monitor). `None` = pantalla completa.
    region: Option<Region>,
    /// Sesión de captura que prepara la imagen para el selector de zona.
    screenshot_session: Option<(Recorder, Instant)>,
    /// Selector de zona a pantalla completa.
    selector: Option<SelectorState>,
    phase: Phase,
    last_title: String,
    preview_texture: Option<egui::TextureHandle>,
    level_smooth: f32,
    file_size: u64,
    last_size_check: Instant,
    fps_window_start: Instant,
    fps_window_frames: u64,
    measured_fps: f32,
    shortcut: Shortcut,
    capturing_shortcut: bool,
    screenshot_shortcut: Shortcut,
    capturing_screenshot_shortcut: bool,
    screenshot_hotkey: Option<HotKey>,
    screenshot_job: Option<std::sync::mpsc::Receiver<Result<PathBuf, String>>>,
    hotkey_manager: Option<GlobalHotKeyManager>,
    hotkey_current: Option<HotKey>,
    hotkey_rx: Option<std::sync::mpsc::Receiver<GlobalHotKeyEvent>>,
    hotkey_status: String,
    max_minutes: u32,
    max_megabytes: u32,
    audio_device: Option<String>,
    audio_devices: Vec<String>,
    audio_gain: f32,
    history: Vec<RecordingInfo>,
    last_history_refresh: Instant,
    window_geometry_saved: Instant,
    window_pos: Option<[f32; 2]>,
    window_size: Option<[f32; 2]>,
    notice: Option<(String, Instant)>,
    update_state: UpdateState,
    update_rx: Option<std::sync::mpsc::Receiver<UpdateEvent>>,
    /// HUD flotante de grabación (viewport diferido).
    hud: Option<HudState>,
    /// La ventana se minimizó al empezar la grabación de una zona y hay que
    /// restaurarla al terminar.
    minimized_while_recording: bool,
    settings_open: bool,
    settings_tab: SettingsTab,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    General,
    Audio,
    Atajo,
    Historial,
    AcercaDe,
    Actualizaciones,
}

struct RecordingInfo {
    path: PathBuf,
    size: u64,
    modified: SystemTime,
}

struct MonitorInfo {
    name: String,
    width: u32,
    height: u32,
}

impl MonitorInfo {
    fn label(&self) -> String {
        format!("{}  ·  {}×{}", self.name, self.width, self.height)
    }
}

/// Estado del selector de zona. Ocupa la ventana principal en modo
/// pantalla completa mientras dura la selección y la cuenta atrás.
struct SelectorState {
    texture: egui::TextureHandle,
    stage: OverlayStage,
    drag_start: Option<egui::Pos2>,
    drag_end: Option<egui::Pos2>,
    selection: Option<Rect>,
    pending: Option<Region>,
    /// `Some(Some(zona))` confirmado, `Some(None)` cancelado.
    result: Option<Option<Region>>,
}

#[derive(Clone, Copy)]
enum OverlayStage {
    Selecting,
    /// Cuenta atrás a pantalla completa antes de empezar a grabar.
    Countdown {
        started: Instant,
        region: Region,
    },
}

impl SelectorState {
    fn new(texture: egui::TextureHandle) -> Self {
        Self {
            texture,
            stage: OverlayStage::Selecting,
            drag_start: None,
            drag_end: None,
            selection: None,
            pending: None,
            result: None,
        }
    }
}

/// Estado compartido del HUD flotante de grabación.
struct HudShared {
    started: Instant,
    region: Option<Region>,
    finishing: AtomicBool,
    stop_requested: AtomicBool,
    excluded: AtomicBool,
}

type HudState = Arc<HudShared>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quality {
    Alta,
    Equilibrada,
    Compacta,
}

impl Quality {
    const ALL: [Quality; 3] = [Self::Alta, Self::Equilibrada, Self::Compacta];

    fn label(self) -> &'static str {
        match self {
            Self::Alta => "Alta",
            Self::Equilibrada => "Equilibrada",
            Self::Compacta => "Compacta",
        }
    }

    fn from_label(label: &str) -> Self {
        match label.to_lowercase().as_str() {
            "alta" => Self::Alta,
            "compacta" => Self::Compacta,
            _ => Self::Equilibrada,
        }
    }

    /// Bits por segundo de referencia a 1080p60.
    fn base_bitrate(self) -> f64 {
        match self {
            Self::Alta => 24_000_000.0,
            Self::Equilibrada => 14_000_000.0,
            Self::Compacta => 8_000_000.0,
        }
    }
}

enum Phase {
    Idle,
    Countdown {
        started: Instant,
    },
    Recording {
        recorder: Recorder,
        started: Instant,
    },
    Finalizing {
        rx: Receiver<anyhow::Result<(PathBuf, Option<String>)>>,
        started: Instant,
    },
    Saved {
        path: PathBuf,
        warning: Option<String>,
    },
    Failed {
        message: String,
    },
}

enum Action {
    Start,
    CancelCountdown,
    Stop,
    NewRecording,
    OpenFolder(PathBuf),
    StartRegionPicker,
    ClearRegion,
    OpenSettings,
}

enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading,
    Scheduled,
    Error(String),
}

enum UpdateEvent {
    Checked(Result<Option<Release>, String>),
    Installed(Result<(), String>),
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::setup(&cc.egui_ctx);
        let config = Config::load();
        let window_pos = config.window_pos;
        let window_size = config.window_size;
        let (hotkey_manager, hotkey_rx) = setup_hotkey_channel(&cc.egui_ctx);
        let mut app = Self {
            monitors: enumerate_monitors(),
            monitor_index: 0,
            fps: config.fps,
            quality: Quality::from_label(&config.quality),
            capture_audio: config.capture_audio,
            output_dir: config
                .output_dir
                .filter(|dir| dir.exists())
                .unwrap_or_else(default_output_dir),
            region: config.region.map(|[x, y, width, height]| Region {
                x,
                y,
                width,
                height,
            }),
            screenshot_session: None,
            selector: None,
            phase: Phase::Idle,
            last_title: String::new(),
            preview_texture: None,
            level_smooth: 0.0,
            file_size: 0,
            last_size_check: Instant::now(),
            fps_window_start: Instant::now(),
            fps_window_frames: 0,
            measured_fps: 0.0,
            shortcut: config.shortcut,
            capturing_shortcut: false,
            screenshot_shortcut: config.screenshot_shortcut,
            capturing_screenshot_shortcut: false,
            screenshot_hotkey: None,
            screenshot_job: None,
            hotkey_manager,
            hotkey_current: None,
            hotkey_rx,
            hotkey_status: String::new(),
            max_minutes: config.max_minutes,
            max_megabytes: config.max_megabytes,
            audio_device: config.audio_device,
            audio_devices: crate::audio::list_render_devices(),
            audio_gain: config.audio_gain,
            history: Vec::new(),
            last_history_refresh: Instant::now()
                .checked_sub(Duration::from_secs(60))
                .unwrap_or_else(Instant::now),
            window_geometry_saved: Instant::now(),
            window_pos,
            window_size,
            notice: None,
            update_state: UpdateState::Idle,
            update_rx: None,
            hud: None,
            minimized_while_recording: false,
            settings_open: false,
            settings_tab: SettingsTab::General,
        };
        app.register_shortcut();
        app
    }

    fn save_config(&self) {
        Config {
            shortcut: self.shortcut,
            screenshot_shortcut: self.screenshot_shortcut,
            output_dir: Some(self.output_dir.clone()),
            fps: self.fps,
            quality: self.quality.label().to_lowercase(),
            capture_audio: self.capture_audio,
            region: self
                .region
                .map(|region| [region.x, region.y, region.width, region.height]),
            max_minutes: self.max_minutes,
            max_megabytes: self.max_megabytes,
            audio_device: self.audio_device.clone(),
            audio_gain: self.audio_gain,
            window_pos: self.window_pos,
            window_size: self.window_size,
        }
        .save();
    }

    /// (Re)registra ambos atajos globales con las combinaciones actuales.
    fn register_shortcut(&mut self) {
        if let Some(manager) = &self.hotkey_manager {
            if let Some(current) = &self.hotkey_current {
                let _ = manager.unregister(current.clone());
            }
            if let Some(current) = &self.screenshot_hotkey {
                let _ = manager.unregister(current.clone());
            }
        }
        self.hotkey_current = None;
        self.screenshot_hotkey = None;

        let Some(manager) = &self.hotkey_manager else {
            self.hotkey_status = "Atajos globales no disponibles en este sistema".to_owned();
            return;
        };

        let mut problems = Vec::new();
        let hotkey = HotKey::new(Some(self.shortcut.modifiers), self.shortcut.code);
        match manager.register(hotkey) {
            Ok(()) => self.hotkey_current = Some(hotkey),
            Err(_) => problems.push(format!("{} ocupado", self.shortcut.label())),
        }
        let screenshot = HotKey::new(
            Some(self.screenshot_shortcut.modifiers),
            self.screenshot_shortcut.code,
        );
        match manager.register(screenshot) {
            Ok(()) => self.screenshot_hotkey = Some(screenshot),
            Err(_) => problems.push(format!("{} ocupado", self.screenshot_shortcut.label())),
        }
        self.hotkey_status = if problems.is_empty() {
            String::new()
        } else {
            format!("Atajos no registrados: {}", problems.join(", "))
        };
    }

    /// Inicia una captura instantánea en segundo plano.
    fn capture_screenshot(&mut self) {
        if self.screenshot_job.is_some() {
            return;
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        self.screenshot_job = Some(receiver);
        let monitor = self.monitor_index;
        let folder = self.output_dir.clone();
        std::thread::spawn(move || {
            let _ = sender.send(screenshot::capture(monitor, &folder).map_err(|e| e.to_string()));
        });
    }

    /// Consulta GitHub en segundo plano y publica el resultado por un canal.
    fn check_updates(&mut self) {
        if matches!(
            self.update_state,
            UpdateState::Checking | UpdateState::Downloading
        ) {
            return;
        }
        self.update_state = UpdateState::Checking;
        let (sender, receiver) = std::sync::mpsc::channel();
        self.update_rx = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(UpdateEvent::Checked(updater::check_latest()));
        });
    }

    /// Descarga la versión nueva y programa el reemplazo al cerrar la app.
    fn install_update(&mut self, release: Release) {
        self.update_state = UpdateState::Downloading;
        let (sender, receiver) = std::sync::mpsc::channel();
        self.update_rx = Some(receiver);
        std::thread::spawn(move || {
            let result = updater::download_and_schedule(&release).map(|_| ());
            let _ = sender.send(UpdateEvent::Installed(result));
        });
    }

    fn poll_updates(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.update_rx else {
            return;
        };
        if let Ok(event) = rx.try_recv() {
            self.update_rx = None;
            match event {
                UpdateEvent::Checked(Ok(Some(release))) => {
                    self.update_state = UpdateState::Available(release);
                }
                UpdateEvent::Checked(Ok(None)) => {
                    self.update_state = UpdateState::UpToDate;
                }
                UpdateEvent::Checked(Err(message)) => {
                    self.update_state = UpdateState::Error(message);
                }
                UpdateEvent::Installed(Ok(())) => {
                    self.update_state = UpdateState::Scheduled;
                    // El script instaló el exe nuevo al cerrar: salimos para
                    // que pueda reemplazarlo y volver a abrirlo.
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                UpdateEvent::Installed(Err(message)) => {
                    self.update_state = UpdateState::Error(message);
                }
            }
            ctx.request_repaint();
        }
    }

    fn next_filename(&self) -> String {
        format!(
            "Grabacion {}.mp4",
            chrono::Local::now().format("%Y-%m-%d %H-%M-%S")
        )
    }

    fn effective_bitrate(&self) -> u32 {
        let (width, height) = match (self.region, self.monitors.get(self.monitor_index)) {
            (Some(region), _) => (region.width as f64, region.height as f64),
            (None, Some(monitor)) => (monitor.width as f64, monitor.height as f64),
            _ => (1920.0, 1080.0),
        };
        (self.quality.base_bitrate() * width * height / (1920.0 * 1080.0)
            * (self.fps as f64 / 60.0))
            .clamp(2_000_000.0, 60_000_000.0) as u32
    }

    fn begin_recording(&mut self) {
        let path = self.output_dir.join(self.next_filename());
        let config = RecorderConfig {
            monitor_index: self.monitor_index,
            fps: self.fps,
            bitrate: self.effective_bitrate(),
            capture_audio: self.capture_audio,
            output_path: path,
            region: self.region,
            screenshot_mode: false,
            max_duration: if self.max_minutes > 0 {
                Some(Duration::from_secs(self.max_minutes as u64 * 60))
            } else {
                None
            },
            max_bytes: if self.max_megabytes > 0 {
                Some(self.max_megabytes as u64 * 1_000_000)
            } else {
                None
            },
            audio_device: self.audio_device.clone(),
            audio_gain: self.audio_gain,
        };
        match Recorder::start(config) {
            Ok(recorder) => {
                self.file_size = 0;
                self.last_size_check = Instant::now();
                self.fps_window_start = Instant::now();
                self.fps_window_frames = 0;
                self.measured_fps = 0.0;
                self.hud = Some(Arc::new(HudShared {
                    started: Instant::now(),
                    region: self.region,
                    finishing: AtomicBool::new(false),
                    stop_requested: AtomicBool::new(false),
                    excluded: AtomicBool::new(false),
                }));
                self.phase = Phase::Recording {
                    recorder,
                    started: Instant::now(),
                };
            }
            Err(e) => {
                self.phase = Phase::Failed {
                    message: format!("{e:#}"),
                }
            }
        }
    }

    fn stop_recording(&mut self) {
        if let Phase::Recording { recorder, .. } = std::mem::replace(&mut self.phase, Phase::Idle) {
            if let Some(hud) = &self.hud {
                hud.finishing.store(true, Ordering::Relaxed);
            }
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(recorder.wait());
            });
            self.phase = Phase::Finalizing {
                rx,
                started: Instant::now(),
            };
        }
    }

    /// Abre una sesión de captura que produce una imagen completa de la
    /// pantalla para dibujar el selector de zona.
    fn start_region_selection(&mut self) {
        if self.screenshot_session.is_some() || self.selector.is_some() {
            return;
        }
        // La propia ventana se excluye de la captura para que la imagen del
        // selector no la incluya (el usuario la sigue viendo en pantalla).
        set_main_window_capture_affinity(true);
        let config = RecorderConfig {
            monitor_index: self.monitor_index,
            fps: 30,
            bitrate: 0,
            capture_audio: false,
            output_path: std::env::temp_dir().join("grabador-captura.mp4"),
            region: None,
            screenshot_mode: true,
            max_duration: None,
            max_bytes: None,
            audio_device: None,
            audio_gain: 1.0,
        };
        match Recorder::start(config) {
            Ok(session) => {
                self.screenshot_session = Some((session, Instant::now()));
            }
            Err(e) => {
                set_main_window_capture_affinity(false);
                self.phase = Phase::Failed {
                    message: format!("No se pudo abrir el selector de zona: {e:#}"),
                }
            }
        }
    }

    /// Procesa la sesión de captura; cuando la imagen está lista entra en el
    /// selector a pantalla completa.
    fn poll_screenshot_session(&mut self, ctx: &egui::Context) {
        let progress = self
            .screenshot_session
            .as_ref()
            .map(|(session, started)| (session.shared().clone(), *started));
        let Some((shared, started)) = progress else {
            return;
        };

        let screenshot = shared.screenshot.lock().unwrap().take();
        if let Some(shot) = screenshot {
            let image =
                egui::ColorImage::from_rgba_unmultiplied([shot.width, shot.height], &shot.rgba);
            let texture = ctx.load_texture("captura-zona", image, egui::TextureOptions::LINEAR);
            if let Some((session, _)) = self.screenshot_session.take() {
                std::thread::spawn(move || {
                    let _ = session.wait();
                });
            }
            self.selector = Some(SelectorState::new(texture));
            self.enter_selector_fullscreen(ctx);
        } else if started.elapsed() > Duration::from_secs(4) {
            let message = shared.error.lock().unwrap().clone().unwrap_or_else(|| {
                "No se pudo capturar la pantalla para elegir la zona".to_owned()
            });
            if let Some((session, _)) = self.screenshot_session.take() {
                std::thread::spawn(move || {
                    let _ = session.wait();
                });
            }
            set_main_window_capture_affinity(false);
            self.phase = Phase::Failed { message };
        }
    }

    /// La ventana principal pasa a ocupar toda la pantalla para elegir zona.
    ///
    /// No se marca como always-on-top: en Windows esa combinación con
    /// fullscreen deja de repintar la ventana (eframe/glow) y el selector se
    /// quedaría congelado.
    fn enter_selector_fullscreen(&self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    /// Devuelve la ventana principal a su estado normal.
    fn leave_selector_fullscreen(&self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(true));
        set_main_window_capture_affinity(false);
    }

    fn drain_hotkeys(&mut self) {
        let events: Vec<GlobalHotKeyEvent> = match &self.hotkey_rx {
            Some(receiver) => receiver.try_iter().collect(),
            None => return,
        };
        for event in events {
            if event.state != HotKeyState::Pressed
                || self.selector.is_some()
                || self.screenshot_session.is_some()
                || self.capturing_shortcut
                || self.capturing_screenshot_shortcut
            {
                continue;
            }
            if self
                .screenshot_hotkey
                .as_ref()
                .is_some_and(|hotkey| hotkey.id() == event.id)
            {
                self.capture_screenshot();
                continue;
            }
            // Alt+3 (o el atajo configurado): graba si está libre, detiene si graba.
            let is_main = self
                .hotkey_current
                .as_ref()
                .is_some_and(|hotkey| hotkey.id() == event.id);
            if !is_main {
                continue;
            }
            let toggle = match &self.phase {
                Phase::Idle | Phase::Saved { .. } | Phase::Failed { .. } => Some(true),
                Phase::Recording { .. } => Some(false),
                _ => None,
            };
            match toggle {
                Some(true) => {
                    self.preview_texture = None;
                    self.level_smooth = 0.0;
                    self.begin_recording();
                }
                Some(false) => self.stop_recording(),
                None => {}
            }
        }
    }

    fn apply(&mut self, action: Option<Action>) {
        match action {
            Some(Action::Start) => {
                self.preview_texture = None;
                self.level_smooth = 0.0;
                self.phase = Phase::Countdown {
                    started: Instant::now(),
                };
            }
            Some(Action::CancelCountdown) => self.phase = Phase::Idle,
            Some(Action::Stop) => self.stop_recording(),
            Some(Action::NewRecording) => {
                self.preview_texture = None;
                self.level_smooth = 0.0;
                self.phase = Phase::Idle;
            }
            Some(Action::OpenFolder(path)) => {
                let _ = std::process::Command::new("explorer").arg(path).spawn();
            }
            Some(Action::StartRegionPicker) => {
                if matches!(
                    self.phase,
                    Phase::Idle | Phase::Saved { .. } | Phase::Failed { .. }
                ) {
                    self.start_region_selection();
                }
            }
            Some(Action::ClearRegion) => self.region = None,
            Some(Action::OpenSettings) => self.settings_open = true,
            None => {}
        }
    }

    /// Actualiza la lista de grabaciones recientes.
    fn refresh_history(&mut self) {
        if self.last_history_refresh.elapsed() < Duration::from_secs(2) && !self.history.is_empty()
        {
            return;
        }
        self.last_history_refresh = Instant::now();
        let mut items = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&self.output_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let is_video = path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"));
                let is_recording = path
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("Grabacion"));
                if is_video
                    && is_recording
                    && let Ok(metadata) = entry.metadata()
                    && let Ok(modified) = metadata.modified()
                {
                    items.push(RecordingInfo {
                        path,
                        size: metadata.len(),
                        modified,
                    });
                }
            }
        }
        items.sort_by(|a, b| b.modified.cmp(&a.modified));
        items.truncate(12);
        self.history = items;
    }

    fn poll_screenshot(&mut self) {
        let Some(receiver) = &self.screenshot_job else {
            return;
        };
        if let Ok(result) = receiver.try_recv() {
            self.screenshot_job = None;
            let message = match result {
                Ok(path) => format!(
                    "Captura guardada: {}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
                Err(error) => format!("No se pudo guardar la captura: {error}"),
            };
            self.notice = Some((message, Instant::now()));
        }
    }

    fn save_window_geometry(&mut self, ctx: &egui::Context) {
        if self.window_geometry_saved.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.window_geometry_saved = Instant::now();
        let rect = ctx.input(|input| input.viewport().outer_rect);
        let Some(rect) = rect else {
            return;
        };
        let position = [rect.min.x, rect.min.y];
        let size = [rect.width(), rect.height()];
        let changed = self.window_pos.is_none_or(|old| {
            (old[0] - position[0]).abs() > 1.0 || (old[1] - position[1]).abs() > 1.0
        }) || self
            .window_size
            .is_none_or(|old| (old[0] - size[0]).abs() > 1.0 || (old[1] - size[1]).abs() > 1.0);
        if changed {
            self.window_pos = Some(position);
            self.window_size = Some(size);
            self.save_config();
        }
    }

    fn notice(&self, ui: &mut egui::Ui) {
        let Some((message, time)) = &self.notice else {
            return;
        };
        if time.elapsed() > Duration::from_secs(5) {
            return;
        }
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(message.as_str())
                    .size(11.5)
                    .color(theme::TEAL),
            );
        });
    }

    fn tick(&mut self, ctx: &egui::Context) {
        self.poll_updates(ctx);
        self.poll_screenshot();
        self.refresh_history();
        self.save_window_geometry(ctx);
        let mut begin = false;
        let mut auto_stop = false;
        let mut outcome: Option<anyhow::Result<(PathBuf, Option<String>)>> = None;

        // Decaimiento del medidor de audio en todos los estados.
        self.level_smooth *= 0.90;

        match &self.phase {
            Phase::Countdown { started } => {
                if started.elapsed() >= COUNTDOWN {
                    begin = true;
                }
            }
            Phase::Recording { recorder, started } => {
                let shared = recorder.shared().clone();

                // Si la captura murió por su cuenta (error o cierre), cerramos
                // la sesión en vez de dejar la interfaz esperando.
                if started.elapsed() > Duration::from_secs(1)
                    && !shared.capture_alive.load(Ordering::Relaxed)
                {
                    auto_stop = true;
                }

                pull_preview(&mut self.preview_texture, ctx, &shared);
                self.level_smooth = self.level_smooth.max(shared.level());

                if self.fps_window_start.elapsed() >= Duration::from_millis(500) {
                    let frames = shared.video_frames.load(Ordering::Relaxed);
                    let dt = self.fps_window_start.elapsed().as_secs_f64().max(0.001);
                    self.measured_fps =
                        (frames.saturating_sub(self.fps_window_frames)) as f32 / dt as f32;
                    self.fps_window_start = Instant::now();
                    self.fps_window_frames = frames;
                }

                if self.last_size_check.elapsed() >= Duration::from_millis(500) {
                    self.last_size_check = Instant::now();
                    self.file_size = std::fs::metadata(&shared.temp_path)
                        .map(|m| m.len())
                        .unwrap_or(0);
                }
            }
            Phase::Finalizing { rx, started } => match rx.try_recv() {
                Ok(result) => outcome = Some(result),
                Err(TryRecvError::Empty) => {
                    if started.elapsed() > Duration::from_secs(25) {
                        outcome = Some(Err(anyhow::anyhow!(
                            "El cierre del video tardó demasiado; puede seguir procesándose en segundo plano"
                        )));
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    outcome = Some(Err(anyhow::anyhow!(
                        "El proceso de guardado terminó inesperadamente"
                    )));
                }
            },
            _ => {}
        }

        self.poll_screenshot_session(ctx);

        if begin {
            self.begin_recording();
        }
        if auto_stop {
            self.stop_recording();
        }
        if let Some(result) = outcome {
            self.hud = None;
            self.phase = match result {
                Ok((path, warning)) => Phase::Saved { path, warning },
                Err(e) => Phase::Failed {
                    message: format!("{e:#}"),
                },
            };
        }

        match self.phase {
            Phase::Countdown { .. } | Phase::Recording { .. } if self.selector.is_none() => {
                ctx.request_repaint_after(Duration::from_millis(16));
            }
            Phase::Finalizing { .. } => ctx.request_repaint_after(Duration::from_millis(100)),
            _ => {}
        }
        if self.selector.is_some() || self.screenshot_session.is_some() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }

        if self.minimized_while_recording
            && matches!(
                self.phase,
                Phase::Saved { .. } | Phase::Failed { .. } | Phase::Idle
            )
        {
            self.minimized_while_recording = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    fn sync_title(&mut self, ctx: &egui::Context) {
        let title: String = if self.screenshot_session.is_some() || self.selector.is_some() {
            let stage = match self.selector.as_ref().map(|selector| selector.stage) {
                Some(OverlayStage::Countdown { .. }) => "Cuenta atrás",
                _ => "Seleccionando zona",
            };
            format!("Grabador Pro · {stage}")
        } else {
            match &self.phase {
                Phase::Idle => "Grabador Pro",
                Phase::Countdown { .. } => "Grabador Pro · Cuenta atrás",
                Phase::Recording { .. } => "Grabador Pro · Grabando",
                Phase::Finalizing { .. } => "Grabador Pro · Procesando",
                Phase::Saved { .. } => "Grabador Pro · Guardado",
                Phase::Failed { .. } => "Grabador Pro · Error",
            }
            .to_owned()
        };
        if self.last_title != title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }

    /// Selector de zona a pantalla completa sobre la propia ventana.
    fn selector_screen(&mut self, ctx: &egui::Context) {
        let Some(overlay) = self.selector.as_mut() else {
            return;
        };
        let (screen_width, screen_height) = self
            .monitors
            .get(self.monitor_index)
            .map(|monitor| (monitor.width, monitor.height))
            .unwrap_or((1920, 1080));

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Color32::BLACK))
            .show(ctx, |ui| {
                let screen = ui.max_rect();

                match overlay.stage {
                    OverlayStage::Selecting => {
                        let response = ui.interact(
                            screen,
                            ui.id().with("selector-zona-arrastre"),
                            Sense::click_and_drag(),
                        );
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);

                        if response.drag_started() {
                            // `press_origin` es donde se pulsó de verdad: egui
                            // solo marca el inicio cuando el puntero ya se ha
                            // movido, y eso recortaría la zona elegida.
                            overlay.drag_start = ui
                                .input(|i| i.pointer.press_origin())
                                .or(response.interact_pointer_pos());
                            overlay.drag_end = response.interact_pointer_pos();
                        } else if response.dragged() {
                            overlay.drag_end = response.interact_pointer_pos();
                        }

                        if let (Some(from), Some(to)) = (overlay.drag_start, overlay.drag_end) {
                            let selection = Rect::from_two_pos(from, to).intersect(screen);
                            if selection.width() >= 8.0 && selection.height() >= 8.0 {
                                overlay.selection = Some(selection);
                                overlay.pending = Some(region_from_selection(
                                    selection,
                                    screen,
                                    screen_width,
                                    screen_height,
                                ));
                            } else {
                                overlay.selection = None;
                                overlay.pending = None;
                            }
                        }

                        if response.drag_stopped()
                            && let Some(region) = overlay.pending
                        {
                            overlay.stage = OverlayStage::Countdown {
                                started: Instant::now(),
                                region,
                            };
                        }
                        if ui.input(|i| i.key_pressed(egui::Key::Escape))
                            || response.secondary_clicked()
                        {
                            overlay.result = Some(None);
                        }
                    }
                    OverlayStage::Countdown { started, region } => {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            overlay.result = Some(None);
                        }
                        if started.elapsed() >= COUNTDOWN {
                            overlay.result = Some(Some(region));
                        }
                    }
                }

                let painter = ui.painter();
                let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                painter.image(overlay.texture.id(), screen, uv, Color32::WHITE);
                painter.rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(5, 8, 12, 165));

                if let Some(selection) = overlay.selection {
                    painter.with_clip_rect(selection).image(
                        overlay.texture.id(),
                        screen,
                        uv,
                        Color32::WHITE,
                    );
                    painter.rect(
                        selection,
                        Rounding::same(2.0),
                        Color32::TRANSPARENT,
                        Stroke::new(1.5_f32, theme::TEAL),
                    );
                    if let Some(region) = overlay.pending {
                        let (anchor, align) = if selection.top() > screen.top() + 48.0 {
                            (
                                egui::pos2(selection.center().x, selection.top() - 8.0),
                                Align2::CENTER_BOTTOM,
                            )
                        } else {
                            (
                                egui::pos2(selection.center().x, selection.bottom() + 8.0),
                                Align2::CENTER_TOP,
                            )
                        };
                        overlay_chip(
                            painter,
                            anchor,
                            align,
                            &format!("{} × {}", region.width, region.height),
                            None,
                        );
                    }
                }

                match overlay.stage {
                    OverlayStage::Selecting => {
                        let hint = Rect::from_center_size(
                            egui::pos2(screen.center().x, screen.top() + 46.0),
                            egui::vec2(440.0, 36.0),
                        );
                        painter.rect_filled(
                            hint,
                            Rounding::same(18.0),
                            Color32::from_rgba_unmultiplied(10, 14, 20, 225),
                        );
                        painter.text(
                            hint.center(),
                            Align2::CENTER_CENTER,
                            "Arrastra para elegir la zona · Esc para cancelar",
                            FontId::proportional(13.0),
                            theme::TEXT,
                        );
                    }
                    OverlayStage::Countdown { started, .. } => {
                        let remaining = COUNTDOWN.saturating_sub(started.elapsed());
                        let number = (remaining.as_secs_f32().ceil() as i32).max(1);
                        painter.circle_filled(
                            screen.center(),
                            92.0,
                            Color32::from_rgba_unmultiplied(5, 8, 12, 200),
                        );
                        painter.text(
                            screen.center() - egui::vec2(0.0, 12.0),
                            Align2::CENTER_CENTER,
                            number.to_string(),
                            FontId::monospace(120.0),
                            theme::TEXT,
                        );
                        painter.text(
                            screen.center() + egui::vec2(0.0, 58.0),
                            Align2::CENTER_CENTER,
                            "La grabación comienza · Esc para cancelar",
                            FontId::proportional(13.0),
                            theme::MUTED,
                        );
                    }
                }
            });

        if overlay.result.is_some() {
            // Nunca debe quedar en el video: la ventana ya está excluida de la
            // captura y la grabación empieza al salir del selector.
            let result = overlay.result;
            self.selector = None;
            self.leave_selector_fullscreen(ctx);
            if let Some(region) = result.flatten() {
                self.region = Some(region);
                self.preview_texture = None;
                self.level_smooth = 0.0;
                // La ventana se aparta mientras dura la grabación; vuelve al
                // guardar el video.
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                self.minimized_while_recording = true;
                self.begin_recording();
            }
        }
    }

    /// Ventana flotante con el tiempo de grabación y el botón de parada.
    ///
    /// Se excluye de la captura con `WDA_EXCLUDEFROMCAPTURE`: la ves tú, pero
    /// no queda en el video. `Alt+3` detiene la grabación igual que el botón.
    fn show_recording_hud(&mut self, ctx: &egui::Context) {
        let Some(hud) = self.hud.clone() else {
            return;
        };
        let monitor = ctx
            .input(|i| i.viewport().monitor_size)
            .unwrap_or(egui::vec2(1920.0, 1080.0));
        let size = egui::vec2(330.0, 58.0);
        let builder = egui::ViewportBuilder::default()
            .with_title(HUD_TITLE)
            .with_decorations(false)
            .with_always_on_top()
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(false)
            .with_inner_size(size)
            .with_position(egui::pos2(
                (monitor.x - size.x) / 2.0,
                monitor.y - size.y - 56.0,
            ));
        let callback_hud = hud.clone();
        ctx.show_viewport_deferred(
            egui::ViewportId::from_hash_of("hud-grabacion"),
            builder,
            move |ctx, _class| Self::hud_ui(ctx, &callback_hud),
        );
        if hud.stop_requested.swap(false, Ordering::Relaxed) {
            self.stop_recording();
        }
    }

    /// Dibuja el HUD; se ejecuta dentro de su viewport diferido.
    fn hud_ui(ctx: &egui::Context, hud: &HudState) {
        let finishing = hud.finishing.load(Ordering::Relaxed);
        let elapsed = hud.started.elapsed();
        let region = hud.region;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin::symmetric(16.0, 11.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (dot_rect, _) =
                        ui.allocate_exact_size(egui::vec2(12.0, 12.0), Sense::hover());
                    let time = ui.input(|i| i.time) as f32;
                    let pulse = ((time * 2.5).sin() * 0.5 + 0.5) as f32;
                    if finishing {
                        ui.painter()
                            .circle_filled(dot_rect.center(), 5.0, theme::AMBER);
                    } else {
                        ui.painter().circle_filled(
                            dot_rect.center(),
                            5.0,
                            theme::REC.gamma_multiply(0.55 + 0.45 * pulse),
                        );
                    }
                    if finishing {
                        ui.label(RichText::new("Procesando…").size(14.0).color(theme::TEXT));
                    } else {
                        ui.label(
                            RichText::new(fmt_time(elapsed))
                                .font(FontId::monospace(22.0))
                                .color(theme::TEXT),
                        );
                        if let Some(region) = region {
                            ui.label(
                                RichText::new(format!("{}×{}", region.width, region.height))
                                    .size(10.5)
                                    .color(theme::DIM),
                            );
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !finishing {
                            if hud_stop_button(ui).clicked() {
                                hud.stop_requested.store(true, Ordering::Relaxed);
                            }
                            ui.add_space(2.0);
                        }
                        hud_keycap(ui, "Alt+3");
                    });
                });
            });
        // El cronómetro cambia cada segundo; con 200 ms sobra.
        ctx.request_repaint_after(Duration::from_millis(200));
        if !hud.excluded.load(Ordering::Relaxed) {
            hud.excluded
                .store(exclude_from_capture(HUD_TITLE), Ordering::Relaxed);
        }
    }

    fn header(&self, ui: &mut egui::Ui, action: &mut Option<Action>) {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), Sense::hover());
            let center = rect.center();
            ui.painter().circle_filled(center, 9.0, theme::REC);
            ui.painter().circle_filled(center, 3.6, theme::TEXT);
            ui.add_space(4.0);
            ui.label(RichText::new("Grabador").size(20.0).color(theme::TEXT));
            ui.label(RichText::new("Pro").size(20.0).color(theme::MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::gear_button(ui, self.settings_open).clicked() {
                    *action = Some(Action::OpenSettings);
                }
                ui.add_space(8.0);
                self.status_pill(ui);
            });
        });
    }

    fn status_pill(&self, ui: &mut egui::Ui) {
        let (label, color) = if self.selector.is_some() || self.screenshot_session.is_some() {
            ("Seleccionando zona", theme::TEAL)
        } else {
            match &self.phase {
                Phase::Idle => ("Listo", theme::TEAL),
                Phase::Countdown { .. } => ("Cuenta atrás", theme::AMBER),
                Phase::Recording { .. } => ("Grabando", theme::REC),
                Phase::Finalizing { .. } => ("Procesando", theme::AMBER),
                Phase::Saved { .. } => ("Guardado", theme::TEAL),
                Phase::Failed { .. } => ("Error", theme::REC),
            }
        };
        widgets::pill(ui, label, theme::TEXT, Some(color));
    }

    /// Zona inicial (centrada) para escribir coordenadas sin arrastrar.
    fn default_region(&self) -> Region {
        let (screen_width, screen_height) = self
            .monitors
            .get(self.monitor_index)
            .map(|monitor| (monitor.width, monitor.height))
            .unwrap_or((1920, 1080));
        let width = 640.min(screen_width.saturating_sub(2)) & !1;
        let height = 480.min(screen_height.saturating_sub(2)) & !1;
        Region {
            x: (screen_width - width) / 2 & !1,
            y: (screen_height - height) / 2 & !1,
            width,
            height,
        }
        .clamp_to(screen_width, screen_height)
    }

    /// Opciones de captura, ahora en el panel principal (fuera de Ajustes).
    fn capture_panel(&mut self, ui: &mut egui::Ui, action: &mut Option<Action>) {
        let selecting = self.screenshot_session.is_some() || self.selector.is_some();
        let locked = matches!(
            self.phase,
            Phase::Countdown { .. } | Phase::Recording { .. } | Phase::Finalizing { .. }
        ) || selecting;

        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Captura").size(14.0).color(theme::TEXT));
                if locked {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new("bloqueado al grabar")
                                .size(11.0)
                                .color(theme::AMBER),
                        );
                    });
                }
            });
            ui.add_space(4.0);

            ui.add_enabled_ui(!locked, |ui| {
                ui.columns(4, |columns| {
                    // Pantalla
                    {
                        let ui = &mut columns[0];
                        widgets::field_label(ui, "Pantalla");
                        let previous_monitor = self.monitor_index;
                        egui::ComboBox::from_id_salt("selector-pantalla")
                            .width(ui.available_width() - 4.0)
                            .selected_text(
                                self.monitors
                                    .get(self.monitor_index)
                                    .map(MonitorInfo::label)
                                    .unwrap_or_else(|| "Pantalla principal".to_owned()),
                            )
                            .show_ui(ui, |ui| {
                                for (index, monitor) in self.monitors.iter().enumerate() {
                                    ui.selectable_value(
                                        &mut self.monitor_index,
                                        index,
                                        monitor.label(),
                                    );
                                }
                            });
                        if self.monitor_index != previous_monitor {
                            *action = Some(Action::ClearRegion);
                        }
                    }

                    // Área
                    {
                        let ui = &mut columns[1];
                        widgets::field_label(ui, "Área");
                        let mut zone = self.region.is_some()
                            || self.screenshot_session.is_some()
                            || self.selector.is_some();
                        if widgets::segmented(
                            ui,
                            "area",
                            &mut zone,
                            &[(false, "Pantalla completa"), (true, "Zona")],
                        ) {
                            if zone {
                                if self.region.is_none() {
                                    self.region = Some(self.default_region());
                                    self.save_config();
                                }
                            } else {
                                *action = Some(Action::ClearRegion);
                            }
                        }
                        if zone {
                            ui.add_space(4.0);
                            match self.region {
                                Some(region) => {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} × {} en ({}, {})",
                                            region.width, region.height, region.x, region.y
                                        ))
                                        .font(FontId::monospace(10.5))
                                        .color(theme::MUTED),
                                    );
                                }
                                None => {
                                    ui.label(
                                        RichText::new("Arrastra sobre la pantalla.")
                                            .size(10.5)
                                            .color(theme::DIM),
                                    );
                                }
                            }
                            if let Some(mut region) = self.region {
                                ui.add_space(3.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("X").size(10.5).color(theme::DIM));
                                    ui.add(egui::DragValue::new(&mut region.x).speed(1));
                                    ui.label(RichText::new("Y").size(10.5).color(theme::DIM));
                                    ui.add(egui::DragValue::new(&mut region.y).speed(1));
                                });
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("A").size(10.5).color(theme::DIM));
                                    ui.add(
                                        egui::DragValue::new(&mut region.width)
                                            .speed(1)
                                            .range(2..=u32::MAX),
                                    );
                                    ui.label(RichText::new("L").size(10.5).color(theme::DIM));
                                    ui.add(
                                        egui::DragValue::new(&mut region.height)
                                            .speed(1)
                                            .range(2..=u32::MAX),
                                    );
                                });
                                let (screen_width, screen_height) = self
                                    .monitors
                                    .get(self.monitor_index)
                                    .map(|monitor| (monitor.width, monitor.height))
                                    .unwrap_or((1920, 1080));
                                let clamped = region.clamp_to(screen_width, screen_height);
                                if Some(clamped) != self.region {
                                    self.region = Some(clamped);
                                    self.save_config();
                                }
                            }
                            ui.add_space(3.0);
                            ui.horizontal(|ui| {
                                if widgets::ghost_button(ui, "Elegir zona…", true).clicked() {
                                    *action = Some(Action::StartRegionPicker);
                                }
                                if self.region.is_none()
                                    && widgets::ghost_button(ui, "Introducir valores", true)
                                        .clicked()
                                {
                                    self.region = Some(self.default_region());
                                    self.save_config();
                                }
                            });
                        }
                    }

                    // Fotogramas por segundo
                    {
                        let ui = &mut columns[2];
                        widgets::field_label(ui, "Fotogramas por segundo");
                        let mut fps = self.fps;
                        if widgets::segmented(
                            ui,
                            "fps",
                            &mut fps,
                            &[(30u32, "30 fps"), (60u32, "60 fps")],
                        ) {
                            self.fps = fps;
                            self.save_config();
                        }
                    }

                    // Calidad
                    {
                        let ui = &mut columns[3];
                        widgets::field_label(ui, "Calidad");
                        let mut quality = self.quality;
                        let options = Quality::ALL.map(|q| (q, q.label()));
                        if widgets::segmented(ui, "calidad", &mut quality, &options) {
                            self.quality = quality;
                            self.save_config();
                        }
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!(
                                "≈ {:.0} Mbps · MP4 H.264",
                                self.effective_bitrate() as f64 / 1_000_000.0
                            ))
                            .size(10.5)
                            .color(theme::DIM),
                        );
                    }
                });
            });
        });
    }

    fn preview(&self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        let max_height = (ui.available_height() - 320.0).max(180.0);
        let height = (width * 9.0 / 16.0).clamp(220.0, max_height);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());

        ui.painter().rect(
            rect,
            Rounding::same(18.0),
            theme::CARD,
            Stroke::new(1.0_f32, theme::LINE),
        );
        let inner = rect.shrink(2.0);

        if let Some(texture) = &self.preview_texture {
            let tex_size = egui::vec2(texture.size()[0] as f32, texture.size()[1] as f32);
            let scale = (inner.width() / tex_size.x).min(inner.height() / tex_size.y);
            let size = tex_size * scale;
            let image_rect = Rect::from_center_size(inner.center(), size);
            ui.put(
                image_rect,
                egui::Image::new(egui::load::SizedTexture::new(texture.id(), size))
                    .rounding(Rounding::same(16.0)),
            );
        } else if !matches!(self.phase, Phase::Countdown { .. }) {
            let painter = ui.painter();
            let center = inner.center() - egui::vec2(0.0, 10.0);
            painter.rect(
                Rect::from_center_size(center, egui::vec2(52.0, 34.0)),
                Rounding::same(6.0),
                Color32::TRANSPARENT,
                Stroke::new(1.5_f32, theme::LINE),
            );
            painter.line_segment(
                [
                    center + egui::vec2(0.0, 17.0),
                    center + egui::vec2(0.0, 26.0),
                ],
                Stroke::new(1.5_f32, theme::LINE),
            );
            painter.line_segment(
                [
                    center + egui::vec2(-11.0, 26.0),
                    center + egui::vec2(11.0, 26.0),
                ],
                Stroke::new(1.5_f32, theme::LINE),
            );
            painter.text(
                inner.center() + egui::vec2(0.0, 52.0),
                Align2::CENTER_CENTER,
                "La vista previa aparece al grabar",
                FontId::proportional(13.5),
                theme::DIM,
            );
        }

        match &self.phase {
            Phase::Recording { started, .. } => {
                let time = ui.input(|i| i.time) as f32;
                let pulse = ((time * 2.0).sin() * 0.5 + 0.5) as f32;
                let painter = ui.painter();
                overlay_chip(
                    painter,
                    inner.min + egui::vec2(12.0, 12.0),
                    Align2::LEFT_TOP,
                    &format!("REC  {}", fmt_time(started.elapsed())),
                    Some(theme::REC.gamma_multiply(0.5 + 0.5 * pulse)),
                );
                if let Some(monitor) = self.monitors.get(self.monitor_index) {
                    let (width, height) = self
                        .region
                        .map(|region| (region.width, region.height))
                        .unwrap_or((monitor.width, monitor.height));
                    overlay_chip(
                        painter,
                        egui::pos2(inner.right() - 12.0, inner.top() + 12.0),
                        Align2::RIGHT_TOP,
                        &format!("{width} × {height} · {} fps", self.fps),
                        None,
                    );
                }
            }
            Phase::Countdown { started } => {
                let remaining = COUNTDOWN.saturating_sub(started.elapsed());
                let number = (remaining.as_secs_f32().ceil() as i32).max(1);
                let painter = ui.painter();
                painter.rect(
                    inner,
                    Rounding::same(16.0),
                    Color32::from_rgba_unmultiplied(5, 8, 12, 210),
                    Stroke::NONE,
                );
                painter.text(
                    inner.center() - egui::vec2(0.0, 14.0),
                    Align2::CENTER_CENTER,
                    number.to_string(),
                    FontId::monospace(84.0),
                    theme::TEXT,
                );
                painter.text(
                    inner.center() + egui::vec2(0.0, 44.0),
                    Align2::CENTER_CENTER,
                    "La grabación comienza",
                    FontId::proportional(13.0),
                    theme::MUTED,
                );
            }
            _ => {}
        }
    }

    fn transport(&mut self, ui: &mut egui::Ui, action: &mut Option<Action>) {
        ui.horizontal(|ui| {
            if self.screenshot_session.is_some() {
                ui.add_space(24.0);
                ui.spinner();
                ui.add_space(24.0);
                ui.vertical(|ui| {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("Preparando la zona…")
                            .size(17.0)
                            .color(theme::TEXT),
                    );
                    ui.label(
                        RichText::new("capturando la pantalla")
                            .size(12.0)
                            .color(theme::MUTED),
                    );
                });
                return;
            }

            match &self.phase {
                Phase::Recording { started, .. } => {
                    if widgets::record_button(ui, true, true).clicked() {
                        *action = Some(Action::Stop);
                    }
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("Detener grabación")
                                .size(17.0)
                                .color(theme::TEXT),
                        );
                        ui.label(
                            RichText::new("el video se guarda al detener")
                                .size(12.0)
                                .color(theme::MUTED),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.vertical(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(fmt_time(started.elapsed()))
                                        .font(FontId::monospace(30.0))
                                        .color(theme::TEXT),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                widgets::pill(
                                    ui,
                                    &format!("{:.0} fps", self.measured_fps),
                                    theme::MUTED,
                                    Some(theme::TEAL),
                                );
                                widgets::pill(ui, &fmt_bytes(self.file_size), theme::MUTED, None);
                            });
                        });
                    });
                }
                Phase::Countdown { .. } => {
                    if widgets::record_button(ui, false, true).clicked() {
                        *action = Some(Action::CancelCountdown);
                    }
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.add_space(12.0);
                        ui.label(RichText::new("Comenzando…").size(17.0).color(theme::TEXT));
                        ui.label(
                            RichText::new("pulsa el botón para cancelar")
                                .size(12.0)
                                .color(theme::MUTED),
                        );
                    });
                }
                Phase::Finalizing { .. } => {
                    ui.add_space(24.0);
                    ui.spinner();
                    ui.add_space(24.0);
                    ui.vertical(|ui| {
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("Procesando video…")
                                .size(17.0)
                                .color(theme::TEXT),
                        );
                        ui.label(
                            RichText::new("cerrando el archivo MP4")
                                .size(12.0)
                                .color(theme::MUTED),
                        );
                    });
                }
                _ => {
                    if widgets::record_button(ui, false, true).clicked() {
                        *action = Some(Action::Start);
                    }
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("Grabar pantalla")
                                .size(17.0)
                                .color(theme::TEXT),
                        );
                        ui.label(
                            RichText::new(match self.region {
                                Some(_) => "solo la zona elegida · cuenta atrás de 3 s",
                                None => "cuenta atrás de 3 segundos",
                            })
                            .size(12.0)
                            .color(theme::MUTED),
                        );
                    });
                }
            }
        });
    }

    fn settings_window(&mut self, ui: &mut egui::Ui) {
        let selecting = self.screenshot_session.is_some() || self.selector.is_some();
        let locked = matches!(
            self.phase,
            Phase::Countdown { .. } | Phase::Recording { .. } | Phase::Finalizing { .. }
        ) || selecting;

        // Barra de pestañas, como en otros programas.
        ui.horizontal(|ui| {
            let tabs = [
                (SettingsTab::General, "General"),
                (SettingsTab::Audio, "Audio"),
                (SettingsTab::Atajo, "Atajo"),
                (SettingsTab::Historial, "Historial"),
                (SettingsTab::AcercaDe, "Acerca de"),
                (SettingsTab::Actualizaciones, "Actualizaciones"),
            ];
            for (tab, label) in tabs {
                let selected = self.settings_tab == tab;
                let text = RichText::new(label).size(12.5).color(if selected {
                    theme::TEXT
                } else {
                    theme::MUTED
                });
                if ui.button(text).clicked() {
                    self.settings_tab = tab;
                }
            }
        });
        ui.add_space(4.0);
        widgets::hairline(ui);
        ui.add_space(8.0);

        if locked {
            ui.label(
                RichText::new("Los ajustes están bloqueados mientras se graba.")
                    .size(11.0)
                    .color(theme::AMBER),
            );
            ui.add_space(6.0);
        }

        ui.add_enabled_ui(!locked, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {

                  if self.settings_tab == SettingsTab::General {
                    card(ui, |ui| {
                        widgets::section_title(ui, "Límites de grabación");
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Detener a los").size(12.0).color(theme::TEXT));
                            ui.add(egui::DragValue::new(&mut self.max_minutes).speed(1).range(0..=600));
                            ui.label(RichText::new("minutos · 0 = sin límite").size(11.0).color(theme::DIM));
                        });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Detener al llegar a").size(12.0).color(theme::TEXT));
                            ui.add(egui::DragValue::new(&mut self.max_megabytes).speed(5).range(0..=100_000));
                            ui.label(RichText::new("MB · 0 = sin límite").size(11.0).color(theme::DIM));
                        });
                        if ui.button("Guardar límites").clicked() {
                            self.save_config();
                        }
                    });
                  }

                  if self.settings_tab == SettingsTab::Audio {
                    card(ui, |ui| {
                        widgets::section_title(ui, "Audio");
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Audio del sistema")
                                    .size(13.5)
                                    .color(theme::TEXT),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let mut on = self.capture_audio;
                                widgets::toggle(ui, &mut on);
                                if on != self.capture_audio {
                                    self.capture_audio = on;
                                    self.save_config();
                                }
                            });
                        });
                        ui.label(
                            RichText::new("Graba lo que se reproduce en el equipo.")
                                .size(11.5)
                                .color(theme::DIM),
                        );
                        ui.add_space(8.0);
                        widgets::field_label(ui, "Dispositivo de salida");
                        let mut selected = self
                            .audio_device
                            .clone()
                            .unwrap_or_else(|| "Predeterminado".to_owned());
                        let mut options = vec!["Predeterminado".to_owned()];
                        options.extend(self.audio_devices.iter().cloned());
                        egui::ComboBox::from_id_salt("dispositivo-audio")
                            .width(ui.available_width() - 4.0)
                            .selected_text(selected.clone())
                            .show_ui(ui, |ui| {
                                for option in &options {
                                    ui.selectable_value(&mut selected, option.clone(), option);
                                }
                            });
                        let new_device = if selected == "Predeterminado" {
                            None
                        } else {
                            Some(selected.clone())
                        };
                        if new_device != self.audio_device {
                            self.audio_device = new_device;
                            self.save_config();
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Ganancia").size(12.0).color(theme::TEXT));
                            if ui
                                .add(
                                    egui::Slider::new(&mut self.audio_gain, 0.0..=3.0)
                                        .text("×")
                                        .fixed_decimals(2),
                                )
                                .changed()
                            {
                                self.save_config();
                            }
                        });
                        ui.add_space(10.0);
                        widgets::level_meter(ui, self.level_smooth);
                    });
                  }

                  if self.settings_tab == SettingsTab::Atajo {
                    card(ui, |ui| {
                        widgets::section_title(ui, "Atajo");
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Grabar / detener")
                                    .size(13.0)
                                    .color(theme::TEXT),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if self.capturing_shortcut {
                                    ui.label(
                                        RichText::new("Pulsa la combinación…")
                                            .size(11.5)
                                            .color(theme::AMBER),
                                    );
                                } else {
                                    if widgets::ghost_button(ui, "Cambiar", true).clicked() {
                                        // Se libera mientras se captura para
                                        // que el atajo actual no se dispare.
                                        if let (Some(manager), Some(current)) =
                                            (&self.hotkey_manager, &self.hotkey_current)
                                        {
                                            let _ = manager.unregister(current.clone());
                                        }
                                        self.hotkey_current = None;
                                        self.capturing_shortcut = true;
                                    }
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(self.shortcut.label())
                                            .font(FontId::monospace(12.0))
                                            .color(theme::MUTED),
                                    );
                                }
                            });
                        });
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Funciona desde cualquier aplicación.")
                                .size(11.0)
                                .color(theme::DIM),
                        );
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Captura instantánea")
                                    .size(13.0)
                                    .color(theme::TEXT),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if self.capturing_screenshot_shortcut {
                                    ui.label(
                                        RichText::new("Pulsa la combinación…")
                                            .size(11.5)
                                            .color(theme::AMBER),
                                    );
                                } else {
                                    if widgets::ghost_button(ui, "Cambiar", true).clicked() {
                                        if let (Some(manager), Some(current)) =
                                            (&self.hotkey_manager, &self.screenshot_hotkey)
                                        {
                                            let _ = manager.unregister(current.clone());
                                        }
                                        self.screenshot_hotkey = None;
                                        self.capturing_screenshot_shortcut = true;
                                    }
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(self.screenshot_shortcut.label())
                                            .font(FontId::monospace(12.0))
                                            .color(theme::MUTED),
                                    );
                                }
                            });
                        });
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Guarda un PNG de la pantalla sin grabar vídeo.")
                                .size(11.0)
                                .color(theme::DIM),
                        );
                        if self.hotkey_current.is_none()
                            && self.screenshot_hotkey.is_none()
                            && !self.capturing_shortcut
                            && !self.capturing_screenshot_shortcut
                        {
                            ui.label(
                                RichText::new(self.hotkey_status.as_str())
                                    .size(11.0)
                                    .color(theme::AMBER),
                            );
                        }
                    });
                  }

                  if self.settings_tab == SettingsTab::General {
                    card(ui, |ui| {
                        widgets::section_title(ui, "Destino");
                        ui.add_space(6.0);
                        widgets::field_label(ui, "Carpeta de grabaciones");
                        ui.label(
                            RichText::new(shorten_path(&self.output_dir))
                                .font(FontId::monospace(11.5))
                                .color(theme::MUTED),
                        );
                        ui.add_space(6.0);
                        if widgets::ghost_button(ui, "Cambiar carpeta…", true).clicked()
                            && let Some(folder) = rfd::FileDialog::new()
                                .set_directory(&self.output_dir)
                                .pick_folder()
                        {
                            self.output_dir = folder;
                            self.save_config();
                        }
                        ui.add_space(10.0);
                        widgets::field_label(ui, "Próximo archivo");
                        ui.label(
                            RichText::new(self.next_filename())
                                .font(FontId::monospace(11.0))
                                .color(theme::DIM),
                        );
                    });
                  }

                  if self.settings_tab == SettingsTab::Historial {
                    card(ui, |ui| {
                        widgets::section_title(ui, "Grabaciones recientes");
                        ui.add_space(6.0);
                        if self.history.is_empty() {
                            ui.label(
                                RichText::new("Aún no hay grabaciones en esta carpeta.")
                                    .size(11.5)
                                    .color(theme::DIM),
                            );
                        }
                        let mut remove_index = None;
                        for (index, item) in self.history.iter().enumerate() {
                            let name = item
                                .path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string();
                            let date = chrono::DateTime::<chrono::Local>::from(item.modified)
                                .format("%d/%m %H:%M")
                                .to_string();
                            ui.label(
                                RichText::new(name).font(FontId::monospace(11.0)).color(theme::TEXT),
                            );
                            ui.label(
                                RichText::new(format!("{date} · {}", fmt_bytes(item.size)))
                                    .size(10.5)
                                    .color(theme::DIM),
                            );
                            ui.horizontal(|ui| {
                                if widgets::ghost_button(ui, "Abrir", true).clicked() {
                                    let _ = std::process::Command::new("explorer")
                                        .arg(&item.path)
                                        .spawn();
                                }
                                if widgets::ghost_button(ui, "Borrar", true).clicked() {
                                    remove_index = Some(index);
                                }
                            });
                            widgets::hairline(ui);
                        }
                        if let Some(index) = remove_index {
                            let path = self.history[index].path.clone();
                            let _ = std::fs::remove_file(path);
                            self.last_history_refresh = Instant::now()
                                .checked_sub(Duration::from_secs(60))
                                .unwrap_or_else(Instant::now);
                        }
                        if widgets::ghost_button(ui, "Actualizar lista", true).clicked() {
                            self.last_history_refresh = Instant::now()
                                .checked_sub(Duration::from_secs(60))
                                .unwrap_or_else(Instant::now);
                        }
                    });
                  }

                  if self.settings_tab == SettingsTab::AcercaDe {
                    card(ui, |ui| {
                        widgets::section_title(ui, "Acerca de");
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::hover());
                            let center = rect.center();
                            ui.painter().circle_filled(center, 7.5, theme::REC);
                            ui.painter().circle_filled(center, 3.0, theme::TEXT);
                            ui.label(RichText::new("Grabador Pro").size(14.0).color(theme::TEXT));
                            ui.label(
                                RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                    .size(11.0)
                                    .color(theme::MUTED),
                            );
                        });
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(
                                "Grabador de pantalla con audio del sistema para Windows.",
                            )
                            .size(11.5)
                            .color(theme::DIM),
                        );
                        ui.label(
                            RichText::new("Rust · egui · Windows Graphics Capture · WASAPI")
                                .size(10.5)
                                .color(theme::DIM),
                        );
                    });
                  }

                  if self.settings_tab == SettingsTab::Actualizaciones {
                    card(ui, |ui| {
                        widgets::section_title(ui, "Actualizaciones");
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Versión instalada: {}", env!("CARGO_PKG_VERSION")))
                                    .size(11.5)
                                    .color(theme::MUTED),
                            );
                            ui.add_space(6.0);
                            let busy = matches!(
                                self.update_state,
                                UpdateState::Checking | UpdateState::Downloading
                            );
                            if widgets::accent_button(ui, "Buscar actualizaciones", !busy).clicked() {
                                self.check_updates();
                            }
                            ui.add_space(8.0);
                        });
                        match &self.update_state {
                            UpdateState::Idle => {}
                            UpdateState::Checking => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(
                                        RichText::new("Comprobando GitHub…")
                                            .size(11.0)
                                            .color(theme::MUTED),
                                    );
                                });
                            }
                            UpdateState::UpToDate => {
                                ui.label(
                                    RichText::new("Estás usando la última versión publicada.")
                                        .size(11.0)
                                        .color(theme::TEAL),
                                );
                            }
                            UpdateState::Available(release) => {
                                if release.same_version {
                                    ui.label(
                                        RichText::new(format!(
                                            "Hay una compilación actualizada de {} ({})",
                                            release.version, release.tag
                                        ))
                                        .size(11.5)
                                        .color(theme::AMBER),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new(format!(
                                            "Versión {} disponible ({})",
                                            release.version, release.tag
                                        ))
                                        .size(11.5)
                                        .color(theme::AMBER),
                                    );
                                }
                                ui.add_space(6.0);
                                if widgets::accent_button(ui, "Descargar e instalar", true).clicked()
                                {
                                    self.install_update(release.clone());
                                }
                                ui.add_space(3.0);
                                ui.label(
                                    RichText::new(
                                        "Se instalará al cerrar la app y se abrirá sola.",
                                    )
                                    .size(10.5)
                                    .color(theme::DIM),
                                );
                            }
                            UpdateState::Downloading => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(
                                        RichText::new("Descargando actualización…")
                                            .size(11.0)
                                            .color(theme::MUTED),
                                    );
                                });
                            }
                            UpdateState::Scheduled => {
                                ui.label(
                                    RichText::new("Actualización preparada. Cerrando e instalando…")
                                        .size(11.0)
                                        .color(theme::TEAL),
                                );
                            }
                            UpdateState::Error(message) => {
                                ui.label(
                                    RichText::new(message.as_str())
                                        .size(11.0)
                                        .color(theme::REC),
                                );
                                if updater::error_file().is_some_and(|path| path.exists()) {
                                    ui.label(
                                        RichText::new(
                                            "El actualizador dejó error-actualizacion.txt junto al ejecutable.",
                                        )
                                        .size(10.5)
                                        .color(theme::AMBER),
                                    );
                                }
                            }
                        }
                        ui.add_space(4.0);
                        if widgets::ghost_button(ui, "Abrir carpeta del proyecto", true).clicked()
                        {
                            let _ = std::process::Command::new("explorer")
                                .arg(env!("CARGO_MANIFEST_DIR"))
                                .spawn();
                        }
                    });
                  }
                });
        });
    }

    fn footer(&mut self, ui: &mut egui::Ui, action: &mut Option<Action>) {
        self.notice(ui);
        match &self.phase {
            Phase::Saved { path, warning } => {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
                    ui.painter().circle_filled(rect.center(), 4.0, theme::TEAL);
                    ui.label(RichText::new("Guardado").size(12.0).color(theme::TEAL));
                    ui.label(
                        RichText::new(shorten_path(path))
                            .font(FontId::monospace(11.5))
                            .color(theme::MUTED),
                    );
                    if let Some(warning) = warning {
                        ui.label(
                            RichText::new("con advertencias")
                                .size(11.5)
                                .color(theme::AMBER),
                        )
                        .on_hover_text(warning.as_str());
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::accent_button(ui, "Nueva grabación", true).clicked() {
                            *action = Some(Action::NewRecording);
                        }
                        if widgets::ghost_button(ui, "Abrir carpeta", true).clicked()
                            && let Some(dir) = path.parent()
                        {
                            *action = Some(Action::OpenFolder(dir.to_path_buf()));
                        }
                    });
                });
            }
            Phase::Failed { message } => {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
                    ui.painter().circle_filled(rect.center(), 4.0, theme::REC);
                    ui.label(RichText::new(message).size(12.0).color(theme::REC));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::ghost_button(ui, "Volver", true).clicked() {
                            *action = Some(Action::NewRecording);
                        }
                    });
                });
            }
            Phase::Recording { recorder, .. } => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Grabando en").size(11.5).color(theme::MUTED));
                    ui.label(
                        RichText::new(shorten_path(&recorder.shared().output_path))
                            .font(FontId::monospace(11.0))
                            .color(theme::DIM),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.capture_audio {
                            widgets::pill(ui, "audio del sistema", theme::MUTED, Some(theme::TEAL));
                        }
                    });
                });
            }
            _ => {
                ui.horizontal(|ui| {
                    if self.screenshot_session.is_some() || self.selector.is_some() {
                        ui.label(
                            RichText::new("Selecciona la zona en pantalla · Esc cancela")
                                .size(11.5)
                                .color(theme::DIM),
                        );
                    } else {
                        ui.label(
                            RichText::new("Listo para grabar · MP4 con H.264 y AAC")
                                .size(11.5)
                                .color(theme::DIM),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(shorten_path(&self.output_dir))
                                .font(FontId::monospace(11.0))
                                .color(theme::DIM),
                        );
                    });
                });
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Captura de nuevas combinaciones de atajos.
        for target in [true, false] {
            let active = if target {
                self.capturing_shortcut
            } else {
                self.capturing_screenshot_shortcut
            };
            if !active {
                continue;
            }
            let pressed = ctx.input(|i| {
                i.events.iter().find_map(|event| match event {
                    egui::Event::Key {
                        key,
                        modifiers,
                        pressed: true,
                        ..
                    } => Some((*key, *modifiers)),
                    _ => None,
                })
            });
            if let Some((key, modifiers)) = pressed {
                if key == egui::Key::Escape {
                    if target {
                        self.capturing_shortcut = false;
                    } else {
                        self.capturing_screenshot_shortcut = false;
                    }
                    self.register_shortcut();
                } else if let Some(shortcut) = Shortcut::from_egui(key, modifiers) {
                    if target {
                        self.shortcut = shortcut;
                        self.capturing_shortcut = false;
                    } else {
                        self.screenshot_shortcut = shortcut;
                        self.capturing_screenshot_shortcut = false;
                    }
                    self.register_shortcut();
                    self.save_config();
                }
            }
        }
        self.drain_hotkeys();
        self.tick(ctx);
        self.sync_title(ctx);

        // Con el selector activo, la ventana entera es el selector.
        if self.selector.is_some() {
            self.selector_screen(ctx);
            return;
        }

        let mut action: Option<Action> = None;

        egui::TopBottomPanel::top("cabecera")
            .frame(
                egui::Frame::none()
                    .fill(theme::INK)
                    .inner_margin(egui::Margin::symmetric(26.0, 16.0)),
            )
            .show(ctx, |ui| self.header(ui, &mut action));

        egui::TopBottomPanel::bottom("pie")
            .frame(
                egui::Frame::none()
                    .fill(theme::INK)
                    .inner_margin(egui::Margin::symmetric(26.0, 12.0)),
            )
            .show(ctx, |ui| self.footer(ui, &mut action));

        if self.settings_open {
            let mut open = true;
            egui::Window::new("Ajustes")
                .open(&mut open)
                .resizable(false)
                .default_width(480.0)
                .default_height(560.0)
                .min_width(420.0)
                .min_height(420.0)
                .frame(
                    egui::Frame::none()
                        .fill(theme::PANEL)
                        .rounding(Rounding::same(14.0))
                        .stroke(Stroke::new(1.0_f32, theme::LINE))
                        .inner_margin(egui::Margin::same(20.0)),
                )
                .show(ctx, |ui| self.settings_window(ui));
            if !open {
                self.settings_open = false;
            }
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(theme::INK)
                    .inner_margin(egui::Margin {
                        left: 26.0,
                        right: 18.0,
                        top: 8.0,
                        bottom: 8.0,
                    }),
            )
            .show(ctx, |ui| {
                self.preview(ui);
                ui.add_space(12.0);
                self.capture_panel(ui, &mut action);
                ui.add_space(12.0);
                self.transport(ui, &mut action);
            });

        self.apply(action);
        self.show_recording_hud(ctx);
    }
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none()
        .fill(theme::CARD)
        .rounding(Rounding::same(14.0))
        .stroke(Stroke::new(1.0_f32, theme::LINE))
        .inner_margin(egui::Margin::same(16.0))
        .show(ui, add);
    ui.add_space(12.0);
}

fn overlay_chip(
    painter: &egui::Painter,
    anchor: egui::Pos2,
    align: Align2,
    text: &str,
    dot: Option<Color32>,
) {
    let galley = painter.layout_no_wrap(text.to_owned(), FontId::monospace(12.0), theme::TEXT);
    let mut size = galley.size() + egui::vec2(20.0, 9.0);
    if dot.is_some() {
        size.x += 10.0;
    }
    let offset = if align == Align2::RIGHT_TOP {
        egui::vec2(-size.x, 0.0)
    } else if align == Align2::CENTER_BOTTOM {
        egui::vec2(-size.x / 2.0, -size.y)
    } else if align == Align2::CENTER_TOP {
        egui::vec2(-size.x / 2.0, 0.0)
    } else {
        egui::Vec2::ZERO
    };
    let rect = Rect::from_min_size(anchor + offset, size);
    painter.rect_filled(
        rect,
        Rounding::same(size.y / 2.0),
        Color32::from_rgba_unmultiplied(5, 8, 12, 180),
    );
    let mut x = rect.left() + 10.0;
    if let Some(color) = dot {
        painter.circle_filled(egui::pos2(x + 3.0, rect.center().y), 3.5, color);
        x += 10.0;
    }
    painter.galley(
        egui::pos2(x, rect.center().y - galley.size().y / 2.0),
        galley,
        theme::TEXT,
    );
}

/// Sube la última miniatura compartida como textura de la interfaz.
fn pull_preview(texture: &mut Option<egui::TextureHandle>, ctx: &egui::Context, shared: &Shared) {
    if let Some(preview) = shared.preview.lock().unwrap().take() {
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [preview.width, preview.height],
            &preview.rgba,
        );
        match texture {
            Some(handle) => handle.set(image, egui::TextureOptions::LINEAR),
            None => {
                *texture =
                    Some(ctx.load_texture("vista-previa", image, egui::TextureOptions::LINEAR));
            }
        }
    }
}

/// Traduce un rectángulo de la vista previa a píxeles del monitor.
fn region_from_selection(
    selection: Rect,
    image: Rect,
    screen_width: u32,
    screen_height: u32,
) -> Region {
    let scale_x = screen_width as f32 / image.width();
    let scale_y = screen_height as f32 / image.height();
    let x = ((selection.left() - image.left()) * scale_x)
        .round()
        .max(0.0) as u32;
    let y = ((selection.top() - image.top()) * scale_y).round().max(0.0) as u32;
    let width = (selection.width() * scale_x).round() as u32;
    let height = (selection.height() * scale_y).round() as u32;
    Region {
        x,
        y,
        width,
        height,
    }
    .clamp_to(screen_width, screen_height)
}

/// Crea el gestor del atajo global y el canal de eventos.
///
/// El gestor debe seguir vivo mientras la app funcione; un hilo propio
/// despierta la interfaz en cuanto llega un evento, aunque esté minimizada.
fn setup_hotkey_channel(
    ctx: &egui::Context,
) -> (
    Option<GlobalHotKeyManager>,
    Option<std::sync::mpsc::Receiver<GlobalHotKeyEvent>>,
) {
    let manager = match GlobalHotKeyManager::new() {
        Ok(manager) => manager,
        Err(_) => return (None, None),
    };
    let (sender, receiver) = std::sync::mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        while let Ok(event) = GlobalHotKeyEvent::receiver().recv() {
            if sender.send(event).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
    (Some(manager), Some(receiver))
}

fn hud_stop_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(resp.id, resp.hovered(), 0.12);
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        Rounding::same(8.0),
        theme::REC.gamma_multiply(0.75 + 0.25 * hover),
    );
    painter.rect_filled(
        Rect::from_center_size(rect.center(), egui::vec2(9.0, 9.0)),
        Rounding::same(2.0),
        Color32::WHITE,
    );
    resp
}

fn hud_keycap(ui: &mut egui::Ui, label: &str) {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), FontId::monospace(10.5), theme::MUTED);
    let size = galley.size() + egui::vec2(12.0, 6.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(
        rect,
        Rounding::same(5.0),
        theme::CARD,
        Stroke::new(1.0_f32, theme::LINE),
    );
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, theme::MUTED);
}

/// Marca una ventana propia para que Windows no la incluya en las capturas.
fn exclude_from_capture(title: &str) -> bool {
    let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), wide.as_ptr());
        if hwnd.is_null() {
            return false;
        }
        SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) != 0
    }
}

struct MainWindowSearch {
    pid: u32,
    found: Option<HWND>,
}

unsafe extern "system" fn find_main_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` apunta a un `MainWindowSearch` vivo durante la enumeración.
    let state = unsafe { &mut *(lparam as *mut MainWindowSearch) };
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == state.pid {
        let mut buffer = [0u16; 512];
        let copied = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
        if copied > 0 {
            let title = String::from_utf16_lossy(&buffer[..copied as usize]);
            if title.starts_with("Grabador Pro") && !title.contains("HUD") {
                state.found = Some(hwnd);
            }
        }
    }
    TRUE
}

/// Localiza la ventana principal del proceso (la del título "Grabador Pro").
fn main_window_hwnd() -> Option<HWND> {
    let mut state = MainWindowSearch {
        pid: std::process::id(),
        found: None,
    };
    unsafe {
        EnumWindows(Some(find_main_window_proc), &mut state as *mut _ as LPARAM);
    }
    state.found
}

/// Incluye o excluye la ventana principal de las capturas de pantalla.
fn set_main_window_capture_affinity(exclude: bool) {
    if let Some(hwnd) = main_window_hwnd() {
        let affinity = if exclude {
            WDA_EXCLUDEFROMCAPTURE
        } else {
            WDA_NONE
        };
        unsafe {
            SetWindowDisplayAffinity(hwnd, affinity);
        }
    }
}

fn enumerate_monitors() -> Vec<MonitorInfo> {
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

fn default_output_dir() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let videos = PathBuf::from(&profile).join("Videos");
        if videos.exists() {
            return videos;
        }
        return PathBuf::from(profile).join("Desktop");
    }
    PathBuf::from(".")
}

fn fmt_time(duration: Duration) -> String {
    let secs = duration.as_secs();
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    let seconds = secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

fn fmt_bytes(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.2} GB", bytes as f64 / 1e9)
    } else if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1e6)
    } else {
        format!("{} KB", bytes / 1000)
    }
}

fn shorten_path(path: &Path) -> String {
    let text = path.display().to_string();
    if text.chars().count() <= 52 {
        return text;
    }
    let tail: String = text
        .chars()
        .rev()
        .take(49)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("…{tail}")
}
