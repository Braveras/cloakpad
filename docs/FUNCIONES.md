# Funciones añadidas (vibración, turbo, capas Shift)

Orden de los ajustes de botones (`crates/cloakpad-core/src/tuning.rs`, `apply_at`): intercambios -> forma de sticks -> giroscopio (se suma al stick derecho ya formado) -> Shift/remapeo -> turbo.

## Vibración de vuelta al mando físico
- `rumble.rs`: lógica pura (tipos `Vibration`, escalado de fuerza, codificación HD del Switch Pro con la fuente dekuNukem en los comentarios, `RumbleDriver`: contador 0-15, <= 60 informes/s, refresco cada 50 ms, apagado forzado). Informes de DualShock 4/DualSense: solo formato, desactivados (`EXPERIMENTAL_PS_RUMBLE = false` en `engine.rs`).
- `VirtualGamepad::vibration()` (en `platform/mod.rs`) entrega un canal con la vibración del juego. Windows: solo salida Xbox 360 (notificaciones de `vigem-client`; la crate no las expone para el DualShock 4). Linux/otros: `None`.
- Ajustes: `rumble_enabled` (true), `rumble_strength` 0..100 (100). UI: Ajustes > General > Vibración, con «Probar vibración» (comando `test_rumble`, 0,4 s).
- Se apaga al parar el juego, desactivar Cloak, perder o cambiar de mando y cerrar.

## Turbo
- `Tuning`: `turbo_buttons`, `turbo_hz` (1-30, 10 por defecto), `turbo_mode` (`hold` | `toggle`). Actúa sobre el botón de salida (tras remapear). Estado en `TuningState` (propiedad del motor); el tiempo entra como `now_ms`.
- UI: Ajustes > Botones > Turbo.

## Capas Shift
- `Tuning`: `shift_button` (ninguno por defecto) y `shift_remap`. El botón Shift no llega al juego; solo «mantener».
- UI: Ajustes > Botones > Capa Shift (segunda tabla con el mismo componente que el remapeo). El monitor en vivo (Experto) muestra «Shift activo/inactivo».

## Giroscopio (Switch Pro)
- **Lectura** (`switch.rs`): en el handshake se activa el IMU (subcomando `0x40`) y se lee la calibración de la SPI con el subcomando `0x10` (usuario `0x8026` si empieza por `B2 A1`; si no, fábrica `0x6020`; si el mando no responde o los valores son absurdos, calibración teórica y la conexión sigue). El informe `0x30` trae 3 muestras de IMU (bytes 13..49, i16 LE: acelerómetro xyz + giro xyz); se promedian por informe. Si algún programa (Steam al reaparecer el mando, etc.) apaga el IMU, el informe sigue llegando con ceros: tras 30 informes seguidos a cero se reenvía `0x40` (como mucho 1/s).
- **Conversión** (comentarios de `switch.rs`): acelerómetro `g = raw * 4 / coef` (coef 16384 -> 1/4096 g/LSB; el «origen» de la SPI no se resta: en el mando real daba 0,89 g en reposo y sin restarlo 1,02 g); giro `°/s = (raw - origen) * 936 / (coef - origen)` (coef de fábrica 15335 -> 0,0610 °/s/LSB = 2000/32768; calibración teórica: origen 0, coef 15335). `imu_axes()` fija los ejes canónicos (x derecha, y delante, z arriba, giro con la mano derecha).
- **Canal propio**: `pad::Motion { gyro [°/s], accel [g] }` (no entra en `PadState`, que es `Copy` y va al mando virtual). `Input::take_motion()` -> motor -> `Snapshot.motion` (UI) y `tuning::apply_motion`. `PadModel::has_motion()` (solo Switch Pro; el comentario explica cómo añadir DS4/DualSense) -> `DeviceView.has_motion`.
- **Sesgo en reposo**: `SwitchPad::calibrate_gyro()` mide 0,8 s; solo acepta si el ruido es <= 1,5 °/s por eje y el sesgo <= 30 °/s (si no, conserva el anterior: estado `warn`). Se ejecuta al conectar y con el botón «Calibrar giroscopio» (comando `calibrate_gyro`, estado en `Snapshot.gyro_calib` con los mismos `running/done/warn/error/na` que `calib`; independiente de la calibración de sticks).
- **Procesado** (`gyro.rs`, puro; el tiempo entra como `now_ms`, el intervalo se limita a 1..40 ms): ejes + inversiones -> zona muerta radial en °/s con reescalado -> suavizado exponencial -> sensibilidad -> tope radial. `Tuning.gyro` (`GyroTuning`, serde default, saneado, por perfil): `mode` (`off` por defecto | `stick` | `mouse`), `axes` (`turn` = guiñada+cabeceo | `tilt` = alabeo+cabeceo), `sensitivity` (0,1-10; stick: 1,0 = 100 °/s al tope; ratón: 4 px/grado), `deadzone` (0-20 °/s, 2 por defecto), `smoothing` (0-100 %, 100 % = 150 ms), `invert_x/y`, `limit` (10-100 %), `button` + `gate` (`hold`: solo actúa mientras se mantiene; `disable`: actúa salvo mientras se pulsa; el botón no se consume).
- **Orden**: el giro se suma al stick derecho DESPUÉS de dar forma a los sticks (no pasa por la zona muerta ni la curva del stick físico) y antes de Shift/remapeo; ver la cabecera de `tuning.rs`.
- **Ratón**: `platform::mouse_supported()` / `mouse_move(dx, dy)` (Windows: `SendInput` relativo; Linux y otros: no disponible). Solo se mueve con Cloak activo. `Snapshot.mouse_supported` deshabilita la opción en la UI.
- **UI**: pestaña «Giroscopio» (visible solo si el mando tiene IMU; con selector de perfil como Sticks/Botones). Es una pestaña propia y no una sección de Sticks porque tiene su propio modo, 7 ajustes, un visor y su calibración, y Sticks ya está llena. Incluye el visor en vivo de los 3 ejes del giro y del acelerómetro, el ángulo acumulado (aproximado, para comprobar la escala girando el mando 90°) y «Calibrar giroscopio».
- **CLI**: `cloakpad-cli imu [s]` resume con el mando quieto: calibración usada, sesgo, ruido, |a| (debe salir ≈ 1 g) y gravedad por eje.
- Medido con el Switch Pro real (calibración de fábrica leída de la SPI): |a| = 1,021 g (desv. 0,0006), gravedad (-0,169; -0,001; +1,007) g con el mando sobre la mesa, ruido del giro 0,04-0,05 °/s, sesgo (-0,09; 0,03; -0,46) °/s, 74 informes/s.


