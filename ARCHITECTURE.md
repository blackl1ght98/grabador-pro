# Arquitectura de Grabador Pro

El proyecto sigue una arquitectura en capas al estilo Clean Architecture:
las dependencias apuntan siempre hacia dentro (UI → Aplicación → Dominio;
Infraestructura → Aplicación → Dominio).

```
            ┌─────────────────────────────┐
            │  ui/ (presentación egui)    │
            └──────────────┬──────────────┘
                           │ usa
            ┌──────────────▼──────────────┐
            │  application/ (puertos y    │
            │  casos de uso)              │
            └───────┬─────────────▲───────┘
                    │ usa         │ implementa
        ┌───────────▼──────┐  ┌───┴──────────────────┐
        │  domain/          │  │  platform/ (Windows) │
        │  datos y reglas   │  │  WGC, WASAPI, DWM…   │
        └───────────────────┘  └──────────────────────┘
```

`main.rs` es la raíz de composición: crea los adaptadores concretos y los
inyecta en la UI como `trait objects`.

## Capas

| Capa | Carpeta | Responsabilidad |
| --- | --- | --- |
| Dominio | `src/domain` | Tipos y reglas puras: región, calidad, modos, petición de grabación, configuración como dato. Sin Windows, egui ni disco. |
| Aplicación | `src/application` | Puertos (`ports.rs`) y caso de uso de grabación (`recording.rs`). Solo depende del dominio. |
| Infraestructura | `src/platform` | Adaptadores de Windows: captura WGC + encoder, WASAPI, bandeja, registro, GitHub, archivos, DWM. |
| Presentación | `src/ui` | Interfaz egui: tema, widgets, traducciones y vistas de `app/`. |

## Puertos y adaptadores

| Puerto (`application/ports.rs`) | Adaptador (`platform/…`) |
| --- | --- |
| `RecordingEngine` / `RecordingHandle` / `RecordingBackend` | `recorder.rs` (`WindowsRecordingEngine`, `Recorder`, `Shared`) |
| `ConfigRepository` | `config_store.rs` (`FileConfigRepository`) |
| `WindowCatalog` | `window_catalog.rs` (`WindowsWindowCatalog`) |
| `MonitorCatalog` | `recorder.rs` (`WindowsMonitors`) |
| `AudioDeviceCatalog` / `MicLevelService` | `audio.rs` (`WasapiAudioDevices`, `MicMonitor`) |
| `UpdateService` | `updater.rs` (`GitHubUpdater`) |
| `ScreenshotService` | `screenshot.rs` (`PngScreenshotService`) |
| `TrayService` | `tray.rs` (`SystemTray`) |
| `AutostartService` | `autostart.rs` (`RegistryAutostart`) |
| `DiagnosticsService` | `diagnostics.rs` (`FileDiagnostics`) |

La UI habla únicamente de estos trait: no importa `wasapi`, `windows_capture`
ni el registro de Windows. La gestión de su propia ventana nativa (excluirla de
la captura, ocultarla en la bandeja, recordar su geometría) sí usa Win32
directamente, porque forma parte del adaptador de presentación.

## SOLID en el código

- **S (responsabilidad única)**: cada vista de `ui/app/` (hud, selector,
  vista previa, ajustes, captura, transporte, cabecera/pie) tiene un cometido;
  el dominio no sabe de IO y la plataforma no sabe de UI. Las funciones de
  audio se limitan a audio y las de ventanas a ventanas.
- **O (abierto/cerrado)**: la UI no cambia cuando se añade un adaptador; se
  añade una implementación de puerto y se inyecta en `main`.
- **L (sustitución de Liskov)**: los `Box<dyn Puerto>` aceptan cualquier
  implementación (la real de Windows o una de prueba) sin cambiar la UI.
- **I (segregación de interfaces)**: puertos pequeños y específicos
  (`TrayService`, `AutostartService`, `UpdateService`…) en vez de un único
  «servicio de sistema» gigante.
- **D (inversión de dependencias)**: dominio y aplicación no conocen la
  infraestructura; esta implementa los puertos definidos en la aplicación y
  `main` los conecta.

## Flujo de una grabación

1. La UI construye un `domain::recording::RecordingRequest` con lo elegido.
2. `application::recording::RecordingSession::start(engine, request)` pide la
   grabación al `RecordingEngine` inyectado.
3. El adaptador de Windows (`platform::recorder`) captura por WGC, codifica a
   MP4 y mezcla el audio de WASAPI.
4. La UI consulta el estado a través de `RecordingBackend` y, al terminar,
   `RecordingSession::finish()` cierra el archivo y devuelve la ruta final.
