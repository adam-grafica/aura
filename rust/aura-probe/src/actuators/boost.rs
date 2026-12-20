//! Actuador de boost: sube la clase de prioridad de un proceso en primer plano
//! mientras siga siendo el objetivo y la devuelve a su clase original al soltarlo.
//!
//! Paridad con `ForegroundBoostActuator` del oráculo .NET:
//!
//! - Nunca se toca el propio proceso de Aura, los procesos del sistema, el audio
//!   (`audiodg`) ni la seguridad (`MsMpEng`, `SecurityHealthService`, …).
//! - Solo se sube la prioridad: si el proceso ya está en una clase igual o superior
//!   a la objetivo, no se baja ni se devuelve `true`.
//! - Al cambiar de ventana se restaura primero la anterior para no acumular
//!   elevaciones; el handle original se conserva hasta `release`.
//! - La comparación usa el **rango real** de las clases, no el valor del flag
//!   (`AboveNormal` = 0x8000 es mayor que `High` = 0x0080 aunque su número sea menor).
//!
//! El handle se guarda como `isize` para que el actuador pueda compartirse entre
//! hilos (un `HANDLE` crudo no es `Send`).

use std::process;
use std::sync::Mutex;
use std::sync::MutexGuard;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{
    ABOVE_NORMAL_PRIORITY_CLASS, GetPriorityClass, HIGH_PRIORITY_CLASS, OpenProcess,
    PROCESS_CREATION_FLAGS, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SET_INFORMATION, QueryFullProcessImageNameW, SetPriorityClass,
};
use windows::core::PWSTR;

use crate::engine::governor::BoostLevel;
use crate::sensors::foreground::process_name;

/// Procesos que no se elevan: núcleo del sistema, audio y seguridad.
///
/// Misma lista que `ForegroundBoostActuator.Protected` del oráculo, comparada sin
/// distinguir mayúsculas.
const PROTECTED: &[&str] = &[
    "system",
    "idle",
    "registry",
    "memory compression",
    "memcompression",
    "smss",
    "csrss",
    "wininit",
    "winlogon",
    "services",
    "lsass",
    "lsaiso",
    "dwm",
    "fontdrvhost",
    "audiodg",
    "msmpeng",
    "nissrv",
    "mpdefendercore",
    "securityhealthservice",
    "securityhealthsystray",
];

/// Handle y estado que se restauran al soltar el boost.
#[derive(Debug, Default)]
struct Held {
    handle: isize,
    pid: u32,
    original: u32,
}

/// Actuador de boost con estado: como mucho un proceso elevado a la vez.
#[derive(Debug, Default)]
pub struct BoostActuator {
    held: Mutex<Held>,
}

impl BoostActuator {
    /// Crea un actuador sin ningún proceso elevado.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            held: Mutex::new(Held {
                handle: 0,
                pid: 0,
                original: 0,
            }),
        }
    }

    /// Verdadero si el proceso sigue vivo y se puede abrir para consultarlo.
    ///
    /// Sirve para no conservar una elevacion sobre un proceso que ya termino.
    #[must_use]
    pub fn alive(pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        // SAFETY: `pid` es un identificador de proceso y el handle se cierra enseguida.
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.is_ok_and(|handle| {
            let _ = unsafe { CloseHandle(handle) };
            true
        })
    }

    /// Eleva el PID dado a la clase del nivel pedido y conserva su clase original.
    ///
    /// Devuelve `true` solo si la prioridad cambió. Devuelve `false` sin tocar nada
    /// si el PID es el propio, es cero, ya está elevado en este actuador, es un
    /// proceso protegido, ya tiene una clase igual o superior o no se puede abrir.
    #[must_use]
    pub fn hold(&self, pid: u32, level: BoostLevel) -> bool {
        let mut held = self.lock();

        if pid == 0 {
            release_locked(&mut held);
            return false;
        }
        if held.handle != 0 && pid == held.pid {
            return false;
        }
        if pid == process::id() {
            release_locked(&mut held);
            return false;
        }

        // Cambio de objetivo: se restaura el anterior antes de elevar el nuevo.
        release_locked(&mut held);

        let Some(name) = name_of(pid) else {
            return false;
        };
        if is_protected(&name) {
            return false;
        }

        let access = PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION;

        // SAFETY: `pid` es un identificador de proceso; el handle se cierra en
        // todos los caminos de salida.
        let Ok(handle) = (unsafe { OpenProcess(access, false, pid) }) else {
            return false;
        };

        // SAFETY: el handle tiene PROCESS_QUERY_LIMITED_INFORMATION.
        let original = unsafe { GetPriorityClass(handle) };

        let target = match level {
            BoostLevel::AboveNormal => ABOVE_NORMAL_PRIORITY_CLASS,
            BoostLevel::High => HIGH_PRIORITY_CLASS,
        };

        if original == 0 || rank(original) >= rank(target.0) {
            // SAFETY: el handle se abrió en esta función y no se usa después.
            let _ = unsafe { CloseHandle(handle) };
            return false;
        }

        // SAFETY: el handle tiene PROCESS_SET_INFORMATION y `target` es una clase
        // de prioridad válida.
        if unsafe { SetPriorityClass(handle, target) }.is_err() {
            let _ = unsafe { CloseHandle(handle) };
            return false;
        }

        held.handle = handle.0 as isize;
        held.pid = pid;
        held.original = original;
        true
    }

    /// Restaura la clase original del proceso elevado y lo suelta.
    ///
    /// Devuelve `true` si había algo que soltar; `false` si no había nada.
    #[must_use]
    pub fn release(&self) -> bool {
        release_locked(&mut self.lock())
    }

    /// Bloquea el estado interno; un pánico anterior no debe dejar el actuador inutilizable.
    fn lock(&self) -> MutexGuard<'_, Held> {
        self.held
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Restaura y suelta el proceso elevado, si lo hay.
fn release_locked(held: &mut Held) -> bool {
    if held.handle == 0 {
        return false;
    }

    let handle = HANDLE(held.handle as *mut core::ffi::c_void);

    // SAFETY: el handle se conservó desde `hold` y solo se usa aquí; se cierra una
    // sola vez y el estado se limpia aunque la restauración falle.
    unsafe {
        let _ = SetPriorityClass(handle, PROCESS_CREATION_FLAGS(held.original));
        let _ = CloseHandle(handle);
    }

    held.handle = 0;
    held.pid = 0;
    held.original = 0;
    true
}

