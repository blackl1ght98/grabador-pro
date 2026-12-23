//! Decodificación del MP4 grabado para el editor.
//!
//! Usa `IMFSourceReader` de Media Foundation para entregar vídeo en RGBA/BGRA
//! y audio PCM, en orden de presentación.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use anyhow::{Result, anyhow};
use windows::{
    Win32::{
        Media::MediaFoundation::{
            IMFMediaType, IMFSample, IMFSourceReader, MF_MT_AUDIO_BITS_PER_SAMPLE,
            MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_DEFAULT_STRIDE,
            MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_PD_DURATION,
            MF_SOURCE_READER_ANY_STREAM, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
            MF_SOURCE_READER_FIRST_AUDIO_STREAM, MF_SOURCE_READER_MEDIASOURCE,
            MF_SOURCE_READERF_ENDOFSTREAM, MF_VERSION, MFAudioFormat_PCM, MFCreateAttributes,
            MFCreateMediaType, MFCreateSourceReaderFromURL, MFMediaType_Audio, MFMediaType_Video,
            MFStartup, MFVideoFormat_RGB32,
        },
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    },
    core::HSTRING,
};
use windows_capture::encoder::{
    AudioSettingsBuilder, ContainerSettingsBuilder, VideoEncoder, VideoSettingsBuilder,
    VideoSettingsSubType,
};

use crate::domain::annotation::Stroke;

/// Formato de la grabación.
#[allow(dead_code)] // duration/sample_rate/channels los usa el editor
#[derive(Clone, Copy, Debug)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub duration: Duration,
    pub sample_rate: u32,
    pub channels: u32,
}

/// Fotograma decodificado: búfer RGB32 (BGRA en memoria) tal cual lo entrega
/// Media Foundation, con su stride.
pub struct VideoFrame {
    pub timestamp: Duration,
    data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    stride: i32,
}

impl VideoFrame {
    /// Arriba a abajo, RGBA (solo para la vista previa).
    pub fn to_rgba(&self) -> Vec<u8> {
        let row = self.width as usize * 4;
        let stride = self.stride.unsigned_abs() as usize;
        let mut out = vec![0u8; row * self.height as usize];
        for y in 0..self.height as usize {
            let source_y = if self.stride >= 0 {
                y
            } else {
                self.height as usize - 1 - y
            };
            let source = source_y * stride;
            if source + row > self.data.len() {
                break;
            }
            let input = &self.data[source..source + row];
            let target = y * row;
            for x in 0..self.width as usize {
                let i = x * 4;
                let o = target + i;
                out[o] = input[i + 2];
                out[o + 1] = input[i + 1];
                out[o + 2] = input[i];
                out[o + 3] = 255;
            }
        }
        out
    }

    /// BGRA de abajo arriba, el formato que espera el encoder: solo hay que
    /// invertir las filas (el dato ya es BGRA).
    pub fn to_bgra_bottom_up(&self) -> Vec<u8> {
        let row = self.width as usize * 4;
        let stride = self.stride.unsigned_abs() as usize;
        let height = self.height as usize;
        let mut out = vec![0u8; row * height];
        for y in 0..height {
            let source_y = if self.stride >= 0 { y } else { height - 1 - y };
            let source = source_y * stride;
            if source + row > self.data.len() {
                continue;
            }
            let target = (height - 1 - y) * row;
            out[target..target + row].copy_from_slice(&self.data[source..source + row]);
        }
        out
    }
}

/// Muestra decodificada: vídeo, audio o fin.
pub enum Sample {
    Video(VideoFrame),
    Audio { timestamp: Duration, bytes: Vec<u8> },
    End,
}

pub struct VideoDecoder {
    reader: IMFSourceReader,
    video_stream: u32,
    audio_stream: Option<u32>,
    pub info: VideoInfo,
}

impl VideoDecoder {
    /// Abre la grabación solo para leer su audio.
    pub fn open_audio(path: &Path) -> Result<Self> {
        let decoder = Self::open(path)?;
        unsafe {
            let _ = decoder
                .reader
                .SetStreamSelection(decoder.video_stream, false);
        }
        Ok(decoder)
    }

