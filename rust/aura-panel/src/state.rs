//! Modelo del panel y su hilo de pipe.
//!
//! El hilo conecta con el daemon, pide el estado una vez por segundo y publica
//! solo los cambios (el panel no repinta por tick). Si la conexion se cae,
//! reintenta con backoff 1/2/5/10 s y el modelo lo muestra como desconectado.
//! Los cambios de modo pedidos (bandeja o pills) quedan pendientes en el modelo
//! y los aplica el hilo en el siguiente ciclo.
//!
//! Los textos de pantalla replican los del panel WPF del oraculo (mismos
//! formatos de vatios, autonomia, salud, presion y termica).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aura_probe::corpus::Mode;
use aura_probe::daemon::client::PipeClient;
use aura_probe::daemon::protocol::Status;
use aura_probe::engine::{Fluidity, PowerProfile};
use aura_probe::json;
use aura_probe::snapshot::Source;
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE, WINHTTP_OPEN_REQUEST_FLAGS, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts,
};

/// Color RGB del anillo y la fluidez, como los recursos del panel WPF.
pub type Rgb = (u8, u8, u8);
/// Acento azul del tema.
pub const ACCENT: Rgb = (0x6A, 0xA9, 0xFF);
/// Verde de estado bueno.
pub const GOOD: Rgb = (0x7B, 0xD8, 0x8F);
/// Ambar de aviso.
pub const WARN: Rgb = (0xE8, 0xB2, 0x5C);
/// Rojo de estado malo.
pub const BAD: Rgb = (0xE5, 0x67, 0x4F);

/// Pantalla visible del panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// Estado general: cabecera, pills de modo y detalle como el panel WPF.
    Estado,
    /// Bateria y consumo.
    Bateria,
    /// Fluidez y presion del sistema.
    Fluidez,
}

impl Screen {
    /// Siguiente pantalla en orden circular.
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Estado => Self::Bateria,
            Self::Bateria => Self::Fluidez,
            Self::Fluidez => Self::Estado,
        }
    }

    /// Siguiente pantalla hacia atras (Shift+Tab).
    #[must_use]
    pub fn prev(self) -> Self {
        match self {
            Self::Estado => Self::Fluidez,
            Self::Bateria => Self::Estado,
            Self::Fluidez => Self::Bateria,
        }
    }

    /// Etiqueta de la pestana.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Estado => "Estado",
            Self::Bateria => "Batería",
            Self::Fluidez => "Fluidez",
        }
    }

    /// Las tres pantallas en orden, para dibujar las pestanas.
    #[must_use]
    pub fn all() -> [Self; 3] {
        [Self::Estado, Self::Bateria, Self::Fluidez]
    }
}

/// Estado compartido entre la ventana y el hilo del pipe.
#[derive(Clone, Debug)]
pub struct PanelModel {
    /// Ultimo estado recibido del daemon.
    pub status: Option<Status>,
    /// Hay conexion viva con el daemon.
    pub connected: bool,
    /// Ultimo error legible, para mostrarlo sin conexion.
    pub last_error: Option<String>,
    /// Pantalla visible.
    pub screen: Screen,
    /// Cambio de modo pedido por el usuario, pendiente de aplicar.
    pub pending_mode: Option<Mode>,
    /// PID propio, para no mostrarse a si mismo como primer plano.
    pub own_pid: u32,
    /// Historial de CPU total (una muestra por sondeo, maximo 60 s).
    pub cpu_history: VecDeque<f64>,
    /// Muestras (epoca ms, mWh restantes) de los ultimos 15 min, para la pendiente.
    pub battery_history: VecDeque<(i64, u32)>,
    /// Media exponencial de la tasa de descarga (mW), respaldo de la pendiente.
    pub discharge_ema_mw: Option<f64>,
    /// Actualizacion disponible detectada (aviso en el pie del panel).
    pub update: Option<UpdateInfo>,
}

impl Default for PanelModel {
    fn default() -> Self {
        Self {
            status: None,
            connected: false,
            last_error: None,
            screen: Screen::Estado,
            pending_mode: None,
            own_pid: 0,
            cpu_history: VecDeque::new(),
            battery_history: VecDeque::new(),
            discharge_ema_mw: None,
            update: None,
        }
    }
}

/// Estado compartido entre la ventana y el hilo del pipe.
pub type Shared = Arc<Mutex<PanelModel>>;

/// Crea el estado compartido inicial.
#[must_use]
pub fn new_shared() -> Shared {
    Arc::new(Mutex::new(PanelModel::default()))
}

/// Pide un cambio de modo (bandeja o pills): queda pendiente para el hilo.
pub fn request_mode(shared: &Shared, mode: Mode) {
    if let Ok(mut model) = shared.lock() {
        model.pending_mode = Some(mode);
    }
}

/// Anade una muestra de CPU al historial de 60 s (lo descarta por la cola).
pub fn push_cpu_history(model: &mut PanelModel, value: f64) {
    model.cpu_history.push_back(value);
    while model.cpu_history.len() > 60 {
        model.cpu_history.pop_front();
    }
}

