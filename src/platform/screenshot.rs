//! Captura instantánea de pantalla a PNG, sin vídeo ni audio.

use std::{
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow};
use image::save_buffer;

use crate::platform::recorder::{Recorder, RecorderConfig};

/// Captura el monitor indicado y guarda un PNG en `output_dir`.
///
/// Se ejecuta en su propio hilo: usa la misma sesión ligera que el selector
/// de zona (una sola imagen, sin encoder).
pub fn capture(monitor_index: usize, output_dir: &Path) -> Result<PathBuf> {
    let filename = format!(
        "Captura {}.png",
        chrono::Local::now().format("%Y-%m-%d %H-%M-%S")
    );
    let output = output_dir.join(filename);

    let config = RecorderConfig {
        monitor_index,
        fps: 30,
        bitrate: 0,
        capture_audio: false,
        output_path: output.clone(),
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
        webcam: false,
        webcam_position: (1.0, 1.0),
    };

    let session = Recorder::start(config)?;
    let shared = session.shared().clone();
    let deadline = Instant::now() + Duration::from_secs(5);
    let frame = loop {
        if let Some(frame) = shared.screenshot.lock().unwrap().take() {
            break Some(frame);
        }
        if Instant::now() >= deadline {
            break None;
        }
        thread::sleep(Duration::from_millis(20));
    };
    let _ = session.wait();

    let frame = frame.ok_or_else(|| anyhow!("No se pudo capturar la pantalla"))?;
    save_buffer(
        &output,
        &frame.rgba,
        frame.width as u32,
        frame.height as u32,
        image::ColorType::Rgba8,
    )?;
    Ok(output)
}

/// Adaptador PNG al puerto de capturas de la UI.
pub struct PngScreenshotService;

impl crate::application::ports::ScreenshotService for PngScreenshotService {
    fn capture(&self, monitor_index: usize, output_dir: &Path) -> Result<PathBuf> {
        capture(monitor_index, output_dir)
    }
}