    /// Siguiente bloque de audio PCM; None al terminar.
    pub fn next_audio(&mut self) -> Result<Option<(Duration, Vec<u8>)>> {
        let stream = self
            .audio_stream
            .unwrap_or(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32);
        unsafe {
            loop {
                let mut flags = 0u32;
                let mut timestamp = 0i64;
                let mut sample: Option<IMFSample> = None;
                let mut actual = 0u32;
                self.reader.ReadSample(
                    stream,
                    0,
                    Some(&mut actual as *mut u32),
                    Some(&mut flags as *mut u32),
                    Some(&mut timestamp as *mut i64),
                    Some(&mut sample as *mut Option<IMFSample>),
                )?;
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    return Ok(None);
                }
                let Some(sample) = sample else { continue };
                let buffer = sample.ConvertToContiguousBuffer()?;
                let mut data = std::ptr::null_mut();
                let mut length = 0u32;
                buffer.Lock(&mut data, None, Some(&mut length as *mut u32))?;
                let bytes = std::slice::from_raw_parts(data, length as usize).to_vec();
                buffer.Unlock()?;
                return Ok(Some((Duration::from_nanos(timestamp as u64 * 100), bytes)));
            }
        }
    }
    pub fn open(path: &Path) -> Result<Self> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let _ = MFStartup(MF_VERSION, 0);
            let url = HSTRING::from(path.as_os_str());
            // Habilita la conversión de formato (vídeo RGB32 y audio PCM).
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 2)?;
            let attributes = attributes.unwrap();
            attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
            let reader = MFCreateSourceReaderFromURL(&url, &attributes)
                .map_err(|error| anyhow!("No se pudo abrir el video: {error}"))?;

            // Índices reales de los flujos: se identifican por su tipo nativo
            // (las constantes FIRST_* son solo selectores).
            let mut video_stream = 0u32;
            let mut audio_index: Option<u32> = None;
            for index in 0..16u32 {
                let Ok(native) = reader.GetNativeMediaType(index, 0) else {
                    break;
                };
                let Ok(major) = native.GetGUID(&MF_MT_MAJOR_TYPE) else {
                    continue;
                };
                if major == MFMediaType_Video {
                    video_stream = index;
                } else if major == MFMediaType_Audio {
                    audio_index = Some(index);
                }
            }

            // Vídeo en RGB32 (BGRA en memoria).
            let video_type: IMFMediaType = MFCreateMediaType()?;
            video_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            video_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            reader.SetCurrentMediaType(video_stream, None, &video_type)?;
            let current = reader.GetCurrentMediaType(video_stream)?;
            let size = current.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let width = (size >> 32) as u32;
            let height = size as u32;

            let duration = reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
                .ok()
                .map(|value| {
                    let ticks = value.as_raw().Anonymous.Anonymous.Anonymous.uhVal;
                    Duration::from_nanos(ticks * 100)
                })
                .unwrap_or_default();

            // Audio PCM 16 bits estéreo a 48 kHz (el mismo formato del encoder).
            let audio_type: IMFMediaType = MFCreateMediaType()?;
            audio_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            audio_type.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            audio_type.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            audio_type.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
            audio_type.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
            let audio_stream = match audio_index {
                Some(index) => match reader.SetCurrentMediaType(index, None, &audio_type) {
                    Ok(()) => {
                        let current = reader.GetCurrentMediaType(index)?;
                        Some((
                            index,
                            current
                                .GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)
                                .unwrap_or(48_000),
                            current.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(2),
                        ))
                    }
                    Err(_) => {
                        // Sin formato PCM utilizable: se ignora el audio para
                        // que no se cuele como si fuera vídeo.
                        let _ = reader.SetStreamSelection(index, false);
                        None
                    }
                },
                None => None,
            };

            Ok(Self {
                reader,
                video_stream,
                audio_stream: audio_stream.map(|(stream, _, _)| stream),
                info: VideoInfo {
                    width,
                    height,
                    duration,
                    sample_rate: audio_stream.map(|(_, rate, _)| rate).unwrap_or(48_000),
                    channels: audio_stream.map(|(_, _, channels)| channels).unwrap_or(2),
                },
            })
        }
    }

    /// Salta a un instante del vídeo (búsqueda real del decodificador).
    pub fn seek(&mut self, position: Duration) -> Result<()> {
        let ticks = (position.as_nanos() / 100) as i64;
        let variant = windows::core::PROPVARIANT::from(ticks);
        // GUID nulo = posición en unidades de 100 ns.
        let format = windows::core::GUID::from_u128(0);
        unsafe {
            self.reader.SetCurrentPosition(&format, &variant)?;
        }
        Ok(())
    }

    /// Siguiente muestra en orden; `Sample::End` al terminar.
    pub fn next_sample(&mut self) -> Result<Sample> {
        unsafe {
            loop {
                let mut flags = 0u32;
                let mut timestamp = 0i64;
                let mut sample: Option<IMFSample> = None;
                let mut stream = 0u32;
                self.reader.ReadSample(
                    MF_SOURCE_READER_ANY_STREAM.0 as u32,
                    0,
                    Some(&mut stream as *mut u32),
                    Some(&mut flags as *mut u32),
                    Some(&mut timestamp as *mut i64),
                    Some(&mut sample as *mut Option<IMFSample>),
                )?;
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    return Ok(Sample::End);
                }
                // Sin muestra es un aviso de flujo (stream tick): seguir.
                let Some(sample) = sample else {
                    continue;
                };
                let timestamp = Duration::from_nanos((timestamp as u64) * 100);
                let buffer = sample.ConvertToContiguousBuffer()?;
                let mut data = std::ptr::null_mut();
                let mut length = 0u32;
                buffer.Lock(&mut data, None, Some(&mut length as *mut u32))?;
                let bytes = std::slice::from_raw_parts(data, length as usize).to_vec();
                buffer.Unlock()?;

                if stream == self.video_stream {
                    let stride = self
                        .reader
                        .GetCurrentMediaType(self.video_stream)?
                        .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                        .unwrap_or(self.info.width * 4) as i32;
                    return Ok(Sample::Video(convert_frame(
                        &bytes,
                        self.info.width,
                        self.info.height,
                        stride,
                        timestamp,
                    )));
                }
                if self.audio_stream == Some(stream) {
                    return Ok(Sample::Audio { timestamp, bytes });
                }
                // Otro flujo: ignorarlo y seguir.
            }
        }
    }
}

