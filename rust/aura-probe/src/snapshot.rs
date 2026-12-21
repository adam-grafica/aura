//! Instantánea con el mismo esquema que `SensorSnapshot` del oráculo .NET.
#![forbid(unsafe_code)]

use std::fmt::Write as _;

/// Origen de energía, con la misma semántica que `PowerStatusMapper.Source`:
/// cualquier cosa que no sea "en línea" se considera batería.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Enchufado a la red.
    Ac,
    /// Con batería (incluye "desconocido": el oráculo lo trata igual).
    Battery,
}

impl Source {
    /// Cadena exacta que espera el JSON del oráculo (`Ac` o `Battery`).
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
    /// Origen de energía; `None` si ni siquiera eso se pudo leer.
    pub source: Option<Source>,
    /// Carga de la batería 0–100; `-1` significa "sin dato", como el oráculo.
    pub battery_percent: i32,
    /// Descarga en mW del driver (solo en batería); `None` en corriente alterna.
    pub discharge_rate_mw: Option<u32>,
    /// Uso total de CPU 0–100 entre las dos últimas muestras.
    pub cpu_total_percent: f64,
    /// Parte de la CPU que gastó el proceso en primer plano, 0–100.
    pub foreground_cpu_percent: f64,
    /// PID de la ventana en primer plano; `-1` si no hay ninguna.
    pub foreground_pid: i32,
    /// Nombre del proceso en primer plano, sin ruta ni extensión.
    pub foreground_exe: Option<String>,
    /// Ruta completa del ejecutable en primer plano. No se serializa: el
    /// contrato JSON del oráculo no la incluye y solo la usa el modo juego.
    pub foreground_path: Option<String>,
    /// Verdadero si el usuario tocó algo en los últimos 2 s.
    pub user_active: bool,
    /// Segundos desde la última entrada del usuario.
    pub idle_seconds: f64,
    /// Brillo del panel 0–100; `-1` significa "sin dato", como el oráculo.
    pub brightness_percent: i32,
    /// Temperatura de la zona térmica en grados, redondeada a dos decimales.
    pub temperature_c: Option<f64>,
    /// Máscara de motivos de limitación del firmware.
    pub throttle_reasons: Option<u32>,
    /// Verdadero si `throttle_reasons` tiene una lectura (aunque valga cero).
    pub throttle_known: bool,
    /// Longitud de la cola del procesador: hilos listos esperando CPU. Instantánea.
    pub cpu_queue_length: Option<f64>,
    /// Porcentaje de tiempo en DPC (trabajo diferido del núcleo).
    pub dpc_percent: Option<f64>,
    /// Procesos vivos en el sistema.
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

#[cfg(test)]
mod tests {
    use super::{Sensors, Source};

    /// Las claves en el orden en que aparecen en el JSON.
    fn keys(json: &str) -> Vec<String> {
        let bytes = json.as_bytes();
        let mut out = Vec::new();
        let mut index = 0;

        while index < bytes.len() {
            // Una comilla escapada pertenece a un valor, no abre una clave.
            if bytes[index] == b'"' && (index == 0 || bytes[index - 1] != b'\\') {
                let start = index + 1;
                let mut end = start;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_')
                {
                    end += 1;
                }
                if end < bytes.len() && bytes[end] == b'"' && bytes.get(end + 1) == Some(&b':') {
                    out.push(json[start..end].to_string());
                    index = end + 1;
                    continue;
                }
            }
            index += 1;
        }

        out
    }

    #[test]
    fn json_has_the_oracle_fields_in_order() {
        let json = Sensors::default().to_json();
        assert_eq!(
            keys(&json),
            [
                "source",
                "batteryPercent",
                "dischargeRateMw",
                "cpuTotalPercent",
                "foregroundCpuPercent",
                "foregroundPid",
                "foregroundExe",
                "userActive",
                "idleSeconds",
                "brightnessPercent",
                "temperatureC",
                "throttleReasons",
                "throttleKnown",
                "cpuQueueLength",
                "dpcPercent",
                "processCount",
            ]
        );
    }

    #[test]
    fn missing_values_are_null_never_zero() {
        let json = Sensors::default().to_json();
        for key in [
            "\"source\":null",
            "\"dischargeRateMw\":null",
            "\"temperatureC\":null",
            "\"throttleReasons\":null",
            "\"cpuQueueLength\":null",
            "\"dpcPercent\":null",
            "\"processCount\":null",
            "\"foregroundExe\":null",
        ] {
            assert!(json.contains(key), "falta {key} en {json}");
        }
    }

    #[test]
    fn source_strings_match_the_oracle() {
        let ac = Sensors {
            source: Some(Source::Ac),
            ..Sensors::default()
        };
        assert!(ac.to_json().starts_with("{\"source\":\"Ac\""));

        let battery = Sensors {
            source: Some(Source::Battery),
            ..Sensors::default()
        };
        assert!(battery.to_json().starts_with("{\"source\":\"Battery\""));
    }

    #[test]
    fn a_quote_inside_a_value_does_not_create_a_key() {
        let sensors = Sensors {
            foreground_exe: Some("raro\"x".to_string()),
            ..Sensors::default()
        };
        let json = sensors.to_json();
        assert_eq!(keys(&json).len(), 16);
        assert!(json.contains(r#""foregroundExe":"raro\"x""#));
    }
}
