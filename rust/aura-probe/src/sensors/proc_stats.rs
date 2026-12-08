//! Nº de procesos vía CreateToolhelp32Snapshot.

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::EnumProcesses;

pub fn process_count() -> Option<u32> {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        let mut count = 0u32;
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            count = 1;
            while Process32NextW(snapshot, &mut entry).is_ok() {
                count += 1;
            }
        }
        let _ = CloseHandle(snapshot);
        Some(count)
    }
}

/// Alternativa documentada (psapi): devuelve solo los PIDs, sin construir la
/// entrada completa de cada proceso. Se mide en bench para comparar coste.
pub fn process_count_enum() -> Option<u32> {
    let mut pids = vec![0u32; 8192];
    let mut needed = 0u32;
    unsafe {
        EnumProcesses(
            pids.as_mut_ptr(),
            (pids.len() * std::mem::size_of::<u32>()) as u32,
            &mut needed,
        )
        .ok()?;
    }
    Some(needed / std::mem::size_of::<u32>() as u32)
}
