# Contribuir a Cloakpad

Gracias por ayudar. Español primero; *English contributions are welcome too.*

## Compilar

Necesitas Windows 10/11, [Rust estable](https://rustup.rs) (MSVC) y WebView2. Para ejecutar el motor de verdad
también HidHide y ViGEmBus (ver [README](README.md)).

```
cargo build --release -p cloakpad-app -p cloakpad-cli   # target\release\cloakpad-app.exe
cargo run -p cloakpad-cli -- list                       # mandos detectados
cargo run -p cloakpad-cli -- selftest                   # crea Xbox 360 y DS4 virtuales (no necesita mando)
```

Instalador (NSIS) con [`tauri-cli`](https://tauri.app): `cargo install tauri-cli --version "^2" --locked` y luego
`cargo tauri build` dentro de `crates/cloakpad-app`. Proceso completo en [docs/RELEASE.md](docs/RELEASE.md).

## Tests

```
cargo test --workspace
```

Cubren la lógica pura (parsers de mandos, ajustes, políticas, mapeos). **No** cubren HidHide, ViGEmBus ni mandos
reales: eso se prueba a mano. En la UI, `I18N.selfTest()` en la consola de DevTools comprueba los diccionarios.

## Estructura

* `crates/cloakpad-core`: motor y plataforma (`platform/windows`, `platform/linux`).
* `crates/cloakpad-cli`: herramienta de línea de comandos (diagnóstico, `hh-restore`).
* `crates/cloakpad-app`: aplicación Tauri; la interfaz está en `ui/` (HTML/JS sin dependencias).

## Añadir un idioma

Sigue [`ui/I18N.md`](crates/cloakpad-app/ui/I18N.md): copia `es.js` a `ui/i18n/<código>.js` con **exactamente las mismas
claves**, registra el script en `index.html`, añade las etiquetas de la bandeja en `tray_labels()` (`src/main.rs`) y
comprueba `I18N.selfTest()` (en el CI: `node tools/check-i18n.js`). Las cadenas de «Instalar por mí» están en `ui/i18n/install.js`.

## Añadir un mando

1. Un mando HID estándar suele funcionar ya por el **lector genérico** (`generic.rs`). Antes de escribir código,
   pruébalo y abre un [informe de mando nuevo](.github/ISSUE_TEMPLATE/mando_nuevo.yml).
2. Si necesita protocolo propio: añade un parser puro en su propio módulo (como `switch.rs` o `dualshock.rs`) que
   convierta el informe de entrada en `PadState` (`pad.rs`), con **tests con informes de ejemplo**.
3. Registra su VID/PID en `devices::model_for` y el modelo en `PadModel` (`pad.rs`).
4. Un mando sin probar con hardware real se documenta como **experimental** en la UI y en el README.
5. Si un mando no se puede soportar aún, su VID/PID va a `devices::NOT_YET` con el motivo.

## Añadir un perfil a la biblioteca

La biblioteca (`profiles/*.json`, un archivo por entrada) se incrusta en el ejecutable: el efecto de red es que cualquiera
puede proponer un perfil por juego con un PR y todos lo añaden con un clic (*Ajustes > Perfiles > Biblioteca*). El formato
completo está en [`profiles/README.md`](profiles/README.md) (en inglés). En resumen:

1. En Cloakpad crea el perfil del juego, ajústalo y juega con él.
2. Pulsa **Compartir** en el perfil, pestaña *Entrada de biblioteca*, y guárdala como `profiles/<id>.json`.
3. Sustituye los `TODO` (descripción, autor, notas): el validador los rechaza mientras queden.
4. `verified: true` **solo** si lo has probado de verdad; entonces `notes` dice qué probaste y con qué mando. Si no, `verified: false`
   y `notes` empieza por «Untested». Nada de ajustes «perfectos» inventados.
5. `match` = nombre del proceso en minúsculas (Administrador de tareas > Detalles). Sin `match` es una plantilla genérica.
6. `cargo test -p cloakpad-core library` valida **todos** los archivos de `profiles/`; cualquier CI que ejecute `cargo test --workspace` lo comprueba en cada PR.

Si no puedes hacer un PR, abre una incidencia con el formulario [perfil nuevo](.github/ISSUE_TEMPLATE/perfil_nuevo.yml).

## Reglas

* Cloakpad no hace telemetría ni peticiones de red, salvo la única excepción de «Instalar por mí» (`cloakpad-core/src/install.rs`): solo al pulsar el botón, con `curl.exe` y una lista cerrada de direcciones. No añadas otras ni bibliotecas de red.
* Cualquier cambio que toque HidHide debe poder deshacerse (copia de seguridad + restauración).
* Cambios pequeños y enfocados; describe cómo los probaste (la [plantilla de PR](.github/PULL_REQUEST_TEMPLATE.md) ayuda).
