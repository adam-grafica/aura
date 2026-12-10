//! Prototipo mínimo del panel nativo de Aura.
//!
//! Mide lo que la puerta R6 exige antes de escribir el panel completo:
//! arranque hasta el primer pintado, memoria estable con la ventana visible y
//! coste de la bandeja. Todavía no habla con el daemon: el objetivo es decidir
//! la tecnología con cifras, no enseñar una maqueta.
//!
//! Uso:
//!   aura-panel-proto --seconds 10 --out %TEMP%\aura-panel.json

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use aura_probe::sensors::self_proc;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreateSolidBrush,
    DEFAULT_CHARSET, DEFAULT_PITCH, DT_LEFT, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW,
    EndPaint, FillRect, HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT, UpdateWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, GetClientRect, GetCursorPos,
    GetMessageW, IDC_ARROW, IDI_APPLICATION, KillTimer, LoadCursorW, LoadIconW, MF_STRING, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, SW_SHOW, SetForegroundWindow, SetTimer,
    ShowWindow, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE, WM_COMMAND,
    WM_DESTROY, WM_NULL, WM_PAINT, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};
use windows::core::w;

const TIMER_ID: usize = 1;
const TRAY_ID: u32 = 1;
const TRAY_MSG: u32 = WM_APP + 1;
const MENU_EXIT: usize = 1;

// COLORREF es 0x00BBGGRR.
const BG: COLORREF = COLORREF(0x0018_1412);
const FG: COLORREF = COLORREF(0x00F2_F2F2);
const DIM: COLORREF = COLORREF(0x00A8_A8A8);
const ACCENT: COLORREF = COLORREF(0x0078_D75A);

struct State {
    out: PathBuf,
    started: Instant,
    seconds: u32,
    ticks: u32,
    ready: bool,
    tray: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn log_line(path: &Path, line: &str) {
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{line}");
    }
}

fn event_json(event: &str, fields: &str) -> String {
    let proc = self_proc::read().to_json();
    if fields.is_empty() {
        format!("{{\"event\":\"{event}\",\"proc\":{proc}}}")
    } else {
        format!("{{\"event\":\"{event}\",{fields},\"proc\":{proc}}}")
    }
}

fn scale(value: i32, dpi: u32) -> i32 {
    (value * dpi as i32 + 48) / 96
}

unsafe fn draw_text(hdc: HDC, text: &str, mut rect: RECT, font: HFONT, color: COLORREF) {
    let _ = unsafe { SetTextColor(hdc, color) };
    let old = unsafe { SelectObject(hdc, HGDIOBJ(font.0)) };
    let mut buf: Vec<u16> = text.encode_utf16().collect();
    let _ = unsafe {
        DrawTextW(
            hdc,
            &mut buf,
            &mut rect,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER,
        )
    };
    if !old.0.is_null() {
        let _ = unsafe { SelectObject(hdc, old) };
    }
}

unsafe fn add_tray(hwnd: HWND) -> bool {
    let mut sz_tip = [0_u16; 128];
    for (slot, code) in sz_tip.iter_mut().zip("Aura — panel nativo".encode_utf16()) {
        *slot = code;
    }
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ID,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: TRAY_MSG,
        hIcon: unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap_or_default(),
        szTip: sz_tip,
        ..Default::default()
    };
    unsafe { Shell_NotifyIconW(NIM_ADD, &nid) }.as_bool()
}

unsafe fn remove_tray(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ID,
        ..Default::default()
    };
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
}