/// Hilo del pipe: conecta, sondea cada segundo publicando solo cambios y
/// reconecta con backoff 1/2/5/10 s. `notify` despierta a la ventana para
/// repintar; no se llama si nada cambio.
pub fn run_pipe_thread(
    shared: Shared,
    pipe_name: String,
    notify: impl Fn() + Send + 'static,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let backoffs = [
            Duration::from_secs(1),
            Duration::from_secs(2),
            Duration::from_secs(5),
            Duration::from_secs(10),
        ];
        let mut attempt: usize = 0;
        loop {
            let mut client = match PipeClient::connect(&pipe_name, Duration::from_secs(2)) {
                Ok(client) => client,
                Err(error) => {
                    set_connection(&shared, false, Some(error.to_string()));
                    notify();
                    let wait = backoffs[attempt.min(backoffs.len() - 1)];
                    attempt += 1;
                    std::thread::sleep(wait);
                    continue;
                }
            };
            attempt = 0;
            set_connection(&shared, true, None);
            notify();
            let mut last_status: Option<Status> = None;
            loop {
                let pending = take_pending_mode(&shared);
                let result = match pending {
                    Some(mode) => client.set_mode(mode.as_str()),
                    None => client.status(),
                };
                match result {
                    Ok(status) => {
                        let changed = last_status.as_ref() != Some(&status);
                        set_status(&shared, status.clone());
                        last_status = Some(status);
                        if changed {
                            notify();
                        }
                    }
                    Err(error) => {
                        set_connection(&shared, false, Some(error.to_string()));
                        notify();
                        break;
                    }
                }
                // Duerme en rebanadas: un cambio de modo pendiente despierta ya.
                for _ in 0..10 {
                    if has_pending_mode(&shared) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    })
}

fn set_connection(shared: &Shared, connected: bool, error: Option<String>) {
    if let Ok(mut model) = shared.lock() {
        model.connected = connected;
        model.last_error = error;
        if !connected {
            model.status = None;
        }
    }
}

fn epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn set_status(shared: &Shared, status: Status) {
    if let Ok(mut model) = shared.lock() {
        push_cpu_history(&mut model, status.cpu_total_percent);
        if let Some(remaining) = status.remaining_mwh {
            push_battery_sample(&mut model, remaining, epoch_ms());
        }
        if let Some(rate) = status.discharge_rate_mw.filter(|r| *r > 0) {
            push_discharge_ema(&mut model, rate);
        }
        model.status = Some(status);
        model.connected = true;
        model.last_error = None;
    }
}

fn take_pending_mode(shared: &Shared) -> Option<Mode> {
    shared
        .lock()
        .ok()
        .and_then(|mut model| model.pending_mode.take())
}

fn has_pending_mode(shared: &Shared) -> bool {
    shared
        .lock()
        .is_ok_and(|model| model.pending_mode.is_some())
}

/// Duracion como el panel WPF: "0 min", "12 min", "1 h 1 min".
#[must_use]
pub fn format_duration(seconds: i32) -> String {
    let total = seconds.max(0);
    let h = total / 3600;
    let m = (total % 3600) / 60;
    if h >= 1 {
        format!("{h} h {m} min")
    } else {
        format!("{} min", total / 60)
    }
}

/// Autonomia formateada como el panel WPF (horas del TimeSpan, minutos a 2 digitos).
#[must_use]
pub fn format_hours(hours: f64) -> String {
    if hours >= 1.0 {
        let total_minutes = (hours * 60.0) as i64;
        format!(
            "{} h {:02} min",
            (total_minutes / 60) % 24,
            total_minutes % 60
        )
    } else {
        format!("{} min", (hours * 60.0) as i64)
    }
}

/// Potencia instantanea en W desde la descarga en mW (misma formula que el
/// campo Watts del protocolo).
#[must_use]
pub fn watts(status: &Status) -> Option<f64> {
    status
        .discharge_rate_mw
        .filter(|rate| *rate > 0)
        .map(|rate| f64::from(rate) / 1000.0)
}

/// Horas de autonomia proyectadas (misma formula que ProjectedHours).
#[must_use]
pub fn projected_hours(status: &Status) -> Option<f64> {
    match (status.remaining_mwh, status.discharge_rate_mw) {
        (Some(remaining), Some(rate)) if rate > 0 && remaining > 0 => {
            Some(f64::from(remaining) / f64::from(rate))
        }
        _ => None,
    }
}

/// Textos de la cabecera (anillo y columna derecha), como el panel WPF.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeaderTexts {
    /// Fuente de energia o estado de conexion.
    pub source: String,
    /// Vatios grandes o Enchufado.
    pub watts: String,
    /// Autonomia proyectada o su ausencia.
    pub autonomy: String,
    /// Salud de bateria derivada de restante/completa.
    pub health: String,
}

