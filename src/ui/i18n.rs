//! Traducción de la interfaz (español → inglés).
//!
//! Los textos se escriben en español en el código y se traducen al mostrarse:
//! el diccionario solo contiene las cadenas visibles, y lo que no está se deja
//! tal cual (nombres de dispositivos, rutas, marcas…).

use std::sync::atomic::{AtomicU8, Ordering};

use eframe::egui::RichText;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Es,
    En,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Self::Es => "es",
            Self::En => "en",
        }
    }

    pub fn from_code(code: &str) -> Self {
        if code.eq_ignore_ascii_case("en") {
            Self::En
        } else {
            Self::Es
        }
    }
}

static LANG: AtomicU8 = AtomicU8::new(0);

pub fn set(lang: Lang) {
    LANG.store(
        match lang {
            Lang::Es => 0,
            Lang::En => 1,
        },
        Ordering::Relaxed,
    );
}

pub fn lang() -> Lang {
    if LANG.load(Ordering::Relaxed) == 1 {
        Lang::En
    } else {
        Lang::Es
    }
}

/// Traduce un texto de la interfaz; devuelve el original si no hay entrada.
pub fn tr(text: &str) -> String {
    if lang() == Lang::Es {
        return text.to_owned();
    }
    english(text)
        .map(str::to_owned)
        .unwrap_or_else(|| text.to_owned())
}

