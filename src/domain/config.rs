//! Ajustes persistentes de la aplicación y utilidades del atajo global.

use std::path::PathBuf;

use eframe::egui;
use global_hotkey::hotkey::{Code, Modifiers};

pub const DEFAULT_SHORTCUT: Shortcut = Shortcut {
    modifiers: Modifiers::ALT,
    code: Code::Digit3,
};

pub const DEFAULT_SCREENSHOT_SHORTCUT: Shortcut = Shortcut {
    modifiers: Modifiers::ALT,
    code: Code::Digit4,
};

pub const DEFAULT_PAUSE_SHORTCUT: Shortcut = Shortcut {
    modifiers: Modifiers::ALT,
    code: Code::Digit5,
};

pub const DEFAULT_MARKER_SHORTCUT: Shortcut = Shortcut {
    modifiers: Modifiers::ALT,
    code: Code::Digit6,
};

/// Combinación de teclas del atajo global.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Shortcut {
    pub modifiers: Modifiers,
    pub code: Code,
}

impl Shortcut {
    /// Texto legible, p. ej. «Ctrl+Shift+R».
    pub fn label(self) -> String {
        let mut parts = Vec::new();
        if self.modifiers.contains(Modifiers::CONTROL) {
            parts.push("Ctrl".to_owned());
        }
        if self.modifiers.contains(Modifiers::ALT) {
            parts.push("Alt".to_owned());
        }
        if self.modifiers.contains(Modifiers::SHIFT) {
            parts.push("Shift".to_owned());
        }
        if self.modifiers.contains(Modifiers::META) {
            parts.push("Win".to_owned());
        }
        parts.push(key_name(self.code).to_owned());
        parts.join("+")
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut modifiers = Modifiers::empty();
        let mut code = None;
        for part in text.split('+') {
            match part.trim().to_lowercase().as_str() {
                "ctrl" | "control" => modifiers |= Modifiers::CONTROL,
                "alt" => modifiers |= Modifiers::ALT,
                "shift" => modifiers |= Modifiers::SHIFT,
                "win" | "super" | "meta" => modifiers |= Modifiers::META,
                other => code = code_from_name(other),
            }
        }
        Some(Self {
            modifiers,
            code: code?,
        })
    }

    /// Construye el atajo a partir de una pulsación de tecla de egui.
    /// Exige al menos un modificador para no secuestrar teclas sueltas.
    pub fn from_egui(key: egui::Key, modifiers: egui::Modifiers) -> Option<Self> {
        let mut mods = Modifiers::empty();
        if modifiers.ctrl {
            mods |= Modifiers::CONTROL;
        }
        if modifiers.alt {
            mods |= Modifiers::ALT;
        }
        if modifiers.shift {
            mods |= Modifiers::SHIFT;
        }
        if mods.is_empty() {
            return None;
        }
        Some(Self {
            modifiers: mods,
            code: code_from_egui(key)?,
        })
    }
}

impl Default for Shortcut {
    fn default() -> Self {
        DEFAULT_SHORTCUT
    }
}

fn key_name(code: Code) -> &'static str {
    match code {
        Code::Digit0 => "0",
        Code::Digit1 => "1",
        Code::Digit2 => "2",
        Code::Digit3 => "3",
        Code::Digit4 => "4",
        Code::Digit5 => "5",
        Code::Digit6 => "6",
        Code::Digit7 => "7",
        Code::Digit8 => "8",
        Code::Digit9 => "9",
        Code::KeyA => "A",
        Code::KeyB => "B",
        Code::KeyC => "C",
        Code::KeyD => "D",
        Code::KeyE => "E",
        Code::KeyF => "F",
        Code::KeyG => "G",
        Code::KeyH => "H",
        Code::KeyI => "I",
        Code::KeyJ => "J",
        Code::KeyK => "K",
        Code::KeyL => "L",
        Code::KeyM => "M",
        Code::KeyN => "N",
        Code::KeyO => "O",
        Code::KeyP => "P",
        Code::KeyQ => "Q",
        Code::KeyR => "R",
        Code::KeyS => "S",
        Code::KeyT => "T",
        Code::KeyU => "U",
        Code::KeyV => "V",
        Code::KeyW => "W",
        Code::KeyX => "X",
        Code::KeyY => "Y",
        Code::KeyZ => "Z",
        Code::F1 => "F1",
        Code::F2 => "F2",
        Code::F3 => "F3",
        Code::F4 => "F4",
        Code::F5 => "F5",
        Code::F6 => "F6",
        Code::F7 => "F7",
        Code::F8 => "F8",
        Code::F9 => "F9",
        Code::F10 => "F10",
        Code::F11 => "F11",
        Code::F12 => "F12",
        Code::Space => "Espacio",
        Code::Enter => "Intro",
        Code::ArrowLeft => "Izquierda",
        Code::ArrowRight => "Derecha",
        Code::ArrowUp => "Arriba",
        Code::ArrowDown => "Abajo",
        _ => "?",
    }
}

