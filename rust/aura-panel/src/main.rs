//! Panel nativo de Aura (R6): ventana Win32 que replica el diseno del panel
//! WPF del oraculo (cabecera con anillo, pills de modo, tarjeta de detalle,
//! sparkline de CPU y estado de conexion) sobre el cliente del pipe v1.
//!
//! Arranque oculto en la bandeja; doble clic en el icono muestra u oculta la
//! ventana, y cerrar con la X o Esc la oculta (salir solo desde el menu de la
//! bandeja). El hilo del pipe (modulo state) publica los cambios y esta ventana
//! solo repinta entonces, con GDI cacheado por DPI y doble buffer.
//!
//! Uso:
//!   aura-panel [--pipe NOMBRE] [--state-file RUTA]

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod state;

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use aura_probe::corpus::Mode;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap,
    CreateCompatibleDC, CreateFontW, CreatePen, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH,
    DRAW_TEXT_FORMAT, DT_CENTER, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteDC,
    DeleteObject, DrawTextW, Ellipse, EndPaint, FillRect, HBRUSH, HDC, HFONT, HGDIOBJ, HPEN,
    LineTo, MoveToEx, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, RoundRect, SRCCOPY,
    ScreenToClient, SelectObject, SetBkMode, SetTextColor, TRANSPARENT, UpdateWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
    ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, GetClientRect, GetCursorPos,
    GetMessageW, IDC_ARROW, IDC_HAND, IDI_APPLICATION, IMAGE_ICON, IsWindowVisible,
    LR_LOADFROMFILE, LoadCursorW, LoadIconW, LoadImageW, MF_CHECKED, MF_SEPARATOR, MF_STRING, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, SW_HIDE, SW_SHOW, SW_SHOWNORMAL, SWP_NOACTIVATE,
    SWP_NOZORDER, SendMessageW, SetCursor, SetForegroundWindow, SetWindowPos, ShowWindow,
    TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY,
    WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_PAINT,
    WM_RBUTTONUP, WM_SETCURSOR, WM_SETICON, WNDCLASSW, WS_CAPTION, WS_MINIMIZEBOX, WS_OVERLAPPED,
    WS_SYSMENU,
};
use windows::core::{BOOL, PCWSTR, w};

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

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

// Paleta del panel WPF del oraculo (App.xaml).
const BG: COLORREF = rgb(0x12, 0x14, 0x17);
const CARD: COLORREF = rgb(0x1A, 0x1D, 0x22);
const LINE: COLORREF = rgb(0x2A, 0x2E, 0x35);
const FG: COLORREF = rgb(0xEC, 0xED, 0xEF);
const MUTED: COLORREF = rgb(0xA8, 0xAD, 0xB5);
const ACCENT: COLORREF = rgb(0x6A, 0xA9, 0xFF);
const GOOD: COLORREF = rgb(0x7B, 0xD8, 0x8F);
const WARN: COLORREF = rgb(0xE8, 0xB2, 0x5C);
const BAD: COLORREF = rgb(0xE5, 0x67, 0x4F);
const DARK_ON_ACCENT: COLORREF = rgb(0x0D, 0x10, 0x14);

fn color_of(c: state::Rgb) -> COLORREF {
    rgb(c.0, c.1, c.2)
}

const MODES: [(Mode, &str); 4] = [
    (Mode::Auto, "Auto"),
    (Mode::Performance, "Rendimiento"),
    (Mode::Eco, "Eco"),
    (Mode::Pause, "Pausa"),
];

static SHARED: OnceLock<Shared> = OnceLock::new();
static STATE_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);
static HAND_CURSOR: OnceLock<usize> = OnceLock::new();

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

// ---------------------------------------------------------------------------
// GDI cacheado por DPI (fuentes, pinceles y plumas; handles como usize)

#[derive(Clone, Copy)]
struct Assets {
    dpi: u32,
    percent: usize,
    watts: usize,
    body: usize,
    semi: usize,
    small: usize,
    bg: usize,
    card: usize,
    accent: usize,
    good: usize,
    warn: usize,
    line_pen: usize,
    line: usize,
    knob: usize,
    accent_pen: usize,
    track_pen: usize,
    ring_accent: usize,
    ring_warn: usize,
    ring_bad: usize,
    spark_pen: usize,
}

impl Assets {
    fn font_percent(&self) -> HFONT {
        HFONT(self.percent as *mut core::ffi::c_void)
    }
    fn font_watts(&self) -> HFONT {
        HFONT(self.watts as *mut core::ffi::c_void)
    }
    fn font_body(&self) -> HFONT {
        HFONT(self.body as *mut core::ffi::c_void)
    }
    fn font_semi(&self) -> HFONT {
        HFONT(self.semi as *mut core::ffi::c_void)
    }
    fn font_small(&self) -> HFONT {
        HFONT(self.small as *mut core::ffi::c_void)
    }
    fn brush_bg(&self) -> HBRUSH {
        HBRUSH(self.bg as *mut core::ffi::c_void)
    }
    fn brush_card(&self) -> HBRUSH {
        HBRUSH(self.card as *mut core::ffi::c_void)
    }
    fn brush_accent(&self) -> HBRUSH {
        HBRUSH(self.accent as *mut core::ffi::c_void)
    }
    fn brush_good(&self) -> HBRUSH {
        HBRUSH(self.good as *mut core::ffi::c_void)
    }
    fn brush_warn(&self) -> HBRUSH {
        HBRUSH(self.warn as *mut core::ffi::c_void)
    }

    fn brush_line(&self) -> HBRUSH {
        HBRUSH(self.line as *mut core::ffi::c_void)
    }

