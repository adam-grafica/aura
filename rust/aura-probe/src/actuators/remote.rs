//! Modo remoto: mantiene el equipo y la pantalla despiertos con una solicitud de energía.
//!
//! Usa la API documentada de solicitudes de energía (`PowerCreateRequest` +
//! `PowerSetRequest`) en vez de cambiar los tiempos de espera del plan. La solicitud
//! vive mientras viva este objeto y el sistema la libera aunque el proceso muera:
//! no deja el equipo con "nunca suspender" pegado tras un fallo.
//!
//! Es ortogonal al perfil del gobernador: se puede combinar con `Auto`, `Eco`,
//! `Performance` o `Pause` sin alterar la decisión de energía.
//!
//! - `PowerRequestSystemRequired`: impide la suspensión automática por inactividad.
//! - `PowerRequestDisplayRequired`: mantiene la pantalla encendida.
//!
//! No bloquea una suspensión pedida por el usuario, el cierre de la tapa ni la
//! batería crítica: esas siguen siendo decisiones del usuario y del sistema.

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Power::{
    PowerClearRequest, PowerCreateRequest, PowerRequestDisplayRequired, PowerRequestSystemRequired,
    PowerSetRequest,
};
use windows::Win32::System::Threading::{
    POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
};
use windows::core::PWSTR;

/// Versión documentada de `REASON_CONTEXT` para solicitudes de energía.
const POWER_REQUEST_CONTEXT_VERSION: u32 = 0;

/// Solicitud de energía activa. Al soltarla se liberan los bloqueos y el handle.
#[derive(Debug)]
pub struct RemoteHold {
    handle: HANDLE,
    /// La API puede conservar el puntero a la cadena: el buffer vive tanto como el handle.
    _reason: Vec<u16>,
    system_required: bool,
    display_required: bool,
}

impl RemoteHold {
    /// Crea la solicitud. Devuelve `None` si no se pudo pedir el bloqueo del sistema;
    /// si solo falla el de la pantalla, la solicitud sigue activa y
    /// [`Self::display_required`] lo refleja.
    #[must_use]
    pub fn acquire(reason: &str, keep_display_on: bool) -> Option<Self> {
        let mut reason = wide_reason(reason);
        let context = REASON_CONTEXT {
            Version: POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: PWSTR(reason.as_mut_ptr()),
            },
        };

        // SAFETY: `context` apunta a un `REASON_CONTEXT` válido y `reason` sigue
        // vivo hasta después del cierre del handle. La API devuelve un handle propio
        // que se cierra en `Drop`.
        let handle = unsafe { PowerCreateRequest(&context) }.ok()?;

        // SAFETY: `handle` es válido y la cadena de motivo sigue viva.
        let system_required =
            unsafe { PowerSetRequest(handle, PowerRequestSystemRequired) }.is_ok();
        if !system_required {
            // SAFETY: el handle se creó arriba y todavía no se ha cerrado.
            let _ = unsafe { CloseHandle(handle) };
            return None;
        }

        // SAFETY: el handle sigue siendo válido.
        let display_required = keep_display_on
            && unsafe { PowerSetRequest(handle, PowerRequestDisplayRequired) }.is_ok();

        Some(Self {
            handle,
            _reason: reason,
            system_required,
            display_required,
        })
    }

    /// Si el sistema no entrará en suspensión automática.
    #[must_use]
    pub fn system_required(&self) -> bool {
        self.system_required
    }

    /// Si la pantalla permanecerá encendida.
    #[must_use]
    pub fn display_required(&self) -> bool {
        self.display_required
    }
}

impl Drop for RemoteHold {
    fn drop(&mut self) {
        // SAFETY: el handle proviene de `PowerCreateRequest` y solo se cierra aquí.
        unsafe {
            if self.display_required {
                let _ = PowerClearRequest(self.handle, PowerRequestDisplayRequired);
            }
            if self.system_required {
                let _ = PowerClearRequest(self.handle, PowerRequestSystemRequired);
            }
            let _ = CloseHandle(self.handle);
        }
    }
}

/// Cadena UTF-16 terminada en NUL para `REASON_CONTEXT`.
///
/// Los NUL interiores se sustituyen por espacios: el sistema corta el motivo en el
/// primer NUL y no queremos un texto truncado.
fn wide_reason(text: &str) -> Vec<u16> {
    let mut wide: Vec<u16> = text
        .encode_utf16()
        .map(|unit| if unit == 0 { u16::from(b' ') } else { unit })
        .collect();
    wide.push(0);
    wide
}

#[cfg(test)]
mod tests {
    use super::wide_reason;

    #[test]
    fn reason_is_utf16_and_ends_in_nul() {
        let text = "Aura: modo remoto";
        let wide = wide_reason(text);
        assert_eq!(wide.last(), Some(&0));
        assert_eq!(wide.len(), text.encode_utf16().count() + 1);
    }

    #[test]
    fn interior_nul_cannot_truncate_the_reason() {
        let wide = wide_reason("Aura\0remoto");
        let expected: Vec<u16> = "Aura remoto".encode_utf16().chain([0]).collect();
        assert_eq!(wide, expected);
    }
}
