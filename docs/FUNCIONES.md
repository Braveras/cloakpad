# Funciones añadidas (vibración, turbo, capas Shift)

Orden de los ajustes de botones (`crates/cloakpad-core/src/tuning.rs`, `apply_at`): intercambios -> forma de sticks -> Shift/remapeo -> turbo.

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
