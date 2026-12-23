# Grabador Pro

Grabador de pantalla para Windows en Rust: captura la pantalla (o una ventana
concreta) y el audio que se reproduce en el equipo, y lo guarda como un único
video MP4 (H.264 + AAC).

La interfaz está construida con egui/eframe y tiene una estética de sala de
control de emisión: tinta azul profunda, acento bermellón para la grabación,
medidor de audio en verde azulado y timecode en monoespaciada. Incluye tema
oscuro y claro.

## Funciones

- Captura de cualquier monitor, con el cursor incluido.
- Grabación de una zona concreta: pulsa «Zona» para obtener una zona inicial
  editable con campos X/Y/ancho/alto, o «Elegir zona…» para arrastrar sobre
  el escritorio en pantalla completa.
- Grabación de una ventana concreta: elige «Ventana» y selecciona la ventana
  en la lista (se puede actualizar en cualquier momento).
- Pausa y reanudación: el tiempo pausado se recorta del video y del audio, así
  que la grabación resultante no contiene la pausa.
- Micrófono opcional: se mezcla con el audio del sistema (con saturación, sin
  distorsionar por desbordamiento), con selector de dispositivo y un medidor
  en vivo en Ajustes → Audio para comprobar que detecta sonido antes de grabar.
  Por defecto usa el micrófono «de comunicaciones» de Windows (donde suelen
  estar los auriculares inalámbricos) y la lista se refresca al conectarlos.
- Supresión de ruido opcional del micrófono (paso alto, puerta de ruido y
  normalización suave).
- Grabación segura: se escribe en un archivo temporal y solo se renombra al
  finalizar, para que un cierre brusco no deje un MP4 inválido. Al arrancar se
  detectan grabaciones interrumpidas y se pueden conservar o descartar.
- Cuenta atrás configurable (0–10 s) y plantilla de nombre de archivo con
  `{fecha}`/`{hora}` (o `{date}`/`{time}`).
- Límites opcionales de duración y tamaño: la grabación se detiene sola.
- Atajos globales configurables: grabar/detener (Alt+3), captura PNG (Alt+4)
  y pausar/reanudar (Alt+5).
- Historial de grabaciones recientes con miniatura, duración, resolución,
  apertura, borrado y acceso a la carpeta.
- Selección de dispositivo de salida y ganancia de audio.
- La ventana recuerda su posición y tamaño entre sesiones.
- HUD flotante al grabar con el tiempo transcurrido, pausa y parada, visible
  para ti pero excluido de la propia grabación.
- Ajustes persistentes entre sesiones (`%APPDATA%\GrabadorPro\config.txt`):
  atajos, carpeta, fps, calidad, audio, tema, idioma y geometría. En modo
  portable se guardan junto al ejecutable.
- Las opciones de captura (pantalla, área, fps y calidad) están en el panel
  principal; el resto de ajustes, en la ventana engranaje, con pestañas:
  General, Audio, Atajos, Historial, Acerca de y Actualizaciones.
- **Barra de menús** (Archivo, Editor, Herramientas, Ver y Ayuda): las
  acciones habituales (grabar, captura PNG, carpeta de salida, tema, idioma,
  registro, salir) viven fuera de Ajustes, que queda solo para configuración.
- Tema oscuro o claro e interfaz en español o inglés, con cambio inmediato.
- Arranque con Windows opcional (clave Run del usuario) y minimizar a la
  bandeja del sistema.
- Registro de diagnóstico (`grabador.log`, con rotación) y botón para abrirlo.
- Sección «Actualizaciones»: consulta la última release de GitHub, muestra la
  versión disponible y permite descargarla e instalarla: al cerrar la app se
  reemplaza el ejecutable y se abre sola.
- Audio del sistema por loopback WASAPI.
- Codificación MP4 en tiempo real con Media Foundation (H.264 + AAC),
  acelerada por hardware cuando está disponible.
- Vista previa en vivo durante la grabación, medidor de nivel de audio,
  tiempo transcurrido, FPS reales y tamaño del archivo.
- **Resaltado de clics** opcional: dibuja un anillo que se expande y desvanece en cada clic del ratón durante la grabación (útil para tutoriales). Usa la ruta de copia por CPU, así que conviene activarlo solo cuando se necesita.
- **Marcadores** durante la grabación (Alt+6 o el botón del transporte/HUD): guarda instantes concretos en los metadatos y los muestra en el historial.
- **Editor de la grabación**: desde el menú Editor (o el botón Editar al guardar), abre cualquier MP4, previsualízalo con audio, marca cortes, recorta inicio/fin, guarda el proyecto y exporta un MP4 nuevo con la calidad elegida.
- La ventana de Grabador Pro se excluye de la captura mientras graba, así que no aparece en el vídeo.
- **Webcam opcional** (interruptor en el panel de captura): superpone la cámara (esquina elegible o arrastrándola en la vista previa y en el HUD, que también se mueve); si no hay cámara, se graba sin ella.
- Cuenta atrás de 3 segundos, con opción de cancelar.