/// Anade una muestra de bateria a la ventana de 15 min de la pendiente.
pub fn push_battery_sample(model: &mut PanelModel, remaining_mwh: u32, now_ms: i64) {
    model.battery_history.push_back((now_ms, remaining_mwh));
    while let Some((t, _)) = model.battery_history.front() {
        if now_ms - *t > 900_000 {
            model.battery_history.pop_front();
        } else {
            break;
        }
    }
}

/// Suaviza la tasa de descarga instantanea (EMA, horizonte ~50 muestras).
pub fn push_discharge_ema(model: &mut PanelModel, rate_mw: u32) {
    if rate_mw == 0 {
        return;
    }
    let rate = f64::from(rate_mw);
    model.discharge_ema_mw = Some(match model.discharge_ema_mw {
        Some(ema) => ema * 0.98 + rate * 0.02,
        None => rate,
    });
}

/// Horas restantes por pendiente real de descarga: regresion lineal de los
/// mWh restantes frente al tiempo en la ventana reciente. Integra el uso
/// mixto (picos y reposo) en lugar de fiarse de la tasa instantanea, que en
/// esta maquina oscila entre 8 y 15 W entre lecturas seguidas. Devuelve None
/// sin ventana suficiente (>= 5 min y >= 10 muestras) o sin drenaje claro.
#[must_use]
pub fn slope_hours(samples: &[(i64, u32)], remaining_mwh: u32) -> Option<f64> {
    if samples.len() < 10 {
        return None;
    }
    let (t0, _) = *samples.first()?;
    let (t1, _) = *samples.last()?;
    if t1 - t0 < 300_000 {
        return None;
    }
    let n = samples.len() as f64;
    let mean_x: f64 = samples
        .iter()
        .map(|(t, _)| (*t - t0) as f64 / 1000.0)
        .sum::<f64>()
        / n;
    let mean_y: f64 = samples.iter().map(|(_, y)| f64::from(*y)).sum::<f64>() / n;
    let (mut cov, mut var) = (0.0f64, 0.0f64);
    for (t, y) in samples {
        let x = (*t - t0) as f64 / 1000.0;
        cov += (x - mean_x) * (f64::from(*y) - mean_y);
        var += (x - mean_x) * (x - mean_x);
    }
    if var <= 0.0 {
        return None;
    }
    let slope_mwh_per_s = cov / var;
    if slope_mwh_per_s >= -0.001 {
        return None;
    }
    let hours = f64::from(remaining_mwh) / -slope_mwh_per_s / 3600.0;
    if hours.is_finite() && hours > 0.0 {
        Some(hours)
    } else {
        None
    }
}

/// Autonomia estimada en horas: pendiente de 15 min si hay ventana, si no la
/// media exponencial de descarga, y como ultimo recurso la instantanea del
/// protocolo. En corriente alterna no hay autonomia que estimar.
#[must_use]
pub fn estimate_hours(model: &PanelModel, status: &Status) -> Option<f64> {
    if matches!(status.source, Source::Ac) {
        return None;
    }
    let remaining_mwh = status.remaining_mwh?;
    let samples: Vec<(i64, u32)> = model.battery_history.iter().copied().collect();
    if let Some(hours) = slope_hours(&samples, remaining_mwh) {
        return Some(hours);
    }
    if let Some(ema_mw) = model.discharge_ema_mw {
        if ema_mw >= 100.0 {
            return Some((f64::from(remaining_mwh) / 1000.0) / (ema_mw / 1000.0));
        }
    }
    projected_hours(status)
}

/// Textos de cabecera segun el modelo (sin conexion: variante offline del WPF).
#[must_use]
pub fn header_texts(model: &PanelModel) -> HeaderTexts {
    let Some(status) = &model.status else {
        return HeaderTexts {
            source: "Daemon no disponible".to_string(),
            watts: "— W".to_string(),
            autonomy: "autonomía —".to_string(),
            health: " ".to_string(),
        };
    };
    let charging = matches!(status.source, Source::Ac);
    let watts_text = if charging {
        "Enchufado".to_string()
    } else if let Some(w) = watts(status) {
        format!("{w:.1} W")
    } else {
        "— W".to_string()
    };
    let autonomy = match estimate_hours(model, status) {
        Some(hours) if !charging => format!("autonomía {}", format_hours(hours)),
        _ if charging => "sin consumo de batería".to_string(),
        _ => "autonomía —".to_string(),
    };
    let health = match (status.remaining_mwh, status.full_charge_mwh) {
        (Some(remaining), Some(full)) if full > 0 => {
            format!(
                "{:.1} Wh · {:.0} % salud",
                f64::from(remaining) / 1000.0,
                100.0 * f64::from(remaining) / f64::from(full)
            )
        }
        _ => " ".to_string(),
    };
    HeaderTexts {
        source: if charging {
            "Alimentación de red".to_string()
        } else {
            "Batería".to_string()
        },
        watts: watts_text,
        autonomy,
        health,
    }
}

