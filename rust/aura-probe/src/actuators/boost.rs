//! Actuador de boost: sube la clase de prioridad de un proceso en primer plano.
//!
//! Paridad con `ForegroundBoostActuator` del oráculo .NET: se usa
//! `SetPriorityClass` sobre el handle del proceso. Si el proceso ya está en
//! `HIGH` o `REALTIME`, no se baja: se devuelve `false` sin tocar nada.

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{
    GetPriorityClass, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION,
};

use crate::engine::governor::BoostLevel;

/// Constantes de clase de prioridad como u32, para comparar con el retorno de `GetPriorityClass`.
const PRIORITY_HIGH: u32 = 0x0080;
const PRIORITY_REALTIME: u32 = 0x0100;
const PRIORITY_ABOVE_NORMAL: u32 = 0x8000;

/// Actuador de boost. Sin estado: cada llamada va directo al sistema.
#[derive(Clone, Copy, Debug, Default)]
pub struct BoostActuator;

// SAFETY: `SetPriorityClass` no está proyectada por el crate `windows` 0.101.
// Se declara aquí como FFI sobre `kernel32.dll`.
unsafe extern "system" {
    fn SetPriorityClass(hProcess: HANDLE, dwPriority: u32) -> i32;
}

impl BoostActuator {
    /// Aplica un boost al PID dado.
    ///
    /// Devuelve `true` si se aplicó, `false` si el PID es de sistema, si ya está
    /// en prioridad alta (no se baja) o si no se pudo abrir el proceso.
    #[must_use]
    pub fn apply(&self, pid: i32, level: BoostLevel) -> bool {
        if pid <= 4 {
            return false;
        }

        let access = PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION;

        // SAFETY: `pid` es un identificador válido; `OpenProcess` devuelve un
        // handle que se cierra con `CloseHandle`.
        let Ok(handle) = (unsafe { OpenProcess(access, false, pid as u32) }) else {
            return false;
        };

        // SAFETY: `handle` es un handle válido con `PROCESS_QUERY_LIMITED_INFORMATION`.
        let current: u32 = unsafe { GetPriorityClass(handle) };

        // No se baja la prioridad de un proceso que ya está en HIGH o REALTIME.
        if current == PRIORITY_HIGH || current == PRIORITY_REALTIME {
            let _ = unsafe { CloseHandle(handle) };
            return false;
        }

        let target = match level {
            BoostLevel::AboveNormal => PRIORITY_ABOVE_NORMAL,
            BoostLevel::High => PRIORITY_HIGH,
        };

        // SAFETY: `handle` es un handle válido con `PROCESS_SET_INFORMATION`.
        // `target` es una clase de prioridad válida.
        let result = unsafe { SetPriorityClass(handle, target) == 1 };
        let _ = unsafe { CloseHandle(handle) };
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_pid_rejected() {
        let actuator = BoostActuator;
        assert!(!actuator.apply(0, BoostLevel::High));
        assert!(!actuator.apply(4, BoostLevel::AboveNormal));
    }
}