/// Convierte el búfer RGB32 del decodificador a RGBA (arriba abajo) y BGRA
/// (abajo arriba, lo que espera el encoder).
fn convert_frame(
    data: &[u8],
    width: u32,
    height: u32,
    stride: i32,
    timestamp: Duration,
) -> VideoFrame {
    VideoFrame {
        timestamp,
        data: data.to_vec(),
        width,
        height,
        stride,
    }
}

/// Trazo con su ventana temporal (segundos del vídeo original).
pub struct TimedStroke {
    pub stroke: Stroke,
    pub start: f64,
    pub end: f64,
}

pub struct ExportOptions {
    /// Tramos que se eliminan del vídeo final.
    pub cuts: Vec<crate::domain::edit::Cut>,
    pub input: PathBuf,
    pub output: PathBuf,
    pub start: f64,
    pub end: f64,
    pub strokes: Vec<TimedStroke>,
    pub progress: Arc<AtomicU32>,
    /// Bandera para cancelar la exportación en curso.
    pub cancel: Arc<std::sync::atomic::AtomicBool>,
    /// Bits por segundo del vídeo exportado.
    pub bitrate: u32,
}

/// Re-codifica la grabación aplicando los trazos activos en cada instante.
pub fn export(options: ExportOptions) -> Result<PathBuf> {
    let mut decoder = VideoDecoder::open(&options.input)?;
    let width = decoder.info.width;
    let height = decoder.info.height;
    let stem = options
        .output
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("edicion");
    let temp = options
        .output
        .with_file_name(format!("{stem}.exportando.mp4"));

    let mut encoder = VideoEncoder::new(
        VideoSettingsBuilder::new(width, height)
            .sub_type(VideoSettingsSubType::H264)
            .bitrate(options.bitrate)
            .frame_rate(60),
        AudioSettingsBuilder::new(),
        ContainerSettingsBuilder::new(),
        &temp,
    )
    .map_err(|error| anyhow!("No se pudo crear el encoder de la edición: {error}"))?;

    let start_ticks = (options.start * 10_000_000.0) as i64;
    let end_ticks = (options.end * 10_000_000.0) as i64;
    let cuts = crate::domain::edit::normalize(&options.cuts);
    let total = ((options.end - options.start) - crate::domain::edit::total_length(&cuts)).max(0.1);

    let mut last: Option<Vec<u8>> = None;
    loop {
        if options.cancel.load(std::sync::atomic::Ordering::Relaxed) {
            let _ = encoder.finish();
            let _ = std::fs::remove_file(&temp);
            return Err(anyhow!("Exportación cancelada"));
        }
        match decoder.next_sample() {
            Ok(Sample::Video(frame)) => {
                let ticks = frame.timestamp.as_nanos() as i64 / 100;
                if ticks < start_ticks {
                    continue;
                }
                if ticks > end_ticks {
                    break;
                }
                let seconds = ticks as f64 / 10_000_000.0;
                let Some(output_seconds) = crate::domain::edit::mapped_time(seconds, &cuts) else {
                    // Tramo cortado: no se codifica.
                    continue;
                };
                let mut buffer = frame.to_bgra_bottom_up();
                for timed in &options.strokes {
                    if seconds >= timed.start && seconds <= timed.end {
                        crate::platform::recorder::draw_stroke(
                            &mut buffer,
                            width,
                            height,
                            &timed.stroke,
                        );
                    }
                }
                // Los fotogramas idénticos no aportan nada: el anterior se
                // mantiene hasta el siguiente timestamp.
                if last.as_deref() == Some(buffer.as_slice()) {
                    continue;
                }
                encoder
                    .send_frame_buffer(&buffer, (output_seconds * 10_000_000.0) as i64)
                    .map_err(|error| anyhow!("Error al codificar la edición: {error}"))?;
                last = Some(buffer);
                let percent = ((output_seconds - options.start) / total * 100.0).clamp(0.0, 100.0);
                options.progress.store(percent as u32, Ordering::Relaxed);
            }
            Ok(Sample::Audio { timestamp, bytes }) => {
                let ticks = timestamp.as_nanos() as i64 / 100;
                if ticks < start_ticks || ticks > end_ticks {
                    continue;
                }
                let seconds = ticks as f64 / 10_000_000.0;
                if crate::domain::edit::mapped_time(seconds, &cuts).is_none() {
                    continue;
                }
                encoder
                    .send_audio_buffer(&bytes, 0)
                    .map_err(|error| anyhow!("Error al codificar el audio: {error}"))?;
            }
            Ok(Sample::End) => break,
            Err(error) => {
                let _ = encoder.finish();
                return Err(error);
            }
        }
    }

    encoder
        .finish()
        .map_err(|error| anyhow!("No se pudo cerrar el video editado: {error}"))?;
    if options.output.exists() {
        let _ = std::fs::remove_file(&options.output);
    }
    std::fs::rename(&temp, &options.output)?;
    options.progress.store(100, Ordering::Relaxed);
    Ok(options.output)
}

