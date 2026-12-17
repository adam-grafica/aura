//! Snapshot del estado original del sistema y su restauración, con paridad con
//! `SnapshotService` + `AuraSnapshot` del oráculo .NET.
//!
//! `capture` lee el plan de energía activo, el overlay de energía vigente, el brillo
//! del panel y los valores DC de suspensión. Cada lectura es independiente: si una
//! falla, su campo queda `None`/vacío y el resto sigue.
//!
//! `restore` reproduce el orden del oráculo:
//!
//! 1. Escribe los valores DC grabados en el plan original (aunque esté inactivo).
//! 2. Restaura el overlay.
//! 3. Restaura el brillo, salvo que el usuario lo haya cambiado a mano después del
//!    último brillo aplicado por Aura (`last_aura_brightness`).
//! 4. Activa el plan original; si ya no existe, activa Equilibrado.
//! 5. Borra el plan propio de Aura, si existe.
//!
//! Los valores DC se guardan solo cuando la lectura fue correcta. A diferencia del
//! oráculo, que usa `uint.MaxValue` como centinela de error y por eso omite el valor
//! legítimo `0xFFFFFFFF` («nunca»), aquí la ausencia en el mapa ya distingue el fallo:
//! un `0xFFFFFFFF` grabado se restaura tal cual. Es una divergencia deliberada que
//! evita dejar puesto un valor de Aura que el usuario tenía como «nunca».
//!
//! `PowerGetActiveScheme` y `PowerSetActiveScheme` requieren la feature
//! `Win32_System_Registry` del crate `windows` 0.101; sin ella no se proyectan.
//!
//! El `unsafe` se concentra aquí y se documenta con `// SAFETY:`.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::System::Power::{
    ACCESS_SCHEME, PowerDeleteScheme, PowerEnumerate, PowerGetActiveScheme, PowerReadDCValueIndex,
    PowerSetActiveScheme, PowerWriteDCValueIndex,
};
use windows::core::GUID;

use super::{brightness::BrightnessActuator, overlay::OverlayActuator};

/// GUID del plan Equilibrado de Windows, el que se activa si el original desapareció.
const BALANCED_SCHEME: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";

/// GUIDs de suspensión y vídeo que la sonda graba, con su subgrupo de origen.
///
/// Hibernate y Standby viven bajo `Sleep`; Video y `AdaptiveBrightness`, bajo `Video`,
/// mismo agrupamiento que `PowerSettingIds` del oráculo .NET.
pub(crate) mod power_ids {
    pub const SUB_SLEEP: &str = "238c9fa8-0aad-41ed-83f4-97be242c8f20";
    pub const SUB_VIDEO: &str = "7516b95f-f776-4464-8c53-06167f40cc99";

    pub const HIBERNATE_IDLE: &str = "9d7815a6-7ee4-497e-8888-515a05f02364";
    pub const STANDBY_IDLE: &str = "29f6c1db-86da-48c5-9fdb-f2b67b1f44da";
    pub const VIDEO_IDLE: &str = "3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e";
    pub const ADAPTIVE_BRIGHTNESS: &str = "fbd9aa66-9553-4097-ba44-ed6e9d65eab8";
}

/// Ajustes DC con su subgrupo, en el orden de `AuraSnapshot`.
const SUSPEND_SETTINGS: [(&str, &str, &str); 4] = [
    (
        "hibernate-idle",
        power_ids::SUB_SLEEP,
        power_ids::HIBERNATE_IDLE,
    ),
    (
        "standby-idle",
        power_ids::SUB_SLEEP,
        power_ids::STANDBY_IDLE,
    ),
    ("video-idle", power_ids::SUB_VIDEO, power_ids::VIDEO_IDLE),
    (
        "adaptive-brightness",
        power_ids::SUB_VIDEO,
        power_ids::ADAPTIVE_BRIGHTNESS,
    ),
];

