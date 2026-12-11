//! Panel nativo de Aura (R6): ventana Win32 con tres pantallas y bandeja.
//!
//! Arranque oculto en la bandeja; doble clic en el icono muestra u oculta la
//! ventana, y cerrar con la X o Esc la oculta (salir solo desde el menu de la
//! bandeja). El hilo del pipe (modulo state) publica los cambios y esta ventana
//! solo repinta entonces, con GDI cacheado y doble buffer.
//!
//! Uso:
//!   aura-panel [--pipe NOMBRE] [--state-file RUTA]

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod state;

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use aura_probe::corpus::Mode;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap,
    CreateCompatibleDC, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH,
    DRAW_TEXT_FORMAT, DT_CENTER, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteDC,
    DeleteObject, DrawTextW, EndPaint, FillRect, FrameRect, HBRUSH, HDC, HFONT, HGDIOBJ,
    InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT, UpdateWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, GetClientRect, GetCursorPos,
    GetMessageW, IDC_ARROW, IDI_APPLICATION, IMAGE_ICON, IsWindowVisible, LR_LOADFROMFILE,
    LoadCursorW, LoadIconW, LoadImageW, MF_CHECKED, MF_SEPARATOR, MF_STRING, MSG, PostMessageW,
    PostQuitMessage, RegisterClassW, SW_HIDE, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER,
    SetForegroundWindow, SetWindowPos, ShowWindow, TPM_RIGHTBUTTON, TrackPopupMenu,
    TranslateMessage, WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND,
    WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_NULL, WM_PAINT, WM_RBUTTONUP, WNDCLASSW, WS_CAPTION,
    WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
};
use windows::core::{PCWSTR, w};

use state::{PanelModel, Screen, Shared};

const TRAY_ID: u32 = 1;
const TRAY_MSG: u32 = WM_APP + 1;
const UPDATE_MSG: u32 = WM_APP + 2;
const MENU_AUTO: usize = 100;
const MENU_PERFORMANCE: usize = 101;
const MENU_ECO: usize = 102;
const MENU_PAUSE: usize = 103;
const MENU_TOGGLE: usize = 200;
const MENU_EXIT: usize = 201;

// COLORREF es 0x00BBGGRR.
const BG: COLORREF = COLORREF(0x0018_1412);
const FG: COLORREF = COLORREF(0x00F2_F2F2);
const DIM: COLORREF = COLORREF(0x00A8_A8A8);
const ACCENT: COLORREF = COLORREF(0x0078_D75A);
const ALERT: COLORREF = COLORREF(0x0050_50E8);

static SHARED: OnceLock<Shared> = OnceLock::new();
static STATE_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

fn shared() -> Option<Shared> {
    SHARED.get().cloned()
}

fn model_snapshot() -> PanelModel {
    shared()
        .and_then(|s| s.lock().ok().map(|m| m.clone()))
        .unwrap_or_default()
}

fn scale(value: i32, dpi: u32) -> i32 {
    (value * dpi as i32 + 48) / 96
}

/// GDI cacheado: fuentes y pinceles se crean una vez por DPI y solo se recrean
/// cuando cambia el DPI del monitor (WM_DPICHANGED).
#[derive(Clone, Copy)]
struct Assets {
    dpi: u32,
    title: usize,
    body: usize,
    small: usize,
    bg: usize,
    accent: usize,
}

impl Assets {
    fn title_font(&self) -> HFONT {
        HFONT(self.title as *mut core::ffi::c_void)
    }
    fn body_font(&self) -> HFONT {
        HFONT(self.body as *mut core::ffi::c_void)
    }
    fn small_font(&self) -> HFONT {
        HFONT(self.small as *mut core::ffi::c_void)
    }
    fn bg_brush(&self) -> HBRUSH {
        HBRUSH(self.bg as *mut core::ffi::c_void)
    }
    fn accent_brush(&self) -> HBRUSH {
        HBRUSH(self.accent as *mut core::ffi::c_void)
    }
}

static ASSETS: Mutex<Option<Assets>> = Mutex::new(None);

fn make_font(dpi: u32, size: i32, weight: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -scale(size, dpi),
            0,
            0,
            0,
            weight,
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
    }
}