unsafe fn show_menu(hwnd: HWND) {
    let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
        return;
    };
    let _ = unsafe { AppendMenuW(menu, MF_STRING, MENU_EXIT, w!("Salir")) };
    let mut point = POINT::default();
    let _ = unsafe { GetCursorPos(&mut point) };
    let _ = unsafe { SetForegroundWindow(hwnd) };
    let _ = unsafe { TrackPopupMenu(menu, TPM_RIGHTBUTTON, point.x, point.y, None, hwnd, None) };
    let _ = unsafe { PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0)) };
    let _ = unsafe { DestroyMenu(menu) };
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let mut client = RECT::default();
            let _ = unsafe { GetClientRect(hwnd, &mut client) };

            let dpi = match unsafe { GetDpiForWindow(hwnd) } {
                0 => 96,
                value => value,
            };
            let pad = scale(24, dpi);

            let brush = unsafe { CreateSolidBrush(BG) };
            let _ = unsafe { FillRect(hdc, &client, brush) };
            let _ = unsafe { DeleteObject(brush.into()) };
            let _ = unsafe { SetBkMode(hdc, TRANSPARENT) };

            let title = unsafe {
                CreateFontW(
                    -scale(30, dpi),
                    0,
                    0,
                    0,
                    600,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    CLEARTYPE_QUALITY,
                    u32::from(DEFAULT_PITCH.0),
                    w!("Segoe UI"),
                )
            };
            let body = unsafe {
                CreateFontW(
                    -scale(18, dpi),
                    0,
                    0,
                    0,
                    400,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    CLEARTYPE_QUALITY,
                    u32::from(DEFAULT_PITCH.0),
                    w!("Segoe UI"),
                )
            };
            let small = unsafe {
                CreateFontW(
                    -scale(14, dpi),
                    0,
                    0,
                    0,
                    400,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    CLEARTYPE_QUALITY,
                    u32::from(DEFAULT_PITCH.0),
                    w!("Segoe UI"),
                )
            };

            let mut line = RECT {
                left: pad,
                top: pad,
                right: client.right - pad,
                bottom: pad + scale(42, dpi),
            };
            unsafe { draw_text(hdc, "Aura", line, title, FG) };

            line.top = line.bottom + scale(6, dpi);
            line.bottom = line.top + scale(26, dpi);
            unsafe { draw_text(hdc, "Daemon: conectado  ·  Modo: Auto", line, body, ACCENT) };

            line.top = line.bottom + scale(6, dpi);
            line.bottom = line.top + scale(26, dpi);
            unsafe { draw_text(hdc, "Batería 82 %  ·  CPU 12 %  ·  Cola 3", line, body, DIM) };

            line.top = line.bottom + scale(18, dpi);
            line.bottom = line.top + scale(22, dpi);
            unsafe { draw_text(hdc, "Prototipo nativo — sin WebView2", line, small, DIM) };

            let _ = unsafe { DeleteObject(title.into()) };
            let _ = unsafe { DeleteObject(body.into()) };
            let _ = unsafe { DeleteObject(small.into()) };
            let _ = unsafe { EndPaint(hwnd, &ps) };

            if let Ok(mut guard) = STATE.lock() {
                if let Some(state) = guard.as_mut() {
                    if !state.ready {
                        let ms = state.started.elapsed().as_secs_f64() * 1000.0;
                        state.ready = true;
                        let line = event_json("ready", &format!("\"ms\":{ms:.3}"));
                        log_line(&state.out, &line);
                    }
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            let mut guard = match STATE.lock() {
                Ok(guard) => guard,
                Err(_) => return LRESULT(0),
            };
            if let Some(state) = guard.as_mut() {
                state.ticks += 1;
                let tick = state.ticks;
                let line = event_json("tick", &format!("\"t\":{tick}"));
                log_line(&state.out, &line);
                if tick >= state.seconds {
                    let _ = unsafe { DestroyWindow(hwnd) };
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            if id == MENU_EXIT {
                let _ = unsafe { DestroyWindow(hwnd) };
            }
            LRESULT(0)
        }
        TRAY_MSG => {
            let event = (lparam.0 & 0xFFFF) as u32;
            if event == WM_RBUTTONUP {
                unsafe { show_menu(hwnd) };
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            if let Ok(mut guard) = STATE.lock() {
                if let Some(state) = guard.as_mut() {
                    if state.tray {
                        unsafe { remove_tray(hwnd) };
                    }
                    let line = event_json("exit", "");
                    log_line(&state.out, &line);
                }
            }
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut seconds = 10u32;
    let mut out = std::env::temp_dir().join("aura-panel-proto.json");
    let mut index = 1;
    while index < args.len() {
        match args[index].as_str() {
            "--seconds" => {
                if let Some(value) = args.get(index + 1).and_then(|value| value.parse().ok()) {
                    seconds = value;
                    index += 1;
                }
            }
            "--out" => {
                if let Some(value) = args.get(index + 1) {
                    out = PathBuf::from(value);
                    index += 1;
                }
            }
            _ => {}
        }
        index += 1;
    }

    let _ = std::fs::File::create(&out);
    let started = Instant::now();

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = match GetModuleHandleW(None) {
            Ok(instance) => instance,
            Err(_) => return,
        };
        let class = w!("AuraPanelProto");
        let window_class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: HINSTANCE(instance.0),
            hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: CreateSolidBrush(BG),
            lpszClassName: class,
            ..Default::default()
        };
        if RegisterClassW(&window_class) == 0 {
            return;
        }

        let hwnd = match CreateWindowExW(
            Default::default(),
            class,
            w!("Aura — prototipo nativo"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            460,
            320,
            None,
            None,
            Some(HINSTANCE(instance.0)),
            None,
        ) {
            Ok(hwnd) => hwnd,
            Err(_) => return,
        };
        if hwnd.0.is_null() {
            return;
        }

        if let Ok(mut guard) = STATE.lock() {
            *guard = Some(State {
                out,
                started,
                seconds,
                ticks: 0,
                ready: false,
                tray: add_tray(hwnd),
            });
        }

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
        let _timer = SetTimer(Some(hwnd), TIMER_ID, 1000, None);

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        let _ = KillTimer(Some(hwnd), TIMER_ID);
    }
}
