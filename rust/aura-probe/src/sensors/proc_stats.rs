//! Nº de procesos vía `EnumProcesses` (psapi).
//!
//! Medido contra `CreateToolhelp32Snapshot`: Toolhelp se llevaba el 94 % del coste de muestreo
//! porque construye una entrada completa por proceso. `EnumProcesses` solo devuelve PIDs.

use windows::Win32::System::ProcessStatus::EnumProcesses;

const INITIAL_CAPACITY: usize = 4096;
const MAX_CAPACITY: usize = 65_536;

/// Número de procesos del sistema, incluidos Idle y System, igual que el oráculo.
#[must_use]
pub fn process_count() -> Option<u32> {
    let mut pids = vec![0u32; INITIAL_CAPACITY];

    loop {
        let mut needed = 0u32;
        // SAFETY: el buffer es de u32 y se le pasa su tamaño en bytes.
        let call =
            unsafe { EnumProcesses(pids.as_mut_ptr(), (pids.len() * 4) as u32, &mut needed) };
        if call.is_err() {
            return None;
        }

        if (needed as usize) < pids.len() * 4 {
            return Some(needed / 4);
        }

        // Se llenó: puede haber más procesos de los que caben. Se duplica y se reintenta.
        if pids.len() >= MAX_CAPACITY {
            return Some(needed / 4);
        }
        pids.resize(pids.len() * 2, 0);
    }
}
