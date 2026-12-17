//! Trabajo autonomo: pantalla, suspension e hibernacion a "nunca" (CA y CC)
//! en el plan de Aura, con restauracion de los valores anteriores.
//!
//! La primera activacion guarda los timeouts vigentes en
//! `autonomous-state.json` junto a los datos; al desactivar se restauran
//! tal cual y el archivo se borra. Sin ese archivo no hay nada que
//! restaurar y desactivar es un no-op. El `unsafe` se concentra aqui
//! (llamadas a `powrprof`) y se documenta con `// SAFETY:`.

use std::fs;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::System::Power::{
    PowerGetActiveScheme, PowerReadACValueIndex, PowerReadDCValueIndex, PowerWriteACValueIndex,
    PowerWriteDCValueIndex,
};
use windows::core::GUID;

use super::snapshot::{format_scheme, parse_scheme, power_ids};

/// Timeouts de pantalla/suspension/hibernacion, en segundos (CA y CC).
/// Un valor 0 en Windows significa "nunca".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeoutSet {
    /// Apagar pantalla en corriente alterna.
    pub video_ac: u32,
    /// Apagar pantalla en bateria.
    pub video_dc: u32,
    /// Suspender en corriente alterna.
    pub standby_ac: u32,
    /// Suspender en bateria.
    pub standby_dc: u32,
    /// Hibernar en corriente alterna.
    pub hibernate_ac: u32,
    /// Hibernar en bateria.
    pub hibernate_dc: u32,
}

impl TimeoutSet {
    /// Todo a "nunca".
    const NEVER: Self = Self {
        video_ac: 0,
        video_dc: 0,
        standby_ac: 0,
        standby_dc: 0,
        hibernate_ac: 0,
        hibernate_dc: 0,
    };
}

/// Valores guardados la primera vez que se activo el trabajo autonomo.
struct SavedState {
    scheme: GUID,
    timeouts: TimeoutSet,
}

/// Aplica o retira el trabajo autonomo sobre el plan de Aura.
///
/// Devuelve `true` si escribio algo en el plan. En modo activo es
/// idempotente: si los timeouts ya estan a cero no toca nada.
pub fn enforce(data_dir: &Path, enabled: bool, aura_plan: Option<&GUID>) -> Result<bool, String> {
    let path = state_path(data_dir);
    if enabled {
        let scheme = match aura_plan {
            Some(guid) => *guid,
            None => active_scheme_guid()
                .ok_or_else(|| "sin plan activo para aplicar el trabajo autonomo".to_string())?,
        };
        let current = read_timeouts(&scheme).ok_or_else(|| {
            format!(
                "no se pudieron leer los timeouts del plan {}",
                format_scheme(&scheme)
            )
        })?;
        let saved = load_state(&path).filter(|state| state.scheme == scheme);
        if saved.is_none() {
            save_state(
                &path,
                &SavedState {
                    scheme,
                    timeouts: current,
                },
            )
            .map_err(|error| format!("no se pudo guardar el estado autonomo: {error}"))?;
        }
        if current == TimeoutSet::NEVER {
            return Ok(false);
        }
        if write_timeouts(&scheme, &TimeoutSet::NEVER) {
            Ok(true)
        } else {
            Err(format!(
                "no se pudieron poner los timeouts a nunca en {}",
                format_scheme(&scheme)
            ))
        }
    } else {
        let Some(saved) = load_state(&path) else {
            return Ok(false);
        };
        let mut changed = false;
        if let Some(current) = read_timeouts(&saved.scheme) {
            if current != saved.timeouts && write_timeouts(&saved.scheme, &saved.timeouts) {
                changed = true;
            }
        }
        let _ = fs::remove_file(&path);
        Ok(changed)
    }
}

fn state_path(data_dir: &Path) -> PathBuf {
    data_dir.join("autonomous-state.json")
}

