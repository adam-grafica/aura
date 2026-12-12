//! Asistente de instalacion de Aura para Windows (doble clic en AuraSetup.exe).
//!
//! Flujo clasico con branding: bienvenida que se adapta al equipo detectado
//! (sobremesa sin bateria vs notebook), componentes conmutables que se
//! traducen a las opciones del instalador de aura-probe, progreso y resumen
//! final por componentes. Al pulsar Instalar se relanza elevado (UAC) y el
//! hijo instala llamando a la misma rutina que `aura-probe install`, con la
//! guia abierta al terminar (lo hace el propio instalador).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use aura_probe::install::{
    InstallOptions, PRODUCT_VERSION, default_prefix, product_data_dir, run_install,
};
use aura_probe::sensors::{battery, cpu};
use windows::Win32::Foundation::{
    COLORREF, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BITMAP, BeginPaint, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap,
    CreateCompatibleDC, CreateFontW, CreatePen, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH,
    DRAW_TEXT_FORMAT, DT_CENTER, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteDC,
    DeleteObject, DrawTextW, Ellipse, EndPaint, FillRect, FrameRect, GetObjectW, HALFTONE, HBITMAP,
    HBRUSH, HDC, HFONT, HGDIOBJ, HPEN, LineTo, MoveToEx, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID,
    RoundRect, SRCCOPY, SelectObject, SetBkMode, SetStretchBltMode, SetTextColor, StretchBlt,
    TRANSPARENT, UpdateWindow,
};
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2,
};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, REG_ROUTINE_FLAGS, RegGetValueW};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN;
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GetClientRect, GetMessageW, IDC_ARROW, IMAGE_BITMAP, KillTimer,
    LR_LOADFROMFILE, LoadCursorW, LoadIconW, LoadImageW, MSG, PostMessageW, PostQuitMessage,
    RegisterClassW, SW_SHOW, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER, SetForegroundWindow,
    SetTimer, SetWindowPos, ShowWindow, TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY,
    WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEWHEEL, WM_PAINT, WM_TIMER,
    WNDCLASSW, WS_CAPTION, WS_OVERLAPPED, WS_SYSMENU,
};
use windows::core::{BOOL, PCWSTR, w};

const UPDATE_MSG: u32 = WM_APP + 2;
const TIMER_ID: usize = 1;
const TIMER_MS: u32 = 400;

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

const BG: COLORREF = rgb(0x12, 0x14, 0x17);
const CARD: COLORREF = rgb(0x1A, 0x1D, 0x22);
const LINE: COLORREF = rgb(0x2A, 0x2E, 0x35);
const FG: COLORREF = rgb(0xEC, 0xED, 0xEF);
const MUTED: COLORREF = rgb(0xA8, 0xAD, 0xB5);
const ACCENT: COLORREF = rgb(0x6A, 0xA9, 0xFF);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Welcome,
    Components,
    Progress,
    ConfigWindows,
    Guide,
    Finish,
}

#[derive(Clone)]
struct Toggles {
    agent: bool,
    panel: bool,
    plan: bool,
    network: bool,
    battery: bool,
}

#[derive(Clone)]
struct Detected {
    has_battery: bool,
    cpu_name: String,
    cpu_topology: String,
    gpu_name: String,
    ram_gb: f64,
    adapter: String,
    battery_line: Option<String>,
}

struct WizardState {
    page: Page,
    toggles: Toggles,
    detected: Detected,
    done_code: Option<i32>,
    payload_root: Option<PathBuf>,
    source_exe: Option<PathBuf>,
    progress: aura_probe::install::ProgressLog,
    /// Primera linea visible del visor de guia.
    guide_scroll: usize,
    /// Pagina a la que vuelve el visor (configuracion o resumen).
    guide_return: Page,
}

static PAYLOAD_DAEMON: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload-Aura.exe"));
static PAYLOAD_PANEL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload-Aura.Panel.exe"));
static PAYLOAD_ICON: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload-aura.ico"));
static WIZARD_BMP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/aura-wizard.bmp"));
static GUIA_MD: &str = include_str!(concat!(env!("OUT_DIR"), "/GUIA-WINDOWS.md"));
static GUIA_PNG_ENERGIA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/energia-bateria.png"));
static GUIA_PNG_RECOMENDACIONES: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/recomendaciones.png"));
static GUIA_PDF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/GUIA-WINDOWS.pdf"));
static GUIA_BMP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/energia-bateria.bmp"));
static GUIA_TOP_BMP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/energia-top.bmp"));
static GUIA_BOTTOM_BMP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/energia-bottom.bmp"));

static STATE: OnceLock<Arc<Mutex<WizardState>>> = OnceLock::new();
static BITMAP_WIZARD: OnceLock<usize> = OnceLock::new();
static GUIA_BITMAP: OnceLock<usize> = OnceLock::new();
static GUIA_BITMAP_BOTTOM: OnceLock<usize> = OnceLock::new();

fn state() -> Arc<Mutex<WizardState>> {
    STATE.get().expect("estado del asistente").clone()
}

fn scale(value: i32, dpi: u32) -> i32 {
    (value * dpi as i32 + 48) / 96
}

// ---------------------------------------------------------------------------
// Deteccion del equipo

fn battery_present(flag: u8) -> bool {
    flag != 128
}

fn reg_string(key: &str, value: &str) -> Option<String> {
    let key_w: Vec<u16> = key.encode_utf16().chain(std::iter::once(0)).collect();
    let val_w: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    for cap_chars in [512usize, 4096] {
        let mut buf = vec![0u16; cap_chars];
        let mut size = (cap_chars * 2) as u32;
        let code = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(key_w.as_ptr()),
                PCWSTR(val_w.as_ptr()),
                REG_ROUTINE_FLAGS(2),
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        if code.0 == 0 {
            let n = (size as usize / 2).min(buf.len());
            let text = String::from_utf16_lossy(&buf[..n])
                .trim_end_matches('\0')
                .trim()
                .to_string();
            if !text.is_empty() {
                return Some(text);
            }
        }
        if code.0 != 234 {
            break;
        }
    }
    None
}

fn detect_adapter() -> String {
    // SAFETY: GetIfTable2 entrega una tabla que se libera con FreeMibTable
    // en todas las rutas; solo se lee.
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table).0 != 0 || table.is_null() {
            return "Adaptador de red del sistema".to_string();
        }
        let count = (*table).NumEntries as usize;
        let rows_ptr = std::ptr::addr_of!((*table).Table).cast::<MIB_IF_ROW2>();
        let mut best: Option<(u64, String)> = None;
        for i in 0..count {
            let row = &*rows_ptr.add(i);
            let oper_up = row.OperStatus.0 == 1;
            let is_loopback = row.Type == 24;
            if !oper_up || is_loopback || row.TransmitLinkSpeed == 0 {
                continue;
            }
            let desc = String::from_utf16_lossy(&row.Description)
                .trim_end_matches('\0')
                .trim()
                .to_string();
            if desc.is_empty() {
                continue;
            }
            if best
                .as_ref()
                .is_none_or(|(speed, _)| row.TransmitLinkSpeed > *speed)
            {
                best = Some((
                    row.TransmitLinkSpeed,
                    format!("{desc} · {} Mbps", row.TransmitLinkSpeed / 1_000_000),
                ));
            }
        }
        FreeMibTable(table.cast());
        best.map_or_else(
            || "Adaptador de red del sistema".to_string(),
            |(_, text)| text,
        )
    }
}

fn detect() -> Detected {
    let mut power = SYSTEM_POWER_STATUS::default();
    let has_battery =
        unsafe { GetSystemPowerStatus(&mut power) }.is_ok() && battery_present(power.BatteryFlag);
    let (info, ram_bytes) = cpu::hardware();
    let cpu_name = reg_string(
        r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        "ProcessorNameString",
    )
    .unwrap_or_else(|| "Procesador del sistema".to_string());
    let topology = match (info.physical, info.logical) {
        (Some(p), Some(l)) => format!("{p}C/{l}T"),
        (Some(p), None) => format!("{p} nucleos"),
        _ => String::new(),
    };
    let gpu_name = reg_string(
        r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0000",
        "DriverDesc",
    )
    .unwrap_or_else(|| "Grafica del sistema".to_string());
    let battery_line = if has_battery {
        let design = battery::design_capacity_mwh();
        let sample = battery::read_cached(design);
        match (design, sample.full_charge_mwh) {
            (Some(d), Some(f)) if d > 0 => Some(format!(
                "Bateria {} Wh de diseno · {} Wh de capacidad real",
                f64::from(d) / 1000.0,
                f64::from(f) / 1000.0
            )),
            _ => Some("Bateria detectada".to_string()),
        }
    } else {
        None
    };
    Detected {
        has_battery,
        cpu_name,
        cpu_topology: topology,
        gpu_name,
        ram_gb: ram_bytes.map_or(0.0, |b| b as f64 / 1e9),
        adapter: detect_adapter(),
        battery_line,
    }
}

// ---------------------------------------------------------------------------
// GDI cacheado