/// Igual que [`tr`] pero para cadenas estáticas.
pub fn t(text: &'static str) -> &'static str {
    if lang() == Lang::Es {
        return text;
    }
    english(text).unwrap_or(text)
}

/// `RichText` con traducción automática, para no tocar cada etiqueta.
pub fn rich_text(text: impl Into<String>) -> RichText {
    let text = text.into();
    if lang() == Lang::En {
        let translated = english(&text).unwrap_or(text.as_str()).to_owned();
        RichText::new(translated)
    } else {
        RichText::new(text)
    }
}

/// Traduce una plantilla y sustituye cada `{}` por los argumentos, en orden.
pub fn tr_args(template: &str, args: &[&str]) -> String {
    let mut out = tr(template);
    for arg in args {
        if let Some(index) = out.find("{}") {
            out.replace_range(index..index + 2, arg);
        }
    }
    out
}

fn english(text: &str) -> Option<&'static str> {
    let translation = match text {
        // -- Ventana principal y estado ------------------------------------
        "Listo" => "Ready",
        "Cuenta atrás" => "Countdown",
        "Grabando" => "Recording",
        "Archivo" => "File",
        "Herramientas" => "Tools",
        "Ver" => "View",
        "Ayuda" => "Help",
        "Abrir carpeta de grabaciones" => "Open recordings folder",
        "Elegir carpeta…" => "Choose folder…",
        "Grabaciones interrumpidas" => "Interrupted recordings",
        "Tema oscuro" => "Dark theme",
        "Tema claro" => "Light theme",
        "Página de descargas" => "Download page",
        "Cancelar cuenta atrás" => "Cancel countdown",
        "Grabación" => "Recording",
        "segundos · 0 = inmediato" => "seconds · 0 = immediate",
        "Grabación interrumpida" => "Interrupted recording",
        "La app se cerró sin terminar de guardar. El archivo puede estar incompleto." => {
            "The app closed before finishing the save. The file may be incomplete."
        }
        "Conservar" => "Keep",
        "Descartar" => "Discard",
        "Guardado como {}" => "Saved as {}",
        "Supresión de ruido" => "Noise suppression",
        "Reduce el ruido de fondo del micrófono." => "Reduces microphone background noise.",
        "Plantilla del nombre" => "File name template",
        "Admite {fecha} y {hora} (o {date} y {time})." => {
            "Supports {fecha} and {hora} (or {date} and {time})."
        }
        "Carpeta" => "Folder",
        "Superpone la cámara en la esquina inferior derecha." => {
            "Overlays the camera in the bottom-right corner."
        }
        "Probar" => "Test",
        "No se detectan cámaras" => "No cameras detected",
        "Editor" => "Editor",
        "Cargando vista previa…" => "Loading preview…",
        "Reproducir" => "Play",
        "Recorte" => "Trim",
        "Inicio" => "Start",
        "Fin" => "End",
        "Exportar vídeo editado" => "Export edited video",
        "Exportando…" => "Exporting…",
        "Exportado: {}" => "Exported: {}",
        "Editar" => "Edit",
        "Maximizar" => "Maximize",
        "Restaurar" => "Restore",
        "Activa Cortar en el transporte y arrastra sobre la pista de cortes." => {
            "Enable Cut in the transport and drag on the cuts track."
        }
        "Se dibuja al reproducir: el trazo dura 3 s desde el cabezal." => {
            "Drawn during playback: each stroke lasts 3 s from the playhead."
        }
        "Atajos: Espacio reproducir/pausar · Ctrl+Z deshacer · Ctrl+Y rehacer · Ctrl+B dividir · F9 exportar." => {
            "Shortcuts: Space play/pause · Ctrl+Z undo · Ctrl+Y redo · Ctrl+B split · F9 export."
        }
        "Guardar" => "Save",
        "Rehacer" => "Redo",
        "Proyecto guardado: {}" => "Project saved: {}",
        "Trazos" => "Strokes",
        "Todo" => "All",
        "Abrir vídeo…" => "Open video…",
        "Abrir última grabación" => "Open last recording",
        "Arrastra los trazos y los extremos del recorte." => {
            "Drag the strokes and the trim handles."
        }
        "Cortes" => "Cuts",
        "Cortar" => "Cut",
        "Arrastra en la línea de tiempo para marcar el tramo que se elimina." => {
            "Drag on the timeline to mark the segment to remove."
        }
        "Se eliminan {} s" => "Removed: {} s",
        "Trazo" => "Stroke",
        "Corte" => "Cut",
        "Selección" => "Selection",
        "Eliminar trazo" => "Delete stroke",
        "Eliminar corte" => "Delete cut",
        "Selecciona un trazo o un corte en la línea de tiempo." => {
            "Select a stroke or a cut on the timeline."
        }
        "Exportar" => "Export",
        "Resaltar clics" => "Highlight clicks",
        "Dibuja un anillo al hacer clic durante la grabación." => {
            "Draws a ring on each click while recording."
        }
        "Marcador" => "Marker",
        "{} marcadores" => "{} markers",
        "Marcador en {}" => "Marker at {}",
        "Anotar" => "Annotate",
        "Anotando" => "Annotating",
        "Anotaciones" => "Annotations",
        "Deshacer" => "Undo",
        "Borrar todo" => "Clear all",
        "Lápiz" => "Pen",
        "Flecha" => "Arrow",
        "Rectángulo" => "Rectangle",
        "Texto" => "Text",
        "Contenido" => "Content",
        "Tamaño" => "Size",
        "Título" => "Title",
        "Marcadores: {}" => "Markers: {}",
        "Marca un momento para encontrarlo luego." => "Marks a moment so you can find it later.",
        "Cerrar" => "Close",
        "Procesando" => "Processing",
        "Guardado" => "Saved",
        "Error" => "Error",
        "Seleccionando zona" => "Selecting region",
        "Captura" => "Capture",
        "Pantalla" => "Screen",
        "Pantalla principal" => "Primary display",
        "Área" => "Area",
        "Zona" => "Region",
        "Ventana" => "Window",
        "Fotogramas por segundo" => "Frames per second",
        "Calidad" => "Quality",
        "Alta" => "High",
        "Equilibrada" => "Balanced",
        "Compacta" => "Compact",
        "bloqueado al grabar" => "locked while recording",
        "Arrastra sobre la pantalla." => "Drag on the screen.",
        "Elegir zona…" => "Select region…",
        "Introducir valores" => "Enter values",
        "Ventana a capturar" => "Window to capture",
        "Actualizar lista" => "Refresh list",
        "Elige una ventana…" => "Choose a window…",
        "No hay ventanas disponibles." => "No windows available.",
        "Elige una ventana para grabar" => "Choose a window to record",
        "minimizada" => "minimized",

        // -- Transporte y vista previa -------------------------------------
        "Grabar pantalla" => "Record screen",
        "cuenta atrás de 3 segundos" => "3-second countdown",
        "solo la zona elegida · cuenta atrás de 3 s" => {
            "selected region only · 3-second countdown"
        }
        "Detener grabación" => "Stop recording",
        "el video se guarda al detener" => "the video is saved when you stop",
        "Grabación en pausa" => "Recording paused",
        "pulsa Reanudar para continuar" => "press Resume to continue",
        "Pausar" => "Pause",
        "Reanudar" => "Resume",
        "en pausa" => "paused",
        "Comenzando…" => "Starting…",
        "pulsa el botón para cancelar" => "press the button to cancel",
        "Procesando video…" => "Processing video…",
        "cerrando el archivo MP4" => "finalizing the MP4 file",
        "Preparando la zona…" => "Preparing the region…",
        "capturando la pantalla" => "capturing the screen",
        "La vista previa aparece al grabar" => "The preview appears while recording",
        "La grabación comienza" => "Recording starts",
        "PAUSA" => "PAUSED",
        "Procesando…" => "Finishing…",
        "A" => "W",
        "L" => "H",

        // -- Pie y avisos ---------------------------------------------------
        "Nueva grabación" => "New recording",
        "Abrir carpeta" => "Open folder",
        "Volver" => "Back",
        "con advertencias" => "with warnings",
        "Grabando en" => "Recording to",
        "audio del sistema" => "system audio",
        "Listo para grabar · MP4 con H.264 y AAC" => "Ready to record · MP4 with H.264 and AAC",
        "Selecciona la zona en pantalla · Esc cancela" => {
            "Select the region on screen · Esc cancels"
        }
        "Captura guardada: {}" => "Screenshot saved: {}",
        "No se pudo guardar la captura: {}" => "Could not save the screenshot: {}",
        "El cierre del video tardó demasiado; puede seguir procesándose en segundo plano" => {
            "Closing the video took too long; it may still be processing in the background"
        }
        "El proceso de guardado terminó inesperadamente" => "The save process ended unexpectedly",

        // -- Selector de zona ----------------------------------------------
        "Arrastra para elegir la zona · Esc para cancelar" => {
            "Drag to select the region · Esc to cancel"
        }
        "La grabación comienza · Esc para cancelar" => "Recording starts · Esc to cancel",

        // -- Ajustes --------------------------------------------------------
        "Ajustes" => "Settings",
        "General" => "General",
        "Atajo" => "Shortcuts",
        "Atajos" => "Shortcuts",
        "Sistema, grabación y destino" => "System, recording and destination",
        "Sonido del sistema y micrófono" => "System sound and microphone",
        "Combinaciones globales" => "Global shortcuts",
        "Versión instalada y novedades" => "Installed version and updates",
        "Historial" => "History",
        "Acerca de" => "About",
        "Actualizaciones" => "Updates",
        "Los ajustes están bloqueados mientras se graba." => {
            "Settings are locked while recording."
        }
        "Apariencia" => "Appearance",
        "Tema" => "Theme",
        "Oscuro" => "Dark",
        "Claro" => "Light",
        "Idioma" => "Language",
        "Límites de grabación" => "Recording limits",
        "Detener a los" => "Stop after",
        "minutos · 0 = sin límite" => "minutes · 0 = no limit",
        "Detener al llegar a" => "Stop at",
        "MB · 0 = sin límite" => "MB · 0 = no limit",
        "Guardar límites" => "Save limits",
        "Graba lo que se reproduce en el equipo." => "Records what plays on the computer.",
        "Audio del sistema" => "System audio",
        "Micrófono" => "Microphone",
        "Nivel del micrófono" => "Microphone level",
        "Detectando sonido" => "Sound detected",
        "Sin señal: habla o reproduce algo" => "No signal: speak or play something",
        "Si no se mueve, revisa el micrófono elegido y los permisos de Windows." => {
            "If it doesn't move, check the selected microphone and Windows permissions."
        }
        "Mezcla el micrófono predeterminado con el audio del sistema." => {
            "Mixes the default microphone with system audio."
        }
        "Dispositivo de salida" => "Output device",
        "Dispositivo de micrófono" => "Microphone device",
        "Actualizar dispositivos" => "Refresh devices",
        "Predeterminado" => "Default",
        "Ganancia" => "Gain",
        "Nivel del audio" => "Audio level",
        "Grabar / detener" => "Record / stop",
        "Funciona desde cualquier aplicación." => "Works from any application.",
        "Captura instantánea" => "Screenshot",
        "Guarda un PNG de la pantalla sin grabar vídeo." => {
            "Saves a PNG of the screen without recording video."
        }
        "Pausar / reanudar" => "Pause / resume",
        "Solo actúa mientras se está grabando." => "Only works while recording.",
        "Pulsa la combinación…" => "Press the combination…",
        "Cambiar" => "Change",
        "Atajos globales no disponibles en este sistema" => {
            "Global shortcuts unavailable on this system"
        }
        "Atajos no registrados: {}" => "Shortcuts not registered: {}",
        "{} ocupado" => "{} in use",
        "Destino" => "Destination",
        "Carpeta de grabaciones" => "Recordings folder",
        "Cambiar carpeta…" => "Change folder…",
        "Próximo archivo" => "Next file",
        "Grabaciones recientes" => "Recent recordings",
        "Aún no hay grabaciones en esta carpeta." => "No recordings in this folder yet.",
        "Abrir" => "Open",
        "Borrar" => "Delete",
        "Grabador de pantalla con audio del sistema para Windows." => {
            "Screen recorder with system audio for Windows."
        }
        "Versión instalada: {}" => "Installed version: {}",
        "Buscar actualizaciones" => "Check for updates",
        "Comprobando GitHub…" => "Checking GitHub…",
        "Estás usando la última versión publicada." => {
            "You are using the latest published version."
        }
        "Hay una compilación actualizada de {} ({})" => "There is an updated build of {} ({})",
        "Versión {} disponible ({})" => "Version {} available ({})",
        "Descargar e instalar" => "Download and install",
        "Se instalará al cerrar la app y se abrirá sola." => {
            "It will install when the app closes and reopen itself."
        }
        "Se instalará al cerrar la app (con permiso si hace falta) y se abrirá sola." => {
            "It will install when the app closes (asking for permission if needed) and reopen itself."
        }
        "Se instalará al cerrar la app y se abrirá sola. Si Windows pide permiso de administrador, acéptalo." => {
            "It will install when the app closes and reopen itself. If Windows asks for administrator permission, accept it."
        }
        "Descargando actualización…" => "Downloading update…",
        "Descargando y preparando… si Windows pide permiso, acéptalo." => {
            "Downloading and preparing… if Windows asks for permission, accept it."
        }
        "Actualización preparada. Cerrando e instalando…" => {
            "Update ready. Closing and installing…"
        }
        "El actualizador dejó error-actualizacion.txt junto al ejecutable." => {
            "The updater left error-actualizacion.txt next to the executable."
        }
        "Abrir carpeta del proyecto" => "Open project folder",
        "Abrir página de descargas" => "Open download page",
        "Registro de diagnóstico" => "Diagnostic log",
        "Abrir registro" => "Open log",
        "Iniciar con Windows" => "Start with Windows",
        "Se abre automáticamente al iniciar sesión." => "Opens automatically when you sign in.",
        "Minimizar a la bandeja" => "Minimize to tray",
        "Al minimizar, la ventana se oculta junto al reloj." => {
            "When minimized, the window hides next to the clock."
        }
        "Sistema" => "System",
        "Mostrar Grabador Pro" => "Show Grabador Pro",
        "Salir" => "Exit",

        _ => return None,
    };
    Some(translation)
}