    fn brush_knob(&self) -> HBRUSH {
        HBRUSH(self.knob as *mut core::ffi::c_void)
    }
    fn pen_line(&self) -> HPEN {
        HPEN(self.line_pen as *mut core::ffi::c_void)
    }
    fn pen_accent(&self) -> HPEN {
        HPEN(self.accent_pen as *mut core::ffi::c_void)
    }
    fn pen_track(&self) -> HPEN {
        HPEN(self.track_pen as *mut core::ffi::c_void)
    }
    fn pen_ring_accent(&self) -> HPEN {
        HPEN(self.ring_accent as *mut core::ffi::c_void)
    }
    fn pen_ring_warn(&self) -> HPEN {
        HPEN(self.ring_warn as *mut core::ffi::c_void)
    }
    fn pen_ring_bad(&self) -> HPEN {
        HPEN(self.ring_bad as *mut core::ffi::c_void)
    }
    fn pen_spark(&self) -> HPEN {
        HPEN(self.spark_pen as *mut core::ffi::c_void)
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

fn make_pen(dpi: u32, width: i32, color: COLORREF) -> HPEN {
    unsafe { CreatePen(PS_SOLID, scale(width, dpi).max(1), color) }
}

fn assets_for(dpi: u32) -> Assets {
    let mut guard = ASSETS.lock().expect("cache GDI");
    if let Some(old) = *guard {
        if old.dpi == dpi {
            return old;
        }
        for handle in [
            old.percent,
            old.watts,
            old.body,
            old.semi,
            old.small,
            old.bg,
            old.card,
            old.accent,
            old.good,
            old.warn,
            old.line_pen,
            old.accent_pen,
            old.track_pen,
            old.ring_accent,
            old.ring_warn,
            old.ring_bad,
            old.spark_pen,
        ] {
            let _ = unsafe { DeleteObject(HGDIOBJ(handle as *mut core::ffi::c_void)) };
        }
    }
    let assets = Assets {
        dpi,
        percent: make_font(dpi, 19, 600).0 as usize,
        watts: make_font(dpi, 22, 600).0 as usize,
        body: make_font(dpi, 12, 400).0 as usize,
        semi: make_font(dpi, 12, 600).0 as usize,
        small: make_font(dpi, 11, 400).0 as usize,
        bg: unsafe { CreateSolidBrush(BG) }.0 as usize,
        card: unsafe { CreateSolidBrush(CARD) }.0 as usize,
        accent: unsafe { CreateSolidBrush(ACCENT) }.0 as usize,
        good: unsafe { CreateSolidBrush(GOOD) }.0 as usize,
        warn: unsafe { CreateSolidBrush(WARN) }.0 as usize,
        line_pen: make_pen(dpi, 1, LINE).0 as usize,
        line: unsafe { CreateSolidBrush(LINE) }.0 as usize,
        knob: unsafe { CreateSolidBrush(rgb(0xEC, 0xED, 0xEF)) }.0 as usize,
        accent_pen: make_pen(dpi, 1, ACCENT).0 as usize,
        track_pen: make_pen(dpi, 7, LINE).0 as usize,
        ring_accent: make_pen(dpi, 7, ACCENT).0 as usize,
        ring_warn: make_pen(dpi, 7, WARN).0 as usize,
        ring_bad: make_pen(dpi, 7, BAD).0 as usize,
        spark_pen: make_pen(dpi, 2, ACCENT).0 as usize,
    };
    *guard = Some(assets);
    assets
}

// ---------------------------------------------------------------------------
// Layout puro (mismo calculo para pintar y para el hit-testing del raton)

struct Layout {
    header: RECT,
    ring: RECT,
    header_text_x: i32,
    pills: [RECT; 4],
    detail: RECT,
    tabs: [RECT; 4],
    settings_check: RECT,
    settings_edit: RECT,
    settings_toggle: RECT,
    settings_game: RECT,
    settings_steppers: [RECT; 1],
    settings_eco: RECT,
    spark: RECT,
    footer: RECT,
}

fn compute_layout(width: i32, height: i32, dpi: u32, screen: Screen) -> Layout {
    let margin = scale(16, dpi);
    let x0 = margin;
    let x1 = width - margin;
    let header = RECT {
        left: x0,
        top: margin,
        right: x1,
        bottom: margin + scale(120, dpi),
    };
    let ring_size = scale(76, dpi);
    let ring = RECT {
        left: header.left + scale(14, dpi),
        top: header.top + (header.bottom - header.top - ring_size) / 2,
        right: header.left + scale(14, dpi) + ring_size,
        bottom: header.top + (header.bottom - header.top - ring_size) / 2 + ring_size,
    };
    let header_text_x = ring.right + scale(14, dpi);

    let pills_y = header.bottom + scale(10, dpi);
    let pill_h = scale(30, dpi);
    let gap = scale(6, dpi);
    let pill_w = (x1 - x0 - 3 * gap) / 4;
    let mut pills = [RECT::default(); 4];
    for (i, pill) in pills.iter_mut().enumerate() {
        let left = x0 + i as i32 * (pill_w + gap);
        *pill = RECT {
            left,
            top: pills_y,
            right: if i == 3 { x1 } else { left + pill_w },
            bottom: pills_y + pill_h,
        };
    }

    let footer_h = scale(18, dpi);
    let footer = RECT {
        left: x0,
        top: height - margin - footer_h,
        right: x1,
        bottom: height - margin,
    };
    let spark_h = scale(86, dpi);
    let detail_top = pills_y + pill_h + scale(10, dpi);
    let detail_bottom = if screen == Screen::Estado {
        footer.top - scale(10, dpi) - spark_h
    } else {
        footer.top - scale(10, dpi)
    };
    let detail = RECT {
        left: x0,
        top: detail_top,
        right: x1,
        bottom: detail_bottom,
    };
    let spark = RECT {
        left: x0,
        top: detail_bottom + scale(10, dpi),
        right: x1,
        bottom: detail_bottom + scale(10, dpi) + spark_h,
    };

    let tab_y = detail.top + scale(8, dpi);
    let tab_h = scale(24, dpi);
    let tabs_w = detail.right - detail.left - 2 * scale(14, dpi);
    let tab_w = tabs_w / 4;
    let mut tabs = [RECT::default(); 4];
    for (i, tab) in tabs.iter_mut().enumerate() {
        let left = detail.left + scale(14, dpi) + i as i32 * tab_w;
        *tab = RECT {
            left,
            top: tab_y,
            right: if i == 3 {
                detail.right - scale(14, dpi)
            } else {
                left + tab_w
            },
            bottom: tab_y + tab_h,
        };
    }

    let btn_w = (tabs_w - scale(10, dpi)) / 2;
    let btn_y = detail.bottom - scale(48, dpi);
    let btn_h = scale(32, dpi);
    let settings_check = RECT {
        left: detail.left + scale(14, dpi),
        top: btn_y,
        right: detail.left + scale(14, dpi) + btn_w,
        bottom: btn_y + btn_h,
    };
    let settings_edit = RECT {
        left: settings_check.right + scale(10, dpi),
        top: btn_y,
        right: settings_check.right + scale(10, dpi) + btn_w,
        bottom: btn_y + btn_h,
    };

    let rows_top = tab_y + tab_h + scale(6, dpi);
    let row_h = scale(26, dpi);
    let settings_toggle = RECT {
        left: detail.left + scale(14, dpi),
        top: rows_top + row_h * 2,
        right: detail.right - scale(14, dpi),
        bottom: rows_top + row_h * 3,
    };
    let settings_game = RECT {
        left: detail.left + scale(14, dpi),
        top: settings_toggle.bottom,
        right: detail.right - scale(14, dpi),
        bottom: settings_toggle.bottom + row_h,
    };
    let value_x =
        detail.left + scale(14, dpi) + (detail.right - detail.left - scale(28, dpi)) * 2 / 5;
    let settings_steppers = [RECT {
        left: value_x,
        top: settings_game.bottom,
        right: detail.right - scale(14, dpi),
        bottom: settings_game.bottom + row_h,
    }];
    let settings_eco = RECT {
        left: detail.left + scale(14, dpi),
        top: settings_steppers[0].bottom,
        right: detail.right - scale(14, dpi),
        bottom: settings_steppers[0].bottom + scale(26, dpi),
    };

    Layout {
        header,
        ring,
        header_text_x,
        pills,
        detail,
        tabs,
        settings_check,
        settings_edit,
        settings_toggle,
        settings_game,
        settings_steppers,
        settings_eco,
        spark,
        footer,
    }
}

fn rect_contains(rect: &RECT, x: i32, y: i32) -> bool {
    x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
}

fn hit_pill(layout: &Layout, x: i32, y: i32) -> Option<Mode> {
    for (i, pill) in layout.pills.iter().enumerate() {
        if rect_contains(pill, x, y) {
            return Some(MODES[i].0);
        }
    }
    None
}

fn hit_tab(layout: &Layout, x: i32, y: i32) -> Option<Screen> {
    for (i, tab) in layout.tabs.iter().enumerate() {
        if rect_contains(tab, x, y) {
            return Some(Screen::all()[i]);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Dibujo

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

unsafe fn select_brush_pen(hdc: HDC, brush: HBRUSH, pen: HPEN) -> (HGDIOBJ, HGDIOBJ) {
    let old_brush = unsafe { SelectObject(hdc, HGDIOBJ(brush.0)) };
    let old_pen = unsafe { SelectObject(hdc, HGDIOBJ(pen.0)) };
    (old_brush, old_pen)
}

unsafe fn restore_objects(hdc: HDC, old: (HGDIOBJ, HGDIOBJ)) {
    let _ = unsafe { SelectObject(hdc, old.0) };
    let _ = unsafe { SelectObject(hdc, old.1) };
}

/// Toggle estilo macOS: riel redondeado (azul si on, gris si off) con
/// perilla blanca al extremo, dentro del rect de la fila.
unsafe fn draw_switch(memdc: HDC, rect: RECT, on: bool, dpi: u32, assets: &Assets) {
    let tw = scale(44, dpi);
    let th = scale(24, dpi);
    let left = rect.right - tw - scale(4, dpi);
    let top = rect.top + (rect.bottom - rect.top - th) / 2;
    let rail = RECT {
        left,
        top,
        right: left + tw,
        bottom: top + th,
    };
    let rail_brush = if on {
        assets.brush_accent()
    } else {
        assets.brush_line()
    };
    let old_brush = unsafe { SelectObject(memdc, HGDIOBJ(rail_brush.0)) };
    let old_pen = unsafe { SelectObject(memdc, HGDIOBJ(assets.pen_line().0)) };
    let _ = unsafe { RoundRect(memdc, rail.left, rail.top, rail.right, rail.bottom, th, th) };
    let _ = unsafe { SelectObject(memdc, old_brush) };
    let _ = unsafe { SelectObject(memdc, old_pen) };
    let knob_d = th - scale(6, dpi);
    let knob_left = if on {
        rail.right - knob_d - scale(3, dpi)
    } else {
        rail.left + scale(3, dpi)
    };
    let knob_top = rail.top + scale(3, dpi);
    let old_brush = unsafe { SelectObject(memdc, HGDIOBJ(assets.brush_knob().0)) };
    let old_pen = unsafe { SelectObject(memdc, HGDIOBJ(assets.pen_line().0)) };
    let _ = unsafe {
        Ellipse(
            memdc,
            knob_left,
            knob_top,
            knob_left + knob_d,
            knob_top + knob_d,
        )
    };
    let _ = unsafe { SelectObject(memdc, old_brush) };
    let _ = unsafe { SelectObject(memdc, old_pen) };
}

unsafe fn draw_card(hdc: HDC, rect: &RECT, dpi: u32, assets: &Assets) {
    let old = unsafe { select_brush_pen(hdc, assets.brush_card(), assets.pen_line()) };
    let _ = unsafe {
        RoundRect(
            hdc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            scale(24, dpi),
            scale(24, dpi),
        )
    };
    unsafe { restore_objects(hdc, old) };
}

unsafe fn draw_ring(
    hdc: HDC,
    ring: &RECT,
    percent: i32,
    color: Option<state::Rgb>,
    assets: &Assets,
    dpi: u32,
) {
    let inset = scale(4, dpi);
    let path = RECT {
        left: ring.left + inset,
        top: ring.top + inset,
        right: ring.right - inset,
        bottom: ring.bottom - inset,
    };
    // Pista completa.
    let old = unsafe { select_brush_pen(hdc, assets.brush_card(), assets.pen_track()) };
    let _ = unsafe { Ellipse(hdc, path.left, path.top, path.right, path.bottom) };
    unsafe { restore_objects(hdc, old) };

    let Some(rgb) = color else { return };
    let pct = percent.clamp(0, 100) as f64;
    if pct <= 0.5 {
        return;
    }
    let pen = match rgb {
        state::ACCENT => assets.pen_ring_accent(),
        state::WARN => assets.pen_ring_warn(),
        _ => assets.pen_ring_bad(),
    };
    let old_pen = unsafe { SelectObject(hdc, HGDIOBJ(pen.0)) };
    let old_brush = unsafe { SelectObject(hdc, HGDIOBJ(assets.brush_card().0)) };
    if pct >= 99.5 {
        let _ = unsafe { Ellipse(hdc, path.left, path.top, path.right, path.bottom) };
    } else {
        let cx = (path.left + path.right) as f64 / 2.0;
        let cy = (path.top + path.bottom) as f64 / 2.0;
        let rx = (path.right - path.left) as f64 / 2.0;
        let ry = (path.bottom - path.top) as f64 / 2.0;
        let steps = 48u32;
        for i in 0..=steps {
            let frac = i as f64 / steps as f64;
            let angle = (-90.0 + 360.0 * pct / 100.0 * frac).to_radians();
            let x = (cx + rx * angle.cos()).round() as i32;
            let y = (cy + ry * angle.sin()).round() as i32;
            if i == 0 {
                let _ = unsafe { MoveToEx(hdc, x, y, None) };
            } else {
                let _ = unsafe { LineTo(hdc, x, y) };
            }
        }
    }
    let _ = unsafe { SelectObject(hdc, old_brush) };
    let _ = unsafe { SelectObject(hdc, old_pen) };
}

unsafe fn paint(hwnd: HWND, hdc: HDC, client: RECT) {
    let dpi = match unsafe { GetDpiForWindow(hwnd) } {
        0 => 96,
        value => value,
    };
    let assets = assets_for(dpi);
    let model = model_snapshot();
    let width = client.right - client.left;
    let height = client.bottom - client.top;
    let layout = compute_layout(width, height, dpi, model.screen);
    let pad = scale(14, dpi);

    let memdc = unsafe { CreateCompatibleDC(Some(hdc)) };
    let bitmap = unsafe { CreateCompatibleBitmap(hdc, width, height) };
    let old_bitmap = unsafe { SelectObject(memdc, HGDIOBJ(bitmap.0)) };
    let _ = unsafe { FillRect(memdc, &client, assets.brush_bg()) };
    let _ = unsafe { SetBkMode(memdc, TRANSPARENT) };

    // Cabecera: anillo + textos a la derecha.
    unsafe { draw_card(memdc, &layout.header, dpi, &assets) };
    let status = model.status.as_ref();
    let ring_pct = status.map_or(-1, |s| s.battery_percent);
    let ring_col = status.and_then(state::ring_color);
    unsafe { draw_ring(memdc, &layout.ring, ring_pct, ring_col, &assets, dpi) };
    let ring_text = if ring_pct >= 0 {
        ring_pct.to_string()
    } else {
        "—".to_string()
    };
    unsafe {
        draw_text(
            memdc,
            &ring_text,
            layout.ring,
            assets.font_percent(),
            FG,
            DT_CENTER,
        )
    };

    let texts = state::header_texts(&model);
    let text_x = layout.header_text_x;
    let text_right = layout.header.right - pad;
    let mut ty = layout.header.top + scale(16, dpi);
    let mut rect = RECT {
        left: text_x,
        top: ty,
        right: text_right,
        bottom: ty + scale(17, dpi),
    };
    unsafe {
        draw_text(
            memdc,
            &texts.source,
            rect,
            assets.font_small(),
            MUTED,
            DT_LEFT,
        )
    };
    ty = rect.bottom + scale(2, dpi);
    rect.top = ty;
    rect.bottom = ty + scale(30, dpi);
    unsafe { draw_text(memdc, &texts.watts, rect, assets.font_watts(), FG, DT_LEFT) };
    ty = rect.bottom;
    rect.top = ty;
    rect.bottom = ty + scale(17, dpi);
    unsafe {
        draw_text(
            memdc,
            &texts.autonomy,
            rect,
            assets.font_small(),
            MUTED,
            DT_LEFT,
        )
    };
    ty = rect.bottom + scale(3, dpi);
    rect.top = ty;
    rect.bottom = ty + scale(15, dpi);
    unsafe {
        draw_text(
            memdc,
            &texts.health,
            rect,
            assets.font_small(),
            MUTED,
            DT_LEFT,
        )
    };

    // Pills de modo (clicables, como los RadioButton del WPF).
    let current_mode = status.map(|s| s.mode);
    for (i, (mode, label)) in MODES.iter().enumerate() {
        let pill = layout.pills[i];
        let selected = current_mode == Some(*mode);
        let (brush, pen) = if selected {
            (assets.brush_accent(), assets.pen_accent())
        } else {
            (assets.brush_bg(), assets.pen_line())
        };
        let old = unsafe { select_brush_pen(memdc, brush, pen) };
        let _ = unsafe {
            RoundRect(
                memdc,
                pill.left,
                pill.top,
                pill.right,
                pill.bottom,
                scale(16, dpi),
                scale(16, dpi),
            )
        };
        unsafe { restore_objects(memdc, old) };
        if selected {
            unsafe {
                draw_text(
                    memdc,
                    label,
                    pill,
                    assets.font_semi(),
                    DARK_ON_ACCENT,
                    DT_CENTER,
                )
            };
        } else {
            unsafe { draw_text(memdc, label, pill, assets.font_body(), MUTED, DT_CENTER) };
        }
    }

    // Tarjeta de detalle con pestanas.
    unsafe { draw_card(memdc, &layout.detail, dpi, &assets) };
    for (i, tab) in layout.tabs.iter().enumerate() {
        let screen = Screen::all()[i];
        let selected = screen == model.screen;
        let color = if selected { ACCENT } else { MUTED };
        unsafe {
            draw_text(
                memdc,
                screen.label(),
                *tab,
                assets.font_body(),
                color,
                DT_CENTER,
            )
        };
        if selected {
            let underline = RECT {
                left: tab.left + scale(12, dpi),
                top: tab.bottom - scale(3, dpi),
                right: tab.right - scale(12, dpi),
                bottom: tab.bottom - scale(1, dpi),
            };
            let _ = unsafe { FillRect(memdc, &underline, assets.brush_accent()) };
        }
    }

    let inner_x0 = layout.detail.left + pad;
    let inner_x1 = layout.detail.right - pad;
    let mut y = layout.tabs[0].bottom + scale(6, dpi);
    let line_h = scale(26, dpi);
    for (label, value) in state::screen_lines(&model) {
        let lines_bottom = if model.screen == Screen::Ajustes {
            layout.settings_check.top - scale(8, dpi)
        } else {
            layout.detail.bottom - scale(6, dpi)
        };
        if y + line_h > lines_bottom {
            break;
        }
        let row = RECT {
            left: inner_x0,
            top: y,
            right: inner_x1,
            bottom: y + line_h,
        };
        let mut label_rect = row;
        label_rect.right = inner_x0 + (inner_x1 - inner_x0) * 2 / 5;
        let mut value_rect = row;
        value_rect.left = label_rect.right;
        let mut value_color = FG;
        if let Some(s) = status {
            if label == "Fluidez" {
                value_color = color_of(state::fluidity_color(s));
            }
            if (label == "Térmica" || label == "Limitación térmica") && s.thermal_throttling {
                value_color = BAD;
            }
        }
        unsafe {
            draw_text(
                memdc,
                &label,
                label_rect,
                assets.font_body(),
                MUTED,
                DT_LEFT,
            )
        };
        if label != "Mantener activo siempre"
            && label != "Modo juego"
            && label != "EcoQoS de fondo"
            && label != "Brillo CA / bateria"
        {
            unsafe {
                draw_text(
                    memdc,
                    &value,
                    value_rect,
                    assets.font_body(),
                    value_color,
                    DT_RIGHT,
                )
            };
        }
        if model.screen == Screen::Ajustes && label == "Mantener activo siempre" {
            unsafe { draw_switch(memdc, row, model.autonomous_on, dpi, &assets) };
        }
        if model.screen == Screen::Ajustes && label == "Modo juego" {
            unsafe { draw_switch(memdc, row, model.game_mode_on, dpi, &assets) };
        }
        y = row.bottom;
    }
    if model.screen == Screen::Ajustes {
        for (step, rect) in layout.settings_steppers.iter().enumerate() {
            let text = if step == 0 {
                format!(
                    "−  {}  +",
                    model
                        .config_lines
                        .iter()
                        .find(|(l, _)| l == "Brillo CA / bateria")
                        .map(|(_, v)| v.as_str())
                        .unwrap_or("—")
                )
            } else {
                "−  +".to_string()
            };
            unsafe { draw_text(memdc, &text, *rect, assets.font_semi(), FG, DT_RIGHT) };
        }
        unsafe {
            draw_switch(
                memdc,
                layout.settings_eco,
                model
                    .config_lines
                    .iter()
                    .find(|(l, _)| l == "EcoQoS de fondo")
                    .is_some_and(|(_, v)| v == "Activado"),
                dpi,
                &assets,
            )
        };
    }

    if model.screen == Screen::Ajustes {
        let check_label = if let Some(info) = &model.update {
            format!("Descargar {}", info.version)
        } else if model.update_checking {
            "Buscando...".to_string()
        } else {
            "Buscar actualizaciones".to_string()
        };
        let check_brush = if model.update.is_some() {
            assets.brush_accent()
        } else {
            assets.brush_card()
        };
        let _ = unsafe { FillRect(memdc, &layout.settings_check, check_brush) };
        unsafe {
            draw_text(
                memdc,
                &check_label,
                layout.settings_check,
                assets.font_semi(),
                if model.update.is_some() {
                    DARK_ON_ACCENT
                } else {
                    FG
                },
                DT_CENTER,
            )
        };
        let _ = unsafe { FillRect(memdc, &layout.settings_edit, assets.brush_card()) };
        unsafe {
            draw_text(
                memdc,
                "Restablecer valores",
                layout.settings_edit,
                assets.font_semi(),
                FG,
                DT_CENTER,
            )
        };
    }

    if model.screen == Screen::Estado {
        if let Some(s) = status {
            if y + scale(20, dpi) <= layout.detail.bottom - scale(4, dpi) {
                let up_rect = RECT {
                    left: inner_x0,
                    top: y + scale(2, dpi),
                    right: inner_x1,
                    bottom: y + scale(20, dpi),
                };
                unsafe {
                    draw_text(
                        memdc,
                        &state::uptime_line(s),
                        up_rect,
                        assets.font_small(),
                        MUTED,
                        DT_LEFT,
                    )
                };
            }
        }
    }

    // Sparkline de CPU (solo pantalla Estado, como el panel WPF).
    if model.screen == Screen::Estado {
        unsafe { draw_card(memdc, &layout.spark, dpi, &assets) };
        let chart_x0 = layout.spark.left + pad;
        let chart_x1 = layout.spark.right - pad;
        let title = RECT {
            left: chart_x0,
            top: layout.spark.top + scale(8, dpi),
            right: chart_x1,
            bottom: layout.spark.top + scale(24, dpi),
        };
        let mut title_left = title;
        title_left.right = chart_x0 + scale(120, dpi);
        unsafe {
            draw_text(
                memdc,
                "CPU · 60 s",
                title_left,
                assets.font_small(),
                MUTED,
                DT_LEFT,
            )
        };
        let cpu_now = status.map_or(-1.0, |s| s.cpu_total_percent);
        let cpu_text = if cpu_now >= 0.0 {
            format!("{cpu_now:.0} %")
        } else {
            "—".to_string()
        };
        unsafe { draw_text(memdc, &cpu_text, title, assets.font_small(), FG, DT_RIGHT) };

        let chart_top = title.bottom + scale(4, dpi);
        let chart_bottom = layout.spark.bottom - scale(8, dpi);
        let chart_h = chart_bottom - chart_top;
        if chart_h > 0 && model.cpu_history.len() >= 2 {
            let old_pen = unsafe { SelectObject(memdc, HGDIOBJ(assets.pen_line().0)) };
            let mid_y = chart_top + chart_h / 2;
            let _ = unsafe { MoveToEx(memdc, chart_x0, mid_y, None) };
            let _ = unsafe { LineTo(memdc, chart_x1, mid_y) };
            let _ = unsafe { SelectObject(memdc, old_pen) };

            let old_pen = unsafe { SelectObject(memdc, HGDIOBJ(assets.pen_spark().0)) };
            let n = model.cpu_history.len() as f64;
            for (i, value) in model.cpu_history.iter().enumerate() {
                let frac = if n > 1.0 { i as f64 / (n - 1.0) } else { 0.0 };
                let x = chart_x0 + (frac * (chart_x1 - chart_x0) as f64).round() as i32;
                let v = value.clamp(0.0, 100.0);
                let yy = chart_bottom - 1 - (v / 100.0 * (chart_h - 2) as f64).round() as i32;
                if i == 0 {
                    let _ = unsafe { MoveToEx(memdc, x, yy, None) };
                } else {
                    let _ = unsafe { LineTo(memdc, x, yy) };
                }
            }
            let _ = unsafe { SelectObject(memdc, old_pen) };
        }
    }

    // Pie: punto de conexion + texto, como el WPF.
    let dot_size = scale(7, dpi);
    let dot = RECT {
        left: layout.footer.left,
        top: layout.footer.top + (layout.footer.bottom - layout.footer.top - dot_size) / 2,
        right: layout.footer.left + dot_size,
        bottom: layout.footer.top
            + (layout.footer.bottom - layout.footer.top - dot_size) / 2
            + dot_size,
    };
    let dot_brush = if model.connected {
        assets.brush_good()
    } else {
        assets.brush_warn()
    };
    let old = unsafe { select_brush_pen(memdc, dot_brush, assets.pen_line()) };
    let _ = unsafe { Ellipse(memdc, dot.left, dot.top, dot.right, dot.bottom) };
    unsafe { restore_objects(memdc, old) };
    let footer_text_value = state::footer_status_text(&model);
    let footer_color = if model.update.is_some() {
        ACCENT
    } else {
        MUTED
    };
    let footer_text = RECT {
        left: dot.right + scale(8, dpi),
        top: layout.footer.top,
        right: layout.footer.right,
        bottom: layout.footer.bottom,
    };
    unsafe {
        draw_text(
            memdc,
            &footer_text_value,
            footer_text,
            assets.font_small(),
            footer_color,
            DT_LEFT,
        )
    };

    let _ = unsafe { BitBlt(hdc, 0, 0, width, height, Some(memdc), 0, 0, SRCCOPY) };
    let _ = unsafe { SelectObject(memdc, old_bitmap) };
    let _ = unsafe { DeleteObject(HGDIOBJ(bitmap.0)) };
    let _ = unsafe { DeleteDC(memdc) };
}

/// Icono de la aplicacion: aura.ico junto al ejecutable si existe (lo instala
/// el paquete); si no, el icono generico del sistema.
unsafe fn load_app_icon() -> windows::Win32::UI::WindowsAndMessaging::HICON {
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
                if let Ok(handle) = unsafe {
                    LoadImageW(
                        None,
                        PCWSTR(wide.as_ptr()),
                        IMAGE_ICON,
                        32,
                        32,
                        LR_LOADFROMFILE,
                    )
                } {
                    return windows::Win32::UI::WindowsAndMessaging::HICON(handle.0);
                }
            }
        }
    }
    unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap_or_default()
}

unsafe fn add_tray(hwnd: HWND, icon: windows::Win32::UI::WindowsAndMessaging::HICON) -> bool {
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
        hIcon: icon,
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
    for (mode, id, label) in [
        (Mode::Auto, MENU_AUTO, w!("Modo automatico")),
        (Mode::Performance, MENU_PERFORMANCE, w!("Rendimiento")),
        (Mode::Eco, MENU_ECO, w!("Eco")),
        (Mode::Pause, MENU_PAUSE, w!("Pausa")),
    ] {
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
            if screen == Screen::Ajustes {
                state::refresh_config_lines(&mut model);
            }
        }
    }
}

fn invalidate(hwnd: HWND) {
    let _ = unsafe { windows::Win32::Graphics::Gdi::InvalidateRect(Some(hwnd), None, true) };
}

fn current_layout(hwnd: HWND) -> Option<(Layout, u32)> {
    let mut client = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut client) }.is_err() {
        return None;
    }
    let dpi = match unsafe { GetDpiForWindow(hwnd) } {
        0 => 96,
        value => value,
    };
    let model = model_snapshot();
    Some((
        compute_layout(
            client.right - client.left,
            client.bottom - client.top,
            dpi,
            model.screen,
        ),
        dpi,
    ))
}