fn assets_for(dpi: u32) -> Assets {
    let mut guard = ASSETS.lock().expect("cache GDI");
    if let Some(assets) = *guard {
        if assets.dpi == dpi {
            return assets;
        }
        let _ = unsafe { DeleteObject(HFONT(assets.title as *mut core::ffi::c_void).into()) };
        let _ = unsafe { DeleteObject(HFONT(assets.body as *mut core::ffi::c_void).into()) };
        let _ = unsafe { DeleteObject(HFONT(assets.small as *mut core::ffi::c_void).into()) };
        let _ = unsafe { DeleteObject(HBRUSH(assets.bg as *mut core::ffi::c_void).into()) };
        let _ = unsafe { DeleteObject(HBRUSH(assets.accent as *mut core::ffi::c_void).into()) };
    }
    let assets = Assets {
        dpi,
        title: make_font(dpi, 26, 600).0 as usize,
        body: make_font(dpi, 16, 400).0 as usize,
        small: make_font(dpi, 13, 400).0 as usize,
        bg: unsafe { CreateSolidBrush(BG) }.0 as usize,
        accent: unsafe { CreateSolidBrush(ACCENT) }.0 as usize,
    };
    *guard = Some(assets);
    assets
}

unsafe fn draw_text(
    hdc: HDC,
    text: &str,
    mut rect: RECT,
    font: HFONT,
    color: COLORREF,
    align: DRAW_TEXT_FORMAT,
) {
    let _ = unsafe { SetTextColor(hdc, color) };
    let old = unsafe { SelectObject(hdc, HGDIOBJ(font.0)) };
    let mut buf: Vec<u16> = text.encode_utf16().collect();
    let _ = unsafe { DrawTextW(hdc, &mut buf, &mut rect, align | DT_SINGLELINE | DT_VCENTER) };
    if !old.0.is_null() {
        let _ = unsafe { SelectObject(hdc, old) };
    }
}

/// Icono de bandeja: aura.ico junto al ejecutable si existe (lo instala el
/// paquete); si no, el icono generico del sistema.
unsafe fn load_tray_icon() -> windows::Win32::UI::WindowsAndMessaging::HICON {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let path = dir.join("aura.ico");
            if path.is_file() {
                use std::os::windows::ffi::OsStrExt;
                let wide: Vec<u16> = path
                    .as_os_str()
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                if let Ok(icon) = unsafe {
                    LoadImageW(
                        None,
                        PCWSTR(wide.as_ptr()),
                        IMAGE_ICON,
                        32,
                        32,
                        LR_LOADFROMFILE,
                    )
                } {
                    return windows::Win32::UI::WindowsAndMessaging::HICON(icon.0);
                }
            }
        }
    }
    unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap_or_default()
}

unsafe fn add_tray(hwnd: HWND) -> bool {
    let mut sz_tip = [0_u16; 128];
    for (slot, code) in sz_tip.iter_mut().zip("Aura".encode_utf16()) {
        *slot = code;
    }
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ID,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: TRAY_MSG,
        hIcon: unsafe { load_tray_icon() },
        szTip: sz_tip,
        ..Default::default()
    };
    if !unsafe { Shell_NotifyIconW(NIM_ADD, &nid) }.as_bool() {
        return false;
    }
    true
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

unsafe fn toggle_window(hwnd: HWND) {
    if unsafe { IsWindowVisible(hwnd) }.as_bool() {
        let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
    } else {
        let _ = unsafe { ShowWindow(hwnd, SW_SHOW) };
        let _ = unsafe { SetForegroundWindow(hwnd) };
    }
}

unsafe fn show_menu(hwnd: HWND) {
    let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
        return;
    };
    let model = model_snapshot();
    let current = model.status.as_ref().map(|s| s.mode);
    let modes = [
        (Mode::Auto, MENU_AUTO, w!("Modo automatico")),
        (Mode::Performance, MENU_PERFORMANCE, w!("Rendimiento")),
        (Mode::Eco, MENU_ECO, w!("Eco")),
        (Mode::Pause, MENU_PAUSE, w!("Pausa")),
    ];
    for (mode, id, label) in modes {
        let flags = if current == Some(mode) {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        };
        let _ = unsafe { AppendMenuW(menu, flags, id, label) };
    }
    let _ = unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, w!("")) };
    let visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
    let toggle_label = if visible {
        w!("Ocultar panel")
    } else {
        w!("Abrir panel")
    };
    let _ = unsafe { AppendMenuW(menu, MF_STRING, MENU_TOGGLE, toggle_label) };
    let _ = unsafe { AppendMenuW(menu, MF_STRING, MENU_EXIT, w!("Salir")) };

    let mut point = POINT::default();
    let _ = unsafe { GetCursorPos(&mut point) };
    let _ = unsafe { SetForegroundWindow(hwnd) };
    let _ = unsafe { TrackPopupMenu(menu, TPM_RIGHTBUTTON, point.x, point.y, None, hwnd, None) };
    let _ = unsafe { PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0)) };
    let _ = unsafe { DestroyMenu(menu) };
}

fn set_screen(screen: Screen) {
    if let Some(shared) = shared() {
        if let Ok(mut model) = shared.lock() {
            model.screen = screen;
        }
    }
}

