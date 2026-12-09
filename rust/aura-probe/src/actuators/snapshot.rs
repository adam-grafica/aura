//! Snapshot del estado original del sistema y su restauración, con paridad exacta
//! con `SnapshotService` + `AuraSnapshot` del oráculo .NET.
//!
//! `capture` lee el plan de energía activo, el overlay de energía vigente, el brillo
//! del panel y los valores DC de suspensión. Cada lectura es independiente: si una
//! falla, su campo queda `None`/vacío y el resto sigue. `restore` aplica de vuelta
//! plan, overlay y brillo, con la misma independencia: un paso fallido se comunica
//! pero no aborta el resto. Los valores DC de suspensión **no** se restauran aquí:
//! se restauran en la desinstalación .NET del agente, fuera del alcance de esta sonda.
//!
//! `PowerGetActiveScheme` y `PowerSetActiveScheme` requieren la feature
//! `Win32_System_Registry` del crate `windows` 0.101; sin ella no se proyectan.
//! `PowerReadDCValueIndex` está disponible sin ella.
//!
//! El `unsafe` se concentra aquí y se documenta con `// SAFETY:`.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::System::Power::{
    PowerGetActiveScheme, PowerReadDCValueIndex, PowerSetActiveScheme,
};
use windows::core::GUID;

use crate::engine::governor::PowerProfile;

use super::{brightness::BrightnessActuator, overlay::OverlayActuator};

/// GUIDs de suspensión y vídeo que la sonda graba, con su subgrupo de origen.
///
/// Los tres primeros viven bajo el subgrupo `Sleep`; `AdaptiveBrightness` bajo `Video`,
/// mismo agrupamiento que `PowerSettingIds` del oráculo .NET.
mod power_ids {
    pub const SUB_SLEEP: &str = "238c9fa8-0aad-41ed-83f4-97be242c8f20";
    pub const SUB_VIDEO: &str = "7516b95f-f776-4464-8c53-06167f40cc99";

    pub const HIBERNATE_IDLE: &str = "9d7815a6-7ee4-497e-8888-515a05f02364";
    pub const STANDBY_IDLE: &str = "29f6c1db-86da-48c5-9fdb-f2b67b1f44da";
    pub const VIDEO_IDLE: &str = "3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e";
    pub const ADAPTIVE_BRIGHTNESS: &str = "fbd9aa66-9553-4097-ba44-ed6e9d65eab8";
}

/// Snapshot del estado original del sistema, antes de que Aura toque nada.
///
/// Cada campo es independiente: si su lectura o escritura falla, los demás
/// siguen funcionando.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActuatorSnapshot {
    /// Plan de energía original (el activo cuando se capturó), o `None` si no se pudo leer.
    pub active_plan: Option<GUID>,
    /// Overlay de energía original, o `None` si no había ninguno fijado.
    pub overlay_active: Option<PowerProfile>,
    /// Brillo original del panel, si el equipo lo expone por WMI.
    pub brightness: Option<i32>,
    /// Índices DC de suspensión grabados contra el plan, con clave = nombre de `powercfg`.
    /// Vacío si no se pudo leer el plan o ninguna de las lecturas fue correcta.
    pub suspend_values: HashMap<String, u32>,
    /// Instante de captura en nanosegundos desde la época; `0` si no se pudo medir.
    pub captured_at: i128,
}

impl ActuatorSnapshot {
    /// Captura el estado original del sistema.
    ///
    /// Cada lectura es independiente: si `PowerGetActiveScheme` falla, el plan queda
    /// `None` y los valores DC no se leen, pero el overlay y el brillo se leen igual.
    /// No hay modo de fallo total.
    #[must_use]
    pub fn capture() -> Self {
        // El plan se lee primero porque los valores DC de suspensión se leen contra ese
        // plan, como `SnapshotService` del oráculo. Si el plan no se puede leer, los
        // valores DC no se leen: no hay contra qué leerlos, y el mapa queda vacío.
        let active_plan = read_active_scheme();
        let suspend_values = active_plan
            .as_ref()
            .map(read_suspend_values)
            .unwrap_or_default();

        Self {
            active_plan,
            overlay_active: OverlayActuator.get_actual(),
            brightness: BrightnessActuator.read(),
            suspend_values,
            captured_at: now_ns(),
        }
    }

