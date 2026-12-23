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

use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, Rect, Rounding, Sense, Stroke};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use windows_sys::Win32::{
    Foundation::{BOOL, HWND, LPARAM, TRUE},
    UI::WindowsAndMessaging::{
        EnumWindows, FindWindowW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, SW_HIDE,
        SetWindowDisplayAffinity, ShowWindow, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    },
};

use crate::{
    application::{
        ports::{
            AudioDeviceCatalog, AutostartService, CameraCatalog, ConfigRepository,
            DiagnosticsService, MicLevelMonitor, MicLevelService, MonitorCatalog, RecordingBackend,
            RecordingEngine, ReleaseInfo, ScreenshotService, TrayService, UpdateService,
            WindowCatalog,
        },
        recording::RecordingSession,
    },
    domain::{
        capture::{AreaMode, MonitorInfo, Quality, Region, WindowEntry, WindowTarget},
        config::{Config, Shortcut},
        recording::{PreviewFrame, RecordingRequest},
    },
    ui::{i18n, theme, widgets},
};

mod about;
mod capture_panel;
mod chrome;
mod editor;
use editor::EditorState;
mod hud;
mod preview;
mod transport;
use preview::{pull_preview, upload_webcam_preview};
mod selector;
mod settings;
use hud::{HudShared, HudState};
use selector::{OverlayStage, SelectorState, overlay_chip};
use settings::SettingsTab;

/// Dependencias que inyecta el punto de entrada (composición).
pub struct Services {
    pub engine: Box<dyn RecordingEngine>,
    pub config: Box<dyn ConfigRepository>,
    pub windows: Box<dyn WindowCatalog>,
    pub monitors: Box<dyn MonitorCatalog>,
    pub audio: Box<dyn AudioDeviceCatalog>,
    pub updates: Arc<dyn UpdateService>,
    pub screenshots: Arc<dyn ScreenshotService>,
    pub tray: Box<dyn TrayService>,
    pub autostart: Box<dyn AutostartService>,
    pub diagnostics: Box<dyn DiagnosticsService>,
    pub mic_level: Box<dyn MicLevelService>,
    pub cameras: Box<dyn CameraCatalog>,
}

/// Texto sobre fondos oscuros fijos (chips y avisos encima del video).
const OVERLAY_TEXT: Color32 = Color32::from_rgb(0xEA, 0xF0, 0xF8);
const OVERLAY_MUTED: Color32 = Color32::from_rgb(0x8D, 0x9E, 0xB2);

/// Título (invisible) de la ventana flotante del HUD; se usa para localizarla
/// con Win32 y excluirla de la captura.
const HUD_TITLE: &str = "Grabador Pro HUD";

pub struct App {
    /// Puertos inyectados desde el punto de entrada.
    engine: Box<dyn RecordingEngine>,
    config_repository: Box<dyn ConfigRepository>,
    window_catalog: Box<dyn WindowCatalog>,
    audio_catalog: Box<dyn AudioDeviceCatalog>,
    updates: Arc<dyn UpdateService>,
    screenshots: Arc<dyn ScreenshotService>,
    tray: Box<dyn TrayService>,
    autostart_service: Box<dyn AutostartService>,
    diagnostics: Box<dyn DiagnosticsService>,
    mic_level: Box<dyn MicLevelService>,
    cameras: Box<dyn CameraCatalog>,
    camera_names: Vec<String>,
    monitors: Vec<MonitorInfo>,
    monitor_index: usize,
    fps: u32,
    quality: Quality,
    capture_audio: bool,
    output_dir: PathBuf,
    /// Zona elegida (píxeles físicos del monitor). `None` = pantalla completa.
    region: Option<Region>,
    /// Modo visible del selector de área (pantalla, zona o ventana).
    capture_mode: AreaMode,
    /// Sesión de captura que prepara la imagen para el selector de zona.
    screenshot_session: Option<(RecordingSession, Instant)>,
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
    pause_shortcut: Shortcut,
    capturing_pause_shortcut: bool,
    pause_hotkey: Option<HotKey>,
    marker_shortcut: Shortcut,
    capturing_marker_shortcut: bool,
    marker_hotkey: Option<HotKey>,
    /// Marcadores de la grabación en curso (segundos desde el inicio).
    markers: Vec<f64>,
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
    capture_microphone: bool,
    microphone_device: Option<String>,
    microphone_devices: Vec<String>,
    audio_devices_refresh: Instant,
    /// Medidor en vivo del micrófono mientras se configura (pestaña Audio).
    mic_monitor: Option<Box<dyn MicLevelMonitor>>,
    /// Ventana elegida como fuente de captura (alternativa a pantalla/zona).
    window_target: Option<WindowTarget>,
    window_list: Vec<WindowEntry>,
    last_window_refresh: Instant,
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
    /// Altura medida del panel de captura, para reservar espacio exacto.
    capture_height: f32,
    settings_open: bool,
    settings_tab: SettingsTab,
    about_open: bool,
    editor: Option<EditorState>,
    light_theme: bool,
    language: crate::ui::i18n::Lang,
    autostart: bool,
    minimize_to_tray: bool,
    hidden_to_tray: bool,
    countdown_seconds: u64,
    filename_template: String,
    noise_suppression: bool,
    /// Dibuja un anillo en cada clic durante la grabación.
    highlight_clicks: bool,
    /// Superpone la webcam en la grabación.
    webcam: bool,
    /// Posición normalizada del PiP de la webcam.
    webcam_position: (f32, f32),
    /// Textura reducida de la webcam para la vista previa.
    webcam_texture: Option<egui::TextureHandle>,
    /// Archivos temporales de grabaciones interrumpidas.
    recoverable: Vec<PathBuf>,
    /// Último fotograma de la vista previa, para la miniatura del historial.
    last_preview: Option<PreviewFrame>,
    /// Texturas de las miniaturas del historial, cargadas bajo demanda.
    history_textures: std::collections::HashMap<PathBuf, Option<egui::TextureHandle>>,
    /// Datos de la última grabación para el historial.
    last_duration: f64,
    last_resolution: String,
}

