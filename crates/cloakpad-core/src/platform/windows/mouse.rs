//! Windows backend: relative mouse movement with `SendInput` (for the gyro as a mouse).
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT};

/// The gyro mouse is available.
pub fn mouse_supported() -> bool { true }

/// Moves the pointer `dx`, `dy` pixels from wherever it is (x to the right, y downward). Errors
/// are ignored (e.g. protected or locked desktop: there is nothing to move).
pub fn mouse_move(dx: i32, dy: i32) {
    if dx == 0 && dy == 0 { return; }
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: 0, dwFlags: MOUSEEVENTF_MOVE, time: 0, dwExtraInfo: 0 } },
    };
    // SAFETY: `input` is a valid INPUT struct and the size passed is that of INPUT.
    unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32); }
}
