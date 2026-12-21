# Grabador Pro

Grabador de pantalla para Windows en Rust: captura la pantalla y el audio que
se reproduce en el equipo, y lo guarda como un único video MP4 (H.264 + AAC).

La interfaz está construida con egui/eframe y tiene una estética de sala de
control de emisión: tinta azul profunda, acento bermellón para la grabación,
medidor de audio en verde azulado y timecode en monoespaciada.

## Funciones

- Captura de cualquier monitor, con el cursor incluido.
- Grabación de una zona concreta: pulsa «Zona» para obtener una zona inicial
  editable con campos X/Y/ancho/alto, o «Elegir zona…» para arrastrar sobre
  el escritorio en pantalla completa.
- Grabación segura: se escribe en un archivo temporal y solo se renombra al
  finalizar, para que un cierre brusco no deje un MP4 inválido.
- Límites opcionales de duración y tamaño: la grabación se detiene sola.
- Atajo global configurable para grabar/detener (Alt+3) y otro para guardar
  una captura PNG instantánea (Alt+4).
- Historial de grabaciones recientes con apertura y borrado.
- Selección de dispositivo de salida y ganancia de audio.
- La ventana recuerda su posición y tamaño entre sesiones.
- HUD flotante al grabar con el tiempo transcurrido y botón de parada,
  visible para ti pero excluido de la propia grabación.
- Atajo global Alt+3: inicia (o detiene) la grabación desde cualquier aplicación.
  Se puede cambiar desde Ajustes → Atajo.
- Ajustes persistentes entre sesiones (`%APPDATA%\GrabadorPro\config.txt`):
  atajo, carpeta, fps, calidad y audio.
- Las opciones de captura (pantalla, área, fps y calidad) están en el panel
  principal; el resto de ajustes, en la ventana engranaje.
- Secciones «Acerca de» y «Actualizaciones». El botón consulta la última
  release de GitHub, muestra la versión disponible y permite descargarla e
  instalarla: al cerrar la app se reemplaza el ejecutable y se abre sola.
- Audio del sistema por loopback WASAPI (sin micrófono ni virtual cable).
- Codificación MP4 en tiempo real con Media Foundation (H.264 + AAC),
  acelerada por hardware cuando está disponible.
- Vista previa en vivo durante la grabación, medidor de nivel de audio,
  tiempo transcurrido, FPS reales y tamaño del archivo.
- Ajustes: pantalla, zona o pantalla completa, 30/60 fps, calidad (Alta /
  Equilibrada / Compacta), activar audio y carpeta de destino.
- Cuenta atrás de 3 segundos, con opción de cancelar.
- Todo el texto de la interfaz en español.

## Atajos

| Atajo | Acción |
| --- | --- |
| `Alt+3` (configurable) | Inicia la grabación al instante (o la detiene si ya graba) |
| `Alt+4` (configurable) | Guarda una captura PNG de la pantalla |
| `Esc` | Cancela la selección de zona |

## Requisitos

- Windows 10/11 (64 bits).
- Rust estable reciente (`cargo`, `rustc`).
- No hace falta FFmpeg: el encoder va integrado a través de Media Foundation.

## Instalación

Descarga desde la sección de releases del repositorio:

- **Instalador** (`GrabadorPro-Setup-0.1.2.exe`): instala en Archivos de programa
  con accesos directos y desinstalador.
- **Versión portable** (`GrabadorPro-Portable-0.1.2.zip`): descomprime y ejecuta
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

# Graba N segundos sin interfaz (útil para verificar el pipeline)
cargo run -- --record-seconds 5 --out C:\ruta\prueba.mp4

# Igual, pero grabando solo una zona: x,y,ancho,alto en píxeles
cargo run -- --record-seconds 5 --region 200,150,800,500 --out C:\ruta\zona.mp4
```

## Estructura

| Archivo            | Responsabilidad                                                        |
| ------------------ | ---------------------------------------------------------------------- |
| `src/main.rs`      | Punto de entrada, modos `--selftest` y `--record-seconds`.              |
| `src/app.rs`       | Interfaz egui, estados de la grabación y ajustes.                        |
| `src/recorder.rs`  | Captura WGC, encoder MP4 y estado compartido entre hilos.                |
| `src/audio.rs`     | Loopback WASAPI del audio del sistema (48 kHz, estéreo, 16 bits).        |
| `src/theme.rs`     | Paleta, tipografía y estilos.                                            |
| `src/widgets.rs`   | Botón de grabación, interruptor, segmentos, medidor de audio, píldoras. |

## Cómo funciona

1. `windows-capture` abre la sesión de Windows Graphics Capture sobre el
   monitor elegido y entrega cada frame (por GPU) al `VideoEncoder` integrado.
2. En paralelo, un hilo abre el dispositivo de salida por WASAPI en modo
   loopback, pide a Windows PCM 16 bits estéreo a 48 kHz y envía los bloques al
   mismo encoder. Cuando no suena nada, inserta silencio para conservar la
   línea de tiempo del video.
3. Media Foundation comprime el video y el audio y escribe el MP4 final.

## Notas

- El audio capturado es el de los altavoces del equipo; no se graba el
  micrófono.
- Si el archivo se corta de forma abrupta (cierre forzado de la app), el MP4
  puede quedar incompleto: detén la grabación con el botón antes de salir.
- Los ajustes se aplican a la siguiente grabación, no a la que está en curso.
- Al terminar de grabar una zona, el área vuelve a «Pantalla completa» para
  que la siguiente grabación no se limite sin querer a ese recorte.