/// Color del anillo segun el control BatteryRing del oraculo.
#[must_use]
pub fn ring_color(status: &Status) -> Option<Rgb> {
    if status.battery_percent < 0 {
        return None;
    }
    let pct = status.battery_percent as f64;
    let charging = matches!(status.source, Source::Ac);
    Some(if charging || pct > 40.0 {
        ACCENT
    } else if pct > 20.0 {
        WARN
    } else {
        BAD
    })
}

/// Color del texto de fluidez, como el panel WPF (Good/Warn/Bad).
#[must_use]
pub fn fluidity_color(status: &Status) -> Rgb {
    match status.fluidity {
        Fluidity::Critical => BAD,
        Fluidity::Elevated => WARN,
        Fluidity::Calm => GOOD,
    }
}

/// Etiqueta en espanol del perfil aplicado.
#[must_use]
pub fn profile_label(profile: PowerProfile) -> &'static str {
    match profile {
        PowerProfile::Performance => "Rendimiento",
        PowerProfile::Balanced => "Equilibrado",
        PowerProfile::Eco => "Eco",
    }
}

/// Etiqueta en espanol del nivel de fluidez.
#[must_use]
pub fn fluidity_label(fluidity: Fluidity) -> &'static str {
    match fluidity {
        Fluidity::Critical => "crítica",
        Fluidity::Elevated => "alta",
        Fluidity::Calm => "normal",
    }
}

/// Linea de uptime del pie de la tarjeta de detalle, como UptimeText del WPF.
#[must_use]
pub fn uptime_line(status: &Status) -> String {
    format!(
        "Daemon activo {}",
        format_duration(status.daemon_uptime_seconds)
    )
}

fn opt_1dp(v: Option<f64>) -> String {
    v.map_or_else(|| "—".to_string(), |x| format!("{x:.1}"))
}

fn percent_or_missing(v: i32) -> String {
    if v < 0 {
        "—".to_string()
    } else {
        format!("{v} %")
    }
}

fn wh_or_missing(v: Option<u32>) -> String {
    v.map_or_else(
        || "—".to_string(),
        |mwh| format!("{:.1} Wh", f64::from(mwh) / 1000.0),
    )
}

fn foreground_text(status: &Status, own_pid: u32) -> String {
    if status.foreground_pid <= 0 {
        return "—".to_string();
    }
    if own_pid != 0 && status.foreground_pid == i32::try_from(own_pid).unwrap_or(-1) {
        return "este panel".to_string();
    }
    format!(
        "{} · {}",
        status.foreground_name.as_deref().unwrap_or("proceso"),
        status.foreground_pid
    )
}

fn thermal_label(status: &Status) -> String {
    if !status.thermal_known {
        "sin muestra".to_string()
    } else if status.thermal_throttling {
        "limitando".to_string()
    } else {
        "sin limitación".to_string()
    }
}

/// Filas etiqueta/valor de la pantalla visible. Puro y probado: la ventana
/// solo pinta lo que esto devuelve (con la cabecera de header_texts siempre).
#[must_use]
pub fn screen_lines(model: &PanelModel) -> Vec<(String, String)> {
    let Some(status) = &model.status else {
        let mut lines = vec![(
            "Conexión".to_string(),
            "Sin conexión con el daemon".to_string(),
        )];
        if let Some(error) = &model.last_error {
            lines.push(("Detalle".to_string(), error.clone()));
        }
        return lines;
    };
    let charging = matches!(status.source, Source::Ac);
    match model.screen {
        Screen::Estado => vec![
            ("Perfil".into(), profile_label(status.profile).to_string()),
            (
                "Fluidez".into(),
                fluidity_label(status.fluidity).to_string(),
            ),
            (
                "Primer plano".into(),
                foreground_text(status, model.own_pid),
            ),
            (
                "Brillo".into(),
                percent_or_missing(status.brightness_percent),
            ),
            ("Térmica".into(), thermal_label(status)),
        ],
        Screen::Bateria => vec![
            ("Nivel".into(), percent_or_missing(status.battery_percent)),
            ("Restante".into(), wh_or_missing(status.remaining_mwh)),
            (
                "Capacidad completa".into(),
                wh_or_missing(status.full_charge_mwh),
            ),
            (
                "Descarga".into(),
                status
                    .discharge_rate_mw
                    .map_or_else(|| "—".to_string(), |v| format!("{v} mW")),
            ),
            (
                "Potencia".into(),
                if charging {
                    "Enchufado".to_string()
                } else {
                    watts(status).map_or_else(|| "— W".to_string(), |w| format!("{w:.1} W"))
                },
            ),
            (
                "Autonomía".into(),
                match estimate_hours(model, status) {
                    Some(hours) if !charging => format_hours(hours),
                    _ if charging => "sin consumo".to_string(),
                    _ => "—".to_string(),
                },
            ),
            (
                "Salud".into(),
                match (status.remaining_mwh, status.full_charge_mwh) {
                    (Some(r), Some(f)) if f > 0 => {
                        format!("{:.0} %", 100.0 * f64::from(r) / f64::from(f))
                    }
                    _ => "—".to_string(),
                },
            ),
        ],
        Screen::Fluidez => {
            let mut pressure_parts: Vec<String> = Vec::new();
            if let Some(queue) = status.queue_length {
                pressure_parts.push(format!("cola {queue:.1}"));
            }
            if let Some(dpc) = status.dpc_percent {
                pressure_parts.push(format!("DPC {dpc:.1} %"));
            }
            vec![
                ("Nivel".into(), fluidity_label(status.fluidity).to_string()),
                (
                    "Presión".into(),
                    if pressure_parts.is_empty() {
                        "—".to_string()
                    } else {
                        pressure_parts.join(" · ")
                    },
                ),
                (
                    "CPU total".into(),
                    format!("{:.1} %", status.cpu_total_percent),
                ),
                (
                    "CPU primer plano".into(),
                    format!("{:.1} %", status.foreground_cpu_percent),
                ),
                ("Limitación térmica".into(), thermal_label(status)),
                ("Umbrales".into(), "Alta ≥ 4 cola o ≥ 5 % DPC".to_string()),
                ("Crítica".into(), "≥ 8 cola o ≥ 12 % DPC".to_string()),
            ]
        }
    }
}

