#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Grabador Pro: grabador de pantalla con audio del sistema para Windows.

mod application;
mod domain;
mod platform;
mod ui;

use std::{path::PathBuf, time::Duration};

use eframe::egui;

fn main() -> eframe::Result {
    platform::diagnostics::init();
    platform::diagnostics::write(format!(
        "Grabador Pro {} · inicio · args={:?}",
        env!("CARGO_PKG_VERSION"),
        std::env::args().skip(1).collect::<Vec<_>>()
    ));
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        platform::diagnostics::write(format!("PÁNICO: {info}"));
        default_hook(info);
    }));
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--selftest") {
        selftest();
        return Ok(());
    }

    if args.iter().any(|a| a == "--check-updates") {
        match platform::updater::check_latest() {
            Ok(Some(release)) => println!(
                "ACTUALIZACIÓN DISPONIBLE: {} ({}) -> {} [misma_versión={}]",
                release.version, release.tag, release.exe_url, release.same_version
            ),
            Ok(None) => println!("Sin actualizaciones: ya tienes la última versión publicada."),
            Err(error) => println!("ERROR: {error}"),
        }
        return Ok(());
    }

    if args.iter().any(|a| a == "--install-update-test") {
        match platform::updater::check_latest() {
            Ok(Some(release)) => match platform::updater::download_and_schedule(&release) {
                Ok(script) => println!("ACTUALIZADOR_PREPARADO={}", script.display()),
                Err(error) => println!("ERROR: {error}"),
            },
            Ok(None) => println!("Sin actualizaciones que instalar."),
            Err(error) => println!("ERROR: {error}"),
        }
        return Ok(());
    }

    if let Some(position) = args.iter().position(|a| a == "--media-info") {
        let path = args
            .get(position + 1)
            .map(PathBuf::from)
            .unwrap_or_default();
        match platform::media::VideoDecoder::open(&path) {
            Ok(mut decoder) => {
                println!("Info: {:?}", decoder.info);
                for _ in 0..10 {
                    match decoder.next_sample() {
                        Ok(platform::media::Sample::Video(frame)) => {
                            println!(
                                "Fotograma: {:?} · {} bytes RGBA",
                                frame.timestamp,
                                frame.to_rgba().len()
                            );
                            let png = path.with_extension("frame.png");
                            let _ = image::save_buffer(
                                &png,
                                &frame.to_rgba(),
                                decoder.info.width,
                                decoder.info.height,
                                image::ColorType::Rgba8,
                            );
                            println!("PNG: {}", png.display());
                            match decoder.seek(std::time::Duration::from_secs(1)) {
                                Ok(()) => loop {
                                    match decoder.next_sample() {
                                        Ok(platform::media::Sample::Video(frame)) => {
                                            println!(
                                                "Tras buscar 1 s: fotograma en {:?}",
                                                frame.timestamp
                                            );
                                            break;
                                        }
                                        Ok(platform::media::Sample::Audio { .. }) => continue,
                                        _ => {
                                            println!("Sin fotograma tras buscar");
                                            break;
                                        }
                                    }
                                },
                                Err(error) => println!("ERROR al buscar: {error}"),
                            }
                            break;
                        }
                        Ok(platform::media::Sample::Audio { timestamp, bytes }) => {
                            println!("Audio: {timestamp:?} · {} bytes", bytes.len());
                        }
                        Ok(platform::media::Sample::End) => {
                            println!("Fin del video");
                            break;
                        }
                        Err(error) => {
                            println!("ERROR: {error}");
                            break;
                        }
                    }
                }
            }
            Err(error) => println!("ERROR: {error}"),
        }
        return Ok(());
    }

    if let Some(position) = args.iter().position(|a| a == "--export-test") {
        let input = args
            .get(position + 1)
            .map(PathBuf::from)
            .unwrap_or_default();
        let output = args
            .get(position + 2)
            .map(PathBuf::from)
            .unwrap_or_else(|| input.with_file_name("edicion.mp4"));
        let cut = args
            .iter()
            .position(|a| a == "--cut")
            .and_then(|i| args.get(i + 1))
            .and_then(|value| {
                let parts: Vec<f64> = value
                    .split(',')
                    .filter_map(|part| part.trim().parse().ok())
                    .collect();
                (parts.len() == 2).then(|| domain::edit::Cut {
                    start: parts[0],
                    end: parts[1],
                })
            });
        let progress = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        match platform::media::export(platform::media::ExportOptions {
            input,
            output,
            start: 0.0,
            end: 600.0,
            cuts: cut.into_iter().collect(),
            progress,
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            bitrate: 14_000_000,
        }) {
            Ok(path) => println!("OK {}", path.display()),
            Err(error) => println!("ERROR {error:#}"),
        }
        return Ok(());
    }

    if let Some(position) = args.iter().position(|a| a == "--audio-test") {
        let path = args
            .get(position + 1)
            .map(PathBuf::from)
            .unwrap_or_default();
        match (
            platform::media::AudioOutput::open(),
            platform::media::VideoDecoder::open_audio(&path),
        ) {
            (Ok(output), Ok(mut decoder)) => {
                let mut written = 0usize;
                let mut errors = 0;
                for _ in 0..10 {
                    match decoder.next_audio() {
                        Ok(Some((_, bytes))) => match output.write(&bytes) {
                            Ok(()) => written += bytes.len(),
                            Err(_) => errors += 1,
                        },
                        Ok(None) => break,
                        Err(_) => {
                            errors += 1;
                            break;
                        }
                    }
                }
                println!("Audio escrito: {written} bytes · errores: {errors}");
            }
            (Err(error), _) => println!("ERROR salida: {error:#}"),
            (_, Err(error)) => println!("ERROR entrada: {error:#}"),
        }
        return Ok(());
    }

    if args.iter().any(|a| a == "--camera-test") {
        let cameras = platform::camera::list_cameras();
        println!("Cámaras detectadas ({}):", cameras.len());
        for camera in &cameras {
            println!("  - {camera}");
        }
        match platform::camera::probe() {
            Ok(message) => println!("{message}"),
            Err(error) => println!("ERROR: {error:#}"),
        }
        return Ok(());
    }

    if args.iter().any(|a| a == "--list-windows") {
        for entry in platform::window_catalog::list() {
            println!("{}", entry.title);
        }
        return Ok(());
    }

    if let Some(position) = args.iter().position(|a| a == "--record-seconds") {
        let seconds = args
            .get(position + 1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(3);
        let output = args
            .iter()
            .position(|a| a == "--out")
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("prueba.mp4"));
        let region = args
            .iter()
            .position(|a| a == "--region")
            .and_then(|i| args.get(i + 1))
            .and_then(|s| {
                let parts: Vec<u32> = s.split(',').filter_map(|p| p.trim().parse().ok()).collect();
                (parts.len() == 4).then(|| domain::capture::Region {
                    x: parts[0],
                    y: parts[1],
                    width: parts[2],
                    height: parts[3],
                })
            });
        let audio_device = args
            .iter()
            .position(|a| a == "--audio-device")
            .and_then(|i| args.get(i + 1))
            .cloned();
        let audio_gain = args
            .iter()
            .position(|a| a == "--gain")
            .and_then(|i| args.get(i + 1))
            .and_then(|value| value.parse().ok())
            .unwrap_or(1.0);
        let max_megabytes = args
            .iter()
            .position(|a| a == "--max-mb")
            .and_then(|i| args.get(i + 1))
            .and_then(|value| value.parse().ok());
        let window = args
            .iter()
            .position(|a| a == "--window")
            .and_then(|i| args.get(i + 1))
            .and_then(|title| {
                windows_capture::window::Window::from_contains_name(title)
                    .ok()
                    .map(|window| domain::capture::WindowTarget {
                        hwnd: window.as_raw_hwnd() as isize,
                        title: window.title().unwrap_or_else(|_| title.clone()),
                    })
            });
        let pause_seconds = args
            .iter()
            .position(|a| a == "--pause-seconds")
            .and_then(|i| args.get(i + 1))
            .and_then(|value| value.parse::<u64>().ok());
        let capture_microphone = args.iter().any(|a| a == "--mic");
        let highlight_clicks = args.iter().any(|a| a == "--highlight-clicks");
        let webcam = args.iter().any(|a| a == "--webcam");
        headless_record(
            seconds,
            output,
            region,
            audio_device,
            audio_gain,
            max_megabytes,
            window,
            pause_seconds,
            capture_microphone,
            highlight_clicks,
            webcam,
        );
        return Ok(());
    }

    let initial_editor = args
        .iter()
        .position(|a| a == "--editor")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);
    let saved = platform::config_store::load();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(saved.window_size.unwrap_or([1180.0, 780.0]))
        .with_min_inner_size([1000.0, 680.0])
        .with_title("Grabador Pro")
        .with_icon(egui::IconData {
            rgba: include_bytes!("../assets/icon.rgba").to_vec(),
            width: 64,
            height: 64,
        });
    if let Some(position) = saved.window_pos {
        viewport = viewport.with_position(position);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    // Composición: la UI recibe los adaptadores concretos como trait objects.
    let services = ui::app::Services {
        engine: Box::new(platform::recorder::WindowsRecordingEngine),
        config: Box::new(platform::config_store::FileConfigRepository),
        windows: Box::new(platform::window_catalog::WindowsWindowCatalog),
        monitors: Box::new(platform::recorder::WindowsMonitors),
        audio: Box::new(platform::audio::WasapiAudioDevices),
        updates: std::sync::Arc::new(platform::updater::GitHubUpdater),
        screenshots: std::sync::Arc::new(platform::screenshot::PngScreenshotService),
        tray: Box::new(platform::tray::SystemTray),
        autostart: Box::new(platform::autostart::RegistryAutostart),
        diagnostics: Box::new(platform::diagnostics::FileDiagnostics),
        mic_level: Box::new(platform::audio::WasapiAudioDevices),
        cameras: Box::new(platform::camera::SystemCameras),
    };
    eframe::run_native(
        "Grabador Pro",
        options,
        Box::new(move |cc| Ok(Box::new(ui::app::App::new(cc, services, initial_editor)))),
    )
}