/// Salida de audio del sistema para la vista previa del editor.
pub struct AudioOutput {
    client: wasapi::AudioClient,
    render: wasapi::AudioRenderClient,
}

impl AudioOutput {
    pub fn open() -> Result<Self> {
        wasapi::initialize_mta()
            .ok()
            .map_err(|error| anyhow!("COM: {error}"))?;
        let enumerator = wasapi::DeviceEnumerator::new().map_err(|error| anyhow!("{error}"))?;
        let device = enumerator
            .get_default_device(wasapi::Direction::Render)
            .map_err(|error| anyhow!("No hay dispositivo de salida: {error}"))?;
        let mut client = device
            .get_iaudioclient()
            .map_err(|error| anyhow!("{error}"))?;
        let format = wasapi::WaveFormat::new(16, 16, wasapi::SampleType::Int, 48_000, 2, None);
        let (_, min_period) = client
            .get_device_period()
            .map_err(|error| anyhow!("{error}"))?;
        client
            .initialize_client(
                &format,
                wasapi::Direction::Render,
                wasapi::StreamMode::PollingShared {
                    autoconvert: true,
                    buffer_duration_hns: min_period,
                },
                None,
            )
            .map_err(|error| anyhow!("No se pudo abrir la salida de audio: {error}"))?;
        let render = client
            .get_audiorenderclient()
            .map_err(|error| anyhow!("{error}"))?;
        client
            .start_stream()
            .map_err(|error| anyhow!("No se pudo iniciar el audio: {error}"))?;
        Ok(Self { client, render })
    }

    /// Escribe PCM 16 bits estéreo esperando hueco en el búfer.
    pub fn write(&self, bytes: &[u8]) -> Result<()> {
        let mut rest = bytes;
        while !rest.is_empty() {
            let space = self
                .client
                .get_available_space_in_frames()
                .map_err(|error| anyhow!("{error}"))? as usize;
            if space == 0 {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            let frames = (space * 4).min(rest.len()) & !3;
            if frames == 0 {
                break;
            }
            self.render
                .write_to_device(&rest[..frames], None)
                .map_err(|error| anyhow!("{error}"))?;
            rest = &rest[frames..];
        }
        Ok(())
    }
}

impl Drop for AudioOutput {
    fn drop(&mut self) {
        let _ = self.client.stop_stream();
    }
}