/// Snapshot del estado original del sistema, antes de que Aura toque nada.
///
/// Cada campo es independiente: si su lectura o escritura falla, los demás
/// siguen funcionando.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActuatorSnapshot {
    /// Plan de energía original (el activo cuando se capturó), o `None` si no se pudo leer.
    pub active_plan: Option<GUID>,
    /// Plan propio de Aura creado después de la captura, si el instalador lo adjuntó.
    pub aura_plan: Option<GUID>,
    /// GUID exacto del overlay de energía original, o `None` si no había ninguno fijado.
    pub overlay_active: Option<GUID>,
    /// Brillo original del panel, si el equipo lo expone por WMI.
    pub brightness: Option<i32>,
    /// Último brillo que aplicó Aura. Si el brillo actual difiere, el usuario lo cambió
    /// a mano y la restauración respeta su valor.
    pub last_aura_brightness: Option<i32>,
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
    /// No hay modo de fallo total. `aura_plan` y `last_aura_brightness` empiezan vacíos:
    /// los fija el ciclo de vida de Aura, no la captura.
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
            aura_plan: None,
            overlay_active: OverlayActuator.actual_guid(),
            brightness: BrightnessActuator.read(),
            last_aura_brightness: None,
            suspend_values,
            captured_at: now_ns(),
        }
    }

    /// Restaura el estado original con el orden y las reglas del oráculo.
    ///
    /// Devuelve un mensaje por paso: valores DC, overlay, brillo, plan y plan Aura.
    /// Un paso fallido se comunica en su mensaje pero no aborta el resto.
    #[must_use]
    pub fn restore(&self) -> Vec<String> {
        let mut messages = Vec::with_capacity(5);

        messages.push(self.restore_suspend_values());
        messages.push(match &self.overlay_active {
            Some(guid) => match OverlayActuator.set_guid(guid) {
                Ok(()) => format!("Overlay {} restaurado.", plan_to_string(guid)),
                Err(code) => format!(
                    "No se pudo restaurar el overlay {}: código {code}.",
                    plan_to_string(guid)
                ),
            },
            None => "Sin overlay original: no hay que restaurar el overlay.".to_string(),
        });
        messages.push(self.restore_brightness());
        messages.push(self.restore_plan());
        messages.push(self.delete_aura_plan());

        messages
    }

    /// Escribe los valores DC grabados en el plan original, aunque esté inactivo.
    fn restore_suspend_values(&self) -> String {
        let Some(plan) = &self.active_plan else {
            return "Sin plan original: no hay valores DC que restaurar.".to_string();
        };

        let present: Vec<(&str, &str, &str)> = SUSPEND_SETTINGS
            .iter()
            .filter(|entry| self.suspend_values.contains_key(entry.0))
            .copied()
            .collect();
        if present.is_empty() {
            return "Sin valores DC grabados: no hay que restaurarlos.".to_string();
        }

        let total = present.len();
        let mut restored = 0usize;
        for (name, subgroup, setting) in present {
            let Some(value) = self.suspend_values.get(name) else {
                continue;
            };
            let sub_guid = parse_guid(subgroup);
            let set_guid = parse_guid(setting);

            // SAFETY: los GUID son propios y válidos durante la llamada; el plan es el
            // original capturado y `PowerWriteDCValueIndex` no retiene las referencias.
            let code = unsafe {
                PowerWriteDCValueIndex(None, plan, Some(&sub_guid), Some(&set_guid), *value)
            };
            if code == 0 {
                restored += 1;
            }
        }

        format!(
            "Valores DC restaurados en el plan {}: {restored} de {}.",
            plan_to_string(plan),
            total
        )
    }

    /// Restaura el brillo original salvo que el usuario lo haya cambiado a mano.
    fn restore_brightness(&self) -> String {
        let current = BrightnessActuator.read();
        if brightness_was_manual(self.last_aura_brightness, current) {
            return match current {
                Some(percent) => {
                    format!("Brillo cambiado a mano: se respeta el {percent}% actual.")
                }
                None => "Brillo cambiado a mano: se respeta el valor actual.".to_string(),
            };
        }

        match self.brightness {
            Some(percent) => {
                if BrightnessActuator.set(percent) {
                    format!("Brillo {percent}% restaurado.")
                } else {
                    format!("No se pudo restaurar el brillo {percent}%.")
                }
            }
            None => "Sin brillo original: no hay que restaurar el brillo.".to_string(),
        }
    }

    /// Activa el plan original, o Equilibrado si el original ya no existe.
    fn restore_plan(&self) -> String {
        let Some(plan) = &self.active_plan else {
            return "Sin plan original: no hay que restaurar el plan.".to_string();
        };

        if scheme_exists(plan) {
            return match write_active_scheme(plan) {
                Ok(()) => format!("Plan {} restaurado.", plan_to_string(plan)),
                Err(code) => format!(
                    "No se pudo restaurar el plan {}: código {code}.",
                    plan_to_string(plan)
                ),
            };
        }

        let balanced = parse_guid(BALANCED_SCHEME);
        match write_active_scheme(&balanced) {
            Ok(()) => format!(
                "El plan original {} ya no existe; se activa Equilibrado.",
                plan_to_string(plan)
            ),
            Err(code) => format!(
                "El plan original {} ya no existe y no se pudo activar Equilibrado: código {code}.",
                plan_to_string(plan)
            ),
        }
    }

    /// Borra el plan propio de Aura si sigue existiendo.
    fn delete_aura_plan(&self) -> String {
        let Some(aura) = &self.aura_plan else {
            return "Sin plan Aura: no hay que eliminarlo.".to_string();
        };

        if !scheme_exists(aura) {
            return format!("El plan Aura {} ya no existe.", plan_to_string(aura));
        }

        // SAFETY: el GUID es propio y válido durante la llamada; el plan ya está
        // inactivo porque se activó el original en el paso anterior.
        let code = unsafe { PowerDeleteScheme(None, aura) };
        if code.0 == 0 {
            format!("Plan Aura {} eliminado.", plan_to_string(aura))
        } else {
            format!(
                "No se pudo eliminar el plan Aura {}: código {}.",
                plan_to_string(aura),
                code.0
            )
        }
    }
}