    /// Restaura el estado original: plan, overlay y brillo. No toca `suspend_values`.
    ///
    /// Devuelve un mensaje por cada paso, en orden: plan, overlay, brillo. Un paso
    /// fallido se comunica en su mensaje pero no aborta el resto: se intenta todo lo
    /// que se podía intentar.
    #[must_use]
    pub fn restore(&self) -> Vec<String> {
        let mut messages = Vec::with_capacity(3);

        messages.push(match &self.active_plan {
            Some(plan) => match write_active_scheme(plan) {
                Ok(()) => format!("Plan {} restaurado.", plan_to_string(plan)),
                Err(code) => format!(
                    "No se pudo restaurar el plan {}: código {code}.",
                    plan_to_string(plan)
                ),
            },
            None => "Sin plan original: no hay que restaurar el plan.".to_string(),
        });

        messages.push(match self.overlay_active {
            Some(profile) => match OverlayActuator.set_overlay(profile) {
                Ok(()) => format!("Overlay {profile:?} restaurado."),
                Err(code) => format!("No se pudo restaurar el overlay {profile:?}: código {code}."),
            },
            None => "Sin overlay original: no hay que restaurar el overlay.".to_string(),
        });

        messages.push(match self.brightness {
            Some(percent) => {
                if BrightnessActuator.set(percent) {
                    format!("Brillo {percent}% restaurado.")
                } else {
                    format!("No se pudo restaurar el brillo {percent}%.")
                }
            }
            None => "Sin brillo original: no hay que restaurar el brillo.".to_string(),
        });

        messages
    }
}

/// Llama a `PowerGetActiveScheme` y devuelve el GUID del plan activo, o `None` si la
/// llamada falla. El GUID devuelto por la API se copia y el puntero se libera al
/// momento con `LocalFree`.
fn read_active_scheme() -> Option<GUID> {
    let mut guid_ptr: *mut GUID = core::ptr::null_mut();

    // SAFETY: la función rellena `guid_ptr` y devuelve 0 en éxito; si el código es 0
    // el puntero es válido y debe liberarse con `LocalFree`.
    let code = unsafe { PowerGetActiveScheme(None, &mut guid_ptr) };
    if code.0 != 0 || guid_ptr.is_null() {
        return None;
    }

    // SAFETY: el puntero fue devuelto por `PowerGetActiveScheme` y se lee de inmediato;
    // no se retiene la referencia.
    let guid = unsafe { *guid_ptr };

    // SAFETY: el puntero es el que devolvió la API y se libera exactamente una vez;
    // `LocalFree` es un no-op sobre un manejero nulo, que ya fue descartado arriba.
    unsafe {
        LocalFree(Some(HLOCAL(guid_ptr as *mut core::ffi::c_void)));
    }

    Some(guid)
}

/// Llama a `PowerSetActiveScheme` con el plan dado. `Ok` si se aplicó, `Err` con el
/// código de la API si no.
fn write_active_scheme(plan: &GUID) -> Result<(), u32> {
    // SAFETY: el GUID es propio y válido durante la llamada; `powrprof` no lo retiene.
    let code = unsafe { PowerSetActiveScheme(None, Some(plan)) };
    if code.0 == 0 {
        Ok(())
    } else {
        Err(code.0 as u32)
    }
}

/// Índices DC de suspensión grabados contra el plan dado, con clave = nombre legible
/// de `powercfg`. Cada lectura fallida simplemente no se añade al mapa: no se inventa
/// un valor.
fn read_suspend_values(plan: &GUID) -> HashMap<String, u32> {
    let mut map = HashMap::new();

    read_dc_value(
        plan,
        &mut map,
        "hibernate-idle",
        power_ids::SUB_SLEEP,
        power_ids::HIBERNATE_IDLE,
    );
    read_dc_value(
        plan,
        &mut map,
        "standby-idle",
        power_ids::SUB_SLEEP,
        power_ids::STANDBY_IDLE,
    );
    read_dc_value(
        plan,
        &mut map,
        "video-idle",
        power_ids::SUB_SLEEP,
        power_ids::VIDEO_IDLE,
    );
    read_dc_value(
        plan,
        &mut map,
        "adaptive-brightness",
        power_ids::SUB_VIDEO,
        power_ids::ADAPTIVE_BRIGHTNESS,
    );

    map
}