fn hand_cursor() -> windows::Win32::UI::WindowsAndMessaging::HCURSOR {
    let bits = *HAND_CURSOR
        .get_or_init(|| unsafe { LoadCursorW(None, IDC_HAND) }.map_or(0, |c| c.0 as usize));
    windows::Win32::UI::WindowsAndMessaging::HCURSOR(bits as *mut core::ffi::c_void)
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
            invalidate(hwnd);
            dump_state_file();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i32;
            if let Some((layout, _)) = current_layout(hwnd) {
                let model_now = model_snapshot();
                if rect_contains(&layout.footer, x, y) {
                    if let Some(info) = &model_now.update {
                        open_external(&info.url);
                    } else {
                        set_screen(Screen::Ajustes);
                        invalidate(hwnd);
                    }
                    return LRESULT(0);
                }
                if model_now.screen == Screen::Ajustes {
                    if rect_contains(&layout.settings_toggle, x, y) {
                        state::toggle_autonomous_work();
                        if let Some(shared) = shared() {
                            if let Ok(mut model) = shared.lock() {
                                state::refresh_config_lines(&mut model);
                            }
                        }
                        invalidate(hwnd);
                        return LRESULT(0);
                    }
                    for (step, rect) in layout.settings_steppers.iter().enumerate() {
                        if rect_contains(rect, x, y) {
                            let third = (rect.right - rect.left) / 3;
                            if x >= rect.left + third && x < rect.right - third {
                                return LRESULT(0);
                            }
                            let delta = if x < rect.left + third { -5 } else { 5 };
                            state::adjust_brightness(step == 0, delta);
                            if let Some(shared) = shared() {
                                if let Ok(mut model) = shared.lock() {
                                    state::refresh_config_lines(&mut model);
                                }
                            }
                            invalidate(hwnd);
                            return LRESULT(0);
                        }
                    }
                    if rect_contains(&layout.settings_game, x, y) {
                        state::toggle_game_mode();
                        if let Some(shared) = shared() {
                            if let Ok(mut model) = shared.lock() {
                                state::refresh_config_lines(&mut model);
                            }
                        }
                        invalidate(hwnd);
                        return LRESULT(0);
                    }
                    if rect_contains(&layout.settings_eco, x, y) {
                        state::toggle_eco_qos();
                        if let Some(shared) = shared() {
                            if let Ok(mut model) = shared.lock() {
                                state::refresh_config_lines(&mut model);
                            }
                        }
                        invalidate(hwnd);
                        return LRESULT(0);
                    }
                    if rect_contains(&layout.settings_check, x, y) {
                        if let Some(info) = &model_now.update {
                            open_external(&info.url);
                        } else if let Some(shared) = shared() {
                            state::request_update_check(shared, make_notify(hwnd.0 as usize));
                        }
                        invalidate(hwnd);
                        return LRESULT(0);
                    }
                    if rect_contains(&layout.settings_edit, x, y) {
                        state::reset_config_defaults();
                        return LRESULT(0);
                    }
                }
                if let Some(mode) = hit_pill(&layout, x, y) {
                    if let Some(shared) = shared() {
                        state::request_mode(&shared, mode);
                    }
                    invalidate(hwnd);
                } else if let Some(screen) = hit_tab(&layout, x, y) {
                    set_screen(screen);
                    invalidate(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if let Some((layout, _)) = current_layout(hwnd) {
                let mut point = POINT::default();
                let _ = unsafe { GetCursorPos(&mut point) };
                let _ = unsafe { ScreenToClient(hwnd, &mut point) };
                let (x, y) = (point.x, point.y);
                if hit_pill(&layout, x, y).is_some() || hit_tab(&layout, x, y).is_some() {
                    let _ = unsafe { SetCursor(Some(hand_cursor())) };
                    return LRESULT(1);
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let code = wparam.0 as u32;
            match code {
                0x1B => {
                    let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
                }
                0x31 => {
                    set_screen(Screen::Estado);
                    invalidate(hwnd);
                }
                0x32 => {
                    set_screen(Screen::Bateria);
                    invalidate(hwnd);
                }
                0x33 => {
                    set_screen(Screen::Fluidez);
                    invalidate(hwnd);
                }
                0x09 => {
                    let back = (unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } as i16) < 0;
                    let current = model_snapshot().screen;
                    set_screen(if back { current.prev() } else { current.next() });
                    invalidate(hwnd);
                }
                _ => {}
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
            invalidate(hwnd);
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

fn make_notify(hwnd_bits: usize) -> impl Fn() {
    move || {
        let target = HWND(hwnd_bits as *mut core::ffi::c_void);
        let _ = unsafe { PostMessageW(Some(target), UPDATE_MSG, WPARAM(0), LPARAM(0)) };
    }
}

fn open_external(url: &str) {
    let wide_url: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    let verb_w: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
    let _ = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(wide_url.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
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
    if let Ok(mut model) = shared.lock() {
        model.own_pid = std::process::id();
    }
    let _ = SHARED.set(shared.clone());

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = match GetModuleHandleW(None) {
            Ok(instance) => instance,
            Err(_) => return,
        };
        let app_icon = load_app_icon();
        let class = w!("AuraPanel");
        let window_class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: HINSTANCE(instance.0),
            hIcon: app_icon,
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
            scale(420, dpi),
            scale(560, dpi),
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
        // Barra de titulo oscura como el WPF: modo inmersivo + color de leyenda del tema.
        let dark_mode = BOOL(1);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark_mode).cast::<core::ffi::c_void>(),
            u32::try_from(std::mem::size_of::<BOOL>()).unwrap_or(0),
        );
        let caption_color = BG;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR,
            (&raw const caption_color).cast::<core::ffi::c_void>(),
            u32::try_from(std::mem::size_of::<COLORREF>()).unwrap_or(0),
        );

        // Icono en barra de tareas y Alt+Tab (WM_SETICON pequeno y grande).
        let _ = SendMessageW(
            hwnd,
            WM_SETICON,
            Some(WPARAM(0)),
            Some(LPARAM(app_icon.0 as isize)),
        );
        let _ = SendMessageW(
            hwnd,
            WM_SETICON,
            Some(WPARAM(1)),
            Some(LPARAM(app_icon.0 as isize)),
        );

        let _ = add_tray(hwnd, app_icon);

        // Hilo del pipe: despierta a la ventana con UPDATE_MSG solo ante cambios.
        let hwnd_bits = hwnd.0 as usize;
        let _pipe_thread =
            state::run_pipe_thread(shared.clone(), pipe_name, make_notify(hwnd_bits));
        if let Ok(mut model) = shared.lock() {
            state::refresh_config_lines(&mut model);
        }
        let _update_thread = state::run_update_thread(shared, make_notify(hwnd_bits));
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

#[cfg(test)]
mod tests {
    use super::{compute_layout, hit_pill, hit_tab, scale};
    use crate::state::Screen;
    use aura_probe::corpus::Mode;

    #[test]
    fn layout_fits_wpf_window_at_96dpi() {
        let layout = compute_layout(420, 560, 96, Screen::Estado);
        assert_eq!(layout.header.bottom - layout.header.top, 120);
        assert!(layout.pills[0].right > layout.pills[0].left);
        assert!(layout.detail.bottom > layout.detail.top);
        assert!(layout.spark.bottom <= layout.footer.top);
        assert!(layout.tabs[2].right <= layout.detail.right);
    }

    #[test]
    fn settings_rows_fit_above_the_buttons() {
        for (w, h, dpi) in [(420, 560, 96), (630, 840, 144)] {
            let layout = compute_layout(w, h, dpi, Screen::Ajustes);
            let rows_top = layout.tabs[0].bottom + scale(6, dpi);
            let row_h = scale(26, dpi);
            let rows_bottom = rows_top + 9 * row_h;
            assert!(
                rows_bottom <= layout.settings_check.top - scale(8, dpi),
                "9 filas ({rows_bottom}) invaden los botones ({}) a {dpi} dpi",
                layout.settings_check.top
            );
            assert!(layout.settings_game.top >= layout.settings_toggle.bottom);
            assert!(layout.settings_steppers[0].top >= layout.settings_game.bottom);
            assert!(layout.settings_eco.top >= layout.settings_steppers[0].bottom);
        }
    }

    #[test]
    fn layout_scales_with_dpi() {
        let layout = compute_layout(630, 840, 144, Screen::Bateria);
        assert_eq!(layout.header.bottom - layout.header.top, scale(120, 144));
        assert_eq!(layout.ring.right - layout.ring.left, scale(76, 144));
    }

    #[test]
    fn hit_testing_finds_pills_and_tabs() {
        let layout = compute_layout(420, 560, 96, Screen::Estado);
        let pill = layout.pills[2];
        let hit = hit_pill(
            &layout,
            (pill.left + pill.right) / 2,
            (pill.top + pill.bottom) / 2,
        );
        assert_eq!(hit, Some(Mode::Eco));
        let tab = layout.tabs[1];
        let hit = hit_tab(
            &layout,
            (tab.left + tab.right) / 2,
            (tab.top + tab.bottom) / 2,
        );
        assert_eq!(hit, Some(Screen::Bateria));
        assert_eq!(hit_pill(&layout, 1, 1), None);
        assert_eq!(hit_tab(&layout, 1, 1), None);
    }
}
