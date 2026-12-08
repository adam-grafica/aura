//! Instantánea con el mismo esquema que `SensorSnapshot` del oráculo .NET.
#![forbid(unsafe_code)]

use std::fmt::Write as _;

/// Origen de energía, con la misma semántica que `PowerStatusMapper.Source`:
/// cualquier cosa que no sea "en línea" se considera batería.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Ac,
    Battery,
}

impl Source {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ac => "Ac",
            Self::Battery => "Battery",
        }
    }
}

/// Una lectura completa. Cada campo opcional refleja "no se pudo leer", nunca un cero inventado.
#[derive(Clone, Debug, Default)]
pub struct Sensors {
    pub source: Option<Source>,
    pub battery_percent: i32,
    pub discharge_rate_mw: Option<u32>,
    pub cpu_total_percent: f64,
    pub foreground_cpu_percent: f64,
    pub foreground_pid: i32,
    pub foreground_exe: Option<String>,
    pub user_active: bool,
    pub idle_seconds: f64,
    pub brightness_percent: i32,
    pub temperature_c: Option<f64>,
    pub throttle_reasons: Option<u32>,
    pub throttle_known: bool,
    pub cpu_queue_length: Option<f64>,
    pub dpc_percent: Option<f64>,
    pub process_count: Option<u32>,
}

impl Sensors {
    /// Escribe el objeto `sensors` con el orden de campos del oráculo.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(360);
        let _ = write!(
            out,
            "{{\"source\":{},\"batteryPercent\":{},\"dischargeRateMw\":{},\"cpuTotalPercent\":{},\
             \"foregroundCpuPercent\":{},\"foregroundPid\":{},\"foregroundExe\":{},\"userActive\":{},\
             \"idleSeconds\":{},\"brightnessPercent\":{},\"temperatureC\":{},\"throttleReasons\":{},\
             \"throttleKnown\":{},\"cpuQueueLength\":{},\"dpcPercent\":{},\"processCount\":{}}}",
            match self.source {
                Some(Source::Ac) => "\"Ac\"",
                Some(Source::Battery) => "\"Battery\"",
                None => "null",
            },
            self.battery_percent,
            opt_u32(self.discharge_rate_mw),
            self.cpu_total_percent,
            self.foreground_cpu_percent,
            self.foreground_pid,
            crate::json::opt_str(&self.foreground_exe),
            self.user_active,
            self.idle_seconds,
            self.brightness_percent,
            opt_f64(self.temperature_c),
            opt_u32(self.throttle_reasons),
            self.throttle_known,
            opt_f64(self.cpu_queue_length),
            opt_f64(self.dpc_percent),
            opt_u32(self.process_count),
        );
        out
    }
}

fn opt_u32(value: Option<u32>) -> String {
    value.map_or_else(|| "null".to_string(), |v| v.to_string())
}

fn opt_f64(value: Option<f64>) -> String {
    value.map_or_else(|| "null".to_string(), |v| format!("{v}"))
}