fn code_from_name(name: &str) -> Option<Code> {
    let upper = name.to_uppercase();
    let code = match upper.as_str() {
        "0" => Code::Digit0,
        "1" => Code::Digit1,
        "2" => Code::Digit2,
        "3" => Code::Digit3,
        "4" => Code::Digit4,
        "5" => Code::Digit5,
        "6" => Code::Digit6,
        "7" => Code::Digit7,
        "8" => Code::Digit8,
        "9" => Code::Digit9,
        "A" => Code::KeyA,
        "B" => Code::KeyB,
        "C" => Code::KeyC,
        "D" => Code::KeyD,
        "E" => Code::KeyE,
        "F" => Code::KeyF,
        "G" => Code::KeyG,
        "H" => Code::KeyH,
        "I" => Code::KeyI,
        "J" => Code::KeyJ,
        "K" => Code::KeyK,
        "L" => Code::KeyL,
        "M" => Code::KeyM,
        "N" => Code::KeyN,
        "O" => Code::KeyO,
        "P" => Code::KeyP,
        "Q" => Code::KeyQ,
        "R" => Code::KeyR,
        "S" => Code::KeyS,
        "T" => Code::KeyT,
        "U" => Code::KeyU,
        "V" => Code::KeyV,
        "W" => Code::KeyW,
        "X" => Code::KeyX,
        "Y" => Code::KeyY,
        "Z" => Code::KeyZ,
        "F1" => Code::F1,
        "F2" => Code::F2,
        "F3" => Code::F3,
        "F4" => Code::F4,
        "F5" => Code::F5,
        "F6" => Code::F6,
        "F7" => Code::F7,
        "F8" => Code::F8,
        "F9" => Code::F9,
        "F10" => Code::F10,
        "F11" => Code::F11,
        "F12" => Code::F12,
        "ESPACIO" | "SPACE" => Code::Space,
        "INTRO" | "ENTER" => Code::Enter,
        "IZQUIERDA" | "LEFT" => Code::ArrowLeft,
        "DERECHA" | "RIGHT" => Code::ArrowRight,
        "ARRIBA" | "UP" => Code::ArrowUp,
        "ABAJO" | "DOWN" => Code::ArrowDown,
        _ => return None,
    };
    Some(code)
}

fn code_from_egui(key: egui::Key) -> Option<Code> {
    use egui::Key;
    let code = match key {
        Key::Num0 => Code::Digit0,
        Key::Num1 => Code::Digit1,
        Key::Num2 => Code::Digit2,
        Key::Num3 => Code::Digit3,
        Key::Num4 => Code::Digit4,
        Key::Num5 => Code::Digit5,
        Key::Num6 => Code::Digit6,
        Key::Num7 => Code::Digit7,
        Key::Num8 => Code::Digit8,
        Key::Num9 => Code::Digit9,
        Key::A => Code::KeyA,
        Key::B => Code::KeyB,
        Key::C => Code::KeyC,
        Key::D => Code::KeyD,
        Key::E => Code::KeyE,
        Key::F => Code::KeyF,
        Key::G => Code::KeyG,
        Key::H => Code::KeyH,
        Key::I => Code::KeyI,
        Key::J => Code::KeyJ,
        Key::K => Code::KeyK,
        Key::L => Code::KeyL,
        Key::M => Code::KeyM,
        Key::N => Code::KeyN,
        Key::O => Code::KeyO,
        Key::P => Code::KeyP,
        Key::Q => Code::KeyQ,
        Key::R => Code::KeyR,
        Key::S => Code::KeyS,
        Key::T => Code::KeyT,
        Key::U => Code::KeyU,
        Key::V => Code::KeyV,
        Key::W => Code::KeyW,
        Key::X => Code::KeyX,
        Key::Y => Code::KeyY,
        Key::Z => Code::KeyZ,
        Key::F1 => Code::F1,
        Key::F2 => Code::F2,
        Key::F3 => Code::F3,
        Key::F4 => Code::F4,
        Key::F5 => Code::F5,
        Key::F6 => Code::F6,
        Key::F7 => Code::F7,
        Key::F8 => Code::F8,
        Key::F9 => Code::F9,
        Key::F10 => Code::F10,
        Key::F11 => Code::F11,
        Key::F12 => Code::F12,
        Key::Space => Code::Space,
        Key::Enter => Code::Enter,
        Key::ArrowLeft => Code::ArrowLeft,
        Key::ArrowRight => Code::ArrowRight,
        Key::ArrowUp => Code::ArrowUp,
        Key::ArrowDown => Code::ArrowDown,
        _ => return None,
    };
    Some(code)
}

