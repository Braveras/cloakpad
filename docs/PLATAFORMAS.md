# Plataformas

**Decisión del dueño:** solo se distribuye **Windows**. Linux existe como código **experimental, sin binarios ni
instalador** y macOS **no está soportado ni se distribuye**.

| Sistema | Estado | Distribución | Ocultar el mando físico | Mando virtual |
|---|---|---|---|---|
| Windows 10/11 | Soportado y probado (Switch Pro verificado; el resto de mandos, experimental) | Instalador NSIS (ver [RELEASE.md](RELEASE.md)) | HidHide (IOCTL) | ViGEmBus |
| Linux | **Experimental**: portado y comprobado con `cargo check`, **nunca ejecutado contra el kernel ni con mandos reales** (ver «Qué falta verificar») | **Sin binarios**: solo desde el código fuente, bajo tu responsabilidad | evdev `EVIOCGRAB` | uinput (`/dev/uinput`) |
| macOS | **No soportado** (el código compila, pero todo devuelve un error claro) | **No se distribuye** | — | — |

macOS: «macOS aún no está soportado: no hay una forma estándar de crear un mando virtual sin un driver
firmado.» Crear un mando virtual allí exige una extensión de DriverKit firmada con un entitlement de Apple;
no hay planes de hacerlo.

El instalador de Windows (`cargo tauri build`) es el único artefacto que se publica. Los textos de la interfaz
y el README describen el flujo de Windows (HidHide + ViGEmBus); en Linux algunos avisos no aplican.

## Arquitectura

Todo lo que depende del sistema vive en `crates/cloakpad-core/src/platform/`. El motor (`engine.rs`) y la
lógica pura (`policy`, `tuning`, `settings`, `pad`, `output` —informes—, parsers `switch`/`dualshock`/`generic`)
no conocen la plataforma. `lock`, `launch`, `autostart`, `procs`, `cloak` son fachadas finas sobre `platform`.

```
platform/
  mod.rs        contrato (traits Hider y VirtualGamepad + funciones comunes) y selección del backend por cfg
  paths.rs      carpeta de ajustes (APPDATA en Windows; XDG en Linux), funciones puras
  windows/      HidHide, ViGEmBus, Toolhelp/EnumWindows, registro, mutex, rundll32/joy.cpl, probe
  linux/        abi (ioctl/uinput), mapping (PadState→evdev), ids (sysfs), procinfo (/proc), desktop (autostart),
                udev (regla y mensajes); y solo con cfg(linux): hide, virtual_pad, system, sys, backend
  unsupported.rs  cualquier otro sistema (macOS…)
```

El contrato (mismas firmas en cada backend; el compilador lo comprueba): `Hider`/`HideGuard`,
`VirtualGamepad`/`VirtualPad`, `hider_ready`, `virtual_check`/`virtual_ready`, `has_pending_backup`/`restore`/
`restore_forced`, `running_exes`, `visible_apps`, `autostart_*`, `InstanceLock`/`focus_primary`,
`open_url_unchecked`, `open_game_controllers`, `config_dir`, `backend_checks`, `visibility_checks`,
`instance_id_from_hid_path`/`device_key`/`is_virtual`, `status_report`, `HIDER_NAME`/`VIRTUAL_NAME`.

El código de `platform::linux` que solo usa la biblioteca estándar se compila **también en Windows**, para
poder ejecutar sus tests aquí. Las dependencias por plataforma están en `Cargo.toml`
(`vigem-client` y `windows-sys` solo en Windows; `libc` solo en Linux).

Cfg de prueba: `RUSTFLAGS="--cfg cloakpad_force_unsupported"` fuerza el backend `unsupported` en cualquier
sistema (así se comprueba que compila sin macOS a mano).

## Linux

### Requisitos de compilación

* Núcleo y CLI: `build-essential pkg-config libudev-dev` (hidapi con backend hidraw).
* Aplicación (Tauri 2): además `libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libssl-dev libxdo-dev
  libayatana-appindicator3-dev`. **`libayatana-appindicator3` también hace falta en ejecución** para el icono de
  bandeja; si falta, Cloakpad arranca sin bandeja (el panic de `tray-icon` se captura en `main.rs`).
  En GNOME hace falta además la extensión «AppIndicator» para ver el icono.

```
cargo build --release -p cloakpad-cli -p cloakpad-app
```

### Permisos (udev, uinput)