/// Indica si un nombre de proceso está en la lista protegida.
///
/// La comparación no distingue mayúsculas y tolera el sufijo `.exe`, igual que
/// `ForegroundBoostActuator.IsProtected`.
#[must_use]
pub fn is_protected(process_name: &str) -> bool {
    let name = process_name.strip_suffix(".exe").unwrap_or(process_name);
    PROTECTED
        .iter()
        .any(|entry| entry.eq_ignore_ascii_case(name))
}

/// Orden real de las clases de prioridad, que no coincide con el valor del flag.
fn rank(priority_class: u32) -> u8 {
    match priority_class {
        0x0000_0100 => 6, // Realtime
        0x0000_0080 => 5, // High
        0x0000_8000 => 4, // AboveNormal
        0x0000_0020 => 3, // Normal
        0x0000_4000 => 2, // BelowNormal
        0x0000_0040 => 1, // Idle
        _ => 0,
    }
}

/// Nombre del proceso como lo publica `Process.ProcessName`: sin ruta ni extensión.
fn name_of(pid: u32) -> Option<String> {
    // SAFETY: el handle se abre solo para consultar el nombre y se cierra antes
    // de devolver.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;

    let mut buf = [0u16; 1024];
    let mut size = buf.len() as u32;
    // SAFETY: el búfer y el tamaño son válidos y viven hasta después de la llamada.
    let ok = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
    };
    // SAFETY: el handle no se usa después de cerrarlo.
    let _ = unsafe { CloseHandle(handle) };
    ok.ok()?;

    let used = buf
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(size as usize)
        .min(buf.len());
    if used == 0 {
        return None;
    }

    process_name(&String::from_utf16_lossy(&buf[..used]))
}

#[cfg(test)]
mod tests {
    use super::{BoostActuator, is_protected, rank};

    #[test]
    fn protects_system_audio_and_security_processes() {
        assert!(is_protected("System"));
        assert!(is_protected("SYSTEM"));
        assert!(is_protected("audiodg"));
        assert!(is_protected("MsMpEng"));
        assert!(is_protected("SecurityHealthService.exe"));
    }

    #[test]
    fn leaves_normal_applications_alone() {
        assert!(!is_protected("chrome"));
        assert!(!is_protected("Traycer"));
        assert!(!is_protected("Aura"));
    }

    #[test]
    fn rank_orders_classes_by_real_priority_not_flag_value() {
        assert!(rank(0x0000_0100) > rank(0x0000_0080));
        assert!(rank(0x0000_0080) > rank(0x0000_8000));
        assert!(rank(0x0000_8000) > rank(0x0000_0020));
        assert!(rank(0x0000_0020) > rank(0x0000_4000));
        assert!(rank(0x0000_4000) > rank(0x0000_0040));
        assert_eq!(rank(0), 0);
    }

    #[test]
    fn refuses_the_own_process_and_zero() {
        let actuator = BoostActuator::new();
        assert!(!actuator.hold(0, crate::engine::governor::BoostLevel::High));
        assert!(!actuator.hold(
            std::process::id(),
            crate::engine::governor::BoostLevel::AboveNormal
        ));
        assert!(!actuator.release());
    }

    #[test]
    fn refuses_protected_pids_without_elevating() {
        let actuator = BoostActuator::new();
        assert!(!actuator.hold(4, crate::engine::governor::BoostLevel::High));
        assert!(!actuator.release());
    }
}