#[derive(Clone, Copy)]
enum ShortcutTarget {
    Main,
    Screenshot,
    Pause,
    Marker,
}

struct RecordingInfo {
    path: PathBuf,
    size: u64,
    modified: SystemTime,
    duration: Option<f64>,
    resolution: Option<String>,
    thumbnail: Option<PathBuf>,
    markers: Vec<f64>,
}

enum Phase {
    Idle,
    Countdown {
        started: Instant,
    },
    Recording {
        session: RecordingSession,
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
    TogglePause,
    Marker,
    NewRecording,
    OpenFolder(PathBuf),
    StartRegionPicker,
    ClearRegion,
    OpenSettings,
    OpenSettingsTab(SettingsTab),
    OpenAbout,
    Edit(PathBuf),
    CheckUpdates,
    OpenLog,
    OpenDownloads,
    ToggleTheme,
    SetLanguage(i18n::Lang),
    Quit,
}

enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading,
    Scheduled,
    Error(String),
}

enum UpdateEvent {
    Checked(Result<Option<ReleaseInfo>, String>),
    Installed(Result<(), String>),
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        services: Services,
        initial_editor: Option<PathBuf>,
    ) -> Self {
        let Services {
            engine,
            config: config_repository,
            windows: window_catalog,
            monitors: monitor_catalog,
            audio: audio_catalog,
            updates,
            screenshots,
            tray,
            autostart: autostart_service,
            diagnostics,
            mic_level,
            cameras,
        } = services;
        let config = config_repository.load();
        let camera_names = cameras.list();
        crate::ui::i18n::set(crate::ui::i18n::Lang::from_code(&config.language));
        theme::set_light(config.light_theme);
        theme::setup(&cc.egui_ctx);
        let window_pos = config.window_pos;
        let window_size = config.window_size;
        let window_title = config.window_title.clone();
        let render_devices = audio_catalog.render_devices();
        let capture_devices = audio_catalog.capture_devices();
        let (hotkey_manager, hotkey_rx) = setup_hotkey_channel(&cc.egui_ctx);
        let mut app = Self {
            engine,
            config_repository,
            window_catalog,
            audio_catalog,
            updates,
            screenshots,
            tray,
            autostart_service,
            diagnostics,
            mic_level,
            cameras,
            camera_names,
            monitors: monitor_catalog.list(),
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
            capture_mode: AreaMode::Screen,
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
            pause_shortcut: config.pause_shortcut,
            capturing_pause_shortcut: false,
            pause_hotkey: None,
            marker_shortcut: config.marker_shortcut,
            capturing_marker_shortcut: false,
            marker_hotkey: None,
            markers: Vec::new(),
            screenshot_job: None,
            hotkey_manager,
            hotkey_current: None,
            hotkey_rx,
            hotkey_status: String::new(),
            max_minutes: config.max_minutes,
            max_megabytes: config.max_megabytes,
            audio_device: config.audio_device,
            audio_devices: render_devices,
            audio_gain: config.audio_gain,
            capture_microphone: config.capture_microphone,
            microphone_device: config.microphone_device,
            microphone_devices: capture_devices,
            audio_devices_refresh: Instant::now()
                .checked_sub(Duration::from_secs(60))
                .unwrap_or_else(Instant::now),
            mic_monitor: None,
            window_target: None,
            window_list: Vec::new(),
            last_window_refresh: Instant::now()
                .checked_sub(Duration::from_secs(60))
                .unwrap_or_else(Instant::now),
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
            capture_height: 220.0,
            settings_open: false,
            settings_tab: SettingsTab::General,
            about_open: false,
            editor: None,
            light_theme: config.light_theme,
            language: crate::ui::i18n::Lang::from_code(&config.language),
            autostart: config.autostart,
            minimize_to_tray: config.minimize_to_tray,
            hidden_to_tray: false,
            countdown_seconds: config.countdown_seconds,
            filename_template: config.filename_template,
            noise_suppression: config.noise_suppression,
            highlight_clicks: config.highlight_clicks,
            webcam: config.webcam,
            webcam_position: parse_webcam_position(&config.webcam_position),
            webcam_texture: None,
            recoverable: Vec::new(),
            last_preview: None,
            history_textures: std::collections::HashMap::new(),
            last_duration: 0.0,
            last_resolution: String::new(),
        };
        if let Some(title) = window_title {
            let found = app.find_window_by_title(&title);
            app.window_target = found;
            // Aunque la ventana guardada ya no exista, se mantiene el modo
            // Ventana para poder elegir otra.
            app.capture_mode = AreaMode::Window;
        } else if app.region.is_some() {
            app.capture_mode = AreaMode::Region;
        }
        let autostart_enabled = app.autostart_service.is_enabled();
        app.autostart = autostart_enabled;
        app.tray.start();
        app.tray.set_enabled(app.minimize_to_tray);
        app.recoverable = find_recoverable(&app.output_dir);
        if !app.recoverable.is_empty() {
            crate::platform::diagnostics::write(format!(
                "Grabaciones interrumpidas encontradas: {}",
                app.recoverable.len()
            ));
        }
        app.register_shortcut();
        if let Some(path) = initial_editor {
            app.open_editor(&path);
        }
        app
    }

    /// Grabación activa, si la hay.
    fn recording_backend(&self) -> Option<Arc<dyn RecordingBackend>> {
        match &self.phase {
            Phase::Recording { session, .. } => Some(session.backend()),
            _ => None,
        }
    }

    fn save_config(&self) {
        let config = Config {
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
            microphone_device: self.microphone_device.clone(),
            window_pos: self.window_pos,
            window_size: self.window_size,
            pause_shortcut: self.pause_shortcut,
            marker_shortcut: self.marker_shortcut,
            capture_microphone: self.capture_microphone,
            window_title: self
                .window_target
                .as_ref()
                .map(|target| target.title.clone()),
            language: self.language.code().to_owned(),
            light_theme: self.light_theme,
            autostart: self.autostart,
            minimize_to_tray: self.minimize_to_tray,
            countdown_seconds: self.countdown_seconds,
            filename_template: self.filename_template.clone(),
            noise_suppression: self.noise_suppression,
            highlight_clicks: self.highlight_clicks,
            webcam: self.webcam,
            webcam_position: format!(
                "{:.3},{:.3}",
                self.webcam_position.0, self.webcam_position.1
            ),
        };
        self.config_repository.save(&config);
    }

    /// (Re)registra ambos atajos globales con las combinaciones actuales.
    fn register_shortcut(&mut self) {
        if let Some(manager) = &self.hotkey_manager {
            if let Some(current) = &self.hotkey_current {
                let _ = manager.unregister(*current);
            }
            if let Some(current) = &self.screenshot_hotkey {
                let _ = manager.unregister(*current);
            }
            if let Some(current) = &self.pause_hotkey {
                let _ = manager.unregister(*current);
            }
            if let Some(current) = &self.marker_hotkey {
                let _ = manager.unregister(*current);
            }
        }
        self.hotkey_current = None;
        self.screenshot_hotkey = None;
        self.pause_hotkey = None;
        self.marker_hotkey = None;

        let Some(manager) = &self.hotkey_manager else {
            self.hotkey_status = "Atajos globales no disponibles en este sistema".to_owned();
            return;
        };

        let mut problems = Vec::new();
        let hotkey = HotKey::new(Some(self.shortcut.modifiers), self.shortcut.code);
        match manager.register(hotkey) {
            Ok(()) => self.hotkey_current = Some(hotkey),
            Err(_) => problems.push(i18n::tr_args("{} ocupado", &[&self.shortcut.label()])),
        }
        let screenshot = HotKey::new(
            Some(self.screenshot_shortcut.modifiers),
            self.screenshot_shortcut.code,
        );
        match manager.register(screenshot) {
            Ok(()) => self.screenshot_hotkey = Some(screenshot),
            Err(_) => problems.push(i18n::tr_args(
                "{} ocupado",
                &[&self.screenshot_shortcut.label()],
            )),
        }
        let pause = HotKey::new(
            Some(self.pause_shortcut.modifiers),
            self.pause_shortcut.code,
        );
        match manager.register(pause) {
            Ok(()) => self.pause_hotkey = Some(pause),
            Err(_) => problems.push(i18n::tr_args("{} ocupado", &[&self.pause_shortcut.label()])),
        }
        let marker = HotKey::new(
            Some(self.marker_shortcut.modifiers),
            self.marker_shortcut.code,
        );
        match manager.register(marker) {
            Ok(()) => self.marker_hotkey = Some(marker),
            Err(_) => problems.push(i18n::tr_args(
                "{} ocupado",
                &[&self.marker_shortcut.label()],
            )),
        }
        self.hotkey_status = if problems.is_empty() {
            String::new()
        } else {
            i18n::tr_args("Atajos no registrados: {}", &[&problems.join(", ")])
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
        let screenshots = self.screenshots.clone();
        std::thread::spawn(move || {
            let _ = sender.send(
                screenshots
                    .capture(monitor, &folder)
                    .map_err(|e| e.to_string()),
            );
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
        let updates = self.updates.clone();
        std::thread::spawn(move || {
            let _ = sender.send(UpdateEvent::Checked(updates.check_latest()));
        });
    }

    /// Descarga la versión nueva y programa el reemplazo al cerrar la app.
    fn install_update(&mut self, release: ReleaseInfo) {
        self.update_state = UpdateState::Downloading;
        crate::platform::diagnostics::write(format!(
            "Actualización: descargando {} ({})",
            release.version, release.tag
        ));
        let (sender, receiver) = std::sync::mpsc::channel();
        self.update_rx = Some(receiver);
        let updates = self.updates.clone();
        std::thread::spawn(move || {
            let result = updates.download_and_schedule(&release).map(|_| ());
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
        let now = chrono::Local::now();
        let mut name = self
            .filename_template
            .replace("{fecha}", &now.format("%Y-%m-%d").to_string())
            .replace("{date}", &now.format("%Y-%m-%d").to_string())
            .replace("{hora}", &now.format("%H-%M-%S").to_string())
            .replace("{time}", &now.format("%H-%M-%S").to_string());
        if name.trim().is_empty() {
            name = "Grabacion".to_owned();
        }
        for invalid in ['<', '>', ':', '"', '/', '\\', '|', '?', '*'] {
            name = name.replace(invalid, "-");
        }
        format!("{}.mp4", name.trim())
    }

    /// Duración de la cuenta atrás configurada.
    fn countdown(&self) -> Duration {
        Duration::from_secs(self.countdown_seconds)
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
        // El monitor de la interfaz suelta el micrófono antes de que lo abra
        // el hilo de audio de la grabación.
        self.mic_monitor = None;
        self.markers.clear();
        // La ventana de la app no debe salir en el vídeo (y menos aún la
        // vista previa que se usa para anotar).
        set_main_window_capture_affinity(true);
        if self.capture_mode == AreaMode::Window && self.window_target.is_none() {
            self.notice = Some((
                i18n::t("Elige una ventana para grabar").to_owned(),
                Instant::now(),
            ));
            return;
        }
        let request = RecordingRequest {
            monitor_index: self.monitor_index,
            fps: self.fps,
            bitrate: self.effective_bitrate(),
            capture_audio: self.capture_audio,
            capture_microphone: self.capture_microphone,
            microphone_device: self.microphone_device.clone(),
            audio_device: self.audio_device.clone(),
            audio_gain: self.audio_gain,
            output_path: self.output_dir.join(self.next_filename()),
            region: if self.window_target.is_some() {
                None
            } else {
                self.region
            },
            window: self.window_target.clone(),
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
            noise_suppression: self.noise_suppression,
            highlight_clicks: self.highlight_clicks,
            webcam: self.webcam,
            webcam_position: self.webcam_position,
        };
        match RecordingSession::start(self.engine.as_ref(), request) {
            Ok(session) => {
                self.file_size = 0;
                self.last_size_check = Instant::now();
                self.fps_window_start = Instant::now();
                self.fps_window_frames = 0;
                self.measured_fps = 0.0;
                self.hud = Some(Arc::new(HudShared {
                    shared: session.backend(),
                    finishing: AtomicBool::new(false),
                    stop_requested: AtomicBool::new(false),
                    pause_requested: AtomicBool::new(false),
                    marker_requested: AtomicBool::new(false),
                    excluded: AtomicBool::new(false),
                    stop_label: self.shortcut.label(),
                    webcam: std::sync::Mutex::new(None),
                    moved: AtomicBool::new(false),
                    last_actual: std::sync::Mutex::new(None),
                }));
                self.phase = Phase::Recording {
                    session,
                    started: Instant::now(),
                };
            }
            Err(e) => {
                set_main_window_capture_affinity(false);
                self.phase = Phase::Failed {
                    message: format!("{e:#}"),
                }
            }
        }
    }

    /// Pausa o reanuda la grabación en curso.
    fn toggle_pause(&mut self) {
        if let Phase::Recording { session, .. } = &self.phase {
            session.toggle_pause();
        }
    }

    /// Añade un marcador en el instante actual de la grabación.
    fn add_marker(&mut self) {
        if let Phase::Recording { session, .. } = &self.phase {
            let at = session.backend().active_elapsed().as_secs_f64();
            self.markers.push(at);
            let label = fmt_time(Duration::from_secs_f64(at));
            self.notice = Some((i18n::tr_args("Marcador en {}", &[&label]), Instant::now()));
        }
    }

    fn stop_recording(&mut self) {
        if let Phase::Recording { session, .. } = std::mem::replace(&mut self.phase, Phase::Idle) {
            let backend = session.backend();
            self.last_duration = backend.active_elapsed().as_secs_f64();
            self.last_resolution = match (backend.region(), backend.window_title()) {
                (Some(region), _) => format!("{}×{}", region.width, region.height),
                (None, Some(title)) => format!("Ventana: {title}"),
                (None, None) => self
                    .monitors
                    .get(self.monitor_index)
                    .map(|monitor| format!("{}×{}", monitor.width, monitor.height))
                    .unwrap_or_else(|| "1920×1080".to_owned()),
            };
            if let Some(hud) = &self.hud {
                hud.finishing.store(true, Ordering::Relaxed);
            }
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(session.finish());
            });
            self.phase = Phase::Finalizing {
                rx,
                started: Instant::now(),
            };
            // Persiste la posición de la webcam si se movió durante la grabación.
            self.save_config();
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
        match RecordingSession::start_screenshot(self.engine.as_ref(), self.monitor_index) {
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
            .map(|(session, started)| (session.backend(), *started));
        let Some((backend, started)) = progress else {
            return;
        };

        if let Some(shot) = backend.take_screenshot() {
            let image =
                egui::ColorImage::from_rgba_unmultiplied([shot.width, shot.height], &shot.rgba);
            let texture = ctx.load_texture("captura-zona", image, egui::TextureOptions::LINEAR);
            if let Some((session, _)) = self.screenshot_session.take() {
                std::thread::spawn(move || {
                    let _ = session.finish();
                });
            }
            self.selector = Some(SelectorState::new(texture));
            self.enter_selector_fullscreen(ctx);
        } else if started.elapsed() > Duration::from_secs(4) {
            let message = backend.error().unwrap_or_else(|| {
                "No se pudo capturar la pantalla para elegir la zona".to_owned()
            });
            if let Some((session, _)) = self.screenshot_session.take() {
                std::thread::spawn(move || {
                    let _ = session.finish();
                });
            }
            set_main_window_capture_affinity(false);
            self.phase = Phase::Failed { message };
        }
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
                || self.capturing_pause_shortcut
                || self.capturing_marker_shortcut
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
            if self
                .pause_hotkey
                .as_ref()
                .is_some_and(|hotkey| hotkey.id() == event.id)
            {
                self.toggle_pause();
                continue;
            }
            if self
                .marker_hotkey
                .as_ref()
                .is_some_and(|hotkey| hotkey.id() == event.id)
            {
                self.add_marker();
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

    fn apply(&mut self, action: Option<Action>, ctx: &egui::Context) {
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
            Some(Action::TogglePause) => self.toggle_pause(),
            Some(Action::Marker) => self.add_marker(),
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
            Some(Action::OpenSettingsTab(tab)) => {
                self.settings_open = true;
                self.settings_tab = tab;
            }
            Some(Action::OpenAbout) => self.about_open = true,
            Some(Action::Edit(path)) => self.open_editor(&path),
            Some(Action::CheckUpdates) => {
                self.settings_open = true;
                self.settings_tab = SettingsTab::Actualizaciones;
                self.check_updates();
            }
            Some(Action::OpenLog) => self.diagnostics.open_log(),
            Some(Action::OpenDownloads) => {
                let _ = std::process::Command::new("explorer")
                    .arg("https://github.com/blackl1ght98/grabador-pro/releases/latest")
                    .spawn();
            }
            Some(Action::ToggleTheme) => {
                self.light_theme = !self.light_theme;
                theme::set_light(self.light_theme);
                theme::apply(ctx);
                self.save_config();
            }
            Some(Action::SetLanguage(language)) => {
                self.language = language;
                i18n::set(language);
                self.save_config();
            }
            Some(Action::Quit) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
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
                if !is_video {
                    continue;
                }
                let Ok(metadata) = entry.metadata() else {
                    continue;
                };
                let Ok(modified) = metadata.modified() else {
                    continue;
                };
                let stem = path
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default()
                    .to_owned();
                let (metadata_path, thumbnail_path) = metadata_paths(&path);
                // Compatibilidad con versiones que lo guardaban junto al vídeo.
                let metadata_file = if metadata_path.exists() {
                    metadata_path
                } else {
                    path.with_file_name(format!("{stem}.grabador.json"))
                };
                let thumbnail_file = if thumbnail_path.exists() {
                    thumbnail_path
                } else {
                    path.with_file_name(format!("{stem}.mini.png"))
                };
                let info: Option<serde_json::Value> = std::fs::read_to_string(&metadata_file)
                    .ok()
                    .and_then(|text| serde_json::from_str(&text).ok());
                // Grabaciones propias: las antiguas por nombre, las nuevas
                // por su archivo de metadatos (la plantilla puede cambiar).
                if !stem.starts_with("Grabacion") && info.is_none() {
                    continue;
                }
                items.push(RecordingInfo {
                    path,
                    size: metadata.len(),
                    modified,
                    duration: info
                        .as_ref()
                        .and_then(|value| value.get("duracion"))
                        .and_then(|value| value.as_f64()),
                    resolution: info
                        .as_ref()
                        .and_then(|value| value.get("resolucion"))
                        .and_then(|value| value.as_str())
                        .map(str::to_owned),
                    thumbnail: thumbnail_file.exists().then_some(thumbnail_file),
                    markers: info
                        .as_ref()
                        .and_then(|value| value.get("marcadores"))
                        .and_then(|value| value.as_array())
                        .map(|list| list.iter().filter_map(|value| value.as_f64()).collect())
                        .unwrap_or_default(),
                });
            }
        }
        items.sort_by_key(|item| std::cmp::Reverse(item.modified));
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
                Ok(path) => {
                    let name = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    i18n::tr_args("Captura guardada: {}", &[&name])
                }
                Err(error) => i18n::tr_args("No se pudo guardar la captura: {}", &[error.as_str()]),
            };
            self.notice = Some((message, Instant::now()));
        }
    }

    fn save_window_geometry(&mut self, ctx: &egui::Context) {
        if self.window_geometry_saved.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.window_geometry_saved = Instant::now();
        // La posición es la del rectángulo exterior, pero el tamaño debe ser
        // el interior (cliente): si se guarda el exterior, la ventana crece
        // en cada arranque al aplicarlo como tamaño interior.
        let outer = ctx.input(|input| input.viewport().outer_rect);
        let inner = ctx.input(|input| input.viewport().inner_rect);
        let (Some(outer), Some(inner)) = (outer, inner) else {
            return;
        };
        let position = [outer.min.x, outer.min.y];
        let size = [inner.width(), inner.height()];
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
                if started.elapsed() >= self.countdown() {
                    begin = true;
                }
            }
            Phase::Recording { session, started } => {
                let backend = session.backend();
                if self.webcam
                    && let Some(frame) = backend.webcam_frame()
                {
                    upload_webcam_preview(&mut self.webcam_texture, ctx, &frame);
                }
                // La posición puede cambiarse arrastrando en el HUD.
                if self.webcam {
                    self.webcam_position = backend.webcam_position();
                    if let Some(hud) = &self.hud {
                        *hud.webcam.lock().unwrap() =
                            self.webcam_texture.as_ref().map(|texture| texture.id());
                    }
                }

                // Si la captura murió por su cuenta (error o cierre), cerramos
                // la sesión en vez de dejar la interfaz esperando.
                if started.elapsed() > Duration::from_secs(1) && !backend.is_alive() {
                    auto_stop = true;
                }

                if let Some(frame) = backend.take_preview() {
                    pull_preview(&mut self.preview_texture, ctx, &frame);
                    self.last_preview = Some(frame);
                }
                self.level_smooth = self.level_smooth.max(backend.level());

                if self.fps_window_start.elapsed() >= Duration::from_millis(500) {
                    let frames = backend.video_frames();
                    let dt = self.fps_window_start.elapsed().as_secs_f64().max(0.001);
                    self.measured_fps =
                        (frames.saturating_sub(self.fps_window_frames)) as f32 / dt as f32;
                    self.fps_window_start = Instant::now();
                    self.fps_window_frames = frames;
                }

                if self.last_size_check.elapsed() >= Duration::from_millis(500) {
                    self.last_size_check = Instant::now();
                    self.file_size = backend.temp_size();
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
            set_main_window_capture_affinity(false);
            self.phase = match result {
                Ok((path, warning)) => {
                    self.save_recording_metadata(&path);
                    Phase::Saved { path, warning }
                }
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

        self.update_tray();

        // El medidor del micrófono solo vive mientras se configura el audio.
        let busy = matches!(
            self.phase,
            Phase::Countdown { .. } | Phase::Recording { .. } | Phase::Finalizing { .. }
        );
        if self.mic_monitor.is_some()
            && (!self.settings_open || self.settings_tab != SettingsTab::Audio || busy)
        {
            self.mic_monitor = None;
        }

        // Los auriculares Bluetooth aparecen y desaparecen: refresca la lista
        // mientras la pestaña de Audio está abierta.
        if self.settings_open
            && self.settings_tab == SettingsTab::Audio
            && self.audio_devices_refresh.elapsed() > Duration::from_secs(3)
        {
            self.audio_devices_refresh = Instant::now();
            self.audio_devices = self.audio_catalog.render_devices();
            self.microphone_devices = self.audio_catalog.capture_devices();
        }
    }

    /// Oculta la ventana en la bandeja al minimizar, si está activado.
    fn update_tray(&mut self) {
        if !self.minimize_to_tray {
            return;
        }
        let Some(hwnd) = main_window_hwnd() else {
            return;
        };
        let iconic = unsafe { IsIconic(hwnd) } != 0;
        if self.hidden_to_tray {
            // Restaurada desde el menú de la bandeja.
            if !iconic {
                self.hidden_to_tray = false;
            }
            return;
        }
        let busy = matches!(
            self.phase,
            Phase::Countdown { .. } | Phase::Recording { .. } | Phase::Finalizing { .. }
        ) || self.selector.is_some()
            || self.screenshot_session.is_some();
        if iconic && !busy {
            unsafe { ShowWindow(hwnd, SW_HIDE) };
            self.hidden_to_tray = true;
        }
    }

    /// Guarda miniatura y metadatos en la carpeta de datos de la app (no
    /// junto al vídeo, para no ensuciar la carpeta de grabaciones).
    fn save_recording_metadata(&self, path: &Path) {
        let (metadata_path, thumbnail_path) = metadata_paths(path);
        if let Some(directory) = metadata_path.parent() {
            let _ = std::fs::create_dir_all(directory);
        }
        let metadata = serde_json::json!({
            "duracion": self.last_duration,
            "resolucion": self.last_resolution,
            "microfono": self.capture_microphone,
            "audio": self.capture_audio,
            "marcadores": self.markers,
        });
        if let Ok(text) = serde_json::to_string_pretty(&metadata) {
            let _ = std::fs::write(metadata_path, text);
        }
        if let Some(preview) = &self.last_preview {
            let _ = image::save_buffer(
                thumbnail_path,
                &preview.rgba,
                preview.width as u32,
                preview.height as u32,
                image::ColorType::Rgba8,
            );
        }
    }

    /// Abre una carpeta concreta en el explorador.
    fn reveal(&self, path: &Path) {
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    }

    fn sync_title(&mut self, ctx: &egui::Context) {
        let title: String = if self.screenshot_session.is_some() || self.selector.is_some() {
            let stage = match self.selector.as_ref().map(|selector| selector.stage) {
                Some(OverlayStage::Countdown { .. }) => i18n::t("Cuenta atrás"),
                _ => i18n::t("Seleccionando zona"),
            };
            format!("Grabador Pro · {stage}")
        } else {
            match &self.phase {
                Phase::Idle => "Grabador Pro".to_owned(),
                Phase::Countdown { .. } => {
                    format!("Grabador Pro · {}", i18n::t("Cuenta atrás"))
                }
                Phase::Recording { .. } => format!("Grabador Pro · {}", i18n::t("Grabando")),
                Phase::Finalizing { .. } => format!("Grabador Pro · {}", i18n::t("Procesando")),
                Phase::Saved { .. } => format!("Grabador Pro · {}", i18n::t("Guardado")),
                Phase::Failed { .. } => format!("Grabador Pro · {}", i18n::t("Error")),
            }
        };
        if self.last_title != title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Captura de nuevas combinaciones de atajos.
        for target in [
            ShortcutTarget::Main,
            ShortcutTarget::Screenshot,
            ShortcutTarget::Pause,
            ShortcutTarget::Marker,
        ] {
            let active = match target {
                ShortcutTarget::Main => self.capturing_shortcut,
                ShortcutTarget::Screenshot => self.capturing_screenshot_shortcut,
                ShortcutTarget::Pause => self.capturing_pause_shortcut,
                ShortcutTarget::Marker => self.capturing_marker_shortcut,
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
                    match target {
                        ShortcutTarget::Main => self.capturing_shortcut = false,
                        ShortcutTarget::Screenshot => self.capturing_screenshot_shortcut = false,
                        ShortcutTarget::Pause => self.capturing_pause_shortcut = false,
                        ShortcutTarget::Marker => self.capturing_marker_shortcut = false,
                    }
                    self.register_shortcut();
                } else if let Some(shortcut) = Shortcut::from_egui(key, modifiers) {
                    match target {
                        ShortcutTarget::Main => {
                            self.shortcut = shortcut;
                            self.capturing_shortcut = false;
                        }
                        ShortcutTarget::Screenshot => {
                            self.screenshot_shortcut = shortcut;
                            self.capturing_screenshot_shortcut = false;
                        }
                        ShortcutTarget::Pause => {
                            self.pause_shortcut = shortcut;
                            self.capturing_pause_shortcut = false;
                        }
                        ShortcutTarget::Marker => {
                            self.marker_shortcut = shortcut;
                            self.capturing_marker_shortcut = false;
                        }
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
                    .fill(theme::ink())
                    .inner_margin(egui::Margin::symmetric(26.0, 16.0)),
            )
            .show(ctx, |ui| self.header(ui, &mut action));

        egui::TopBottomPanel::bottom("pie")
            .frame(
                egui::Frame::none()
                    .fill(theme::ink())
                    .inner_margin(egui::Margin::symmetric(26.0, 12.0)),
            )
            .show(ctx, |ui| self.footer(ui, &mut action));

        if self.settings_open {
            let mut open = true;
            egui::Window::new(i18n::t("Ajustes"))
                // Identificador fijo: si dependiera del título, cambiar de
                // idioma crearía otra ventana y la recolocaría.
                .id(egui::Id::new("ventana-ajustes"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .fixed_size(egui::vec2(760.0, 520.0))
                .frame(
                    egui::Frame::none()
                        .fill(theme::panel())
                        .rounding(Rounding::same(14.0))
                        .stroke(Stroke::new(1.0_f32, theme::line()))
                        .inner_margin(egui::Margin::same(20.0)),
                )
                .show(ctx, |ui| self.settings_window(ui));
            if !open {
                self.settings_open = false;
            }
        }
        self.about_window(ctx);
        self.editor_window(ctx);

        egui::TopBottomPanel::bottom("transporte")
            .frame(
                egui::Frame::none()
                    .fill(theme::ink())
                    .inner_margin(egui::Margin {
                        left: 26.0,
                        right: 18.0,
                        top: 2.0,
                        bottom: 14.0,
                    }),
            )
            .show(ctx, |ui| self.transport(ui, &mut action));

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(theme::ink())
                    .inner_margin(egui::Margin {
                        left: 26.0,
                        right: 18.0,
                        top: 8.0,
                        bottom: 8.0,
                    }),
            )
            .show(ctx, |ui| {
                // El transporte queda anclado abajo; la vista previa ocupa el
                // resto descontando la altura real del panel de captura del
                // fotograma anterior.
                let reserve = self.capture_height + 24.0;
                let max_height = (ui.available_height() - reserve).max(180.0);
                let width = ui.available_width();
                let preview_height = (width * 9.0 / 16.0).clamp(180.0, max_height);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.recovery_banner(ui);
                        self.preview(ui, preview_height);
                        ui.add_space(12.0);
                        self.capture_height = self.capture_panel(ui, &mut action);
                    });
            });

        self.apply(action, ctx);
        self.show_recording_hud(ctx);
    }
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) -> f32 {
    let response = egui::Frame::none()
        .fill(theme::card())
        .rounding(Rounding::same(14.0))
        .stroke(Stroke::new(1.0_f32, theme::line()))
        .inner_margin(egui::Margin::same(16.0))
        .show(ui, add);
    ui.add_space(12.0);
    response.response.rect.height() + 12.0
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
pub(crate) fn main_window_hwnd() -> Option<HWND> {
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

/// Grabaciones interrumpidas: el encoder escribe en `<nombre>.grabando.mp4`
/// y solo se renombra al terminar.
fn find_recoverable(directory: &Path) -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Ok(entries) = std::fs::read_dir(directory) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".grabando.mp4"))
            {
                list.push(path);
            }
        }
    }
    list.sort();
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

/// Convierte «x,y» en una posición normalizada válida.
fn parse_webcam_position(text: &str) -> (f32, f32) {
    let parts: Vec<f32> = text
        .split(',')
        .filter_map(|part| part.trim().parse().ok())
        .collect();
    match parts.as_slice() {
        [x, y] => (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)),
        _ => (1.0, 1.0),
    }
}

/// Clave estable por vídeo para su miniatura y metadatos en la caché.
fn metadata_key(path: &Path) -> String {
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("grabacion");
    let mut hash = 1469598103934665603u64;
    for byte in path.to_string_lossy().to_lowercase().bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(1099511628211);
    }
    format!("{stem}-{hash:016x}")
}

/// Rutas de la miniatura y los metadatos de un vídeo (en la carpeta de datos).
fn metadata_paths(path: &Path) -> (PathBuf, PathBuf) {
    let directory = crate::platform::config_store::data_dir().join("historial");
    let key = metadata_key(path);
    (
        directory.join(format!("{key}.json")),
        directory.join(format!("{key}.png")),
    )
}
