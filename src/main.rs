#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Grabador Pro: grabador de pantalla con audio del sistema para Windows.

mod app;
mod audio;
mod config;
mod recorder;
mod theme;
mod updater;
mod widgets;

use std::{path::PathBuf, time::Duration};

use eframe::egui;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--selftest") {
        selftest();
        return Ok(());
    }

    if args.iter().any(|a| a == "--check-updates") {
        match updater::check_latest() {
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
        match updater::check_latest() {
            Ok(Some(release)) => match updater::download_and_schedule(&release) {
                Ok(script) => println!("ACTUALIZADOR_PREPARADO={}", script.display()),
                Err(error) => println!("ERROR: {error}"),
            },
            Ok(None) => println!("Sin actualizaciones que instalar."),
            Err(error) => println!("ERROR: {error}"),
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
                (parts.len() == 4).then(|| recorder::Region {
                    x: parts[0],
                    y: parts[1],
                    width: parts[2],
                    height: parts[3],
                })
            });
        headless_record(seconds, output, region);
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 780.0])
            .with_min_inner_size([1000.0, 680.0])
            .with_title("Grabador Pro")
            .with_icon(egui::IconData {
                rgba: include_bytes!("../assets/icon.rgba").to_vec(),
                width: 64,
                height: 64,
            }),
        ..Default::default()
    };
    eframe::run_native(
        "Grabador Pro",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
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
    match audio::probe() {
        Ok(info) => println!("Audio: {info}"),
        Err(e) => println!("Audio: ERROR {e:#}"),
    }
    println!("Nota: el encoder MP4 (H.264 + AAC) va integrado; no se necesita FFmpeg.");
}

/// Grabación de prueba sin interfaz, útil para verificar el pipeline.
fn headless_record(seconds: u64, output: PathBuf, region: Option<recorder::Region>) {
    let config = recorder::RecorderConfig {
        monitor_index: 0,
        fps: 60,
        bitrate: 14_000_000,
        capture_audio: true,
        output_path: output,
        region,
        screenshot_mode: false,
    };
    match recorder::Recorder::start(config) {
        Ok(recorder) => {
            std::thread::sleep(Duration::from_secs(seconds));
            match recorder.wait() {
                Ok((path, warning)) => {
                    println!("OK {}", path.display());
                    if let Some(warning) = warning {
                        println!("ADVERTENCIA: {warning}");
                    }
                }
                Err(e) => println!("ERROR {e:#}"),
            }
        }
        Err(e) => println!("ERROR {e:#}"),
    }
}
