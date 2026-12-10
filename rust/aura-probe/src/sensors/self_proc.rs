//! Proceso propio: memoria, handles, hilos y tiempo de CPU.
//!
//! `WorkingSetSize` incluye páginas compartidas de DLLs; `PrivateUsage` es la memoria
//! exclusiva del proceso. El presupuesto se mide con las dos cifras a la vez para no
//! confundir el suelo de COM/PDH con una fuga.

use std::mem::size_of;

use windows::Win32::Foundation::{CloseHandle, FILETIME, HMODULE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::ProcessStatus::{
    EnumProcessModules, GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetProcessHandleCount, GetProcessTimes,
};

/// Consumo del propio proceso, para vigilar el presupuesto del motor.
#[derive(Default, Clone, Copy)]
pub struct SelfProc {
    /// PID del proceso actual.
    pub pid: Option<u32>,
    /// Memoria residente actual en bytes (working set, incluye DLLs compartidas).
    pub rss_bytes: Option<usize>,
    /// Pico de memoria residente en bytes.
    pub peak_rss_bytes: Option<usize>,
    /// Memoria privada comprometida en bytes (exclusiva del proceso).
    pub private_bytes: Option<usize>,
    /// Carga comprometida total en bytes (privada + respaldada por el archivo de paginación).
    pub commit_bytes: Option<usize>,
    /// Pico de carga comprometida en bytes.
    pub peak_commit_bytes: Option<usize>,
    /// Handles abiertos.
    pub handles: Option<u32>,
    /// Hilos del proceso.
    pub threads: Option<u32>,
    /// Módulos cargados (DLL del sistema incluidos).
    pub modules: Option<u32>,
    /// Tiempo de CPU consumido (núcleo + usuario) en milisegundos.
    pub cpu_ms: Option<f64>,
}

impl SelfProc {
    /// JSON de una línea con los campos nulos incluidos, para series temporales.
    #[must_use]
    pub fn to_json(self) -> String {
        format!(
            "{{\"pid\":{},\"wsBytes\":{},\"peakWsBytes\":{},\"privateBytes\":{},\
             \"commitBytes\":{},\"peakCommitBytes\":{},\"handles\":{},\"threads\":{},\
             \"modules\":{},\"cpuMs\":{}}}",
            number(self.pid.map(u64::from)),
            number(self.rss_bytes.map(|v| v as u64)),
            number(self.peak_rss_bytes.map(|v| v as u64)),
            number(self.private_bytes.map(|v| v as u64)),
            number(self.commit_bytes.map(|v| v as u64)),
            number(self.peak_commit_bytes.map(|v| v as u64)),
            number(self.handles.map(u64::from)),
            number(self.threads.map(u64::from)),
            number(self.modules.map(u64::from)),
            real(self.cpu_ms),
        )
    }
}

/// Lee el consumo del proceso actual.
#[must_use]
pub fn read() -> SelfProc {
    let pid = unsafe { GetCurrentProcessId() };
    let mut me = SelfProc {
        pid: Some(pid),
        ..Default::default()
    };

    // SAFETY: se usa el pseudo-handle del proceso actual, que no hay que cerrar, con búferes
    // locales cuyo tamaño se pasa en cada llamada.
    unsafe {
        let handle = GetCurrentProcess();

        // La API documenta `PROCESS_MEMORY_COUNTERS_EX` pasando su tamaño en `cb` y
        // proyectando el puntero a la estructura base; así llegan también los campos EX.
        let mut counters = PROCESS_MEMORY_COUNTERS_EX {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        if GetProcessMemoryInfo(
            handle,
            (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
            size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        )
        .is_ok()
        {
            me.rss_bytes = Some(counters.WorkingSetSize);
            me.peak_rss_bytes = Some(counters.PeakWorkingSetSize);
            me.private_bytes = Some(counters.PrivateUsage);
            me.commit_bytes = Some(counters.PagefileUsage);
            me.peak_commit_bytes = Some(counters.PeakPagefileUsage);
        }

        let mut handles = 0u32;
        if GetProcessHandleCount(handle, &mut handles).is_ok() {
            me.handles = Some(handles);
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

    me.threads = thread_count(pid);
    me.modules = module_count();

    me
}

/// Hilos cuyo propietario es este proceso, incluidos los que crea COM.
fn thread_count(pid: u32) -> Option<u32> {
    // SAFETY: la instantánea se cierra en todas las rutas y las entradas son locales.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).ok()?;
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };

        let mut count = 0u32;
        if Thread32First(snapshot, &mut entry).is_ok() {
            loop {
                if entry.th32OwnerProcessID == pid {
                    count += 1;
                }
                entry.dwSize = size_of::<THREADENTRY32>() as u32;
                if Thread32Next(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }

        let _ = CloseHandle(snapshot);
        Some(count)
    }
}

/// Módulos cargados en el proceso. Cuenta las DLLs del sistema que también usa COM/PDH.
fn module_count() -> Option<u32> {
    const CAPACITY: usize = 512;

    // SAFETY: el búfer es local, el proceso es el actual y la API solo escribe en él.
    unsafe {
        let mut modules = [HMODULE::default(); CAPACITY];
        let mut needed = 0u32;
        EnumProcessModules(
            GetCurrentProcess(),
            modules.as_mut_ptr(),
            size_of::<[HMODULE; CAPACITY]>() as u32,
            &mut needed,
        )
        .ok()?;

        Some(needed / size_of::<HMODULE>() as u32)
    }
}

fn filetime_ticks(ft: FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}

fn number(value: Option<u64>) -> String {
    value.map_or_else(|| "null".to_string(), |v| v.to_string())
}

fn real(value: Option<f64>) -> String {
    value.map_or_else(|| "null".to_string(), |v| format!("{v:.3}"))
}