Cloakpad necesita: escribir en `/dev/uinput` (crear el mando virtual), abrir `/dev/input/event*` del mando
(agarrarlo) y `/dev/hidraw*` (leerlo). La regla está en [`packaging/linux/99-cloakpad.rules`](../packaging/linux/99-cloakpad.rules)
y usa `TAG+="uaccess"`: da acceso al usuario de la sesión gráfica activa, sin añadirlo a grupos.

```
sudo cp packaging/linux/99-cloakpad.rules /etc/udev/rules.d/
sudo udevadm control --reload-rules && sudo udevadm trigger
echo uinput | sudo tee /etc/modules-load.d/uinput.conf && sudo modprobe uinput   # si /dev/uinput no existe
```

Después, desconectar y volver a conectar el mando. Para un mando no listado en la regla, añadir una línea con su
VID/PID (`lsusb`). El diagnóstico de la aplicación comprueba el acceso a `/dev/uinput`, a evdev y a hidraw y, si
falla, muestra en español qué regla instalar.

### Cómo funciona (y sus límites)

* **Ocultar = `EVIOCGRAB`** sobre todos los nodos evdev del mando (el mando, y panel táctil/sensores si los hay).
  Mientras dure el agarre, el kernel entrega los eventos solo a Cloakpad. Cloakpad sigue leyendo el mando por
  **hidraw** con hidapi (el agarre no lo afecta). *Restaurar = soltar el agarre*; se libera solo al morir el
  proceso, incluso con `kill -9`. Ventaja sobre HidHide: **un cierre brusco no deja nada modificado**, así que no hay copia de
  seguridad que restaurar (`has_pending_backup()` es siempre `false`).
* **Límite importante:** `EVIOCGRAB` no quita el dispositivo de la lista ni bloquea `/dev/hidraw*`. Los programas que
  leen el mando por hidraw (SDL con el driver HIDAPI para DualShock/DualSense/Switch Pro, Steam Input) **pueden seguir
  viéndolo**, y un juego puede enumerar primero el físico (mudo) y elegirlo. Mitigaciones: desactivar Steam Input
  para ese juego, lanzar con `SDL_JOYSTICK_HIDAPI=0` o `SDL_GAMECONTROLLER_IGNORE_DEVICES=0xVID/0xPID`. Una ocultación
  total exigiría un ayudante con privilegios de root (chmod/bind-mount del nodo), no implementado.
* **Mando virtual = uinput**, con la interfaz clásica (`uinput_user_dev`), VID/PID, nombre y capacidades exactos de
  un Xbox 360 (`045e:028e`, «Microsoft X-Box 360 pad») o un DualShock 4 (`054c:09cc`). La tabla del mapeo
  está documentada en `platform/linux/mapping.rs`. Detalle trampa: en evdev el botón Xbox X es `BTN_X` = 0x133 (que el
  kernel también llama `BTN_NORTH`) y el Y es `BTN_Y` = 0x134 (`BTN_WEST`); se usan esos códigos para el Xbox 360.
* **Identidad de dispositivos:** el id de un mando es `<padre sysfs>/<dispositivo HID>`
  (p. ej. `1-2:1.0/0003:054C:09CC.0005`); de él se sacan sus nodos en `/sys/bus/hid/devices/<hid>/input/input*/event*`.
  Los mandos virtuales (uhid, `/sys/devices/virtual/`) se excluyen de la lista.
* **Procesos y perfiles por juego:** se lee `/proc/*/exe`, `argv[0]` y `comm` y los nombres se normalizan igual que
  en Windows (minúsculas + `.exe`). Los juegos de Windows bajo **Wine/Proton** aparecen como `nombre.exe` en
  `/proc/<pid>/cmdline` (el `exe` es `wine64-preloader`); se usa ese nombre, así que un perfil `eldenring.exe` funciona
  igual con Steam/Proton. La lista «aplicaciones abiertas» no puede enumerar ventanas (no hay API portable en
  X11/Wayland): ofrece procesos de Wine/Proton y de bibliotecas Steam/Heroic/Lutris/GOG.
* **Autoarranque:** `~/.config/autostart/cloakpad.desktop` (respeta `$XDG_CONFIG_HOME` y `$APPIMAGE`).
* **Instancia única:** `flock` sobre `$XDG_RUNTIME_DIR/cloakpad.lock` (el kernel lo libera al morir el proceso).
  La segunda instancia no puede traer al frente la primera (Wayland no lo permite): simplemente termina.
* **URLs:** `xdg-open`, con la misma lista cerrada. **«Dispositivos de juego»:** no hay `joy.cpl`; se abre `jstest-gtk`
  si está instalado, y si no se explica cómo instalarlo.