/// Lee un índice DC de suspensión contra el plan dado y lo añade al mapa si la llamada
/// fue correcta.
fn read_dc_value(
    plan: &GUID,
    map: &mut HashMap<String, u32>,
    name: &str,
    subgroup: &str,
    setting: &str,
) {
    let sub_guid = parse_guid(subgroup);
    let set_guid = parse_guid(setting);

    // SAFETY: los GUID son propios y válidos durante la llamada; `PowerReadDCValueIndex`
    // rellena el entero de salida y devuelve el código de error.
    let mut value = 0u32;
    let code = unsafe {
        PowerReadDCValueIndex(
            None,
            Some(plan),
            Some(&sub_guid),
            Some(&set_guid),
            &mut value,
        )
    };

    // Código 0 = lectura correcta; cualquier otro no se guarda (no se inventa un valor).
    if code == 0 {
        map.insert(name.to_string(), value);
    }
}

/// Instante actual en nanosegundos desde la época; `0` si el reloj del sistema no
/// puede medirse respecto de la época.
fn now_ns() -> i128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i128::try_from(d.as_nanos()).unwrap_or(0))
}

/// Parsea una cadena de GUID fija a `GUID`. Los valores son constantes conocidas del
/// oráculo; si el parseo fallara, se devuelve el GUID vacío para no hacer paniquear.
fn parse_guid(text: &str) -> GUID {
    let parts: Vec<&str> = text.split('-').collect();
    if parts.len() != 5 {
        return GUID::default();
    }

    let d1 = u32::from_str_radix(parts[0], 16).unwrap_or(0);
    let d2 = u16::from_str_radix(parts[1], 16).unwrap_or(0);
    let d3 = u16::from_str_radix(parts[2], 16).unwrap_or(0);
    let mut d4: [u8; 8] = [0; 8];
    // Los dos últimos grupos del GUID: parts[3] son 2 bytes y parts[4] los 6 restantes.
    for (i, byte) in d4.iter_mut().enumerate() {
        let (text, offset) = if i < 2 {
            (parts[3], i * 2)
        } else {
            (parts[4], (i - 2) * 2)
        };
        let hex = text.get(offset..offset + 2).unwrap_or("00");
        *byte = u8::from_str_radix(hex, 16).unwrap_or(0);
    }

    GUID::from_values(d1, d2, d3, d4)
}

/// Devuelve el GUID como cadena hex de 32 caracteres, sin guiones, en minúsculas.
fn plan_to_string(plan: &GUID) -> String {
    format!(
        "{:08x}{:04x}{:04x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        plan.data1,
        plan.data2,
        plan.data3,
        plan.data4[0],
        plan.data4[1],
        plan.data4[2],
        plan.data4[3],
        plan.data4[4],
        plan.data4[5],
        plan.data4[6],
        plan.data4[7],
    )
}

#[cfg(test)]
mod tests {
    use super::{ActuatorSnapshot, parse_guid, plan_to_string};
    use windows::core::GUID;

    #[test]
    fn now_ns_is_positive() {
        assert!(super::now_ns() > 0);
    }

    #[test]
    fn plan_to_string_is_32_hex_chars() {
        let s = plan_to_string(&GUID::default());
        assert_eq!(s.len(), 32);
        assert_eq!(s, "00000000000000000000000000000000");
    }

    #[test]
    fn parse_guid_produces_canonical_bytes() {
        let g = parse_guid("381b4222-f694-41f0-9685-ff5bb260df2e");
        assert_eq!(
            g,
            GUID::from_values(
                0x381b_4222,
                0xf694,
                0x41f0,
                [0x96, 0x85, 0xff, 0x5b, 0xb2, 0x60, 0xdf, 0x2e]
            )
        );
    }

    #[test]
    fn parse_guid_full_guid_round_trips() {
        let g = parse_guid("ded574b5-45a0-4f42-8737-46345c09c238");
        let s = plan_to_string(&g);
        assert_eq!(s, "ded574b545a04f42873746345c09c238");
    }

    #[test]
    fn restore_empty_snapshot_reports_nothing_to_restore() {
        let empty = ActuatorSnapshot::default();
        let messages = empty.restore();
        assert_eq!(messages.len(), 3);
        for m in &messages {
            assert!(
                m.contains("no hay que restaurar"),
                "unexpected message: {m}"
            );
        }
    }
}