/// Pinta la ventana en un doble buffer: fondo, cabecera con conexion, pestanas,
/// las filas de la pantalla activa y el pie de ayuda.
unsafe fn paint(hwnd: HWND, hdc: HDC, client: RECT) {
    let dpi = match unsafe { GetDpiForWindow(hwnd) } {
        0 => 96,
        value => value,
    };
    let assets = assets_for(dpi);
    let model = model_snapshot();
    let pad = scale(20, dpi);
    let width = client.right - client.left;
    let height = client.bottom - client.top;

    let memdc = unsafe { CreateCompatibleDC(Some(hdc)) };
    let bitmap = unsafe { CreateCompatibleBitmap(hdc, width, height) };
    let old_bitmap = unsafe { SelectObject(memdc, HGDIOBJ(bitmap.0)) };
    let _ = unsafe { FillRect(memdc, &client, assets.bg_brush()) };
    let _ = unsafe { SetBkMode(memdc, TRANSPARENT) };

    // Cabecera: titulo a la izquierda, conexion a la derecha.
    let header = RECT {
        left: pad,
        top: pad,
        right: client.right - pad,
        bottom: pad + scale(32, dpi),
    };
    unsafe { draw_text(memdc, "Aura", header, assets.title_font(), FG, DT_LEFT) };
    let (conn_text, conn_color) = if model.connected {
        ("Conectado", ACCENT)
    } else {
        ("Sin conexion", ALERT)
    };
    unsafe {
        draw_text(
            memdc,
            conn_text,
            header,
            assets.body_font(),
            conn_color,
            DT_RIGHT,
        )
    };

    // Pestanas.
    let tab_y = header.bottom + scale(10, dpi);
    let tab_h = scale(28, dpi);
    let tabs_w = client.right - client.left - pad * 2;
    let tab_w = tabs_w / 3;
    for (i, screen) in Screen::all().iter().enumerate() {
        let x0 = pad + tab_w * i as i32;
        let rect = RECT {
            left: x0,
            top: tab_y,
            right: if i == 2 {
                client.right - pad
            } else {
                x0 + tab_w
            },
            bottom: tab_y + tab_h,
        };
        if *screen == model.screen {
            let _ = unsafe { FillRect(memdc, &rect, assets.accent_brush()) };
            unsafe {
                draw_text(
                    memdc,
                    screen.label(),
                    rect,
                    assets.body_font(),
                    BG,
                    DT_CENTER,
                )
            };
        } else {
            unsafe {
                draw_text(
                    memdc,
                    screen.label(),
                    rect,
                    assets.body_font(),
                    DIM,
                    DT_CENTER,
                )
            };
        }
    }

    // Filas de la pantalla activa.
    let mut y = tab_y + tab_h + scale(14, dpi);
    let line_h = scale(25, dpi);
    let mid_x = pad + (client.right - client.left - pad * 2) * 2 / 5;
    for (label, value) in state::screen_lines(&model) {
        let row = RECT {
            left: pad,
            top: y,
            right: client.right - pad,
            bottom: y + line_h,
        };
        let mut label_rect = row;
        label_rect.right = mid_x;
        let mut value_rect = row;
        value_rect.left = mid_x;
        unsafe { draw_text(memdc, &label, label_rect, assets.small_font(), DIM, DT_LEFT) };
        unsafe { draw_text(memdc, &value, value_rect, assets.body_font(), FG, DT_RIGHT) };
        y = row.bottom;
    }

    // Barra de bateria en su pantalla.
    if model.screen == Screen::Bateria {
        if let Some(status) = &model.status {
            let bar_y = y + scale(10, dpi);
            let bar = RECT {
                left: pad,
                top: bar_y,
                right: client.right - pad,
                bottom: bar_y + scale(12, dpi),
            };
            let _ = unsafe { FrameRect(memdc, &bar, assets.accent_brush()) };
            let pct = status.battery_percent.clamp(0, 100);
            if pct > 0 {
                let inner_w = (bar.right - bar.left - 4) * pct / 100;
                if inner_w > 0 {
                    let fill = RECT {
                        left: bar.left + 2,
                        top: bar.top + 2,
                        right: bar.left + 2 + inner_w,
                        bottom: bar.bottom - 2,
                    };
                    let _ = unsafe { FillRect(memdc, &fill, assets.accent_brush()) };
                }
            }
        }
    }

    // Pie de ayuda.
    let footer_y = client.bottom - pad - scale(18, dpi);
    let footer = RECT {
        left: pad,
        top: footer_y,
        right: client.right - pad,
        bottom: footer_y + scale(18, dpi),
    };
    let hint = if model.connected {
        "1/2/3 pantalla · Esc oculta · doble clic en bandeja"
    } else {
        "Reintentando conexion con el daemon..."
    };
    unsafe { draw_text(memdc, hint, footer, assets.small_font(), DIM, DT_LEFT) };

    let _ = unsafe { BitBlt(hdc, 0, 0, width, height, Some(memdc), 0, 0, SRCCOPY) };
    let _ = unsafe { SelectObject(memdc, old_bitmap) };
    let _ = unsafe { DeleteObject(HGDIOBJ(bitmap.0)) };
    let _ = unsafe { DeleteDC(memdc) };
}