* **Ajustes:** `$XDG_CONFIG_HOME/cloakpad` o `~/.config/cloakpad`.

### Qué falta verificar (no se pudo en la máquina de desarrollo, que es Windows)

Se comprobó con `cargo check --target x86_64-unknown-linux-gnu` (con el build script de hidapi sustituido por uno vacío,
porque no hay toolchain C cruzada) y se ejecutan en Windows todos los tests de las partes puras. **No se ha
ejecutado nunca el código que habla con el kernel:** agarre evdev, uinput, flock, xdg-open, lectura real de `/proc` y
sysfs, ni el diagnóstico. Tampoco se ha probado con mandos reales (el mapeo del DualShock 4 está escrito a partir del driver
`hid-sony`, de memoria). La UI sigue redactada para Windows en algunos textos (instalar HidHide/ViGEmBus, «Dispositivos de
juego de Windows»); en Linux esos avisos no aplican.

### Probar en Linux

```
cargo test --workspace                       # tests puros + los de ABI propios de Linux
cargo run -p cloakpad-cli -- hh-status       # estado del acceso a evdev/uinput
cargo run -p cloakpad-cli -- selftest        # crea Xbox 360 y DualShock 4 con uinput y lee los eventos de vuelta (no necesita mando)
cargo run -p cloakpad-cli -- list            # mandos detectados por hidraw
cargo run -p cloakpad-cli -- run 20 xbox360  # con un mando conectado: oculta, emula y muestra el estado cada segundo
```

Con `run` activo: `evtest` sobre el nodo del mando físico no debe mostrar eventos (agarrado) y `evtest` sobre
«Microsoft X-Box 360 pad» sí. `jstest-gtk` (o `sudo libinput debug-events`) muestra el virtual. Si ves el físico doble en un
juego, es el límite de hidraw explicado arriba.

## Conexión: USB, Bluetooth y Wi-Fi

* `DeviceInfo.bus` (`Usb | Bluetooth | Unknown`, `pad::Bus`): se deduce primero de la ruta / Instance ID (Windows:
  `BTHENUM`, el UUID del perfil HID `{00001124-0000-1000-8000-00805f9b34fb}` o `HID\VID_`; Linux: `/0005:` Bluetooth, `/0003:` USB)
  y, si no es concluyente, de `bus_type()` de hidapi 2.6. La interfaz lo muestra en «Tu mando».
* **Switch Pro por Bluetooth** (implementado y **verificado con mando real**: detección, botones, giroscopio, vibración y reconexión): sin comandos `0x80`; informe de salida `0x01` de
  49 bytes (contador, vibración neutra, subcomando `0x03` = `0x30`), luego `0x48` (vibración), `0x30` (luz de jugador),
  `0x40` (IMU) y lectura de la SPI; informe `0x30` con los mismos offsets que por USB; vibración por el informe `0x10`. Si el
  mando vuelve en modo simple (`0x3F`), se repite la orden. Fuente: dekuNukem, `bluetooth_hid_notes.md`, `imu_sensor_notes.md`.
* **DualShock 4 / DualSense por Bluetooth** (experimental, sin hardware): se activan leyendo el feature report `0x05`;
  informes `0x11` (offsets +2) y `0x31` (+1) de 78 bytes con CRC32 (semilla `0xA1` entrada, `0xA2` salida). Fuente: `hid-sony.c`
  y `hid-playstation.c`. La vibración de PlayStation sigue desactivada.
* **HidHide**: se ocultan todas las colecciones HID del mando (`DeviceInfo.all_ids`, mismo `device_key`); un mando USB y otro
  Bluetooth del mismo modelo tienen Instance ID distintos y no se confunden. La reconexión tras dormirse la hace el motor
  (escaneo cada 1-2 s, igual que por USB).
* **Wi-Fi**: ningún mando de PC habla Wi-Fi directo. Los inalámbricos con dongle USB (Xbox Wireless Adapter, 8BitDo 2.4G,
  Steam Controller) aparecen como USB HID/XInput: los HID los lee el lector genérico; los XInput de Xbox no se soportan como entrada.
* Diagnóstico: `cloakpad-cli pad-info [--probe]`.

## Windows

Sin cambios de comportamiento: HidHide + ViGEmBus, copia de seguridad de las listas de HidHide en
`%APPDATA%\cloakpad\hidhide-backup.txt` (restaurada tras un cierre brusco), mutex nombrado, registro `Run`,
prueba de visibilidad desde una copia del ejecutable en `%TEMP%`.