/// Aviso de actualizacion disponible (manifiesto latest.json).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    /// Version disponible, p. ej. "0.0.2".
    pub version: String,
    /// URL de descarga de la nueva version.
    pub url: String,
}

/// Compara versiones punteadas numericamente ("0.0.2" > "0.0.1").
#[must_use]
pub fn is_newer(current: &str, latest: &str) -> bool {
    fn parts(v: &str) -> Vec<u64> {
        v.split('.')
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect()
    }
    let (a, b) = (parts(current), parts(latest));
    let n = a.len().max(b.len());
    for i in 0..n {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if y != x {
            return y > x;
        }
    }
    false
}

fn manifest_string(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let start = text.find(&needle)? + needle.len();
    let rest = text[start..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => out.push(chars.next()?),
            _ => out.push(c),
        }
    }
    None
}

/// Manifiesto latest.json -> aviso si hay version mas nueva que la actual.
#[must_use]
pub fn parse_manifest(text: &str, current: &str) -> Option<UpdateInfo> {
    let version = manifest_string(text, "version")?;
    let url = manifest_string(text, "url")?;
    if is_newer(current, &version) {
        Some(UpdateInfo { version, url })
    } else {
        None
    }
}

fn split_url(url: &str) -> Option<(bool, String, u16, String)> {
    let (secure, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return None;
    };
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], rest[i..].to_string()),
        None => (rest, "/".to_string()),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty() => {
            (h.to_string(), p.parse::<u16>().ok()?)
        }
        _ => (authority.to_string(), if secure { 443 } else { 80 }),
    };
    if host.is_empty() {
        return None;
    }
    Some((secure, host, port, path))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// GET sencillo por WinHTTP con timeouts cortos (maximo 64 KiB de manifiesto).