#[derive(Clone, Copy)]
struct Assets {
    dpi: u32,
    title: usize,
    body: usize,
    semi: usize,
    small: usize,
    bg: usize,
    card: usize,
    accent: usize,
    line_pen: usize,
    accent_pen: usize,
    dark_pen: usize,
}

impl Assets {
    fn font_title(&self) -> HFONT {
        HFONT(self.title as *mut core::ffi::c_void)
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
    fn pen_line(&self) -> HPEN {
        HPEN(self.line_pen as *mut core::ffi::c_void)
    }
    fn pen_accent(&self) -> HPEN {
        HPEN(self.accent_pen as *mut core::ffi::c_void)
    }
    fn pen_dark(&self) -> HPEN {
        HPEN(self.dark_pen as *mut core::ffi::c_void)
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
    if let Some(old) = *guard {
        if old.dpi == dpi {
            return old;
        }
        for handle in [
            old.title,
            old.body,
            old.semi,
            old.small,
            old.bg,
            old.card,
            old.accent,
            old.line_pen,
            old.accent_pen,
            old.dark_pen,
        ] {
            let _ = unsafe { DeleteObject(HGDIOBJ(handle as *mut core::ffi::c_void)) };
        }
    }
    let pen = |width: i32, color: COLORREF| -> usize {
        unsafe { CreatePen(PS_SOLID, scale(width, dpi).max(1), color) }.0 as usize
    };
    let assets = Assets {
        dpi,
        title: make_font(dpi, 20, 600).0 as usize,
        body: make_font(dpi, 13, 400).0 as usize,
        semi: make_font(dpi, 13, 600).0 as usize,
        small: make_font(dpi, 11, 400).0 as usize,
        bg: unsafe { CreateSolidBrush(BG) }.0 as usize,
        card: unsafe { CreateSolidBrush(CARD) }.0 as usize,
        accent: unsafe { CreateSolidBrush(ACCENT) }.0 as usize,
        line_pen: pen(1, LINE),
        accent_pen: pen(1, ACCENT),
        dark_pen: pen(2, rgb(0x0D, 0x10, 0x14)),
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
    if text.is_empty() {
        return;
    }
    let _ = unsafe { SetTextColor(hdc, color) };
    let old = unsafe { SelectObject(hdc, HGDIOBJ(font.0)) };
    let mut buf: Vec<u16> = text.encode_utf16().collect();
    let _ = unsafe { DrawTextW(hdc, &mut buf, &mut rect, align | DT_SINGLELINE | DT_VCENTER) };
    if !old.0.is_null() {
        let _ = unsafe { SelectObject(hdc, old) };
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_lines(
    hdc: HDC,
    lines: &[&str],
    x: i32,
    top: i32,
    width: i32,
    font: HFONT,
    color: COLORREF,
    line_h: i32,
) -> i32 {
    let mut y = top;
    for line in lines {
        let rect = RECT {
            left: x,
            top: y,
            right: x + width,
            bottom: y + line_h,
        };
        unsafe { draw_text(hdc, line, rect, font, color, DT_LEFT) };
        y += line_h;
    }
    y
}

// ---------------------------------------------------------------------------
// Layout puro

struct Layout {
    branding: RECT,
    content: RECT,
    back: Option<RECT>,
    next: RECT,
    cancel: RECT,
    rows_top: i32,
    row_h: i32,
}

fn button_rects(width: i32, height: i32, dpi: u32) -> (RECT, RECT, RECT) {
    let margin = scale(24, dpi);
    let btn_w = scale(128, dpi);
    let btn_h = scale(34, dpi);
    let y = height - scale(20, dpi) - btn_h;
    let cancel = RECT {
        left: width - margin - btn_w,
        top: y,
        right: width - margin,
        bottom: y + btn_h,
    };
    let next = RECT {
        left: cancel.left - scale(10, dpi) - btn_w,
        top: y,
        right: cancel.left - scale(10, dpi),
        bottom: y + btn_h,
    };
    let back = RECT {
        left: next.left - scale(10, dpi) - btn_w,
        top: y,
        right: next.left - scale(10, dpi),
        bottom: y + btn_h,
    };
    (back, next, cancel)
}

fn compute_layout(width: i32, height: i32, dpi: u32, page: Page) -> Layout {
    let brand_w = scale(200, dpi);
    let (back_r, next_r, cancel_r) = button_rects(width, height, dpi);
    Layout {
        branding: RECT {
            left: 0,
            top: 0,
            right: brand_w,
            bottom: height,
        },
        content: RECT {
            left: brand_w + scale(28, dpi),
            top: scale(24, dpi),
            right: width - scale(24, dpi),
            bottom: next_r.top - scale(16, dpi),
        },
        back: if page == Page::Components {
            Some(back_r)
        } else {
            None
        },
        next: next_r,
        cancel: cancel_r,
        rows_top: scale(24, dpi) + scale(92, dpi),
        row_h: scale(46, dpi),
    }
}

fn rect_contains(rect: &RECT, x: i32, y: i32) -> bool {
    x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Component {
    Agent,
    Panel,
    Plan,
    Network,
    Battery,
}

const COMPONENTS: [Component; 5] = [
    Component::Agent,
    Component::Panel,
    Component::Plan,
    Component::Network,
    Component::Battery,
];

fn component_row(layout: &Layout, dpi: u32, index: usize) -> RECT {
    let top = layout.rows_top + index as i32 * layout.row_h;
    RECT {
        left: layout.content.left,
        top,
        right: layout.content.right,
        bottom: top + layout.row_h - scale(4, dpi),
    }
}

/// Pagina tras instalar: con bateria se muestra la configuracion de
/// Windows guiada; sin bateria (o si fallo) se va directo al resumen.
fn page_after_install(code: i32, has_battery: bool) -> Page {
    if code == 0 && has_battery {
        Page::ConfigWindows
    } else {
        Page::Finish
    }
}

/// Detalles ampliados de la captura de Windows: arriba el desplegable de
/// «Con batería» (280x50) y abajo el control del ahorro (245x40). Cada
/// rectángulo conserva la proporción de su BMP; el rótulo va encima.
fn screenshot_rects(layout: &Layout, dpi: u32) -> (RECT, RECT) {
    let avail_w = layout.content.right - layout.content.left;
    let avail_top = layout.content.top + scale(112, dpi);
    let avail_bottom = layout.next.top - scale(66, dpi);
    let block_h = (avail_bottom - avail_top).max(scale(48, dpi));
    let cap_h = scale(30, dpi);
    let gap = scale(18, dpi);
    let mut w = avail_w;
    let mut top_h = w * 50 / 280;
    let mut bottom_h = w * 40 / 245;
    let total = cap_h + top_h + gap + cap_h + bottom_h;
    if total > block_h {
        let factor = block_h * 100 / total.max(1);
        w = (w * factor / 100).max(scale(80, dpi));
        top_h = w * 50 / 280;
        bottom_h = w * 40 / 245;
    }
    let x = layout.content.left + (avail_w - w) / 2;
    let top_rect = RECT {
        left: x,
        top: avail_top + cap_h,
        right: x + w,
        bottom: avail_top + cap_h + top_h,
    };
    let bottom_top = top_rect.bottom + gap + cap_h;
    let bottom_rect = RECT {
        left: x,
        top: bottom_top,
        right: x + w,
        bottom: bottom_top + bottom_h,
    };
    (top_rect, bottom_rect)
}

fn load_guiabmp_bottom() -> Option<HBITMAP> {
    let bits = GUIA_BITMAP_BOTTOM.get().copied().unwrap_or(0);
    if bits == 0 {
        None
    } else {
        Some(HBITMAP(bits as *mut core::ffi::c_void))
    }
}

fn load_guiabmp() -> Option<HBITMAP> {
    let bits = GUIA_BITMAP.get().copied().unwrap_or(0);
    if bits == 0 {
        None
    } else {
        Some(HBITMAP(bits as *mut core::ffi::c_void))
    }
}

fn load_bitmap_file(path: &Path) -> usize {
    if !path.is_file() {
        return 0;
    }
    use std::os::windows::ffi::OsStrExt;
    let wide_path: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    match unsafe {
        LoadImageW(
            None,
            PCWSTR(wide_path.as_ptr()),
            IMAGE_BITMAP,
            0,
            0,
            LR_LOADFROMFILE,
        )
    } {
        Ok(handle) => handle.0 as usize,
        Err(_) => 0,
    }
}

/// Lineas de la guia listas para pintar: (texto, tipo) con tipo 0 cuerpo,
/// 1 subtitulo y 2 titulo. El Markdown se limpia y se ajusta a la caja.
fn guide_lines() -> &'static Vec<(String, u8)> {
    static LINES: std::sync::OnceLock<Vec<(String, u8)>> = std::sync::OnceLock::new();
    LINES.get_or_init(|| {
        let mut out: Vec<(String, u8)> = Vec::new();
        for raw in GUIA_MD.lines() {
            let line = raw.trim();
            if line.starts_with("```") {
                continue;
            }
            if let Some(t) = line.strip_prefix("# ") {
                push_wrapped(&mut out, t, 2, 38);
                continue;
            }
            if let Some(t) = line
                .strip_prefix("## ")
                .or_else(|| line.strip_prefix("### "))
            {
                push_wrapped(&mut out, t, 1, 52);
                continue;
            }
            if line.starts_with('|') {
                if line.contains("---") {
                    continue;
                }
                let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
                push_wrapped(&mut out, &clean_inline(&cells.join(" - ")), 0, 66);
                continue;
            }
            if line.is_empty() {
                out.push((String::new(), 0));
                continue;
            }
            let cleaned = clean_inline(line);
            if !cleaned.is_empty() {
                push_wrapped(&mut out, &cleaned, 0, 66);
            }
        }
        out
    })
}

fn push_wrapped(out: &mut Vec<(String, u8)>, text: &str, kind: u8, width: usize) {
    let mut cur = String::new();
    for word in text.split_whitespace() {
        if cur.is_empty() {
            cur.push_str(word);
        } else if cur.chars().count() + 1 + word.chars().count() <= width {
            cur.push(' ');
            cur.push_str(word);
        } else {
            out.push((std::mem::take(&mut cur), kind));
            cur = word.to_string();
        }
        while cur.chars().count() > width {
            let head: String = cur.chars().take(width).collect();
            let rest: String = cur.chars().skip(width).collect();
            out.push((head, kind));
            cur = rest;
        }
    }
    if !cur.is_empty() {
        out.push((cur, kind));
    }
    out.push((String::new(), 0));
}

/// Quita el marcado simple del Markdown (negritas, codigo, enlaces, imagenes).
fn clean_inline(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '!' && i + 1 < chars.len() && chars[i + 1] == '[' {
            if let Some(end) = chars[i..].iter().position(|&c| c == ')') {
                i += end + 1;
                continue;
            }
        }
        if chars[i] == '[' {
            if let Some(close) = chars[i..].iter().position(|&c| c == ']') {
                if i + close + 1 < chars.len() && chars[i + close + 1] == '(' {
                    if let Some(end) = chars[i..].iter().position(|&c| c == ')') {
                        out.extend(&chars[i + 1..i + close]);
                        i += end + 1;
                        continue;
                    }
                }
            }
        }
        if chars[i] != '*' && chars[i] != '`' {
            out.push(chars[i]);
        }
        i += 1;
    }
    out.trim().to_string()
}

fn guide_box_rect(layout: &Layout, dpi: u32) -> RECT {
    RECT {
        left: layout.content.left,
        top: layout.content.top + scale(72, dpi),
        right: layout.content.right,
        bottom: layout.next.top - scale(16, dpi),
    }
}

fn guide_track_rect(layout: &Layout, dpi: u32) -> RECT {
    let b = guide_box_rect(layout, dpi);
    RECT {
        left: b.right - scale(16, dpi),
        top: b.top + scale(6, dpi),
        right: b.right - scale(6, dpi),
        bottom: b.bottom - scale(6, dpi),
    }
}

fn guide_visible_lines(layout: &Layout, dpi: u32) -> usize {
    let b = guide_box_rect(layout, dpi);
    let usable = (b.bottom - b.top - scale(20, dpi)).max(scale(19, dpi));
    (usable / scale(19, dpi)).max(1) as usize
}

#[must_use]
fn guide_max_scroll(total: usize, visible: usize) -> usize {
    total.saturating_sub(visible)
}

/// Atajo para abrir el visor desde otra pagina.
fn open_guide(back_to: Page) {
    if let Ok(mut guard) = state().lock() {
        guard.guide_return = back_to;
        guard.guide_scroll = 0;
        guard.page = Page::Guide;
    }
}

fn hit_component(layout: &Layout, dpi: u32, x: i32, y: i32) -> Option<Component> {
    for (i, component) in COMPONENTS.iter().enumerate() {
        if rect_contains(&component_row(layout, dpi, i), x, y) {
            return Some(*component);
        }
    }
    None
}

fn toggle_enabled(toggles: &Toggles, component: Component, has_battery: bool) -> bool {
    match component {
        Component::Battery => has_battery && toggles.battery,
        Component::Agent => toggles.agent,
        Component::Panel => toggles.panel,
        Component::Plan => toggles.plan,
        Component::Network => toggles.network,
    }
}

fn toggle_flip(toggles: &mut Toggles, component: Component, has_battery: bool) {
    match component {
        Component::Agent => toggles.agent = !toggles.agent,
        Component::Panel => toggles.panel = !toggles.panel,
        Component::Plan => toggles.plan = !toggles.plan,
        Component::Network => toggles.network = !toggles.network,
        Component::Battery => {
            if has_battery {
                toggles.battery = !toggles.battery;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Pintado

unsafe fn draw_button(
    hdc: HDC,
    rect: &RECT,
    label: &str,
    primary: bool,
    assets: &Assets,
    dpi: u32,
) {
    let (brush, pen) = if primary {
        (assets.brush_accent(), assets.pen_accent())
    } else {
        (assets.brush_bg(), assets.pen_line())
    };
    let old_brush = unsafe { SelectObject(hdc, HGDIOBJ(brush.0)) };
    let old_pen = unsafe { SelectObject(hdc, HGDIOBJ(pen.0)) };
    let _ = unsafe {
        RoundRect(
            hdc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            scale(16, dpi),
            scale(16, dpi),
        )
    };
    let _ = unsafe { SelectObject(hdc, old_brush) };
    let _ = unsafe { SelectObject(hdc, old_pen) };
    let (font, color) = if primary {
        (assets.font_semi(), rgb(0x0D, 0x10, 0x14))
    } else {
        (assets.font_body(), MUTED)
    };
    unsafe { draw_text(hdc, label, *rect, font, color, DT_CENTER) };
}

unsafe fn draw_checkbox(
    hdc: HDC,
    row: &RECT,
    checked: bool,
    enabled: bool,
    assets: &Assets,
    dpi: u32,
) {
    let size = scale(18, dpi);
    let box_rect = RECT {
        left: row.left,
        top: row.top + scale(2, dpi),
        right: row.left + size,
        bottom: row.top + scale(2, dpi) + size,
    };
    let (brush, pen) = if checked && enabled {
        (assets.brush_accent(), assets.pen_accent())
    } else {
        (assets.brush_bg(), assets.pen_line())
    };
    let old_brush = unsafe { SelectObject(hdc, HGDIOBJ(brush.0)) };
    let old_pen = unsafe { SelectObject(hdc, HGDIOBJ(pen.0)) };
    let _ = unsafe {
        RoundRect(
            hdc,
            box_rect.left,
            box_rect.top,
            box_rect.right,
            box_rect.bottom,
            scale(5, dpi),
            scale(5, dpi),
        )
    };
    let _ = unsafe { SelectObject(hdc, old_brush) };
    let _ = unsafe { SelectObject(hdc, old_pen) };
    if checked && enabled {
        let pen_dark = assets.pen_dark();
        let old_pen = unsafe { SelectObject(hdc, HGDIOBJ(pen_dark.0)) };
        let x0 = box_rect.left + scale(4, dpi);
        let y_mid = box_rect.top + scale(9, dpi);
        let x_mid = box_rect.left + scale(8, dpi);
        let y_bot = box_rect.bottom - scale(4, dpi);
        let x1 = box_rect.right - scale(4, dpi);
        let _ = unsafe { MoveToEx(hdc, x0, y_mid, None) };
        let _ = unsafe { LineTo(hdc, x_mid, y_bot) };
        let _ = unsafe { LineTo(hdc, x1, box_rect.top + scale(5, dpi)) };
        let _ = unsafe { SelectObject(hdc, old_pen) };
    }
}

fn load_wizard_bitmap() -> Option<HBITMAP> {
    if let Some(&bits) = BITMAP_WIZARD.get() {
        if bits != 0 {
            return Some(HBITMAP(bits as *mut core::ffi::c_void));
        }
    }
    None
}

unsafe fn draw_strip(memdc: HDC, rect: RECT, bmp: Option<HBITMAP>, assets: &Assets) {
    let _ = unsafe { SetStretchBltMode(memdc, HALFTONE) };
    if let Some(bmp) = bmp {
        let srcdc = unsafe { CreateCompatibleDC(Some(memdc)) };
        let old_bmp = unsafe { SelectObject(srcdc, HGDIOBJ(bmp.0)) };
        let mut info = BITMAP::default();
        let got = unsafe {
            GetObjectW(
                HGDIOBJ(bmp.0),
                u32::try_from(std::mem::size_of::<BITMAP>()).unwrap_or(0) as i32,
                Some((&raw mut info).cast()),
            )
        };
        let (sw, sh) = if got > 0 && info.bmWidth > 0 {
            (info.bmWidth, info.bmHeight)
        } else {
            (280, 50)
        };
        let _ = unsafe { SetStretchBltMode(memdc, HALFTONE) };
        let _ = unsafe {
            StretchBlt(
                memdc,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                Some(srcdc),
                0,
                0,
                sw,
                sh,
                SRCCOPY,
            )
        };
        let _ = unsafe { SelectObject(srcdc, old_bmp) };
        let _ = unsafe { DeleteDC(srcdc) };
    } else {
        let _ = unsafe { FillRect(memdc, &rect, assets.brush_card()) };
    }
    let _ = unsafe { FrameRect(memdc, &rect, assets.brush_accent()) };
}

unsafe fn paint(hwnd: HWND, hdc: HDC, client: RECT) {
    let dpi = match unsafe { GetDpiForWindow(hwnd) } {
        0 => 96,
        value => value,
    };
    let width = client.right - client.left;
    let height = client.bottom - client.top;
    let snapshot = {
        let shared = state();
        let guard = shared.lock().expect("estado del asistente");
        guard.clone_parts()
    };
    let layout = compute_layout(width, height, dpi, snapshot.page);
    let assets = assets_for(dpi);
    let pad = scale(4, dpi);

    let memdc = unsafe { CreateCompatibleDC(Some(hdc)) };
    let bitmap = unsafe { CreateCompatibleBitmap(hdc, width, height) };
    let old_bitmap = unsafe { SelectObject(memdc, HGDIOBJ(bitmap.0)) };
    let _ = unsafe { FillRect(memdc, &client, assets.brush_bg()) };
    let _ = unsafe { SetBkMode(memdc, TRANSPARENT) };

    // Panel de marca lateral.
    if let Some(bmp) = load_wizard_bitmap() {
        let srcdc = unsafe { CreateCompatibleDC(Some(memdc)) };
        let old_bmp = unsafe { SelectObject(srcdc, HGDIOBJ(bmp.0)) };
        let mut info = BITMAP::default();
        let got = unsafe {
            GetObjectW(
                HGDIOBJ(bmp.0),
                u32::try_from(std::mem::size_of::<BITMAP>()).unwrap_or(0) as i32,
                Some((&raw mut info).cast()),
            )
        };
        let (sw, sh) = if got > 0 && info.bmWidth > 0 {
            (info.bmWidth, info.bmHeight)
        } else {
            (400, 1000)
        };
        let _ = unsafe { SetStretchBltMode(memdc, HALFTONE) };
        let _ = unsafe {
            StretchBlt(
                memdc,
                layout.branding.left,
                layout.branding.top,
                layout.branding.right - layout.branding.left,
                layout.branding.bottom - layout.branding.top,
                Some(srcdc),
                0,
                0,
                sw,
                sh,
                SRCCOPY,
            )
        };
        let _ = unsafe { SelectObject(srcdc, old_bmp) };
        let _ = unsafe { DeleteDC(srcdc) };
    } else {
        let _ = unsafe { FillRect(memdc, &layout.branding, assets.brush_card()) };
        let title_rect = RECT {
            left: layout.branding.left,
            top: scale(180, dpi),
            right: layout.branding.right,
            bottom: scale(220, dpi),
        };
        unsafe {
            draw_text(
                memdc,
                "Aura",
                title_rect,
                assets.font_title(),
                FG,
                DT_CENTER,
            )
        };
    }

    let cx = layout.content.left;
    let cw = layout.content.right - layout.content.left;
    let detected = &snapshot.detected;

    match snapshot.page {
        Page::Welcome => {
            let mut y = layout.content.top;
            let title = RECT {
                left: cx,
                top: y,
                right: cx + cw,
                bottom: y + scale(34, dpi),
            };
            unsafe {
                draw_text(
                    memdc,
                    "Bienvenido a Aura",
                    title,
                    assets.font_title(),
                    FG,
                    DT_LEFT,
                )
            };
            y = title.bottom + scale(10, dpi);
            let mut lines: Vec<String> = vec![
                "Aura hace tu Windows rapido y fluido sin que tengas que tocar nada:".to_string(),
                String::new(),
                "• Acelera tu app en primer plano al instante".to_string(),
                "• Mantiene tu red despierta y sin esperas".to_string(),
            ];
            if detected.has_battery {
                lines.push("• En notebook: ahorra bateria sin perder fluidez".to_string());
            } else {
                lines.push("• En sobremesa: maximo rendimiento sin gastar de mas".to_string());
            }
            lines.push(format!("Version {PRODUCT_VERSION}"));
            lines.push(String::new());
            lines.push("Tu equipo:".to_string());
            lines.push(
                format!("CPU {} {}", detected.cpu_name, detected.cpu_topology)
                    .trim()
                    .to_string(),
            );
            lines.push(format!("Grafica: {}", detected.gpu_name));
            lines.push(format!("RAM: {:.0} GB", detected.ram_gb));
            lines.push(format!("Red: {}", detected.adapter));
            if let Some(batt) = &detected.battery_line {
                lines.push(batt.clone());
            } else {
                lines.push(
                    "Sin bateria: el apartado de ahorro se omite en este equipo.".to_string(),
                );
            }
            draw_lines(
                memdc,
                &lines.iter().map(String::as_str).collect::<Vec<_>>(),
                cx,
                y,
                cw,
                assets.font_body(),
                FG,
                scale(22, dpi),
            );
        }
        Page::Components => {
            let title = RECT {
                left: cx,
                top: layout.content.top,
                right: cx + cw,
                bottom: layout.content.top + scale(34, dpi),
            };
            unsafe {
                draw_text(
                    memdc,
                    "Que se instala",
                    title,
                    assets.font_title(),
                    FG,
                    DT_LEFT,
                )
            };
            let rows: [(&str, &str, Component); 5] = [
                (
                    "Agente Aura",
                    "Daemon siempre activo: fluidez automatica y vigilante.",
                    Component::Agent,
                ),
                (
                    "Panel en bandeja",
                    "Icono junto al reloj con el estado en vivo (Inicio).",
                    Component::Panel,
                ),
                (
                    "Plan de energia Aura Dynamic",
                    "Rendimiento y tiempos por fuente (CA/DC).",
                    Component::Plan,
                ),
                (
                    "Optimizacion de red",
                    "Adaptador siempre despierto, sin ahorro de radio.",
                    Component::Network,
                ),
                (
                    "Modulo de bateria",
                    "Brillo DC reducido y perfil Eco con salida por demanda.",
                    Component::Battery,
                ),
            ];
            for (i, (label, desc, component)) in rows.iter().enumerate() {
                let row = component_row(&layout, dpi, i);
                let enabled = *component != Component::Battery || detected.has_battery;
                let checked = toggle_enabled(&snapshot.toggles, *component, detected.has_battery);
                unsafe { draw_checkbox(memdc, &row, checked, enabled, &assets, dpi) };
                let text_x = row.left + scale(28, dpi);
                let label_rect = RECT {
                    left: text_x,
                    top: row.top,
                    right: row.right,
                    bottom: row.top + scale(20, dpi),
                };
                let desc_rect = RECT {
                    top: row.top + scale(20, dpi),
                    bottom: row.top + scale(36, dpi),
                    ..label_rect
                };
                let label_color = if enabled { FG } else { MUTED };
                unsafe {
                    draw_text(
                        memdc,
                        label,
                        label_rect,
                        assets.font_body(),
                        label_color,
                        DT_LEFT,
                    )
                };
                let desc_text = if *component == Component::Battery && !detected.has_battery {
                    "Sin bateria detectada: no aplica en este equipo."
                } else {
                    desc
                };
                unsafe {
                    draw_text(
                        memdc,
                        desc_text,
                        desc_rect,
                        assets.font_small(),
                        MUTED,
                        DT_LEFT,
                    )
                };
            }
            let note = RECT {
                left: cx,
                top: layout.rows_top + 6 * layout.row_h + scale(4, dpi),
                right: cx + cw,
                bottom: layout.rows_top + 6 * layout.row_h + scale(24, dpi),
            };
            unsafe {
                draw_text(
                    memdc,
                    "Todo es reversible: desinstalar restaura tu configuracion original.",
                    note,
                    assets.font_small(),
                    MUTED,
                    DT_LEFT,
                )
            };
        }
        Page::Progress => {
            let title = RECT {
                left: cx,
                top: layout.content.top,
                right: cx + cw,
                bottom: layout.content.top + scale(34, dpi),
            };
            unsafe {
                draw_text(
                    memdc,
                    "Instalando Aura",
                    title,
                    assets.font_title(),
                    FG,
                    DT_LEFT,
                )
            };
            let pct = snapshot.progress.last().map(|(p, _)| *p).unwrap_or(0);
            let bar = RECT {
                left: cx,
                top: title.bottom + scale(22, dpi),
                right: cx + cw,
                bottom: title.bottom + scale(46, dpi),
            };
            let old_brush = unsafe { SelectObject(memdc, HGDIOBJ(assets.brush_bg().0)) };
            let old_pen = unsafe { SelectObject(memdc, HGDIOBJ(assets.pen_line().0)) };
            let _ = unsafe {
                RoundRect(
                    memdc,
                    bar.left,
                    bar.top,
                    bar.right,
                    bar.bottom,
                    scale(12, dpi),
                    scale(12, dpi),
                )
            };
            let _ = unsafe { SelectObject(memdc, old_brush) };
            let _ = unsafe { SelectObject(memdc, old_pen) };
            if pct > 0 {
                let fill_w = (bar.right - bar.left - scale(4, dpi)) * pct as i32 / 100;
                if fill_w > 0 {
                    let fill = RECT {
                        left: bar.left + scale(2, dpi),
                        top: bar.top + scale(2, dpi),
                        right: bar.left + scale(2, dpi) + fill_w,
                        bottom: bar.bottom - scale(2, dpi),
                    };
                    let _ = unsafe { FillRect(memdc, &fill, assets.brush_accent()) };
                }
            }
            let pct_rect = RECT {
                left: bar.left,
                top: bar.top - scale(24, dpi),
                right: bar.right,
                bottom: bar.top,
            };
            unsafe {
                draw_text(
                    memdc,
                    &format!("{pct} %"),
                    pct_rect,
                    assets.font_body(),
                    MUTED,
                    DT_RIGHT,
                )
            };
            let mut y = bar.bottom + scale(16, dpi);
            let start = snapshot.progress.len().saturating_sub(6);
            for (p, label) in &snapshot.progress[start..] {
                let rect = RECT {
                    left: cx,
                    top: y,
                    right: cx + cw,
                    bottom: y + scale(22, dpi),
                };
                let text = format!("[{p}%] {label}");
                let color = if *p == pct { FG } else { MUTED };
                unsafe { draw_text(memdc, &text, rect, assets.font_small(), color, DT_LEFT) };
                y = rect.bottom;
            }
            let note = RECT {
                left: cx,
                top: y + scale(10, dpi),
                right: cx + cw,
                bottom: y + scale(30, dpi),
            };
            unsafe {
                draw_text(
                    memdc,
                    "Windows puede pedirte permiso de administrador.",
                    note,
                    assets.font_small(),
                    MUTED,
                    DT_LEFT,
                )
            };
        }
        Page::ConfigWindows => {
            let title = RECT {
                left: cx,
                top: layout.content.top,
                right: cx + cw,
                bottom: layout.content.top + scale(34, dpi),
            };
            unsafe {
                draw_text(
                    memdc,
                    "Para terminar: 2 ajustes en Windows",
                    title,
                    assets.font_title(),
                    FG,
                    DT_LEFT,
                )
            };
            let intro = [
                "Haz estos 2 ajustes en Configuracion de Windows:",
                "despues vuelve aqui y pulsa Listo, lo hice.",
            ];
            draw_lines(
                memdc,
                intro.as_ref(),
                cx,
                title.bottom + scale(10, dpi),
                cw,
                assets.font_body(),
                FG,
                scale(26, dpi),
            );
            let (top_shot, bottom_shot) = screenshot_rects(&layout, dpi);
            let cap1 = RECT {
                left: cx,
                top: top_shot.top - scale(30, dpi),
                right: cx + cw,
                bottom: top_shot.top - scale(6, dpi),
            };
            unsafe {
                draw_text(
                    memdc,
                    "1 - Modo de energia con bateria: elige Equilibrado",
                    cap1,
                    assets.font_body(),
                    FG,
                    DT_LEFT,
                )
            };
            unsafe { draw_strip(memdc, top_shot, load_guiabmp(), &assets) };
            let cap2 = RECT {
                left: cx,
                top: bottom_shot.top - scale(30, dpi),
                right: cx + cw,
                bottom: bottom_shot.top - scale(6, dpi),
            };
            unsafe {
                draw_text(
                    memdc,
                    "2 - Ahorro de energia: elige Nunca",
                    cap2,
                    assets.font_body(),
                    FG,
                    DT_LEFT,
                )
            };
            unsafe { draw_strip(memdc, bottom_shot, load_guiabmp_bottom(), &assets) };
            let hint = RECT {
                left: cx,
                top: bottom_shot.bottom + scale(10, dpi),
                right: cx + cw,
                bottom: bottom_shot.bottom + scale(30, dpi),
            };
            unsafe {
                draw_text(
                    memdc,
                    "Toca un detalle para ver la pantalla completa (PDF).",
                    hint,
                    assets.font_small(),
                    MUTED,
                    DT_LEFT,
                )
            };
        }
        Page::Guide => {
            let title = RECT {
                left: cx,
                top: layout.content.top,
                right: cx + cw,
                bottom: layout.content.top + scale(34, dpi),
            };
            unsafe {
                draw_text(
                    memdc,
                    "Guía de Windows",
                    title,
                    assets.font_title(),
                    FG,
                    DT_LEFT,
                )
            };
            let hint = RECT {
                left: cx,
                top: title.bottom + scale(4, dpi),
                right: cx + cw,
                bottom: title.bottom + scale(26, dpi),
            };
            unsafe {
                draw_text(
                    memdc,
                    "Rueda del ratón o flechas para desplazarte.",
                    hint,
                    assets.font_small(),
                    MUTED,
                    DT_LEFT,
                )
            };
            let b = guide_box_rect(&layout, dpi);
            let _ = unsafe { FillRect(memdc, &b, assets.brush_card()) };
            let _ = unsafe { FrameRect(memdc, &b, assets.brush_accent()) };
            let lines = guide_lines();
            let total = lines.len();
            let visible = guide_visible_lines(&layout, dpi);
            let max_scroll = guide_max_scroll(total, visible);
            let scroll = snapshot.guide_scroll.min(max_scroll);
            let text_x = b.left + scale(14, dpi);
            let text_w = b.right - scale(30, dpi) - text_x;
            let mut y = b.top + scale(10, dpi);
            for (text, kind) in lines.iter().skip(scroll) {
                if y >= b.bottom - scale(8, dpi) {
                    break;
                }
                let (font, lh) = match kind {
                    2 => (assets.font_title(), scale(30, dpi)),
                    1 => (assets.font_body(), scale(24, dpi)),
                    _ => (assets.font_small(), scale(19, dpi)),
                };
                let rect = RECT {
                    left: text_x,
                    top: y,
                    right: text_x + text_w,
                    bottom: y + lh,
                };
                if !text.is_empty() {
                    unsafe { draw_text(memdc, text, rect, font, FG, DT_LEFT) };
                }
                y += lh;
            }
            let track = guide_track_rect(&layout, dpi);
            let _ = unsafe { FillRect(memdc, &track, assets.brush_bg()) };
            if total > visible {
                let track_h = track.bottom - track.top;
                let thumb_h = (track_h * visible as i32 / total as i32).max(scale(24, dpi));
                let thumb_y = track.top
                    + if max_scroll > 0 {
                        (track_h - thumb_h) * scroll as i32 / max_scroll as i32
                    } else {
                        0
                    };
                let thumb = RECT {
                    left: track.left,
                    top: thumb_y,
                    right: track.right,
                    bottom: thumb_y + thumb_h,
                };
                let _ = unsafe { FillRect(memdc, &thumb, assets.brush_accent()) };
            }
        }
        Page::Finish => {
            let ok = snapshot.done_code == Some(0);
            // Circulo con check o aspa.
            let cx_circle = cx + scale(30, dpi);
            let cy_circle = layout.content.top + scale(26, dpi);
            let r = scale(22, dpi);
            let circle = RECT {
                left: cx_circle - r,
                top: cy_circle - r,
                right: cx_circle + r,
                bottom: cy_circle + r,
            };
            let (brush, pen) = if ok {
                (assets.brush_accent(), assets.pen_accent())
            } else {
                (assets.brush_bg(), assets.pen_line())
            };
            let old_brush = unsafe { SelectObject(memdc, HGDIOBJ(brush.0)) };
            let old_pen = unsafe { SelectObject(memdc, HGDIOBJ(pen.0)) };
            let _ = unsafe { Ellipse(memdc, circle.left, circle.top, circle.right, circle.bottom) };
            let _ = unsafe { SelectObject(memdc, old_brush) };
            let _ = unsafe { SelectObject(memdc, old_pen) };
            let check_pen = if ok {
                assets.pen_dark()
            } else {
                assets.pen_line()
            };
            let old_pen = unsafe { SelectObject(memdc, HGDIOBJ(check_pen.0)) };
            if ok {
                let _ = unsafe { MoveToEx(memdc, cx_circle - scale(11, dpi), cy_circle, None) };
                let _ =
                    unsafe { LineTo(memdc, cx_circle - scale(4, dpi), cy_circle + scale(8, dpi)) };
                let _ =
                    unsafe { LineTo(memdc, cx_circle + scale(12, dpi), cy_circle - scale(9, dpi)) };
            } else {
                let _ = unsafe {
                    MoveToEx(
                        memdc,
                        cx_circle - scale(8, dpi),
                        cy_circle - scale(8, dpi),
                        None,
                    )
                };
                let _ =
                    unsafe { LineTo(memdc, cx_circle + scale(8, dpi), cy_circle + scale(8, dpi)) };
                let _ = unsafe {
                    MoveToEx(
                        memdc,
                        cx_circle + scale(8, dpi),
                        cy_circle - scale(8, dpi),
                        None,
                    )
                };
                let _ =
                    unsafe { LineTo(memdc, cx_circle - scale(8, dpi), cy_circle + scale(8, dpi)) };
            }
            let _ = unsafe { SelectObject(memdc, old_pen) };
            let title = RECT {
                left: cx_circle + scale(38, dpi),
                top: layout.content.top,
                right: cx + cw,
                bottom: layout.content.top + scale(52, dpi),
            };
            let title_text = if ok {
                "Aura quedo instalado"
            } else {
                "La instalacion no se completo"
            };
            unsafe { draw_text(memdc, title_text, title, assets.font_title(), FG, DT_LEFT) };

            let mut y = title.bottom + scale(12, dpi);
            if ok {
                let mut lines: Vec<String> = Vec::new();
                if snapshot.toggles.agent {
                    lines.push("Agente gobernando en segundo plano (con vigilante).".to_string());
                }
                if snapshot.toggles.panel {
                    lines.push(
                        "Panel en tu bandeja, junto al reloj: doble clic para abrirlo.".to_string(),
                    );
                }
                if snapshot.toggles.plan {
                    lines.push("Plan de energia Aura Dynamic activo.".to_string());
                }
                if snapshot.toggles.network {
                    lines.push(
                        "Red siempre despierta: adaptador en maximo rendimiento.".to_string(),
                    );
                }
                if detected.has_battery && snapshot.toggles.battery {
                    lines.push(
                        "Bateria: Eco inteligente con salida a Rendimiento bajo demanda."
                            .to_string(),
                    );
                }
                lines.push(format!(
                    "CPU {} · {} · RAM {:.0} GB",
                    detected.cpu_name, detected.gpu_name, detected.ram_gb
                ));
                lines.push(format!("Red: {}", detected.adapter));
                y = draw_lines(
                    memdc,
                    &lines.iter().map(String::as_str).collect::<Vec<_>>(),
                    cx,
                    y,
                    cw,
                    assets.font_body(),
                    FG,
                    scale(24, dpi),
                );
            } else {
                let code = snapshot.done_code.unwrap_or(-1);
                let lines = [
                    format!("Codigo de salida: {code}"),
                    "Nada quedo a medias: la instalacion se revirtio sola.".to_string(),
                    "Revisa el diario en %ProgramData%\\Aura\\logs\\ e intentalo de nuevo."
                        .to_string(),
                ];
                y = draw_lines(
                    memdc,
                    &lines.iter().map(String::as_str).collect::<Vec<_>>(),
                    cx,
                    y,
                    cw,
                    assets.font_body(),
                    MUTED,
                    scale(24, dpi),
                );
            }
            let _ = y;
            let _ = pad;
        }
    }

    // Botones segun pagina.
    match snapshot.page {
        Page::Welcome => {
            unsafe { draw_button(memdc, &layout.cancel, "Cancelar", false, &assets, dpi) };
            unsafe { draw_button(memdc, &layout.next, "Siguiente", true, &assets, dpi) };
        }
        Page::Components => {
            if let Some(back) = layout.back {
                unsafe { draw_button(memdc, &back, "Atras", false, &assets, dpi) };
            }
            unsafe { draw_button(memdc, &layout.cancel, "Cancelar", false, &assets, dpi) };
            unsafe { draw_button(memdc, &layout.next, "Instalar", true, &assets, dpi) };
        }
        Page::Progress => {}
        Page::ConfigWindows => {
            unsafe { draw_button(memdc, &layout.next, "Listo, lo hice", true, &assets, dpi) };
            unsafe { draw_button(memdc, &layout.cancel, "Cerrar", false, &assets, dpi) };
        }
        Page::Guide => {
            unsafe { draw_button(memdc, &layout.next, "Volver", true, &assets, dpi) };
            unsafe { draw_button(memdc, &layout.cancel, "Cerrar", false, &assets, dpi) };
        }
        Page::Finish => {
            if snapshot.done_code == Some(0) {
                unsafe { draw_button(memdc, &layout.next, "Ver la guia", true, &assets, dpi) };
            }
            unsafe { draw_button(memdc, &layout.cancel, "Cerrar", true, &assets, dpi) };
        }
    }

    let _ = unsafe { BitBlt(hdc, 0, 0, width, height, Some(memdc), 0, 0, SRCCOPY) };
    let _ = unsafe { SelectObject(memdc, old_bitmap) };
    let _ = unsafe { DeleteObject(HGDIOBJ(bitmap.0)) };
    let _ = unsafe { DeleteDC(memdc) };
}

#[derive(Clone)]
struct SnapshotParts {
    page: Page,
    toggles: Toggles,
    detected: Detected,
    done_code: Option<i32>,
    progress: Vec<(u8, String)>,
    guide_scroll: usize,
}

impl WizardState {
    fn clone_parts(&self) -> SnapshotParts {
        SnapshotParts {
            page: self.page,
            toggles: self.toggles.clone(),
            detected: Detected {
                has_battery: self.detected.has_battery,
                cpu_name: self.detected.cpu_name.clone(),
                cpu_topology: self.detected.cpu_topology.clone(),
                gpu_name: self.detected.gpu_name.clone(),
                ram_gb: self.detected.ram_gb,
                adapter: self.detected.adapter.clone(),
                battery_line: self.detected.battery_line.clone(),
            },
            done_code: self.done_code,
            progress: self.progress.lock().map(|g| g.clone()).unwrap_or_default(),
            guide_scroll: self.guide_scroll,
        }
    }
}

fn is_elevated() -> bool {
    // SAFETY: token abierto solo para consulta y cerrado en todas las rutas.
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut length = 0u32;
        let result = GetTokenInformation(
            token,
            windows::Win32::Security::TokenElevation,
            Some((&raw mut elevation).cast()),
            u32::try_from(std::mem::size_of::<TOKEN_ELEVATION>()).unwrap_or(0),
            &mut length,
        );
        let _ = windows::Win32::Foundation::CloseHandle(token);
        result.is_ok() && elevation.TokenIsElevated != 0
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn quote_arg(arg: &str) -> String {
    if arg.contains(' ') || arg.contains('"') {
        format!("\"{}\"", arg.replace('"', "%22"))
    } else {
        arg.to_string()
    }
}

/// Relanza este asistente elevado con UAC y los flags de componentes dados.
/// Devuelve true si la copia elevada arranco (el padre puede cerrarse).
fn relaunch_elevated(extra_flags: &[&str]) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let mut params: Vec<String> = vec!["--elevated".to_string(), "--auto".to_string()];
    params.extend(extra_flags.iter().map(|f| (*f).to_string()));
    let params_text = params
        .iter()
        .map(|a| quote_arg(a))
        .collect::<Vec<_>>()
        .join(" ");
    let exe_text = exe.to_string_lossy().into_owned();
    let dir_text = exe
        .parent()
        .map_or_else(|| ".".to_string(), |p| p.display().to_string());
    let file_w = wide(&exe_text);
    let verb_w = wide("runas");
    let params_w = wide(&params_text);
    let dir_w = wide(&dir_text);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(std::mem::size_of::<SHELLEXECUTEINFOW>()).unwrap_or(0),
        fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: HWND::default(),
        lpVerb: PCWSTR(verb_w.as_ptr()),
        lpFile: PCWSTR(file_w.as_ptr()),
        lpParameters: PCWSTR(params_w.as_ptr()),
        lpDirectory: PCWSTR(dir_w.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        hInstApp: HINSTANCE::default(),
        ..Default::default()
    };
    match unsafe { ShellExecuteExW(&mut info) } {
        Ok(()) => {
            if !info.hProcess.0.is_null() {
                let _ = unsafe { windows::Win32::Foundation::CloseHandle(info.hProcess) };
            }
            true
        }
        Err(_) => false,
    }
}

fn start_install(hwnd: HWND) {
    let snapshot = {
        let shared = state();
        let guard = shared.lock().expect("estado del asistente");
        guard.clone_parts()
    };
    let toggles = snapshot.toggles;
    if !is_elevated() {
        let mut flags: Vec<&str> = Vec::new();
        if !toggles.agent {
            flags.push("--skip-tasks");
        }
        if !toggles.panel {
            flags.push("--skip-run");
        }
        if !toggles.plan {
            flags.push("--skip-plan");
        }
        if !toggles.network {
            flags.push("--skip-network");
        }
        if !toggles.battery {
            flags.push("--skip-battery");
        }
        if relaunch_elevated(&flags) {
            // La copia elevada continua sola; esta ventana se cierra.
            let _ = unsafe { DestroyWindow(hwnd) };
            return;
        }
        // Sin elevacion posible (UAC cancelado): se sigue en este proceso y
        // el instalador de aura-probe lo intentara de nuevo al validar.
    }
    {
        let shared = state();
        let mut guard = shared.lock().expect("estado del asistente");
        guard.page = Page::Progress;
        guard.done_code = None;
    }
    let hwnd_bits = hwnd.0 as usize;
    let (payload_root_opt, source_exe_opt) = {
        let shared = state();
        let guard = shared.lock().expect("estado del asistente");
        (guard.payload_root.clone(), guard.source_exe.clone())
    };
    let progress: aura_probe::install::ProgressLog =
        std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    {
        let shared = state();
        if let Ok(mut guard) = shared.lock() {
            guard.progress = progress.clone();
        }
    }
    std::thread::spawn(move || {
        let mut raw_args: Vec<String> = vec!["install".to_string()];
        if !toggles.agent {
            raw_args.push("--skip-tasks".to_string());
        }
        if !toggles.panel {
            raw_args.push("--skip-run".to_string());
        }
        if !toggles.plan {
            raw_args.push("--skip-plan".to_string());
        }
        if !toggles.network {
            raw_args.push("--skip-network".to_string());
        }
        if !toggles.battery {
            raw_args.push("--skip-battery".to_string());
        }
        let options = InstallOptions {
            prefix: default_prefix(),
            data_dir: product_data_dir(),
            payload_root: payload_root_opt.clone().or_else(|| {
                std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(Path::to_path_buf))
            }),
            source_exe: source_exe_opt.clone(),
            progress: Some(progress.clone()),
            dry_run: false,
            skip_tasks: !toggles.agent,
            skip_run: !toggles.panel,
            skip_plan: !toggles.plan,
            skip_network: !toggles.network,
            skip_battery: !toggles.battery,
            skip_start: false,
            elevated: true,
        };
        let code = run_install(&options, &raw_args);
        {
            let shared = state();
            let mut guard = shared.lock().expect("estado del asistente");
            guard.done_code = Some(code);
        }
        let target = HWND(hwnd_bits as *mut core::ffi::c_void);
        let _ = unsafe { PostMessageW(Some(target), UPDATE_MSG, WPARAM(0), LPARAM(0)) };
    });
}

fn invalidate(hwnd: HWND) {
    let _ = unsafe { windows::Win32::Graphics::Gdi::InvalidateRect(Some(hwnd), None, true) };
}

fn current_layout(hwnd: HWND) -> Option<(Layout, SnapshotParts)> {
    let mut client = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut client) }.is_err() {
        return None;
    }
    let dpi = match unsafe { GetDpiForWindow(hwnd) } {
        0 => 96,
        value => value,
    };
    let snapshot = {
        let shared = state();
        shared.lock().expect("estado del asistente").clone_parts()
    };
    Some((
        compute_layout(
            client.right - client.left,
            client.bottom - client.top,
            dpi,
            snapshot.page,
        ),
        snapshot,
    ))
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
        WM_MOUSEWHEEL => {
            if let Some((layout, snapshot)) = current_layout(hwnd) {
                if snapshot.page == Page::Guide {
                    let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
                    let dpi = match unsafe { GetDpiForWindow(hwnd) } {
                        0 => 96,
                        value => value,
                    };
                    let max_scroll =
                        guide_max_scroll(guide_lines().len(), guide_visible_lines(&layout, dpi));
                    let steps = (delta / 120) * 3;
                    if let Ok(mut guard) = state().lock() {
                        let cur = i32::try_from(guard.guide_scroll).unwrap_or(i32::MAX);
                        guard.guide_scroll = (cur - steps).clamp(0, max_scroll as i32) as usize;
                    }
                    invalidate(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            let mut advance = false;
            if let Ok(guard) = state().lock() {
                if guard.page == Page::Progress {
                    advance = true;
                }
            }
            if advance {
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        UPDATE_MSG => {
            let mut finish = false;
            if let Ok(mut guard) = state().lock() {
                if guard.done_code.is_some() {
                    guard.page = page_after_install(
                        guard.done_code.unwrap_or(-1),
                        guard.detected.has_battery,
                    );
                    finish = true;
                }
            }
            let _ = finish;
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i32;
            if let Some((layout, snapshot)) = current_layout(hwnd) {
                let dpi = match unsafe { GetDpiForWindow(hwnd) } {
                    0 => 96,
                    value => value,
                };
                match snapshot.page {
                    Page::Welcome => {
                        if rect_contains(&layout.next, x, y) {
                            if let Ok(mut guard) = state().lock() {
                                guard.page = Page::Components;
                            }
                            invalidate(hwnd);
                        } else if rect_contains(&layout.cancel, x, y) {
                            let _ = unsafe { DestroyWindow(hwnd) };
                        }
                    }
                    Page::Components => {
                        if rect_contains(&layout.cancel, x, y) {
                            let _ = unsafe { DestroyWindow(hwnd) };
                        } else if rect_contains(&layout.next, x, y) {
                            start_install(hwnd);
                        } else if let Some(back) = layout.back {
                            if rect_contains(&back, x, y) {
                                if let Ok(mut guard) = state().lock() {
                                    guard.page = Page::Welcome;
                                }
                                invalidate(hwnd);
                            } else if let Some(component) = hit_component(&layout, dpi, x, y) {
                                if let Ok(mut guard) = state().lock() {
                                    let has_battery = guard.detected.has_battery;
                                    toggle_flip(&mut guard.toggles, component, has_battery);
                                }
                                invalidate(hwnd);
                            }
                        } else if let Some(component) = hit_component(&layout, dpi, x, y) {
                            if let Ok(mut guard) = state().lock() {
                                let has_battery = guard.detected.has_battery;
                                toggle_flip(&mut guard.toggles, component, has_battery);
                            }
                            invalidate(hwnd);
                        }
                    }
                    Page::ConfigWindows => {
                        if rect_contains(&layout.next, x, y) {
                            if let Ok(mut guard) = state().lock() {
                                guard.page = Page::Finish;
                            }
                            invalidate(hwnd);
                        } else if rect_contains(&layout.cancel, x, y) {
                            let _ = unsafe { DestroyWindow(hwnd) };
                        } else if rect_contains(&screenshot_rects(&layout, dpi).0, x, y)
                            || rect_contains(&screenshot_rects(&layout, dpi).1, x, y)
                        {
                            open_guide(Page::ConfigWindows);
                            invalidate(hwnd);
                        }
                    }
                    Page::Guide => {
                        if rect_contains(&layout.next, x, y) {
                            if let Ok(mut guard) = state().lock() {
                                let back = guard.guide_return;
                                guard.page = back;
                            }
                            invalidate(hwnd);
                        } else if rect_contains(&layout.cancel, x, y) {
                            let _ = unsafe { DestroyWindow(hwnd) };
                        } else if rect_contains(&guide_track_rect(&layout, dpi), x, y) {
                            let track = guide_track_rect(&layout, dpi);
                            let max_scroll = guide_max_scroll(
                                guide_lines().len(),
                                guide_visible_lines(&layout, dpi),
                            );
                            let span = (track.bottom - track.top).max(1);
                            let frac = ((y - track.top) as f64 / span as f64).clamp(0.0, 1.0);
                            let target = (frac * max_scroll as f64) as usize;
                            if let Ok(mut guard) = state().lock() {
                                guard.guide_scroll = target;
                            }
                            invalidate(hwnd);
                        }
                    }
                    Page::Finish => {
                        if snapshot.done_code == Some(0) && rect_contains(&layout.next, x, y) {
                            open_guide(Page::Finish);
                            invalidate(hwnd);
                        } else if rect_contains(&layout.cancel, x, y) {
                            let _ = unsafe { DestroyWindow(hwnd) };
                        }
                    }
                    Page::Progress => {}
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let code = wparam.0 as u32;
            let snapshot = {
                let shared = state();
                shared.lock().expect("estado del asistente").clone_parts()
            };
            match snapshot.page {
                Page::Welcome => {
                    if code == u32::from(VK_RETURN.0) {
                        if let Ok(mut guard) = state().lock() {
                            guard.page = Page::Components;
                        }
                        invalidate(hwnd);
                    } else if code == 0x1B {
                        let _ = unsafe { DestroyWindow(hwnd) };
                    }
                }
                Page::Components => {
                    if code == u32::from(VK_RETURN.0) {
                        start_install(hwnd);
                    } else if code == 0x1B {
                        let _ = unsafe { DestroyWindow(hwnd) };
                    }
                }
                Page::Finish => {
                    if code == u32::from(VK_RETURN.0) || code == 0x1B {
                        let _ = unsafe { DestroyWindow(hwnd) };
                    }
                }
                Page::ConfigWindows => {
                    if code == u32::from(VK_RETURN.0) {
                        if let Ok(mut guard) = state().lock() {
                            guard.page = Page::Finish;
                        }
                        invalidate(hwnd);
                    } else if code == 0x1B {
                        let _ = unsafe { DestroyWindow(hwnd) };
                    }
                }
                Page::Guide => {
                    let dpi = match unsafe { GetDpiForWindow(hwnd) } {
                        0 => 96,
                        value => value,
                    };
                    let visible = current_layout(hwnd)
                        .map_or(10, |(layout, _)| guide_visible_lines(&layout, dpi));
                    let max_scroll = guide_max_scroll(guide_lines().len(), visible);
                    let mut changed = false;
                    if let Ok(mut guard) = state().lock() {
                        match code {
                            0x26 => {
                                guard.guide_scroll = guard.guide_scroll.saturating_sub(1);
                                changed = true;
                            }
                            0x28 => {
                                guard.guide_scroll =
                                    guard.guide_scroll.saturating_add(1).min(max_scroll);
                                changed = true;
                            }
                            0x21 => {
                                guard.guide_scroll = guard.guide_scroll.saturating_sub(visible);
                                changed = true;
                            }
                            0x22 => {
                                guard.guide_scroll =
                                    guard.guide_scroll.saturating_add(visible).min(max_scroll);
                                changed = true;
                            }
                            _ => {}
                        }
                    }
                    if code == u32::from(VK_RETURN.0) {
                        if let Ok(mut guard) = state().lock() {
                            let back = guard.guide_return;
                            guard.page = back;
                        }
                        invalidate(hwnd);
                    } else if code == 0x1B {
                        let _ = unsafe { DestroyWindow(hwnd) };
                    } else if changed {
                        invalidate(hwnd);
                    }
                }
                Page::Progress => {}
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
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = unsafe { KillTimer(Some(hwnd), TIMER_ID) };
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Extrae el payload incrustado a TEMP y devuelve su raiz. None si este
/// binario se compilo sin payload (modo carpeta clasico del repo).
fn extract_payload() -> Option<PathBuf> {
    if PAYLOAD_DAEMON.is_empty() {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("AuraSetup-{}", std::process::id()));
    let panel_dir = dir.join("panel");
    let guia_dir = dir.join("guia");
    std::fs::create_dir_all(&panel_dir).ok()?;
    std::fs::create_dir_all(&guia_dir).ok()?;
    std::fs::write(dir.join("Aura.exe"), PAYLOAD_DAEMON).ok()?;
    std::fs::write(panel_dir.join("Aura.Panel.exe"), PAYLOAD_PANEL).ok()?;
    if !PAYLOAD_ICON.is_empty() {
        let _ = std::fs::write(dir.join("aura.ico"), PAYLOAD_ICON);
    }
    let _ = std::fs::write(dir.join("aura-wizard.bmp"), WIZARD_BMP);
    let _ = std::fs::write(guia_dir.join("GUIA-WINDOWS.md"), GUIA_MD);
    let _ = std::fs::write(guia_dir.join("energia-bateria.png"), GUIA_PNG_ENERGIA);
    let _ = std::fs::write(
        guia_dir.join("recomendaciones.png"),
        GUIA_PNG_RECOMENDACIONES,
    );
    let _ = std::fs::write(guia_dir.join("GUIA-WINDOWS.pdf"), GUIA_PDF);
    let _ = std::fs::write(guia_dir.join("energia-bateria.bmp"), GUIA_BMP);
    let _ = std::fs::write(guia_dir.join("energia-top.bmp"), GUIA_TOP_BMP);
    let _ = std::fs::write(guia_dir.join("energia-bottom.bmp"), GUIA_BOTTOM_BMP);
    Some(dir)
}

fn load_wizard_bitmap_value(payload_dir: Option<&Path>) -> usize {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("aura-wizard.bmp"));
        }
    }
    if let Some(dir) = payload_dir {
        candidates.push(dir.join("aura-wizard.bmp"));
    }
    for path in &candidates {
        if !path.is_file() {
            continue;
        }
        use std::os::windows::ffi::OsStrExt;
        let wide_path: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        if let Ok(handle) = unsafe {
            LoadImageW(
                None,
                PCWSTR(wide_path.as_ptr()),
                IMAGE_BITMAP,
                0,
                0,
                LR_LOADFROMFILE,
            )
        } {
            return handle.0 as usize;
        }
    }
    0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let auto = has("--auto");
    let detected = detect();
    let toggles = Toggles {
        agent: !has("--skip-tasks"),
        panel: !has("--skip-run"),
        plan: !has("--skip-plan"),
        network: !has("--skip-network"),
        battery: has_battery_default(&detected) && !has("--skip-battery"),
    };
    let extracted = extract_payload();
    let wizard = WizardState {
        page: if auto { Page::Progress } else { Page::Welcome },
        toggles,
        detected,
        done_code: None,
        payload_root: extracted.clone(),
        source_exe: extracted.as_ref().map(|d| d.join("Aura.exe")),
        progress: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
        guide_scroll: 0,
        guide_return: Page::Finish,
    };
    let _ = STATE.set(Arc::new(Mutex::new(wizard)));
    let _ = BITMAP_WIZARD.set(load_wizard_bitmap_value(extracted.as_deref()));
    let _ = GUIA_BITMAP.set(extracted.as_ref().map_or(0, |d| {
        load_bitmap_file(&d.join("guia").join("energia-top.bmp"))
    }));
    let _ = GUIA_BITMAP_BOTTOM.set(extracted.as_ref().map_or(0, |d| {
        load_bitmap_file(&d.join("guia").join("energia-bottom.bmp"))
    }));

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = match GetModuleHandleW(None) {
            Ok(instance) => instance,
            Err(_) => return,
        };
        let class = w!("AuraSetup");
        let window_class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: HINSTANCE(instance.0),
            hIcon: LoadIconW(
                None,
                windows::Win32::UI::WindowsAndMessaging::IDI_APPLICATION,
            )
            .unwrap_or_default(),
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
            w!("Instalación de Aura"),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            scale(680, dpi),
            scale(500, dpi),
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
        let dark = BOOL(1);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark).cast::<core::ffi::c_void>(),
            u32::try_from(std::mem::size_of::<BOOL>()).unwrap_or(0),
        );
        let caption = BG;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR,
            (&raw const caption).cast::<core::ffi::c_void>(),
            u32::try_from(std::mem::size_of::<COLORREF>()).unwrap_or(0),
        );
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = UpdateWindow(hwnd);
        let _timer = SetTimer(Some(hwnd), TIMER_ID, TIMER_MS, None);

        if auto {
            start_install(hwnd);
        }

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        let _ = KillTimer(Some(hwnd), TIMER_ID);
    }
}

fn has_battery_default(detected: &Detected) -> bool {
    detected.has_battery
}

#[cfg(test)]
mod tests {
    use super::{
        Component, Layout, Page, Toggles, battery_present, button_rects, component_row,
        compute_layout, guide_lines, guide_max_scroll, hit_component, page_after_install,
        screenshot_rects,
    };
    use aura_probe::corpus::Mode;

    #[test]
    fn battery_flag_detection() {
        assert!(!battery_present(128));
        assert!(battery_present(1));
        assert!(battery_present(6));
    }

    #[test]
    fn buttons_fit_inside_window() {
        let (back, next, cancel) = button_rects(680, 500, 96);
        assert!(back.right <= next.left);
        assert!(next.right <= cancel.left);
        assert!(cancel.right < 680);
        assert!(cancel.bottom <= 500 - 20);
    }

    #[test]
    fn page_after_install_depends_on_battery() {
        assert_eq!(page_after_install(0, true), Page::ConfigWindows);
        assert_eq!(page_after_install(0, false), Page::Finish);
        assert_eq!(page_after_install(1, true), Page::Finish);
    }

    #[test]
    fn screenshot_rects_fit_and_keep_aspect() {
        let layout = compute_layout(680, 500, 96, Page::ConfigWindows);
        let (top, bottom) = screenshot_rects(&layout, 96);
        assert!(top.right > top.left && bottom.bottom > bottom.top);
        assert!(top.left >= layout.content.left);
        assert!(bottom.right <= layout.content.right);
        assert!(bottom.bottom <= layout.next.top - 66);
        assert!(top.bottom < bottom.top);
        let top_h = top.bottom - top.top;
        let bottom_h = bottom.bottom - bottom.top;
        assert!((top_h - (top.right - top.left) * 50 / 280).abs() <= 1);
        assert!((bottom_h - (bottom.right - bottom.left) * 40 / 245).abs() <= 1);
    }

    #[test]
    fn guide_lines_are_clean_and_wrapped() {
        let lines = guide_lines();
        assert!(lines.len() > 40, "lineas: {}", lines.len());
        assert!(lines.iter().any(|(_, kind)| *kind == 2));
        for (text, kind) in lines.iter() {
            assert!(!text.contains("**"), "marcado en: {text}");
            assert!(!text.contains("]("), "enlace en: {text}");
            if *kind == 0 {
                assert!(text.chars().count() <= 66, "linea larga: {text}");
            }
        }
    }

    #[test]
    fn guide_scroll_range_clamps() {
        assert_eq!(guide_max_scroll(100, 18), 82);
        assert_eq!(guide_max_scroll(10, 18), 0);
    }

    #[test]
    fn component_hits_toggle_the_right_rows() {
        let layout = Layout {
            branding: windows::Win32::Foundation::RECT::default(),
            content: windows::Win32::Foundation::RECT {
                left: 228,
                top: 24,
                right: 656,
                bottom: 400,
            },
            back: None,
            next: windows::Win32::Foundation::RECT::default(),
            cancel: windows::Win32::Foundation::RECT::default(),
            rows_top: 116,
            row_h: 46,
        };
        let row = component_row(&layout, 96, 3);
        let hit = hit_component(
            &layout,
            96,
            (row.left + row.right) / 2,
            (row.top + row.bottom) / 2,
        );
        assert_eq!(hit, Some(Component::Network));
        assert_eq!(hit_component(&layout, 96, 1, 1), None);
        let _ = Mode::Auto;
    }

    #[test]
    fn battery_row_disabled_without_battery() {
        let mut toggles = Toggles {
            agent: true,
            panel: true,
            plan: true,
            network: true,
            battery: true,
        };
        super::toggle_flip(&mut toggles, Component::Battery, false);
        assert!(toggles.battery);
        super::toggle_flip(&mut toggles, Component::Battery, true);
        assert!(!toggles.battery);
    }
}
