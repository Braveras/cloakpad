//! Backend Windows: movimiento relativo del ratón con `SendInput` (para el giroscopio como ratón).
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT};

/// El ratón del giroscopio está disponible.
pub fn mouse_supported() -> bool { true }

/// Mueve el puntero `dx`, `dy` píxeles respecto a donde esté (x a la derecha, y hacia abajo). Los errores
/// se ignoran (p. ej. escritorio protegido o bloqueado: no hay nada que mover).
pub fn mouse_move(dx: i32, dy: i32) {
    if dx == 0 && dy == 0 { return; }
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: 0, dwFlags: MOUSEEVENTF_MOVE, time: 0, dwExtraInfo: 0 } },
    };
    // SAFETY: `input` es una estructura INPUT válida y el tamaño pasado es el de INPUT.
    unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32); }
}
