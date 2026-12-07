//! Backend Windows: mando virtual con ViGEmBus (vigem-client).
use crate::output::{to_ds4, to_xbox, OutputKind};
use crate::pad::PadState;
use crate::platform::VirtualGamepad;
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
}