/// Diagnóstico sin interfaz: pantallas disponibles y loopback de audio.
fn selftest() {
    println!("== Grabador Pro · autodiagnóstico ==");
    match windows_capture::monitor::Monitor::enumerate() {
        Ok(monitors) => {
            for (index, monitor) in monitors.iter().enumerate() {
                println!(
                    "Pantalla {index}: {} · {}×{} · {} Hz",
                    monitor.name().unwrap_or_else(|_| "sin nombre".into()),
                    monitor.width().unwrap_or(0),
                    monitor.height().unwrap_or(0),
                    monitor.refresh_rate().unwrap_or(0),
                );
            }
        }
        Err(e) => println!("Pantallas: ERROR {e}"),
    }
    match platform::audio::probe() {
        Ok(info) => println!("Audio: {info}"),
        Err(e) => println!("Audio: ERROR {e:#}"),
    }
    let devices = platform::audio::list_render_devices();
    let cameras = platform::camera::list_cameras();
    println!("Cámaras de video ({}):", cameras.len());
    for camera in cameras {
        println!("  - {camera}");
    }
    println!("Dispositivos de salida ({}):", devices.len());
    for device in devices {
        println!("  - {device}");
    }
    println!("Nota: el encoder MP4 (H.264 + AAC) va integrado; no se necesita FFmpeg.");
}