/// Verdadero si el brillo actual no coincide con el último que aplicó Aura.
///
/// Sin lectura actual o sin último brillo de Aura no se puede afirmar que el cambio
/// sea manual, así que se restaura el original, igual que el oráculo.
fn brightness_was_manual(last_aura: Option<i32>, current: Option<i32>) -> bool {
    matches!((last_aura, current), (Some(last), Some(now)) if last != now)
}

/// Indica si un plan de energía existe en el sistema.
///
/// Enumera los planes con `PowerEnumerate` en vez de lanzar `powercfg /list`: es la
/// API documentada y no depende de la salida localizada de una herramienta.
#[must_use]
pub fn scheme_exists(scheme: &GUID) -> bool {
    let mut index = 0u32;
    loop {
        let mut bytes = [0u8; core::mem::size_of::<GUID>()];
        let mut size = bytes.len() as u32;

        // SAFETY: el búfer tiene capacidad para un GUID y `size` declara su tamaño;
        // `PowerEnumerate` escribe como máximo `size` bytes.
        let code = unsafe {
            PowerEnumerate(
                None,
                None,
                None,
                ACCESS_SCHEME,
                index,
                Some(bytes.as_mut_ptr()),
                &mut size,
            )
        };
        if code.0 != 0 {
            return false;
        }

        // SAFETY: en éxito, `PowerEnumerate` escribió un GUID completo en el búfer.
        let found = unsafe { core::ptr::read_unaligned(bytes.as_ptr().cast::<GUID>()) };
        if found == *scheme {
            return true;
        }

        index = index.saturating_add(1);
        // Un enumerador roto no debe colgar el proceso: Windows no tiene más de un
        // centenar de planes, y este límite solo se alcanza si algo va mal.
        if index > 128 {
            return false;
        }
    }
}

/// Parsea el GUID de un plan desde su forma textual y devuelve `None` si no es un
/// GUID válido (grupos 8-4-4-4-12 hex, con llaves opcionales alrededor). A
/// diferencia de `parse_guid` (constantes del oráculo, GUID vacío ante error),
/// esto valida entrada externa: un `snapshot.json` manipulado no debe convertirse
/// en un GUID al azar que luego se intente activar.
#[must_use]
pub fn parse_scheme(text: &str) -> Option<GUID> {
    let text = text.trim();
    let text = text
        .strip_prefix('{')
        .and_then(|t| t.strip_suffix('}'))
        .unwrap_or(text);
    let parts: Vec<&str> = text.split('-').collect();
    if parts.len() != 5 || parts.iter().map(|p| p.len()).collect::<Vec<_>>() != [8, 4, 4, 4, 12] {
        return None;
    }
    let d1 = u32::from_str_radix(parts[0], 16).ok()?;
    let d2 = u16::from_str_radix(parts[1], 16).ok()?;
    let d3 = u16::from_str_radix(parts[2], 16).ok()?;
    let mut d4 = [0u8; 8];
    for (i, byte) in d4.iter_mut().enumerate() {
        let (group, offset) = if i < 2 {
            (parts[3], i * 2)
        } else {
            (parts[4], (i - 2) * 2)
        };
        *byte = u8::from_str_radix(group.get(offset..offset + 2)?, 16).ok()?;
    }
    Some(GUID::from_values(d1, d2, d3, d4))
}

