//! Primer plano: ventana activa, PID, nombre del proceso y su tiempo de CPU.
//!
//! Todo sale de un solo `OpenProcess`: abrir el proceso dos veces (una para el nombre y otra
//! para el tiempo) duplicaría el coste sin aportar nada.
//!
//! `exe` es el **nombre** del proceso, sin ruta y sin extensión, porque es lo que publica
//! `Process.ProcessName` en el oráculo .NET. Medido: el oráculo escribe `Traycer`, no
//! `Traycer.exe`; con la extensión la paridad de ese campo se rompe.

use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::PWSTR;

/// Lo que se sabe de la ventana en primer plano.
#[derive(Default, Clone)]
pub struct Foreground {
    /// Nombre del proceso sin ruta ni extensión (`Traycer`, no `Traycer.exe`).
    pub exe: Option<String>,
    /// PID dueño de la ventana activa.
    pub pid: Option<u32>,
    /// Ruta completa del ejecutable.
    pub path: Option<String>,
    /// Tiempo de CPU acumulado (núcleo + usuario) en unidades de 100 ns.
    pub cpu_ticks: Option<u64>,
}

/// Lee la ventana activa con un solo `OpenProcess`.
#[must_use]
pub fn read() -> Foreground {
    let mut fg = Foreground::default();

    // SAFETY: se comprueban los valores de retorno antes de usar cada handle y el proceso se
    // cierra en todos los caminos de salida.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return fg;
        }

        let mut pid = 0u32;
        if GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0 || pid == 0 {
            return fg;
        }
        fg.pid = Some(pid);

        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return fg;
        };

        fg.cpu_ticks = process_ticks(handle);

        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(handle);

        if ok.is_err() {
            return fg;
        }

        let used = buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(size as usize)
            .min(buf.len());
        if used == 0 {
            return fg;
        }

        let full = String::from_utf16_lossy(&buf[..used]);
        fg.exe = process_name(&full);
        fg.path = Some(full);
    }

    fg
}

/// Nombre del proceso como lo publica `Process.ProcessName`: último componente de la ruta,
/// sin la extensión final.
pub(crate) fn process_name(full: &str) -> Option<String> {
    let file = full.rsplit(['\\', '/']).next()?;
    if file.is_empty() {
        return None;
    }

    match file.rsplit_once('.') {
        // Un nombre que empieza por punto no tiene nombre propio: `.exe` no es un proceso.
        Some(("", _)) => None,
        Some((stem, _)) => Some(stem.to_string()),
        None => Some(file.to_string()),
    }
}

/// Tiempo de CPU del proceso en unidades de 100 ns.
fn process_ticks(handle: windows::Win32::Foundation::HANDLE) -> Option<u64> {
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();

    // SAFETY: los cuatro punteros apuntan a locales inicializadas y el handle tiene
    // PROCESS_QUERY_LIMITED_INFORMATION, que es lo que exige GetProcessTimes.
    unsafe {
        GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).ok()?;
    }

    Some(to_u64(kernel) + to_u64(user))
}

fn to_u64(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

#[cfg(test)]
mod tests {
    use super::process_name;

    #[test]
    fn strips_directory_and_extension() {
        assert_eq!(
            process_name(r"C:\Program Files\Traycer\Traycer.exe").as_deref(),
            Some("Traycer")
        );
    }

    #[test]
    fn keeps_names_without_extension() {
        assert_eq!(
            process_name(r"C:\Windows\System32\conhost").as_deref(),
            Some("conhost")
        );
    }

    #[test]
    fn strips_only_the_last_extension() {
        assert_eq!(process_name(r"C:\raro\a.exe.exe").as_deref(), Some("a.exe"));
    }

    #[test]
    fn rejects_empty_names() {
        assert_eq!(process_name(""), None);
        assert_eq!(process_name(r"C:\carpeta\"), None);
        assert_eq!(process_name(".exe"), None);
    }
}