fn dump_state_file() {
    let path = STATE_FILE.lock().ok().and_then(|g| g.clone());
    if let Some(path) = path {
        let json = state::state_file_json(&model_snapshot());
        let _ = std::fs::write(path, json);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let mut client = RECT::default();
            let _ = unsafe { GetClientRect(hwnd, &mut client) };
            unsafe { paint(hwnd, hdc, client) };
            let _ = unsafe { EndPaint(hwnd, &ps) };
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        UPDATE_MSG => {
            let _ = unsafe { InvalidateRect(Some(hwnd), None, true) };
            dump_state_file();
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let code = wparam.0 as u32;
            match code {
                0x1B => {
                    let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
                }
                0x31 => set_screen(Screen::Estado),
                0x32 => set_screen(Screen::Bateria),
                0x33 => set_screen(Screen::Fluidez),
                0x09 => {
                    let back = (unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } as i16) < 0;
                    let current = model_snapshot().screen;
                    set_screen(if back { current.prev() } else { current.next() });
                }
                _ => {}
            }
            if matches!(code, 0x1B | 0x31 | 0x32 | 0x33 | 0x09) {
                let _ = unsafe { InvalidateRect(Some(hwnd), None, true) };
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            match id {
                x if x == MENU_AUTO => state::request_mode(&shared().expect("shared"), Mode::Auto),
                x if x == MENU_PERFORMANCE => {
                    state::request_mode(&shared().expect("shared"), Mode::Performance)
                }
                x if x == MENU_ECO => state::request_mode(&shared().expect("shared"), Mode::Eco),
                x if x == MENU_PAUSE => {
                    state::request_mode(&shared().expect("shared"), Mode::Pause)
                }
                x if x == MENU_TOGGLE => unsafe { toggle_window(hwnd) },
                x if x == MENU_EXIT => {
                    let _ = unsafe { DestroyWindow(hwnd) };
                }
                _ => {}
            }
            LRESULT(0)
        }
        TRAY_MSG => {
            let event = (lparam.0 & 0xFFFF) as u32;
            if event == WM_LBUTTONDBLCLK {
                unsafe { toggle_window(hwnd) };
            } else if event == WM_RBUTTONUP {
                unsafe { show_menu(hwnd) };
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if lparam.0 != 0 {
                let rect = unsafe { &*(lparam.0 as *const RECT) };
                let _ = unsafe {
                    SetWindowPos(
                        hwnd,
                        None,
                        rect.left,
                        rect.top,
                        rect.right - rect.left,
                        rect.bottom - rect.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    )
                };
            }
            if let Ok(mut cache) = ASSETS.lock() {
                *cache = None;
            }
            let _ = unsafe { InvalidateRect(Some(hwnd), None, true) };
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { remove_tray(hwnd) };
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut pipe_name = "Aura.Agent.v1".to_string();
    let mut state_file: Option<PathBuf> = None;
    let mut index = 1;
    while index < args.len() {
        match args[index].as_str() {
            "--pipe" => {
                if let Some(value) = args.get(index + 1) {
                    pipe_name = value.clone();
                    index += 1;
                }
            }
            "--state-file" => {
                if let Some(value) = args.get(index + 1) {
                    state_file = Some(PathBuf::from(value));
                    index += 1;
                }
            }
            _ => {}
        }
        index += 1;
    }
    if let Ok(mut slot) = STATE_FILE.lock() {
        *slot = state_file;
    }
    let shared = state::new_shared();
    let _ = SHARED.set(shared.clone());

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = match GetModuleHandleW(None) {
            Ok(instance) => instance,
            Err(_) => return,
        };
        let class = w!("AuraPanel");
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

        let dpi = match GetDpiForSystem() {
            0 => 96,
            value => value,
        };
        let hwnd = match CreateWindowExW(
            Default::default(),
            class,
            w!("Aura"),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            scale(440, dpi),
            scale(360, dpi),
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

        let _ = add_tray(hwnd);

        // Hilo del pipe: despierta a la ventana con UPDATE_MSG solo ante cambios.
        let hwnd_bits = hwnd.0 as usize;
        let _pipe_thread = state::run_pipe_thread(shared, pipe_name, move || {
            let target = HWND(hwnd_bits as *mut core::ffi::c_void);
            let _ = PostMessageW(Some(target), UPDATE_MSG, WPARAM(0), LPARAM(0));
        });

        // Arranque oculto en la bandeja: la ventana nace sin mostrarse.
        dump_state_file();

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        let _ = UpdateWindow(hwnd);
    }
}