/// Devuelve el GUID como cadena canónica con guiones (`xxxxxxxx-xxxx-...`),
/// la forma en que el oráculo lo escribe en el diario.
#[must_use]
pub fn format_scheme(plan: &GUID) -> String {
    let hex = plan_to_string(plan);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// ¿Hay que activar `wanted`? Solo si el plan existe y no es el activo. Puro
/// para poder probarse sin tocar el sistema.
fn activation_needed(active: Option<GUID>, wanted: &GUID, exists: bool) -> bool {
    exists && active != Some(*wanted)
}

/// Reactiva el plan de Aura si dejó de ser el activo, como el bucle del
/// oráculo (comprobación cada minuto en modo real). Devuelve `Ok(true)` si se
/// activó ahora, `Ok(false)` si ya estaba activo o el plan ya no existe, y
/// `Err` con el código de la API si la activación falló.
pub fn ensure_active_scheme(plan: &GUID) -> Result<bool, u32> {
    if !activation_needed(read_active_scheme(), plan, scheme_exists(plan)) {
        return Ok(false);
    }
    write_active_scheme(plan)?;
    Ok(true)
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
    // `LocalFree` es un no-op sobre un manejador nulo, que ya fue descartado arriba.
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
    if code.0 == 0 { Ok(()) } else { Err(code.0) }
}

/// Índices DC de suspensión grabados contra el plan dado, con clave = nombre legible
/// de `powercfg`. Cada lectura fallida simplemente no se añade al mapa: no se inventa
/// un valor.
fn read_suspend_values(plan: &GUID) -> HashMap<String, u32> {
    let mut map = HashMap::new();

    for (name, subgroup, setting) in SUSPEND_SETTINGS {
        read_dc_value(plan, &mut map, name, subgroup, setting);
    }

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
    use super::{
        ActuatorSnapshot, activation_needed, brightness_was_manual, format_scheme, parse_guid,
        parse_scheme, plan_to_string, scheme_exists,
    };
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
    fn parse_scheme_accepts_canonical_and_braced_guids() {
        let g = parse_scheme("3f145968-4a13-42e6-b27d-15453dbd871f").expect("guid aura");
        assert_eq!(format_scheme(&g), "3f145968-4a13-42e6-b27d-15453dbd871f");
        assert_eq!(
            parse_scheme("{3F145968-4A13-42E6-B27D-15453DBD871F}"),
            Some(g)
        );
    }

    #[test]
    fn parse_scheme_rejects_malformed_input() {
        assert_eq!(parse_scheme(""), None);
        assert_eq!(parse_scheme("no-es-un-guid"), None);
        assert_eq!(parse_scheme("3f145968-4a13-42e6-b27d"), None);
        assert_eq!(parse_scheme("zz145968-4a13-42e6-b27d-15453dbd871f"), None);
        assert_eq!(parse_scheme("3f1459684a1342e6b27d15453dbd871f"), None);
    }

    #[test]
    fn activation_needed_only_when_plan_exists_and_is_not_active() {
        let wanted = parse_scheme("3f145968-4a13-42e6-b27d-15453dbd871f").expect("guid aura");
        let other = parse_scheme("381b4222-f694-41f0-9685-ff5bb260df2e").expect("guid equilibrado");
        assert!(!activation_needed(Some(wanted), &wanted, true));
        assert!(activation_needed(Some(other), &wanted, true));
        assert!(activation_needed(None, &wanted, true));
        assert!(!activation_needed(Some(other), &wanted, false));
        assert!(!activation_needed(None, &wanted, false));
    }

    #[test]
    fn restore_empty_snapshot_reports_nothing_to_restore() {
        let empty = ActuatorSnapshot::default();
        let messages = empty.restore();
        assert_eq!(messages.len(), 5);
        for m in &messages {
            assert!(m.contains("no hay"), "unexpected message: {m}");
        }
    }

    #[test]
    fn brightness_is_manual_only_when_both_readings_differ() {
        assert!(!brightness_was_manual(Some(90), Some(90)));
        assert!(brightness_was_manual(Some(90), Some(50)));
        assert!(!brightness_was_manual(Some(90), None));
        assert!(!brightness_was_manual(None, Some(50)));
        assert!(!brightness_was_manual(None, None));
    }

    #[test]
    fn every_suspend_setting_has_a_unique_name_and_canonical_guid() {
        use std::collections::HashSet;

        let mut names = HashSet::new();
        for (name, subgroup, setting) in super::SUSPEND_SETTINGS {
            assert!(names.insert(name), "nombre repetido: {name}");
            assert_eq!(plan_to_string(&parse_guid(subgroup)).len(), 32);
            assert_eq!(plan_to_string(&parse_guid(setting)).len(), 32);
            assert_ne!(parse_guid(subgroup), GUID::default());
            assert_ne!(parse_guid(setting), GUID::default());
        }
        assert_eq!(names.len(), 4);
    }

    #[test]
    fn balanced_scheme_exists_and_a_random_one_does_not() {
        let balanced = parse_guid(super::BALANCED_SCHEME);
        assert!(scheme_exists(&balanced));

        let impossible = GUID::from_values(
            0xdead_beef,
            0xdead,
            0xdead,
            [0xde, 0xad, 0xbe, 0xef, 0xde, 0xad, 0xbe, 0xef],
        );
        assert!(!scheme_exists(&impossible));
    }
}