/// Grabación de prueba sin interfaz, útil para verificar el pipeline.
#[allow(clippy::too_many_arguments)]
fn headless_record(
    seconds: u64,
    output: PathBuf,
    region: Option<domain::capture::Region>,
    audio_device: Option<String>,
    audio_gain: f32,
    max_megabytes: Option<u32>,
    window: Option<domain::capture::WindowTarget>,
    pause_seconds: Option<u64>,
    capture_microphone: bool,
    highlight_clicks: bool,
    webcam: bool,
) {
    let config = platform::recorder::RecorderConfig {
        monitor_index: 0,
        fps: 60,
        bitrate: 14_000_000,
        capture_audio: true,
        output_path: output,
        region,
        window,
        screenshot_mode: false,
        max_duration: Some(Duration::from_secs(
            seconds + pause_seconds.unwrap_or(0) + 1,
        )),
        max_bytes: max_megabytes
            .map(|mb| mb as u64 * 1_000_000)
            .or(Some(500_000_000)),
        audio_device,
        audio_gain,
        capture_microphone,
        microphone_device: None,
        highlight_clicks,
        webcam,
        webcam_position: (1.0, 1.0),
        noise_suppression: false,
    };
    match platform::recorder::Recorder::start(config) {
        Ok(recorder) => {
            let shared = recorder.shared().clone();
            // Prueba de movimiento del PiP (posición animada) sin interfaz.
            if std::env::var("GRABADOR_TEST_PAN").is_ok() {
                let shared_pan = shared.clone();
                std::thread::spawn(move || {
                    for step in 0..90 {
                        let t = step as f32 / 89.0;
                        *shared_pan.webcam_position.lock().unwrap() = (t, t);
                        shared_pan
                            .webcam_dirty
                            .store(true, std::sync::atomic::Ordering::Relaxed);
                        std::thread::sleep(Duration::from_millis(33));
                    }
                });
            }
            if let Some(pause) = pause_seconds {
                std::thread::sleep(Duration::from_secs(1));
                shared.request_pause();
                std::thread::sleep(Duration::from_secs(pause));
                shared.request_resume();
                std::thread::sleep(Duration::from_secs(seconds.saturating_sub(1)));
            } else {
                std::thread::sleep(Duration::from_secs(seconds));
            }
            match recorder.wait() {
                Ok((path, warning)) => {
                    println!("OK {}", path.display());
                    println!(
                        "Fotogramas de video: {} · duración activa: {:.1} s · clics: {} · pintados: {}",
                        shared
                            .video_frames
                            .load(std::sync::atomic::Ordering::Relaxed),
                        shared.active_elapsed().as_secs_f64(),
                        shared.clicks.lock().unwrap().len(),
                        shared
                            .painted_clicks
                            .load(std::sync::atomic::Ordering::Relaxed)
                    );
                    if let Some(warning) = warning {
                        println!("ADVERTENCIA: {warning}");
                    }
                    println!(
                        "Origen de captura: {:?} · posiciones de clics: {:?}",
                        shared.capture_origin,
                        shared
                            .clicks
                            .lock()
                            .unwrap()
                            .iter()
                            .map(|(_, position)| *position)
                            .collect::<Vec<_>>()
                    );
                }
                Err(e) => println!("ERROR {e:#}"),
            }
        }
        Err(e) => println!("ERROR {e:#}"),
    }
}
