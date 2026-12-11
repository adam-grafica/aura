#![windows_subsystem = "windows"]

//! Arranca el panel de Aura y lo deja en la bandeja.
//!
//! El panel .NET no tiene un modo --tray: su ventana principal se muestra al
//! arrancar y solo se oculta cuando recibe un cierre. Mientras llega el panel
//! nativo de R6, este lanzador espera la ventana, la oculta y le manda
//! `WM_CLOSE`. El panel interpreta ese cierre como «minimizar a la bandeja».

use std::env;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    PostMessageW, SW_HIDE, ShowWindow, WM_CLOSE,
};
use windows::core::BOOL;

const PANEL_TITLE: &str = "Aura";
const WAIT_LIMIT: Duration = Duration::from_secs(60);

static FOUND: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn find_panel_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let Ok(pid) = u32::try_from(lparam.0) else {
        return BOOL(1);
    };
    let mut window_pid = 0u32;
    // SAFETY: la API escribe un u32 en el puntero válido que pasamos.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut window_pid)) };
    if window_pid != pid {
        return BOOL(1);
    }

    // SAFETY: hwnd viene de EnumWindows y sigue siendo válido durante el callback.
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return BOOL(1);
    }

    let length = unsafe { GetWindowTextLengthW(hwnd) };
    if length <= 0 {
        return BOOL(1);
    }

    let mut buffer = [0u16; 64];
    // SAFETY: el buffer tiene capacidad suficiente y la API escribe como máximo su longitud.
    let written = unsafe { GetWindowTextW(hwnd, &mut buffer) };
    let written = usize::try_from(written).unwrap_or(0).min(buffer.len());
    let title = String::from_utf16_lossy(&buffer[..written]);
    if title != PANEL_TITLE {
        return BOOL(1);
    }

    FOUND.store(hwnd.0 as isize, Ordering::SeqCst);
    BOOL(0)
}

#[must_use]
fn panel_window(pid: u32) -> Option<HWND> {
    FOUND.store(0, Ordering::SeqCst);
    // SAFETY: el callback solo escribe en FOUND; el LPARAM transporta el PID.
    // Devolver FALSE al encontrar la ventana detiene EnumWindows y hace que la
    // API retorne FALSE: es la señal de éxito, no un error. Por eso se ignora
    // el retorno y se lee FOUND.
    unsafe {
        let _ = EnumWindows(Some(find_panel_window), LPARAM(pid as isize));
    }
    let raw = FOUND.load(Ordering::SeqCst);
    (raw != 0).then_some(HWND(raw as *mut core::ffi::c_void))
}

fn log_line(message: &str) {
    let Some(local) = env::var_os("LOCALAPPDATA") else {
        return;
    };
    let folder = PathBuf::from(local).join("Aura");
    if std::fs::create_dir_all(&folder).is_err() {
        return;
    }
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(folder.join("panel-start.log"))
    {
        let _ = writeln!(file, "{message}");
    }
}

fn run() -> Result<(), String> {
    let exe = env::current_exe().map_err(|error| format!("current_exe: {error}"))?;
    let panel = exe
        .parent()
        .ok_or("sin carpeta de instalación")?
        .join("Aura.App.exe");
    if !panel.is_file() {
        return Err(format!("no existe {}", panel.display()));
    }

    let started = Instant::now();
    let mut child = Command::new(&panel)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("spawn {}: {error}", panel.display()))?;
    let deadline = started + WAIT_LIMIT;
    loop {
        if let Some(hwnd) = panel_window(child.id()) {
            // SAFETY: hwnd pertenece al panel y sigue vivo. WM_CLOSE dispara su
            // ruta de cierre a bandeja; SW_HIDE evita que se vea mientras tanto.
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            log_line(&format!(
                "panel {} oculto en {:.2}s",
                child.id(),
                started.elapsed().as_secs_f32()
            ));
            return Ok(());
        }

        match child.try_wait() {
            Ok(Some(_)) => return Ok(()), // ya había un panel abierto
            Ok(None) => {}
            Err(error) => return Err(format!("try_wait: {error}")),
        }

        if Instant::now() >= deadline {
            return Err(format!(
                "la ventana del panel no apareció en {} s",
                WAIT_LIMIT.as_secs()
            ));
        }
        thread::sleep(Duration::from_millis(15));
    }
}

fn main() {
    if let Err(error) = run() {
        log_line(&format!("error: {error}"));
    }
}