/// Ajustes que se conservan entre sesiones.
#[derive(Clone)]
pub struct Config {
    pub shortcut: Shortcut,
    pub output_dir: Option<PathBuf>,
    pub fps: u32,
    pub quality: String,
    pub capture_audio: bool,
    pub screenshot_shortcut: Shortcut,
    /// Zona recordada como x,y,ancho,alto.
    pub region: Option<[u32; 4]>,
    /// Límites de grabación: 0 = sin límite.
    pub max_minutes: u32,
    pub max_megabytes: u32,
    /// Nombre del dispositivo de salida elegido; `None` = predeterminado.
    pub audio_device: Option<String>,
    /// Ganancia aplicada al audio del sistema (1.0 = sin cambios).
    pub audio_gain: f32,
    /// Nombre del micrófono elegido; `None` = predeterminado.
    pub microphone_device: Option<String>,
    /// Posición y tamaño recordados de la ventana.
    pub window_pos: Option<[f32; 2]>,
    pub window_size: Option<[f32; 2]>,
    /// Atajo para pausar o reanudar la grabación.
    pub pause_shortcut: Shortcut,
    /// Atajo para añadir un marcador durante la grabación.
    pub marker_shortcut: Shortcut,
    /// Mezcla el micrófono predeterminado con el audio del sistema.
    pub capture_microphone: bool,
    /// Título de la ventana que se quiere capturar; se intenta recuperar al abrir.
    pub window_title: Option<String>,
    /// Idioma de la interfaz: «es» o «en».
    pub language: String,
    /// Tema claro en lugar del oscuro.
    pub light_theme: bool,
    /// Arrancar con Windows (clave Run del usuario).
    pub autostart: bool,
    /// Ocultar la ventana en la bandeja del sistema al minimizar.
    pub minimize_to_tray: bool,
    /// Segundos de cuenta atrás antes de empezar (0 = inmediato).
    pub countdown_seconds: u64,
    /// Plantilla del nombre de archivo; admite {fecha} y {hora}.
    pub filename_template: String,
    /// Supresión de ruido del micrófono (puerta + paso alto + normalización).
    pub noise_suppression: bool,
    /// Dibuja un anillo en cada clic durante la grabación.
    pub highlight_clicks: bool,
    /// Superpone la webcam en la esquina inferior derecha.
    pub webcam: bool,
    /// Posición normalizada del PiP de la webcam (`x,y`).
    pub webcam_position: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            shortcut: DEFAULT_SHORTCUT,
            output_dir: None,
            fps: 60,
            quality: "equilibrada".to_owned(),
            capture_audio: true,
            screenshot_shortcut: DEFAULT_SCREENSHOT_SHORTCUT,
            region: None,
            max_minutes: 0,
            max_megabytes: 0,
            audio_device: None,
            audio_gain: 1.0,
            microphone_device: None,
            window_pos: None,
            window_size: None,
            pause_shortcut: DEFAULT_PAUSE_SHORTCUT,
            marker_shortcut: DEFAULT_MARKER_SHORTCUT,
            capture_microphone: false,
            window_title: None,
            language: "es".to_owned(),
            light_theme: false,
            autostart: false,
            minimize_to_tray: false,
            countdown_seconds: 3,
            filename_template: "Grabacion {fecha} {hora}".to_owned(),
            noise_suppression: false,
            highlight_clicks: false,
            webcam: false,
            webcam_position: "1,1".to_owned(),
        }
    }
}

