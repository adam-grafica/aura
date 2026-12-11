//! Modelo del panel y su hilo de pipe.
//!
//! El hilo conecta con el daemon, pide el estado una vez por segundo y publica
//! solo los cambios (el panel no repinta por tick). Si la conexion se cae,
//! reintenta con backoff 1/2/5/10 s y el modelo lo muestra como desconectado.
//! Los cambios de modo pedidos desde la bandeja quedan pendientes en el modelo
//! y los aplica el hilo en el siguiente ciclo.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use aura_probe::corpus::Mode;
use aura_probe::daemon::client::PipeClient;
use aura_probe::daemon::protocol::Status;
use aura_probe::json;

/// Pantalla visible del panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// Estado general: modo, perfil, bateria, CPU y conexion.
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
            Self::Bateria => "Bateria",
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
}

impl Default for PanelModel {
    fn default() -> Self {
        Self {
            status: None,
            connected: false,
            last_error: None,
            screen: Screen::Estado,
            pending_mode: None,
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

/// Pide un cambio de modo (bandeja o teclado): queda pendiente para el hilo.
pub fn request_mode(shared: &Shared, mode: Mode) {
    if let Ok(mut model) = shared.lock() {
        model.pending_mode = Some(mode);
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

fn set_status(shared: &Shared, status: Status) {
    if let Ok(mut model) = shared.lock() {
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

/// Segundos a texto corto: "45 s", "12 min 30 s", "1 h 05 min".
#[must_use]
pub fn format_duration(seconds: i32) -> String {
    let total = seconds.max(0);
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h} h {m:02} min")
    } else if m > 0 {
        format!("{m} min {s:02} s")
    } else {
        format!("{s} s")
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

fn opt_1dp(v: Option<f64>) -> String {
    v.map_or_else(|| "-".to_string(), |x| format!("{x:.1}"))
}

fn percent_or_missing(v: i32) -> String {
    if v < 0 {
        "sin dato".to_string()
    } else {
        format!("{v} %")
    }
}

/// Filas etiqueta/valor de la pantalla visible. Puro y probado: la ventana
/// solo pinta lo que esto devuelve.
#[must_use]
pub fn screen_lines(model: &PanelModel) -> Vec<(String, String)> {
    let Some(status) = &model.status else {
        let mut lines = vec![(
            "Conexion".to_string(),
            "Sin conexion con el daemon".to_string(),
        )];
        if let Some(error) = &model.last_error {
            lines.push(("Detalle".to_string(), error.clone()));
        }
        return lines;
    };
    let source = match status.source.as_str() {
        "Ac" => "Corriente alterna",
        _ => "Bateria",
    };
    let foreground = match (&status.foreground_name, status.foreground_pid) {
        (Some(name), pid) if pid > 0 => format!("{name} · PID {pid}"),
        (Some(name), _) => name.clone(),
        (None, pid) if pid > 0 => format!("PID {pid}"),
        _ => "-".to_string(),
    };
    match model.screen {
        Screen::Estado => vec![
            ("Modo".into(), status.mode.as_str().to_string()),
            ("Perfil".into(), status.profile.as_str().to_string()),
            ("Fluidez".into(), status.fluidity.as_str().to_string()),
            ("Fuente".into(), source.to_string()),
            ("Bateria".into(), percent_or_missing(status.battery_percent)),
            (
                "Brillo".into(),
                percent_or_missing(status.brightness_percent),
            ),
            (
                "CPU total".into(),
                format!("{:.1} %", status.cpu_total_percent),
            ),
            ("Primer plano".into(), foreground),
            ("Cola de CPU".into(), opt_1dp(status.queue_length)),
            ("DPC".into(), opt_1dp(status.dpc_percent)),
            (
                "Uptime daemon".into(),
                format_duration(status.daemon_uptime_seconds),
            ),
        ],
        Screen::Bateria => vec![
            ("Nivel".into(), percent_or_missing(status.battery_percent)),
            (
                "Restante".into(),
                status
                    .remaining_mwh
                    .map_or_else(|| "-".to_string(), |v| format!("{v} mWh")),
            ),
            (
                "Completa".into(),
                status
                    .full_charge_mwh
                    .map_or_else(|| "-".to_string(), |v| format!("{v} mWh")),
            ),
            (
                "Descarga".into(),
                status
                    .discharge_rate_mw
                    .map_or_else(|| "-".to_string(), |v| format!("{v} mW")),
            ),
            (
                "Potencia".into(),
                watts(status).map_or_else(|| "-".to_string(), |w| format!("{w:.1} W")),
            ),
            (
                "Autonomia".into(),
                projected_hours(status).map_or_else(|| "-".to_string(), |h| format!("{h:.1} h")),
            ),
            ("Fuente".into(), source.to_string()),
        ],
        Screen::Fluidez => vec![
            ("Nivel".into(), status.fluidity.as_str().to_string()),
            ("Cola de CPU".into(), opt_1dp(status.queue_length)),
            ("DPC".into(), opt_1dp(status.dpc_percent)),
            (
                "CPU total".into(),
                format!("{:.1} %", status.cpu_total_percent),
            ),
            (
                "CPU primer plano".into(),
                format!("{:.1} %", status.foreground_cpu_percent),
            ),
            (
                "Limitacion termica".into(),
                if !status.thermal_known {
                    "desconocida".to_string()
                } else if status.thermal_throttling {
                    "Activa".to_string()
                } else {
                    "Sin limitacion".to_string()
                },
            ),
            ("Umbrales".into(), "Alta >= 4 cola o >= 5 % DPC".to_string()),
            ("Critica".into(), ">= 8 cola o >= 12 % DPC".to_string()),
        ],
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
    format!(
        "{{\"connected\":{},\"screen\":{},\"error\":{},\"status\":{}}}",
        model.connected,
        quoted(model.screen.label()),
        opt_text(&model.last_error),
        status
    )
}

#[cfg(test)]
mod tests {
    use super::{
        PanelModel, Screen, format_duration, projected_hours, screen_lines, state_file_json, watts,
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
        }
    }

    fn find<'a>(lines: &'a [(String, String)], label: &str) -> &'a str {
        lines
            .iter()
            .find(|(l, _)| l == label)
            .map_or("", |(_, v)| v)
    }

    #[test]
    fn estado_screen_shows_core_fields() {
        let lines = screen_lines(&model_with(Screen::Estado));
        assert_eq!(find(&lines, "Modo"), "Auto");
        assert_eq!(find(&lines, "Perfil"), "Balanced");
        assert_eq!(find(&lines, "Fluidez"), "Elevated");
        assert_eq!(find(&lines, "Fuente"), "Bateria");
        assert_eq!(find(&lines, "Bateria"), "42 %");
        assert_eq!(find(&lines, "Brillo"), "55 %");
        assert_eq!(find(&lines, "Primer plano"), "code · PID 999");
        assert_eq!(find(&lines, "Uptime daemon"), "1 h 01 min");
    }

    #[test]
    fn bateria_screen_derives_power_and_autonomy() {
        let status = sample_status();
        assert_eq!(watts(&status), Some(10.0));
        assert_eq!(projected_hours(&status), Some(2.1));
        let lines = screen_lines(&model_with(Screen::Bateria));
        assert_eq!(find(&lines, "Nivel"), "42 %");
        assert_eq!(find(&lines, "Restante"), "21000 mWh");
        assert_eq!(find(&lines, "Potencia"), "10.0 W");
        assert_eq!(find(&lines, "Autonomia"), "2.1 h");
    }

    #[test]
    fn fluidez_screen_shows_pressure_state() {
        let lines = screen_lines(&model_with(Screen::Fluidez));
        assert_eq!(find(&lines, "Nivel"), "Elevated");
        assert_eq!(find(&lines, "Cola de CPU"), "4.5");
        assert_eq!(find(&lines, "Limitacion termica"), "Sin limitacion");
    }

    #[test]
    fn disconnected_model_says_so() {
        let model = PanelModel {
            last_error: Some("sin daemon en el pipe Aura.Agent.v1".to_string()),
            ..PanelModel::default()
        };
        let lines = screen_lines(&model);
        assert_eq!(find(&lines, "Conexion"), "Sin conexion con el daemon");
        assert_eq!(
            find(&lines, "Detalle"),
            "sin daemon en el pipe Aura.Agent.v1"
        );
        let json = state_file_json(&model);
        assert!(json.contains("\"connected\":false"), "json: {json}");
        assert!(json.contains("\"status\":null"), "json: {json}");
    }

    #[test]
    fn duration_formatting() {
        assert_eq!(format_duration(0), "0 s");
        assert_eq!(format_duration(45), "45 s");
        assert_eq!(format_duration(750), "12 min 30 s");
        assert_eq!(format_duration(3661), "1 h 01 min");
        assert_eq!(format_duration(-5), "0 s");
    }

    #[test]
    fn screen_cycle() {
        assert_eq!(Screen::Estado.next(), Screen::Bateria);
        assert_eq!(Screen::Fluidez.next(), Screen::Estado);
        assert_eq!(Screen::Estado.prev(), Screen::Fluidez);
        assert_eq!(Screen::all().len(), 3);
    }

    #[test]
    fn state_file_json_contains_live_fields() {
        let json = state_file_json(&model_with(Screen::Estado));
        assert!(json.contains("\"connected\":true"), "json: {json}");
        assert!(json.contains("\"BatteryPercent\":42"), "json: {json}");
        assert!(json.contains("\"Mode\":\"Auto\""), "json: {json}");
    }
}
