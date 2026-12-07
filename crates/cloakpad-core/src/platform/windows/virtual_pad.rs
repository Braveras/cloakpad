//! Backend Windows: mando virtual con ViGEmBus (vigem-client).
use crate::output::{to_ds4, to_xbox, OutputKind};
use crate::pad::PadState;
use crate::platform::VirtualGamepad;
use crate::rumble::Vibration;
use std::sync::mpsc::{self, Receiver};
use vigem_client::{Client, DS4Report, DualShock4Wired, TargetId, XButtons, XGamepad, Xbox360Wired};

/// ¿Responde ViGEmBus? El mensaje ya está listo para mostrar.
pub fn virtual_check() -> Result<(), String> {
    Client::connect().map(|_| ()).map_err(|e| format!("No se pudo conectar con ViGEmBus: {e}"))
}

/// Mando virtual conectado al sistema.
pub enum VirtualPad {
    Xbox(Xbox360Wired<Client>),
    Ds4(DualShock4Wired<Client>),
}

impl VirtualGamepad for VirtualPad {
    fn plug(kind: OutputKind) -> Result<Self, String> {
        let client = Client::connect().map_err(|e| format!("No se pudo conectar con ViGEmBus: {e:?}"))?;
        let err = |e| format!("No se pudo crear el mando virtual: {e:?}");
        match kind {
            OutputKind::Xbox360 => {
                let mut v = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
                v.plugin().map_err(err)?;
                v.wait_ready().map_err(err)?;
                Ok(VirtualPad::Xbox(v))
            }
            OutputKind::DualShock4 => {
                let mut v = DualShock4Wired::new(client, TargetId::DUALSHOCK4_WIRED);
                v.plugin().map_err(err)?;
                v.wait_ready().map_err(err)?;
                Ok(VirtualPad::Ds4(v))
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

    /// Slot de XInput (solo Xbox 360; el DualShock 4 no usa XInput).
    fn xinput_slot(&mut self) -> Option<u32> {
        match self { VirtualPad::Xbox(v) => v.get_user_index().ok(), VirtualPad::Ds4(_) => None }
    }

    fn unplug(&mut self) {
        match self { VirtualPad::Xbox(v) => { let _ = v.unplug(); } VirtualPad::Ds4(v) => { let _ = v.unplug(); } }
    }

    /// Xbox 360: `vigem-client` (feature `unstable_xtarget_notification`) avisa de cada cambio de motores
    /// (0..=255) en un hilo propio, que termina solo cuando el mando virtual se desconecta (la petición
    /// pendiente se aborta). DualShock 4: la biblioteca no lo expone → `None`.
    fn vibration(&mut self) -> Option<Receiver<Vibration>> {
        let VirtualPad::Xbox(v) = self else { return None };
        let req = v.request_notification().ok()?;
        let (tx, rx) = mpsc::channel();
        // el hilo no se une: acaba por sí mismo al abortarse la petición al desconectar
        req.spawn_thread(move |_, n| { let _ = tx.send(Vibration { large: n.large_motor, small: n.small_motor }); });
        Some(rx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// De extremo a extremo con ViGEmBus real: el «juego» (XInputSetState) vibra el mando virtual y la
    /// notificación llega por el canal. Necesita ViGEmBus; no oculta ni toca ningún mando físico.
    /// `cargo test -p cloakpad-core --lib vigem_vibracion -- --ignored`
    #[test]
    #[ignore = "necesita ViGEmBus instalado"]
    fn vigem_vibracion_llega_al_canal() {
        use windows_sys::Win32::UI::Input::XboxController::{XInputSetState, XINPUT_VIBRATION};
        let mut vp = <VirtualPad as VirtualGamepad>::plug(OutputKind::Xbox360).expect("ViGEmBus");
        let rx = vp.vibration().expect("notificaciones");
        let slot = vp.xinput_slot().expect("ranura XInput");
        std::thread::sleep(std::time::Duration::from_millis(300));
        // ViGEm solo usa el byte alto de cada motor de 16 bits
        let set = |l: u16, r: u16| unsafe { XInputSetState(slot, &XINPUT_VIBRATION { wLeftMotorSpeed: l, wRightMotorSpeed: r }) };
        assert_eq!(set(0xC800, 0x6400), 0);
        // ViGEm repite notificaciones en reposo (0, 0) varias veces por segundo: se descartan hasta la esperada
        let wait = |want: Vibration| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
            while std::time::Instant::now() < end {
                if rx.recv_timeout(std::time::Duration::from_millis(200)).is_ok_and(|v| v == want) { return; }
            }
            panic!("sin notificación {want:?}");
        };
        wait(Vibration { large: 0xC8, small: 0x64 });
        assert_eq!(set(0, 0), 0);
        wait(Vibration::OFF);
        // al desconectar, el canal se cierra (el hilo de notificaciones termina)
        vp.unplug();
        loop {
            match rx.recv_timeout(std::time::Duration::from_secs(3)) {
                Ok(_) => continue, // alguna notificación residual
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(e) => panic!("el hilo no terminó al desconectar: {e:?}"),
            }
        }
    }
}
