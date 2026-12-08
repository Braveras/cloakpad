//! Windows backend: virtual controller with ViGEmBus (vigem-client).
use crate::output::{to_ds4, to_xbox, OutputKind};
use crate::pad::PadState;
use crate::platform::VirtualGamepad;
use crate::rumble::Vibration;
use std::sync::mpsc::{self, Receiver};
use vigem_client::{Client, DS4Report, DualShock4Wired, TargetId, XButtons, XGamepad, Xbox360Wired};

/// Does ViGEmBus respond? The message is ready to display.
pub fn virtual_check() -> Result<(), String> {
    Client::connect().map(|_| ()).map_err(|e| format!("Couldn’t connect to ViGEmBus: {e}"))
}

/// Virtual controller connected to the system.
pub enum VirtualPad {
    Xbox(Xbox360Wired<Client>),
    Ds4(DualShock4Wired<Client>),
}

/// Right after ViGEmBus is installed the bus answers, but plugging a controller can fail for a few seconds
/// (a field report: `WinError(483)` on the first start). These errors are retried a few times before giving up.
const PLUG_ATTEMPTS: u32 = 6;
const PLUG_PAUSE: std::time::Duration = std::time::Duration::from_millis(600);

/// Errors worth retrying: the driver answered but is not ready. A missing or incompatible bus is not.
fn transient(e: &vigem_client::Error) -> bool {
    matches!(e, vigem_client::Error::WinError(_) | vigem_client::Error::TargetNotReady)
}

fn plug_once(kind: OutputKind) -> Result<VirtualPad, vigem_client::Error> {
    let client = Client::connect()?;
    match kind {
        OutputKind::Xbox360 => {
            let mut v = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
            v.plugin()?;
            v.wait_ready()?;
            Ok(VirtualPad::Xbox(v))
        }
        OutputKind::DualShock4 => {
            let mut v = DualShock4Wired::new(client, TargetId::DUALSHOCK4_WIRED);
            v.plugin()?;
            v.wait_ready()?;
            Ok(VirtualPad::Ds4(v))
        }
    }
}

impl VirtualGamepad for VirtualPad {
    fn plug(kind: OutputKind) -> Result<Self, String> {
        let mut attempt = 1;
        loop {
            match plug_once(kind) {
                Ok(v) => return Ok(v),
                Err(e) if transient(&e) && attempt < PLUG_ATTEMPTS => {
                    crate::applog::warn(format!("Virtual controller not ready yet (attempt {attempt}/{PLUG_ATTEMPTS}): {e:?}"));
                    attempt += 1;
                    std::thread::sleep(PLUG_PAUSE);
                }
                Err(e) if transient(&e) => {
                    return Err(format!("The ViGEmBus driver isn’t ready yet (Windows may still be setting it up). Cloakpad will try again shortly. ({e:?})"));
                }
                Err(e @ (vigem_client::Error::BusNotFound | vigem_client::Error::BusAccessFailed(_) | vigem_client::Error::BusVersionMismatch)) => {
                    return Err(format!("Couldn’t connect to ViGEmBus: {e:?}"));
                }
                Err(e) => return Err(format!("Couldn’t create the virtual controller: {e:?}")),
            }
        }
    }

    fn update(&mut self, p: &PadState) {
        match self {
            VirtualPad::Xbox(v) => {
                let r = to_xbox(p);
                let _ = v.update(&XGamepad {
                    buttons: XButtons { raw: r.buttons },
                    left_trigger: r.left_trigger,
                    right_trigger: r.right_trigger,
                    thumb_lx: r.thumb_lx,
                    thumb_ly: r.thumb_ly,
                    thumb_rx: r.thumb_rx,
                    thumb_ry: r.thumb_ry,
                });
            }
            VirtualPad::Ds4(v) => {
                let r = to_ds4(p);
                let _ = v.update(&DS4Report {
                    thumb_lx: r.thumb_lx,
                    thumb_ly: r.thumb_ly,
                    thumb_rx: r.thumb_rx,
                    thumb_ry: r.thumb_ry,
                    buttons: r.buttons,
                    special: r.special,
                    trigger_l: r.trigger_l,
                    trigger_r: r.trigger_r,
                });
            }
        }
    }

    /// XInput slot (Xbox 360 only; the DualShock 4 does not use XInput).
    fn xinput_slot(&mut self) -> Option<u32> {
        match self { VirtualPad::Xbox(v) => v.get_user_index().ok(), VirtualPad::Ds4(_) => None }
    }

    fn unplug(&mut self) {
        match self { VirtualPad::Xbox(v) => { let _ = v.unplug(); } VirtualPad::Ds4(v) => { let _ = v.unplug(); } }
    }

    /// Xbox 360: `vigem-client` (feature `unstable_xtarget_notification`) reports every motor change
    /// (0..=255) on its own thread, which ends by itself when the virtual controller disconnects (the pending
    /// request is aborted). DualShock 4: the library does not expose it → `None`.
    fn vibration(&mut self) -> Option<Receiver<Vibration>> {
        let VirtualPad::Xbox(v) = self else { return None };
        let req = v.request_notification().ok()?;
        let (tx, rx) = mpsc::channel();
        // the thread is not joined: it ends by itself when the request is aborted on disconnect
        req.spawn_thread(move |_, n| { let _ = tx.send(Vibration { large: n.large_motor, small: n.small_motor }); });
        Some(rx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// End to end with a real ViGEmBus: the "game" (XInputSetState) rumbles the virtual controller and the
    /// notification arrives through the channel. Needs ViGEmBus; it neither hides nor touches any physical controller.
    /// `cargo test -p cloakpad-core --lib vigem_rumble -- --ignored`
    #[test]
    #[ignore = "necesita ViGEmBus instalado"]
    fn vigem_rumble_reaches_the_channel() {
        use windows_sys::Win32::UI::Input::XboxController::{XInputSetState, XINPUT_VIBRATION};
        let mut vp = <VirtualPad as VirtualGamepad>::plug(OutputKind::Xbox360).expect("ViGEmBus");
        let rx = vp.vibration().expect("notificaciones");
        let slot = vp.xinput_slot().expect("ranura XInput");
        std::thread::sleep(std::time::Duration::from_millis(300));
        // ViGEm only uses the high byte of each 16-bit motor
        let set = |l: u16, r: u16| unsafe { XInputSetState(slot, &XINPUT_VIBRATION { wLeftMotorSpeed: l, wRightMotorSpeed: r }) };
        assert_eq!(set(0xC800, 0x6400), 0);
        // ViGEm repeats idle (0, 0) notifications several times per second: they are discarded until the expected one
        let wait = |want: Vibration| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
            while std::time::Instant::now() < end {
                if rx.recv_timeout(std::time::Duration::from_millis(200)).is_ok_and(|v| v == want) { return; }
            }
            panic!("no notification {want:?}");
        };
        wait(Vibration { large: 0xC8, small: 0x64 });
        assert_eq!(set(0, 0), 0);
        wait(Vibration::OFF);
        // on disconnect, the channel closes (the notification thread ends)
        vp.unplug();
        loop {
            match rx.recv_timeout(std::time::Duration::from_secs(3)) {
                Ok(_) => continue, // some residual notification
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(e) => panic!("the thread did not end on disconnect: {e:?}"),
            }
        }
    }
}
