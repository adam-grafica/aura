//! Proceso propio: PID, RSS actual y pico, y tiempo de CPU consumido.

use std::mem::size_of;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, GetProcessTimes};

/// Consumo del propio proceso, para vigilar el presupuesto del motor.
#[derive(Default, Clone, Copy)]
pub struct SelfProc {
    /// PID del proceso actual.
    pub pid: Option<u32>,
    /// Memoria residente actual en bytes.
    pub rss_bytes: Option<usize>,
    /// Pico de memoria residente en bytes.
    pub peak_rss_bytes: Option<usize>,
    /// Tiempo de CPU consumido (núcleo + usuario) en milisegundos.
    pub cpu_ms: Option<f64>,
}

/// Lee el consumo del proceso actual.
#[must_use]
pub fn read() -> SelfProc {
    let mut me = SelfProc {
        // SAFETY: no recibe parámetros ni escribe memoria; siempre devuelve un PID válido.
        pid: Some(unsafe { GetCurrentProcessId() }),
        ..Default::default()
    };

    // SAFETY: se usa el pseudo-handle del proceso actual, que no hay que cerrar, con búferes
    // locales cuyo tamaño se pasa en cada llamada.
    unsafe {
        // Handle pseudo-handle del proceso actual: no se cierra.
        let handle = GetCurrentProcess();

        let mut counters = PROCESS_MEMORY_COUNTERS {
            cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        if GetProcessMemoryInfo(
            handle,
            &mut counters,
            size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
        .is_ok()
        {
            me.rss_bytes = Some(counters.WorkingSetSize);
            me.peak_rss_bytes = Some(counters.PeakWorkingSetSize);
        }

        let mut created = FILETIME::default();
        let mut exited = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user).is_ok() {
            let ticks = filetime_ticks(kernel) + filetime_ticks(user);
            me.cpu_ms = Some(ticks as f64 / 10_000.0); // 100 ns -> ms
        }
    }

    me
}

fn filetime_ticks(ft: FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}