impl Config {
    /// Reconstruye la configuración desde el texto guardado.
    pub fn from_text(text: &str) -> Self {
        let mut config = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "atajo" => {
                    if let Some(shortcut) = Shortcut::parse(value) {
                        config.shortcut = shortcut;
                    }
                }
                "carpeta" => config.output_dir = Some(PathBuf::from(value)),
                "fps" => config.fps = value.parse().unwrap_or(config.fps),
                "calidad" => config.quality = value.to_owned(),
                "audio" => config.capture_audio = value == "1",
                "atajo_captura" => {
                    if let Some(shortcut) = Shortcut::parse(value) {
                        config.screenshot_shortcut = shortcut;
                    }
                }
                "zona" => {
                    let parts: Vec<u32> = value
                        .split(',')
                        .filter_map(|part| part.parse().ok())
                        .collect();
                    if parts.len() == 4 {
                        config.region = Some([parts[0], parts[1], parts[2], parts[3]]);
                    }
                }
                "minutos" => config.max_minutes = value.parse().unwrap_or(config.max_minutes),
                "megabytes" => config.max_megabytes = value.parse().unwrap_or(config.max_megabytes),
                "dispositivo_audio" => config.audio_device = Some(value.to_owned()),
                "ganancia" => config.audio_gain = value.parse().unwrap_or(config.audio_gain),
                "dispositivo_microfono" => config.microphone_device = Some(value.to_owned()),
                "ventana_pos" => {
                    let parts: Vec<f32> = value
                        .split(',')
                        .filter_map(|part| part.parse().ok())
                        .collect();
                    if parts.len() == 2 {
                        config.window_pos = Some([parts[0], parts[1]]);
                    }
                }
                "ventana_tam" => {
                    let parts: Vec<f32> = value
                        .split(',')
                        .filter_map(|part| part.parse().ok())
                        .collect();
                    if parts.len() == 2 {
                        config.window_size = Some([parts[0], parts[1]]);
                    }
                }
                "atajo_pausa" => {
                    if let Some(shortcut) = Shortcut::parse(value) {
                        config.pause_shortcut = shortcut;
                    }
                }
                "atajo_marcador" => {
                    if let Some(shortcut) = Shortcut::parse(value) {
                        config.marker_shortcut = shortcut;
                    }
                }
                "microfono" => config.capture_microphone = value == "1",
                "ventana" => config.window_title = Some(value.to_owned()),
                "idioma" => config.language = value.to_owned(),
                "tema_claro" => config.light_theme = value == "1",
                "inicio_auto" => config.autostart = value == "1",
                "bandeja" => config.minimize_to_tray = value == "1",
                "cuenta_atras" => {
                    config.countdown_seconds = value.parse().unwrap_or(config.countdown_seconds)
                }
                "plantilla_nombre" => config.filename_template = value.to_owned(),
                "suprimir_ruido" => config.noise_suppression = value == "1",
                "resaltar_clics" => config.highlight_clicks = value == "1",
                "webcam" => config.webcam = value == "1",
                "webcam_pos" => config.webcam_position = value.to_owned(),
                _ => {}
            }
        }
        config
    }

    /// Serializa la configuración al formato de texto clave=valor.
    pub fn to_text(&self) -> String {
        let mut text = String::new();
        text.push_str(&format!("atajo={}\n", self.shortcut.label()));
        text.push_str(&format!(
            "atajo_captura={}\n",
            self.screenshot_shortcut.label()
        ));
        if let Some(folder) = &self.output_dir {
            text.push_str(&format!("carpeta={}\n", folder.display()));
        }
        if let Some(region) = self.region {
            text.push_str(&format!(
                "zona={},{},{},{}\n",
                region[0], region[1], region[2], region[3]
            ));
        }
        text.push_str(&format!("fps={}\n", self.fps));
        text.push_str(&format!("calidad={}\n", self.quality));
        text.push_str(&format!("audio={}\n", u8::from(self.capture_audio)));
        text.push_str(&format!("minutos={}\n", self.max_minutes));
        text.push_str(&format!("megabytes={}\n", self.max_megabytes));
        if let Some(device) = &self.audio_device {
            text.push_str(&format!("dispositivo_audio={device}\n"));
        }
        if let Some(device) = &self.microphone_device {
            text.push_str(&format!("dispositivo_microfono={device}\n"));
        }
        text.push_str(&format!("ganancia={:.2}\n", self.audio_gain));
        if let Some(position) = self.window_pos {
            text.push_str(&format!(
                "ventana_pos={:.0},{:.0}\n",
                position[0], position[1]
            ));
        }
        if let Some(size) = self.window_size {
            text.push_str(&format!("ventana_tam={:.0},{:.0}\n", size[0], size[1]));
        }
        text.push_str(&format!("atajo_pausa={}\n", self.pause_shortcut.label()));
        text.push_str(&format!(
            "atajo_marcador={}\n",
            self.marker_shortcut.label()
        ));
        text.push_str(&format!(
            "microfono={}\n",
            u8::from(self.capture_microphone)
        ));
        if let Some(title) = &self.window_title {
            text.push_str(&format!("ventana={title}\n"));
        }
        text.push_str(&format!("idioma={}\n", self.language));
        text.push_str(&format!("tema_claro={}\n", u8::from(self.light_theme)));
        text.push_str(&format!("inicio_auto={}\n", u8::from(self.autostart)));
        text.push_str(&format!("bandeja={}\n", u8::from(self.minimize_to_tray)));
        text.push_str(&format!("cuenta_atras={}\n", self.countdown_seconds));
        text.push_str(&format!("plantilla_nombre={}\n", self.filename_template));
        text.push_str(&format!(
            "suprimir_ruido={}\n",
            u8::from(self.noise_suppression)
        ));
        text.push_str(&format!(
            "resaltar_clics={}\n",
            u8::from(self.highlight_clicks)
        ));
        text.push_str(&format!("webcam={}\n", u8::from(self.webcam)));
        text.push_str(&format!("webcam_pos={}\n", self.webcam_position));
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atajo_ida_y_vuelta() {
        for label in ["Alt+3", "Ctrl+Shift+R", "Alt+F5", "Shift+Ctrl+J"] {
            let shortcut = Shortcut::parse(label).expect(label);
            let round_trip = Shortcut::parse(&shortcut.label()).expect("etiqueta");
            assert_eq!(shortcut, round_trip, "{label}");
        }
    }

    #[test]
    fn configuracion_ida_y_vuelta() {
        let config = Config {
            shortcut: Shortcut::parse("Ctrl+Alt+R").unwrap(),
            output_dir: Some(PathBuf::from(r"C:\Users\Guillermo\Videos")),
            fps: 30,
            quality: "alta".to_owned(),
            capture_audio: false,
            screenshot_shortcut: Shortcut::parse("Alt+4").unwrap(),
            region: Some([10, 20, 640, 480]),
            max_minutes: 5,
            max_megabytes: 100,
            audio_device: Some("Altavoces".to_owned()),
            audio_gain: 1.5,
            microphone_device: Some("Micrófono USB".to_owned()),
            window_pos: Some([100.0, 200.0]),
            window_size: Some([1180.0, 780.0]),
            pause_shortcut: Shortcut::parse("Alt+5").unwrap(),
            marker_shortcut: Shortcut::parse("Alt+6").unwrap(),
            capture_microphone: true,
            window_title: Some("Bloc de notas".to_owned()),
            language: "en".to_owned(),
            light_theme: true,
            autostart: true,
            minimize_to_tray: true,
            countdown_seconds: 5,
            filename_template: "Demo {hora}".to_owned(),
            noise_suppression: true,
            highlight_clicks: true,
            webcam: true,
            webcam_position: "0.25,0.5".to_owned(),
        };
        let loaded = Config::from_text(&config.to_text());
        assert_eq!(loaded.shortcut, config.shortcut);
        assert_eq!(loaded.fps, 30);
        assert_eq!(loaded.quality, "alta");
        assert!(!loaded.capture_audio);
        assert_eq!(loaded.output_dir, config.output_dir);
        assert_eq!(loaded.screenshot_shortcut, config.screenshot_shortcut);
        assert_eq!(loaded.region, config.region);
        assert_eq!(loaded.max_minutes, 5);
        assert_eq!(loaded.max_megabytes, 100);
        assert_eq!(loaded.audio_device, config.audio_device);
        assert_eq!(loaded.audio_gain, 1.5);
        assert_eq!(loaded.microphone_device, config.microphone_device);
        assert_eq!(loaded.window_pos, config.window_pos);
        assert_eq!(loaded.window_size, config.window_size);
        assert_eq!(loaded.pause_shortcut, config.pause_shortcut);
        assert_eq!(loaded.marker_shortcut, config.marker_shortcut);
        assert!(loaded.capture_microphone);
        assert_eq!(loaded.window_title, config.window_title);
        assert_eq!(loaded.language, "en");
        assert!(loaded.light_theme);
        assert!(loaded.autostart);
        assert!(loaded.minimize_to_tray);
        assert_eq!(loaded.countdown_seconds, 5);
        assert_eq!(loaded.filename_template, "Demo {hora}");
        assert!(loaded.noise_suppression);
        assert!(loaded.highlight_clicks);
        assert!(loaded.webcam);
        assert_eq!(loaded.webcam_position, "0.25,0.5");
    }
}
