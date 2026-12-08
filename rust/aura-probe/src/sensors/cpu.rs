//! CPU/RAM: `GetLogicalProcessorInformationEx`, `GlobalMemoryStatusEx`,
//! `GetLastInputInfo` + `GetTickCount64`.

use std::mem::size_of;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, GetTickCount64, GlobalMemoryStatusEx,
    LOGICAL_PROCESSOR_RELATIONSHIP, MEMORYSTATUSEX, RelationProcessorCore,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

#[derive(Default, Clone, Copy)]
pub struct CpuInfo {
    pub logical: Option<u32>,
    pub physical: Option<u32>,
}

/// Devuelve (CPU, RAM total en bytes).
pub fn hardware() -> (CpuInfo, Option<u64>) {
    (cpu(), ram_total())
}

pub fn cpu() -> CpuInfo {
    let logical = std::thread::available_parallelism()
        .ok()
        .map(|n| n.get() as u32);

    let mut info = CpuInfo {
        logical,
        physical: None,
    };

    // RelationProcessorCore: un registro por núcleo físico (con flag SMT).
    let mut buf = vec![0u64; 4096]; // 32 KB, alineado a 8
    let mut len: u32 = (buf.len() * 8) as u32;
    let ptr = buf.as_mut_ptr()
        as *mut windows::Win32::System::SystemInformation::SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX;
    let status =
        unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, Some(ptr), &mut len) };
    if status.is_ok() {
        let mut offset = 0usize;
        let mut cores = 0u32;
        let base = ptr as *const u8;
        while offset + size_of::<LOGICAL_PROCESSOR_RELATIONSHIP>() + size_of::<u32>()
            <= len as usize
        {
            let entry = unsafe { &*(base.add(offset) as *const SYSTEM_HEADER) };
            let size = entry.size as usize;
            if size < 8 || offset + size > len as usize {
                break;
            }
            if entry.relationship == RelationProcessorCore.0 {
                cores += 1;
            }
            offset += size;
        }
        if cores > 0 {
            info.physical = Some(cores);
        }
    }

    info
}

/// Cabecera común de `SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX`.
#[repr(C)]
struct SYSTEM_HEADER {
    relationship: i32,
    size: u32,
}

pub fn ram_total() -> Option<u64> {
    let mut ms = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut ms) }.ok()?;
    Some(ms.ullTotalPhys)
}

/// Contadores de CPU del equipo, para calcular el uso entre dos muestras.
#[must_use]
pub fn system_times() -> Option<crate::sensors::cpu_usage::CpuTimes> {
    use windows::Win32::System::Threading::GetSystemTimes;

    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();

    // SAFETY: los tres punteros apuntan a locales inicializadas.
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()? };

    Some(crate::sensors::cpu_usage::CpuTimes {
        idle: to_u64(idle),
        kernel: to_u64(kernel),
        user: to_u64(user),
    })
}

fn to_u64(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

/// Segundos desde la última entrada del usuario.
pub fn idle_seconds() -> Option<f64> {
    let mut lii = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    let ok = unsafe { GetLastInputInfo(&mut lii) };
    if !ok.as_bool() {
        return None;
    }
    let now = unsafe { GetTickCount64() };
    // dwTime es el tick de 32 bits truncado: se compara en aritmética de 32 bits.
    let idle_ms = u64::from((now as u32).wrapping_sub(lii.dwTime));
    Some(idle_ms as f64 / 1000.0)
}
