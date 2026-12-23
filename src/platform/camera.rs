//! Captura de la webcam para superponerla en la grabación (PiP).
//!
//! Abre la primera cámara de vídeo con Media Foundation y mantiene el último
//! fotograma en memoria; el hilo de captura de pantalla lo compone al vuelo.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

use anyhow::{Result, anyhow};

use crate::platform::diagnostics::diag;
use windows::{
    Win32::{
        Media::MediaFoundation::{
            IMFActivate, IMFAttributes, IMFMediaSource, IMFSample, IMFSourceReader,
            MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE,
            MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
            MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM, MF_VERSION,
            MFCreateAttributes, MFCreateMediaType, MFCreateSourceReaderFromMediaSource,
            MFEnumDeviceSources, MFMediaType_Video, MFStartup, MFVideoFormat_RGB32,
        },
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree},
    },
    core::Interface,
};

/// Cámara abierta mientras dura la grabación.
pub struct CameraCapture {
    frame: Arc<Mutex<Option<crate::domain::webcam::WebcamFrame>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl CameraCapture {
    /// Abre la primera webcam disponible. Si no hay ninguna, devuelve error
    /// (la grabación continúa sin cámara).
    pub fn start() -> Result<Self> {
        let frame = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let frame_thread = frame.clone();
        let stop_thread = stop.clone();
        let thread = thread::Builder::new()
            .name("grabador-webcam".into())
            .spawn(move || camera_loop(frame_thread, stop_thread))
            .map_err(|error| anyhow!("No se pudo iniciar la cámara: {error}"))?;
        Ok(Self {
            frame,
            stop,
            thread: Some(thread),
        })
    }

    /// Último fotograma recibido.
    pub fn latest(&self) -> Option<crate::domain::webcam::WebcamFrame> {
        self.frame.lock().unwrap().clone()
    }

    /// Referencia compartida al último fotograma, para el hilo de captura.
    pub fn shared(&self) -> Arc<Mutex<Option<crate::domain::webcam::WebcamFrame>>> {
        self.frame.clone()
    }
}

impl Drop for CameraCapture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn camera_loop(
    frame: Arc<Mutex<Option<crate::domain::webcam::WebcamFrame>>>,
    stop: Arc<AtomicBool>,
) {
    let (reader, width, height, stride) = match open_camera() {
        Ok(parts) => parts,
        Err(error) => {
            diag!("Webcam no disponible: {error:#}");
            return;
        }
    };
    let mut raw: Vec<u8> = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        match read_frame(&reader, width, height, stride, &mut raw) {
            Ok(Some(bgra)) if !bgra.is_empty() => {
                *frame.lock().unwrap() = Some(crate::domain::webcam::WebcamFrame {
                    width,
                    height,
                    bgra,
                });
            }
            Ok(None) => break,
            Ok(Some(_)) => continue,
            Err(_) => {
                thread::sleep(std::time::Duration::from_millis(200));
            }
        }
    }
}

/// Abre la primera cámara en RGB32 y la configura.
fn open_camera() -> Result<(IMFSourceReader, u32, u32, i32)> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = MFStartup(MF_VERSION, 0);

        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 1)?;
        let attributes = attributes.unwrap();
        attributes.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?;

        let mut devices: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        MFEnumDeviceSources(&attributes, &mut devices, &mut count)
            .map_err(|error| anyhow!("No se pudieron enumerar las cámaras: {error}"))?;
        if count == 0 {
            return Err(anyhow!("No hay ninguna webcam conectada"));
        }
        let list = std::slice::from_raw_parts(devices, count as usize);
        let device = list[0].clone().ok_or_else(|| anyhow!("Cámara no válida"))?;
        CoTaskMemFree(Some(devices as *const _ as *const std::ffi::c_void));

        let source: IMFMediaSource = device
            .ActivateObject()
            .map_err(|error| anyhow!("No se pudo abrir la cámara: {error}"))?;
        // Habilita la conversión al formato RGB32 que se pide después.
        let mut reader_attributes: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut reader_attributes, 1)?;
        let reader_attributes = reader_attributes.unwrap();
        reader_attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromMediaSource(&source, &reader_attributes)
            .map_err(|error| anyhow!("No se pudo leer la cámara: {error}"))?;

        let media_type = MFCreateMediaType()?;
        media_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        media_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        reader.SetCurrentMediaType(
            MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
            None,
            &media_type,
        )?;
        let current = reader.GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)?;
        let size = current.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let width = (size >> 32) as u32;
        let height = size as u32;
        let stride = current
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .unwrap_or(width * 4) as i32;
        Ok((reader, width, height, stride))
    }
}

