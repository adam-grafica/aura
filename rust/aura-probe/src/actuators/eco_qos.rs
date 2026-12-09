//! Actuador `EcoQoS`: limita la velocidad de ejecución de un proceso concreto vía
//! `SetProcessInformation` con `ProcessPowerThrottling`.
//!
//! Paridad con `EcoQosActuator` del oráculo .NET: si el PID es de sistema
//! (≤ 4) no se toca nada. Si se puede abrir el proceso con `PROCESS_SET_INFORMATION`,
//! se fija el estado de `PROCESS_POWER_THROTTLING_STATE` y se cierra el handle.
//!
//! El `unsafe` se concentra en el FFI de `windows` y se documenta con `// SAFETY:`.

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_SET_INFORMATION, ProcessPowerThrottling,
};

/// Construimos el estado manualmente con una estructura compatible.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct ThrottlingState {
    version: u32,
    control_mask: u32,
    state_mask: u32,
}

impl ThrottlingState {
    /// Construye un estado con `version = 1` y el `control_mask` fijo del throttling.
    #[must_use]
    const fn execution_speed(enabled: bool) -> Self {
        Self {
            version: 1,
            control_mask: 0x1,
            state_mask: if enabled { 0x1 } else { 0 },
        }
    }
}

/// Actuador `EcoQoS`. Sin estado: cada llamada va directo al sistema.
#[derive(Clone, Copy, Debug, Default)]
pub struct EcoQosActuator;

impl EcoQosActuator {
    /// Aplica `EcoQoS` a un PID concreto.
    ///
    /// Devuelve `true` si se aplicó, `false` si el PID es de sistema, si no se
    /// pudo abrir el proceso o si la llamada a `SetProcessInformation` falló.
    #[must_use]
    pub fn apply(&self, pid: i32, enabled: bool) -> bool {
        if pid <= 4 {
            return false;
        }

        // SAFETY: `pid` es un identificador válido de proceso; `OpenProcess`
        // devuelve un handle que se cierra con `close()`.
        let Ok(handle) = (unsafe { OpenProcess(PROCESS_SET_INFORMATION, false, pid as u32) })
        else {
            return false;
        };

        let state = ThrottlingState::execution_speed(enabled);
        let ptr = &state as *const ThrottlingState as *const std::ffi::c_void;

        // SAFETY: `handle` es un handle válido con `PROCESS_SET_INFORMATION`.
        // `ptr` apunta a una estructura con el tamaño correcto.
        let result = unsafe {
            windows::Win32::System::Threading::SetProcessInformation(
                handle,
                ProcessPowerThrottling,
                ptr,
                std::mem::size_of::<ThrottlingState>() as u32,
            )
            .is_ok()
        };
        let _ = unsafe { CloseHandle(handle) };
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_pid_rejected() {
        let actuator = EcoQosActuator;
        assert!(!actuator.apply(0, true));
        assert!(!actuator.apply(4, true));
    }
}