fn http_get(url: &str) -> Option<String> {
    let (secure, host, port, path) = split_url(url)?;
    let agent_w = wide("Aura Panel");
    let host_w = wide(&host);
    let path_w = wide(&path);
    let verb_w = wide("GET");
    // SAFETY: handles cerrados en todas las rutas; los punteros a texto
    // viven mientras dura la peticion (buffers locales de esta funcion).
    unsafe {
        let session = WinHttpOpen(
            windows::core::PCWSTR(agent_w.as_ptr()),
            WINHTTP_ACCESS_TYPE(0),
            windows::core::PCWSTR::null(),
            windows::core::PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return None;
        }
        let _ = WinHttpSetTimeouts(session, 3000, 3000, 5000, 5000);
        let connect = WinHttpConnect(session, windows::core::PCWSTR(host_w.as_ptr()), port, 0);
        if connect.is_null() {
            let _ = WinHttpCloseHandle(session);
            return None;
        }
        let flags = if secure {
            WINHTTP_OPEN_REQUEST_FLAGS(0x0080_0000)
        } else {
            WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let request = WinHttpOpenRequest(
            connect,
            windows::core::PCWSTR(verb_w.as_ptr()),
            windows::core::PCWSTR(path_w.as_ptr()),
            windows::core::PCWSTR::null(),
            windows::core::PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if request.is_null() {
            let _ = WinHttpCloseHandle(connect);
            let _ = WinHttpCloseHandle(session);
            return None;
        }
        let mut result: Option<String> = None;
        if WinHttpSendRequest(request, None, None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(request, std::ptr::null_mut()).is_ok()
        {
            let mut bytes: Vec<u8> = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                let mut read = 0u32;
                match WinHttpReadData(
                    request,
                    buf.as_mut_ptr().cast(),
                    buf.len() as u32,
                    &mut read,
                ) {
                    Ok(()) if read > 0 => {
                        bytes.extend_from_slice(&buf[..read as usize]);
                        if bytes.len() > 65536 {
                            break;
                        }
                    }
                    _ => break,
                }
            }
            if !bytes.is_empty() {
                result = Some(String::from_utf8_lossy(&bytes).into_owned());
            }
        }
        let _ = WinHttpCloseHandle(request);
        let _ = WinHttpCloseHandle(connect);
        let _ = WinHttpCloseHandle(session);
        result
    }
}

/// URL del manifiesto de actualizaciones: variable de entorno en tiempo de
/// ejecucion o empaquetada en compilacion (AURA_UPDATE_URL). Sin URL, el
/// chequeo queda inerte y no se hace ninguna llamada de red.
#[must_use]
pub fn update_url() -> Option<String> {
    std::env::var("AURA_UPDATE_URL")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| option_env!("AURA_UPDATE_URL").map(str::to_string))
}

/// Hilo de chequeo de actualizaciones: al arrancar (con 3 s de margen) y
/// luego cada 24 h. Publica en el modelo y despierta a la ventana si hay
/// una version mas nueva que la actual.
pub fn run_update_thread(
    shared: Shared,
    notify: impl Fn() + Send + 'static,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3));
        loop {
            if let Some(url) = update_url() {
                if let Some(text) = http_get(&url) {
                    if let Some(info) = parse_manifest(&text, aura_probe::install::PRODUCT_VERSION)
                    {
                        let changed = {
                            let mut model = shared.lock().expect("modelo del panel");
                            let changed = model.update.as_ref() != Some(&info);
                            if changed {
                                model.update = Some(info);
                            }
                            changed
                        };
                        if changed {
                            notify();
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(24 * 60 * 60));
        }
    })
}

/// Texto del pie: el aviso manda sobre el estado de conexion.
#[must_use]
pub fn footer_status_text(model: &PanelModel) -> String {
    if let Some(info) = &model.update {
        return format!(
            "Actualizacion {} disponible - clic para descargar",
            info.version
        );
    }
    if model.connected {
        "Daemon conectado".to_string()
    } else {
        "Sin conexión con el daemon".to_string()
    }
}

/// Volcado JSON del modelo para diagnostico y pruebas (--state-file). No es
/// parte del protocolo: es la foto local de lo que el panel esta mostrando.
#[must_use]
pub fn state_file_json(model: &PanelModel) -> String {
    fn quoted(s: &str) -> String {
        format!("\"{}\"", json::escape(s))
    }
    fn opt_text(v: &Option<String>) -> String {
        v.as_ref().map_or_else(|| "null".to_string(), |s| quoted(s))
    }
    let status = match &model.status {
        None => "null".to_string(),
        Some(s) => format!(
            "{{\"Mode\":{},\"Profile\":{},\"Fluidity\":{},\"Source\":{},\"BatteryPercent\":{},\"BrightnessPercent\":{},\"CpuTotalPercent\":{:.1},\"ForegroundPid\":{},\"ForegroundName\":{},\"QueueLength\":{},\"DpcPercent\":{},\"DaemonUptimeSeconds\":{}}}",
            quoted(s.mode.as_str()),
            quoted(s.profile.as_str()),
            quoted(s.fluidity.as_str()),
            quoted(s.source.as_str()),
            s.battery_percent,
            s.brightness_percent,
            s.cpu_total_percent,
            s.foreground_pid,
            opt_text(&s.foreground_name),
            opt_1dp(s.queue_length),
            opt_1dp(s.dpc_percent),
            s.daemon_uptime_seconds,
        ),
    };
    let estimated = model
        .status
        .as_ref()
        .and_then(|s| estimate_hours(model, s))
        .map_or_else(|| "null".to_string(), |h| format!("{h:.2}"));
    format!(
        "{{\"connected\":{},\"screen\":{},\"error\":{},\"estimatedHours\":{},\"updateAvailable\":{},\"status\":{}}}",
        model.connected,
        quoted(model.screen.label()),
        opt_text(&model.last_error),
        estimated,
        model.update.is_some(),
        status
    )
}

#[cfg(test)]
mod tests {
    use super::{
        ACCENT, BAD, PanelModel, Screen, WARN, estimate_hours, fluidity_label, footer_status_text,
        format_duration, format_hours, header_texts, is_newer, parse_manifest, projected_hours,
        push_battery_sample, push_cpu_history, push_discharge_ema, ring_color, screen_lines,
        slope_hours, state_file_json, uptime_line, watts,
    };
    use aura_probe::corpus::Mode;
    use aura_probe::daemon::protocol::Status;
    use aura_probe::engine::{Fluidity, PowerProfile};
    use aura_probe::snapshot::Source;

    fn sample_status() -> Status {
        Status {
            source: Source::Battery,
            battery_percent: 42,
            remaining_mwh: Some(21_000),
            full_charge_mwh: Some(50_000),
            discharge_rate_mw: Some(10_000),
            mode: Mode::Auto,
            profile: PowerProfile::Balanced,
            fluidity: Fluidity::Elevated,
            queue_length: Some(4.5),
            dpc_percent: Some(6.0),
            brightness_percent: 55,
            temperature_c: Some(61.5),
            thermal_throttling: false,
            thermal_known: true,
            idle_seconds: 125.0,
            foreground_pid: 999,
            foreground_name: Some("code".to_string()),
            daemon_uptime_seconds: 3661,
            cpu_total_percent: 23.0,
            foreground_cpu_percent: 5.5,
        }
    }

    fn model_with(screen: Screen) -> PanelModel {
        PanelModel {
            status: Some(sample_status()),
            connected: true,
            last_error: None,
            screen,
            pending_mode: None,
            own_pid: 0,
            cpu_history: std::collections::VecDeque::new(),
            battery_history: std::collections::VecDeque::new(),
            discharge_ema_mw: None,
            update: None,
        }
    }

    fn find<'a>(lines: &'a [(String, String)], label: &str) -> &'a str {
        lines
            .iter()
            .find(|(l, _)| l == label)
            .map_or("", |(_, v)| v)
    }

    #[test]
    fn estado_screen_mirrors_wpf_detail_card() {
        let lines = screen_lines(&model_with(Screen::Estado));
        assert_eq!(find(&lines, "Perfil"), "Equilibrado");
        assert_eq!(find(&lines, "Fluidez"), "alta");
        assert_eq!(find(&lines, "Primer plano"), "code · 999");
        assert_eq!(find(&lines, "Brillo"), "55 %");
        assert_eq!(find(&lines, "Térmica"), "sin limitación");
        assert_eq!(uptime_line(&sample_status()), "Daemon activo 1 h 1 min");
    }

    #[test]
    fn own_panel_is_not_shown_as_foreground_app() {
        let mut model = model_with(Screen::Estado);
        model.own_pid = 999;
        let lines = screen_lines(&model);
        assert_eq!(find(&lines, "Primer plano"), "este panel");
    }

    #[test]
    fn bateria_screen_derives_power_autonomy_and_health() {
        let status = sample_status();
        assert_eq!(watts(&status), Some(10.0));
        assert_eq!(projected_hours(&status), Some(2.1));
        let lines = screen_lines(&model_with(Screen::Bateria));
        assert_eq!(find(&lines, "Nivel"), "42 %");
        assert_eq!(find(&lines, "Restante"), "21.0 Wh");
        assert_eq!(find(&lines, "Potencia"), "10.0 W");
        assert_eq!(find(&lines, "Autonomía"), "2 h 06 min");
        assert_eq!(find(&lines, "Salud"), "42 %");
    }

    #[test]
    fn header_texts_follow_wpf_rules() {
        let battery = header_texts(&model_with(Screen::Estado));
        assert_eq!(battery.source, "Batería");
        assert_eq!(battery.watts, "10.0 W");
        assert_eq!(battery.autonomy, "autonomía 2 h 06 min");
        assert_eq!(battery.health, "21.0 Wh · 42 % salud");

        let mut model = model_with(Screen::Estado);
        model.status.as_mut().expect("status").source = Source::Ac;
        let plugged = header_texts(&model);
        assert_eq!(plugged.source, "Alimentación de red");
        assert_eq!(plugged.watts, "Enchufado");
        assert_eq!(plugged.autonomy, "sin consumo de batería");

        let offline = header_texts(&PanelModel::default());
        assert_eq!(offline.source, "Daemon no disponible");
        assert_eq!(offline.watts, "— W");
    }

    #[test]
    fn ring_color_thresholds_match_battery_ring() {
        let mut status = sample_status();
        assert_eq!(ring_color(&status), Some(ACCENT));
        status.battery_percent = 30;
        assert_eq!(ring_color(&status), Some(WARN));
        status.battery_percent = 10;
        assert_eq!(ring_color(&status), Some(BAD));
        status.source = Source::Ac;
        assert_eq!(ring_color(&status), Some(ACCENT));
        status.battery_percent = -1;
        assert_eq!(ring_color(&status), None);
    }

    #[test]
    fn fluidez_screen_shows_pressure_and_thresholds() {
        let lines = screen_lines(&model_with(Screen::Fluidez));
        assert_eq!(find(&lines, "Nivel"), "alta");
        assert_eq!(find(&lines, "Presión"), "cola 4.5 · DPC 6.0 %");
        assert_eq!(find(&lines, "Limitación térmica"), "sin limitación");
        assert_eq!(fluidity_label(Fluidity::Calm), "normal");
    }

    #[test]
    fn disconnected_model_says_so() {
        let model = PanelModel {
            last_error: Some("sin daemon en el pipe Aura.Agent.v1".to_string()),
            ..PanelModel::default()
        };
        let lines = screen_lines(&model);
        assert_eq!(find(&lines, "Conexión"), "Sin conexión con el daemon");
        assert_eq!(
            find(&lines, "Detalle"),
            "sin daemon en el pipe Aura.Agent.v1"
        );
        let json = state_file_json(&model);
        assert!(json.contains("\"connected\":false"), "json: {json}");
        assert!(json.contains("\"status\":null"), "json: {json}");
    }

    #[test]
    fn duration_and_hours_formatting() {
        assert_eq!(format_duration(0), "0 min");
        assert_eq!(format_duration(45), "0 min");
        assert_eq!(format_duration(750), "12 min");
        assert_eq!(format_duration(3661), "1 h 1 min");
        assert_eq!(format_hours(2.1), "2 h 06 min");
        assert_eq!(format_hours(0.5), "30 min");
    }

    #[test]
    fn cpu_history_caps_at_sixty() {
        let mut model = PanelModel::default();
        for v in 0..70 {
            push_cpu_history(&mut model, f64::from(v));
        }
        assert_eq!(model.cpu_history.len(), 60);
        assert_eq!(model.cpu_history.front(), Some(&10.0));
        assert_eq!(model.cpu_history.back(), Some(&69.0));
    }

    #[test]
    fn screen_cycle() {
        assert_eq!(Screen::Estado.next(), Screen::Bateria);
        assert_eq!(Screen::Fluidez.next(), Screen::Estado);
        assert_eq!(Screen::Estado.prev(), Screen::Fluidez);
        assert_eq!(Screen::all().len(), 3);
    }

    #[test]
    fn slope_hours_uses_real_drain_trend() {
        // 60000 -> 50000 mWh en 10 min: 1000 mWh/min exactos.
        let samples: Vec<(i64, u32)> = (0..=10)
            .map(|i| (i * 60_000, (60_000 - i * 1000) as u32))
            .collect();
        let hours = slope_hours(&samples, 50_000).expect("pendiente valida");
        assert!((hours - 50.0 / 60.0).abs() < 0.01, "{hours}");
        assert_eq!(slope_hours(&samples[..3], 50_000), None);
    }

    #[test]
    fn estimate_prefers_slope_over_current_spike() {
        let mut model = model_with(Screen::Bateria);
        for i in 0..=10 {
            push_battery_sample(&mut model, (60_000 - i * 1000) as u32, i * 60_000);
        }
        let status = model.status.clone().expect("status");
        let est = estimate_hours(&model, &status).expect("estimacion");
        // Pendiente: 21000 mWh a 1000 mWh/min = 21 min; el instante darian 2,1 h.
        assert!((est - 0.35).abs() < 0.02, "{est}");
    }

    #[test]
    fn estimate_falls_back_to_smoothed_rate() {
        let mut model = model_with(Screen::Bateria);
        push_discharge_ema(&mut model, 10_000);
        model.status.as_mut().expect("s").discharge_rate_mw = Some(30_000);
        let status = model.status.clone().expect("status");
        let est = estimate_hours(&model, &status).expect("estimacion");
        assert!((est - 2.1).abs() < 0.01, "{est}");
    }

    #[test]
    fn battery_history_prunes_old_samples() {
        let mut model = PanelModel::default();
        push_battery_sample(&mut model, 50_000, 0);
        push_battery_sample(&mut model, 49_000, 16 * 60_000);
        assert_eq!(model.battery_history.len(), 1);
        assert_eq!(model.battery_history.front().map(|s| s.1), Some(49_000));
    }

    #[test]
    fn update_detection_rules() {
        assert!(is_newer("0.0.1", "0.0.2"));
        assert!(is_newer("0.0.9", "0.1.0"));
        assert!(!is_newer("0.0.1", "0.0.1"));
        assert!(!is_newer("1.0", "1.0.0"));
        let manifest = r#"{"version":"9.9.9","url":"http://127.0.0.1/x.zip"}"#;
        let info = parse_manifest(manifest, "0.0.1").expect("aviso");
        assert_eq!(info.version, "9.9.9");
        assert_eq!(info.url, "http://127.0.0.1/x.zip");
        assert_eq!(parse_manifest(manifest, "9.9.9"), None);
        assert_eq!(parse_manifest("sin json", "0.0.1"), None);
    }

    #[test]
    fn footer_prefers_update_notice() {
        let mut model = model_with(Screen::Estado);
        model.update = Some(super::UpdateInfo {
            version: "0.0.2".to_string(),
            url: "http://127.0.0.1/x.zip".to_string(),
        });
        assert!(footer_status_text(&model).contains("0.0.2"));
        model.update = None;
        assert_eq!(footer_status_text(&model), "Daemon conectado");
    }

    #[test]
    fn state_file_json_contains_live_fields() {
        let json = state_file_json(&model_with(Screen::Estado));
        assert!(json.contains("\"connected\":true"), "json: {json}");
        assert!(json.contains("\"BatteryPercent\":42"), "json: {json}");
        assert!(json.contains("\"Mode\":\"Auto\""), "json: {json}");
    }
}