## Atajos

| Atajo | Acción |
| --- | --- |
| `Alt+3` (configurable) | Inicia la grabación al instante (o la detiene si ya graba) |
| `Alt+4` (configurable) | Guarda una captura PNG de la pantalla |
| `Alt+5` (configurable) | Pausa o reanuda la grabación en curso |
| `Esc` | Cancela la selección de zona |

## Requisitos

- Windows 10/11 (64 bits).
- Rust estable reciente (`cargo`, `rustc`).
- No hace falta FFmpeg: el encoder va integrado a través de Media Foundation.

## Instalación

Descarga desde la sección de releases del repositorio:

- **Instalador** (`GrabadorPro-Setup-0.21.0.exe`): instala en Archivos de programa
  con accesos directos y desinstalador.
- **Versión portable** (`GrabadorPro-Portable-0.21.0.zip`): descomprime y ejecuta
  `grabador-pro.exe`. Al incluir `portable.txt`, la configuración se guarda junto
  al ejecutable en lugar de en `%APPDATA%`.
- **Ejecutable suelto** (`grabador-pro.exe`): no necesita instalación.

## Compilar y ejecutar

```powershell
cargo run --release
```

o para generar el ejecutable:

```powershell
cargo build --release
# queda en target\release\grabador-pro.exe
```

## Modos de diagnóstico

```powershell
# Enumera pantallas y prueba el loopback de audio
cargo run -- --selftest

# Lista las ventanas capturables
cargo run -- --list-windows

# Graba N segundos sin interfaz (útil para verificar el pipeline)
cargo run -- --record-seconds 5 --out C:\ruta\prueba.mp4

# Igual, pero grabando solo una zona: x,y,ancho,alto en píxeles
cargo run -- --record-seconds 5 --region 200,150,800,500 --out C:\ruta\zona.mp4

# Grabando una ventana concreta (por parte del título)
cargo run -- --record-seconds 5 --window "Bloc de notas" --out C:\ruta\ventana.mp4

# Con pausa de N segundos y micrófono mezclado
cargo run -- --record-seconds 5 --pause-seconds 3 --mic --out C:\ruta\pausa.mp4
```

## Estructura

```
src/
  main.rs              Raíz de composición y modos de diagnóstico
  domain/              Tipos y reglas puras (captura, configuración, grabación)
  application/         Puertos (trait) y caso de uso de grabación
  platform/            Adaptadores de Windows (WGC, WASAPI, GitHub, bandeja…)
  ui/                  Interfaz egui
    app/               Vistas: hud, selector, vista previa, ajustes, captura,
                       transporte, cabecera/pie
    theme.rs           Paleta conmutable (oscuro/claro)
    widgets.rs         Controles dibujados a mano
    i18n.rs            Traducción de la interfaz al inglés
```

Consulta [ARCHITECTURE.md](ARCHITECTURE.md) para el detalle de capas, puertos y
cómo se aplican los principios SOLID.

## Cómo funciona

1. `windows-capture` abre la sesión de Windows Graphics Capture sobre el
   monitor o la ventana elegida y entrega cada frame al `VideoEncoder`
   integrado.
2. En paralelo, un hilo abre el dispositivo de salida por WASAPI en modo
   loopback, pide a Windows PCM 16 bits estéreo a 48 kHz y envía los bloques al
   mismo encoder; si el micrófono está activo, se suma antes de codificar.
   Cuando no suena nada, inserta silencio para conservar la línea de tiempo.
3. Media Foundation comprime el video y el audio y escribe el MP4 final.

## Notas

- El audio capturado es el de los altavoces del equipo; el micrófono es
  opcional y se mezcla encima.
- Si el archivo se corta de forma abrupta (cierre forzado de la app), el MP4
  puede quedar incompleto: detén la grabación con el botón antes de salir.
- Los ajustes se aplican a la siguiente grabación, no a la que está en curso.
- Al terminar de grabar una zona, el área vuelve a «Pantalla completa» para
  que la siguiente grabación no se limite sin querer a ese recorte.
- Los errores técnicos del motor de captura pueden aparecer en español aunque
  la interfaz esté en inglés.