fn read_frame(
    reader: &IMFSourceReader,
    width: u32,
    height: u32,
    stride: i32,
    raw: &mut Vec<u8>,
) -> Result<Option<Vec<u8>>> {
    unsafe {
        let mut flags = 0u32;
        let mut timestamp = 0i64;
        let mut sample: Option<IMFSample> = None;
        let mut stream = 0u32;
        reader.ReadSample(
            MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
            0,
            Some(&mut stream as *mut u32),
            Some(&mut flags as *mut u32),
            Some(&mut timestamp as *mut i64),
            Some(&mut sample as *mut Option<IMFSample>),
        )?;
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            return Ok(None);
        }
        let Some(sample) = sample else {
            std::thread::sleep(std::time::Duration::from_millis(5));
            return Ok(Some(Vec::new()));
        };
        let buffer = sample.ConvertToContiguousBuffer()?;
        let mut data = std::ptr::null_mut();
        let mut length = 0u32;
        buffer.Lock(&mut data, None, Some(&mut length as *mut u32))?;
        raw.clear();
        raw.extend_from_slice(std::slice::from_raw_parts(data, length as usize));
        buffer.Unlock()?;

        // Se normaliza a BGRA de arriba abajo.
        let row = width as usize * 4;
        let stride = stride.unsigned_abs() as usize;
        let mut out = vec![0u8; row * height as usize];
        for y in 0..height as usize {
            let source_y = if stride > 0 {
                y
            } else {
                height as usize - 1 - y
            };
            let source = source_y * stride;
            if source + row > raw.len() {
                break;
            }
            out[y * row..(y + 1) * row].copy_from_slice(&raw[source..source + row]);
        }
        Ok(Some(out))
    }
}

/// Enumera las cámaras de vídeo conectadas y sus nombres.
pub fn list_cameras() -> Vec<String> {
    let mut names = Vec::new();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = MFStartup(MF_VERSION, 0);
        let mut attributes: Option<IMFAttributes> = None;
        if MFCreateAttributes(&mut attributes, 1).is_err() {
            return names;
        }
        let attributes = attributes.unwrap();
        if attributes
            .SetGUID(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            )
            .is_err()
        {
            return names;
        }
        let mut devices: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        if MFEnumDeviceSources(&attributes, &mut devices, &mut count).is_err() {
            return names;
        }
        let list = std::slice::from_raw_parts(devices, count as usize);
        for device in list {
            if let Some(device) = device {
                let mut buffer = [0u16; 256];
                let mut length = 0u32;
                let name = if device
                    .GetString(
                        &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME,
                        &mut buffer,
                        Some(&mut length as *mut u32),
                    )
                    .is_ok()
                {
                    let end = buffer
                        .iter()
                        .position(|unit| *unit == 0)
                        .unwrap_or(buffer.len());
                    String::from_utf16_lossy(&buffer[..end])
                } else {
                    "Cámara sin nombre".to_owned()
                };
                names.push(name);
            }
        }
        CoTaskMemFree(Some(devices as *const _ as *const std::ffi::c_void));
    }
    names
}

/// Comprueba que se puede abrir la cámara y recibir imagen.
pub fn probe() -> Result<String> {
    let names = list_cameras();
    if names.is_empty() {
        return Err(anyhow!("No se detecta ninguna webcam conectada"));
    }
    let (reader, width, height, stride) = open_camera()?;
    let mut raw = Vec::new();
    for _ in 0..50 {
        if let Some(frame) = read_frame(&reader, width, height, stride, &mut raw)?
            && !frame.is_empty()
        {
            return Ok(format!(
                "Webcam OK: {} · {width}×{height}",
                names.first().cloned().unwrap_or_default()
            ));
        }
    }
    Err(anyhow!("La cámara se abrió pero no entregó imagen"))
}

/// Adaptador de las cámaras del sistema al puerto de la UI.
pub struct SystemCameras;

impl crate::application::ports::CameraCatalog for SystemCameras {
    fn list(&self) -> Vec<String> {
        list_cameras()
    }

    fn probe(&self) -> Result<String> {
        probe()
    }
}
