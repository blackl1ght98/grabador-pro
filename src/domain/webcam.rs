//! Datos de la webcam para superponerla en la grabación.

/// Fotograma de la cámara: BGRA de arriba abajo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebcamFrame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// Posición normalizada del PiP dentro del espacio libre del vídeo:
/// (0,0) arriba a la izquierda, (1,1) abajo a la derecha.
pub type WebcamPosition = (f32, f32);

pub const WEBCAM_BOTTOM_RIGHT: WebcamPosition = (1.0, 1.0);
pub const WEBCAM_BOTTOM_LEFT: WebcamPosition = (0.0, 1.0);
pub const WEBCAM_TOP_LEFT: WebcamPosition = (0.0, 0.0);
pub const WEBCAM_TOP_RIGHT: WebcamPosition = (1.0, 0.0);