fn read_one(plan: &GUID, subgroup: &str, setting: &str, ac: bool) -> Option<u32> {
    let sub_guid = parse_scheme(subgroup)?;
    let set_guid = parse_scheme(setting)?;
    let mut value = 0u32;
    // SAFETY: los GUID son propios y validos durante la llamada;
    // `PowerReadAC/DCValueIndex` rellena el entero de salida.
    let ok = unsafe {
        if ac {
            PowerReadACValueIndex(
                None,
                Some(plan),
                Some(&sub_guid),
                Some(&set_guid),
                &mut value,
            )
            .is_ok()
        } else {
            PowerReadDCValueIndex(
                None,
                Some(plan),
                Some(&sub_guid),
                Some(&set_guid),
                &mut value,
            ) == 0
        }
    };
    ok.then_some(value)
}

fn read_timeouts(plan: &GUID) -> Option<TimeoutSet> {
    Some(TimeoutSet {
        video_ac: read_one(plan, power_ids::SUB_VIDEO, power_ids::VIDEO_IDLE, true)?,
        video_dc: read_one(plan, power_ids::SUB_VIDEO, power_ids::VIDEO_IDLE, false)?,
        standby_ac: read_one(plan, power_ids::SUB_SLEEP, power_ids::STANDBY_IDLE, true)?,
        standby_dc: read_one(plan, power_ids::SUB_SLEEP, power_ids::STANDBY_IDLE, false)?,
        hibernate_ac: read_one(plan, power_ids::SUB_SLEEP, power_ids::HIBERNATE_IDLE, true)?,
        hibernate_dc: read_one(plan, power_ids::SUB_SLEEP, power_ids::HIBERNATE_IDLE, false)?,
    })
}

fn write_one(plan: &GUID, subgroup: &str, setting: &str, ac: bool, value: u32) -> bool {
    let (Some(sub_guid), Some(set_guid)) = (parse_scheme(subgroup), parse_scheme(setting)) else {
        return false;
    };
    // SAFETY: los GUID son propios y validos durante la llamada; estas
    // funciones no retienen las referencias.
    unsafe {
        if ac {
            PowerWriteACValueIndex(None, plan, Some(&sub_guid), Some(&set_guid), value).is_ok()
        } else {
            windows::Win32::Foundation::WIN32_ERROR(PowerWriteDCValueIndex(
                None,
                plan,
                Some(&sub_guid),
                Some(&set_guid),
                value,
            ))
            .is_ok()
        }
    }
}

fn write_timeouts(plan: &GUID, set: &TimeoutSet) -> bool {
    write_one(
        plan,
        power_ids::SUB_VIDEO,
        power_ids::VIDEO_IDLE,
        true,
        set.video_ac,
    ) & write_one(
        plan,
        power_ids::SUB_VIDEO,
        power_ids::VIDEO_IDLE,
        false,
        set.video_dc,
    ) & write_one(
        plan,
        power_ids::SUB_SLEEP,
        power_ids::STANDBY_IDLE,
        true,
        set.standby_ac,
    ) & write_one(
        plan,
        power_ids::SUB_SLEEP,
        power_ids::STANDBY_IDLE,
        false,
        set.standby_dc,
    ) & write_one(
        plan,
        power_ids::SUB_SLEEP,
        power_ids::HIBERNATE_IDLE,
        true,
        set.hibernate_ac,
    ) & write_one(
        plan,
        power_ids::SUB_SLEEP,
        power_ids::HIBERNATE_IDLE,
        false,
        set.hibernate_dc,
    )
}