## «Usar el mando directamente» por perfil (paso-a-través)
- **Motivo**: los juegos y emuladores de Nintendo (Dolphin, Cemu, Yuzu/Ryujinx…) y los juegos con soporte nativo de Switch Pro usan el giroscopio y la vibración HD del propio mando. El mando virtual Xbox 360/DS4 no los transporta (`vigem-client` no expone el informe ampliado de DS4), así que con Cloak activo se perderían.
- **Ajuste**: `Profile.passthrough` (bool, `false` por defecto con `serde(default)`; archivos y exportaciones antiguas cargan sin él). Al sanear, un perfil con `passthrough` descarta `output` y `tuning` propios. Exportar/importar lo incluyen porque comparten `Profile`.
- **Política** (`policy.rs`, pura): mientras un perfil `passthrough` activado tenga su ejecutable en marcha, `Decision.active = false` y `Decision.paused_by = Some(nombre)`, aunque el botón esté encendido o corra un perfil automático (el paso-a-través manda). Los perfiles `passthrough` no se emparejan como perfil normal. Al cerrarse el juego se mantiene la pausa `GRACE_MS` (3 s; evita parpadeos al relanzar) y luego Cloak vuelve a lo que tendría sin él: el manual sigue encendido, o se aplica el perfil automático que siga abierto. `paused_by` solo se informa si, sin el perfil, Cloak estaría activo (con Cloak apagado no hay nada que pausar). Encender el botón durante la pausa se conserva y se activa al terminar.
- **Motor** (`engine.rs`): no necesita ruta nueva; `want = false` suelta la emulación y HidHide se restaura por la ruta normal de desactivación (`emu = None`). `Snapshot.paused_by` → `Status.paused_by` (app).
- **Comando**: `set_profile_passthrough(id, on)`.
- **UI**: en Ajustes → Experto, sección «Usar el mando directamente» con una casilla por perfil (se movió allí a propósito: solo sirve si dejas Cloak siempre activo; si no, basta con no activarlo para ese juego). Con la casilla marcada se oculta el selector de salida del perfil y este desaparece del selector «Ajustes de» (Sticks/Botones/Giroscopio). Botón principal en pausa: «En pausa: «perfil»» (pulsado; clic = desactivar del todo, con tooltip), y nota inferior «Pausado: «perfil» usa el mando directamente…». La bandeja trata «pausado» como encendido para su conmutador.
- **Textos**: claves `go.paused`, `go.pausedtip`, `note.paused`, `pf.direct.badge`, `ex.direct*` en los 8 idiomas (ver `ui/I18N.md`).
