//! Primer plano: GetForegroundWindow + GetWindowThreadProcessId +
//! QueryFullProcessImageNameW.

use std::mem::size_of;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::PWSTR;

#[derive(Default, Clone)]
pub struct Foreground {
    pub exe: Option<String>,
    pub pid: Option<u32>,
    pub path: Option<String>,
}

pub fn read() -> Foreground {
    let mut fg = Foreground::default();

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

        let handle = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(h) => h,
            Err(_) => return fg,
        };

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
        let exe = full.rsplit(['\\', '/']).next().map(|s| s.to_string());
        fg.path = Some(full);
        fg.exe = exe;
    }

    fg
}

const _: usize = size_of::<u32>();