fn active_scheme_guid() -> Option<GUID> {
    let mut guid_ptr: *mut GUID = core::ptr::null_mut();
    // SAFETY: la funcion rellena `guid_ptr` y devuelve 0 en exito; si el
    // codigo es 0 el puntero es valido y debe liberarse con `LocalFree`.
    let code = unsafe { PowerGetActiveScheme(None, &mut guid_ptr) };
    if code.0 != 0 || guid_ptr.is_null() {
        return None;
    }
    // SAFETY: el puntero fue devuelto por `PowerGetActiveScheme` y se lee de
    // inmediato; no se retiene la referencia.
    let guid = unsafe { *guid_ptr };
    // SAFETY: el puntero lo devolvio la API y se libera exactamente una vez.
    unsafe {
        LocalFree(Some(HLOCAL(guid_ptr as *mut core::ffi::c_void)));
    }
    Some(guid)
}

fn save_state(path: &Path, state: &SavedState) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let t = &state.timeouts;
    let text = format!(
        "{{\"scheme\":\"{}\",\"videoAc\":{},\"videoDc\":{},\"standbyAc\":{},\"standbyDc\":{},\"hibernateAc\":{},\"hibernateDc\":{}}}\n",
        format_scheme(&state.scheme),
        t.video_ac,
        t.video_dc,
        t.standby_ac,
        t.standby_dc,
        t.hibernate_ac,
        t.hibernate_dc
    );
    fs::write(path, text)
}

fn load_state(path: &Path) -> Option<SavedState> {
    let text = fs::read_to_string(path).ok()?;
    let scheme = parse_scheme(&quoted_after(&text, "scheme")?)?;
    Some(SavedState {
        scheme,
        timeouts: TimeoutSet {
            video_ac: num_after(&text, "videoAc")?,
            video_dc: num_after(&text, "videoDc")?,
            standby_ac: num_after(&text, "standbyAc")?,
            standby_dc: num_after(&text, "standbyDc")?,
            hibernate_ac: num_after(&text, "hibernateAc")?,
            hibernate_dc: num_after(&text, "hibernateDc")?,
        },
    })
}

fn quoted_after(text: &str, key: &str) -> Option<String> {
    let start = text.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = &text[start..];
    let open = rest.find('"')?;
    let close = rest[open + 1..].find('"')?;
    Some(rest[open + 1..open + 1 + close].to_string())
}

fn num_after(text: &str, key: &str) -> Option<u32> {
    let start = text.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = text[start..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::{SavedState, TimeoutSet, load_state, num_after, quoted_after, save_state};
    use crate::actuators::snapshot::parse_scheme;

    #[test]
    fn saved_state_roundtrips_through_json() {
        let dir = std::env::temp_dir().join(format!("aura-autonomous-test-{}", std::process::id()));
        let path = dir.join("autonomous-state.json");
        let scheme = parse_scheme("381b4222-f694-41f0-9685-ff5bb260df2e").expect("guid");
        let state = SavedState {
            scheme,
            timeouts: TimeoutSet {
                video_ac: 600,
                video_dc: 180,
                standby_ac: 1800,
                standby_dc: 900,
                hibernate_ac: 0,
                hibernate_dc: 1200,
            },
        };
        save_state(&path, &state).expect("guardar");
        let loaded = load_state(&path).expect("cargar");
        assert_eq!(loaded.scheme, scheme);
        assert_eq!(loaded.timeouts, state.timeouts);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn json_helpers_extract_scheme_and_numbers() {
        let text = "{\"scheme\":\"a3f3d269-898b-4555-91dc-c92517adfe02\",\"videoAc\":42}";
        assert_eq!(
            quoted_after(text, "scheme").as_deref(),
            Some("a3f3d269-898b-4555-91dc-c92517adfe02")
        );
        assert_eq!(num_after(text, "videoAc"), Some(42));
        assert_eq!(num_after(text, "standbyAc"), None);
    }

    #[test]
    fn never_means_all_zeros() {
        let never = TimeoutSet::NEVER;
        assert_eq!(
            (
                never.video_ac,
                never.video_dc,
                never.standby_ac,
                never.standby_dc,
                never.hibernate_ac,
                never.hibernate_dc
            ),
            (0, 0, 0, 0, 0, 0)
        );
    }
}
