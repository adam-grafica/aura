//! Lectura del corpus JSONL congelado del oráculo .NET, para el replay de paridad.
//!
//! No se usa serde: el esquema es fijo y se parsea línea a línea buscando claves exactas.
//! La hora ISO-8601 con desplazamiento se convierte a milisegundos de época con la
//! aritmética civil de Hinnant: no depende de ninguna librería de fechas.

#![forbid(unsafe_code)]

use std::fmt::Write as _;

use crate::snapshot::{Sensors, Source};

/// Cabecera del corpus: solo lo que el replay necesita de la configuración.
/// El hash se conserva tal cual para informar si la cabecera está intacta.
#[derive(Clone, Debug)]
pub struct Config {
    /// Brillo de corriente alterna 0–100.
    pub ac_brightness: i32,
    /// Brillo de batería 0–100.
    pub dc_brightness: i32,
    /// Brillo en reposo 0–100.
    pub idle_dim_brightness: i32,
    /// Segundos de inactividad hasta el brillo en reposo.
    pub idle_dim_after_ms: i128,
    /// Umbral de CPU del primer plano para la demanda, 0–100.
    pub demand_enter_foreground_cpu_percent: i32,
    /// Umbral de CPU total para la demanda, 0–100.
    pub demand_enter_total_cpu_percent: i32,
    /// Demanda sostenida para entrar, en segundos.
    pub demand_enter_after_ms: i128,
    /// Ventana de calma tras la demanda, en segundos.
    pub demand_release_after_ms: i128,
    /// Batería por debajo de la cual se exige Eco, 0–100.
    pub battery_eco_percent: i32,
    /// Batería crítica: pide hibernación, 0–100.
    pub battery_critical_percent: i32,
    /// Umbral de temperatura que fija el modo equilibrado.
    pub thermal_throttle_c: f64,
    /// Temperatura a la que se recupera.
    pub thermal_recover_c: f64,
    /// Reajuste de overlay, en segundos.
    pub reconcile_every_ms: i128,
    /// Gracia antes de corregir un desvío, en segundos.
    pub drift_grace_ms: i128,
    /// Si el `EcoQoS` de fondo se habilita.
    pub enable_eco_qos: bool,
    /// Nivel del primer plano: "off", "above" o "high".
    pub foreground_boost: String,
    /// Cola de CPU para pasar a presión alta.
    pub pressure_elevated_queue_length: f64,
    /// Cola de CPU para pasar a presión crítica.
    pub pressure_critical_queue_length: f64,
    /// DPC para pasar a presión alta.
    pub pressure_elevated_dpc_percent: f64,
    /// DPC para pasar a presión crítica.
    pub pressure_critical_dpc_percent: f64,
    /// Presión sostenida para escalar, en segundos.
    pub pressure_enter_dwell_ms: i128,
    /// Calma sostenida para soltar, en segundos.
    pub pressure_release_dwell_ms: i128,
    /// Trabajo autonomo: pantalla/suspension/hibernacion nunca (CA y CC).
    pub autonomous_work: bool,
    /// Modo juego: con un juego conocido en primer plano, prioridad `High`
    /// sostenida, sin atenuar por reposo ni hibernar.
    pub game_mode: bool,
    /// Hash de la configuración incrustada, tal cual el oráculo.
    pub config_hash: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            ac_brightness: 90,
            dc_brightness: 55,
            idle_dim_brightness: 30,
            idle_dim_after_ms: 120_000,
            demand_enter_foreground_cpu_percent: 20,
            demand_enter_total_cpu_percent: 50,
            demand_enter_after_ms: 2_000,
            demand_release_after_ms: 20_000,
            battery_eco_percent: 25,
            battery_critical_percent: 5,
            thermal_throttle_c: 90.0,
            thermal_recover_c: 80.0,
            reconcile_every_ms: 60_000,
            drift_grace_ms: 30_000,
            enable_eco_qos: true,
            foreground_boost: "above".to_string(),
            pressure_elevated_queue_length: 4.0,
            pressure_critical_queue_length: 8.0,
            pressure_elevated_dpc_percent: 5.0,
            pressure_critical_dpc_percent: 12.0,
            pressure_enter_dwell_ms: 3_000,
            pressure_release_dwell_ms: 15_000,
            autonomous_work: false,
            game_mode: true,
            config_hash: String::new(),
        }
    }
}

/// Sensores de una línea de muestra, tal como se graban en el JSONL.
/// Los `null` se mapean por defecto como en `CorpusSensors.ToSnapshot`.
#[derive(Clone, Debug, Default)]
pub struct SampleSensors {
    /// Origen de energía; `null` se graba como batería (nunca se sube por suposición).
    pub source: Option<Source>,
    /// Carga de la batería; `null` pasa a `-1`.
    pub battery_percent: Option<i32>,
    /// Descarga en mW; solo batería.
    pub discharge_rate_mw: Option<u32>,
    /// Uso total de CPU; `null` pasa a 0.
    pub cpu_total_percent: Option<f64>,
    /// CPU del primer plano; `null` pasa a 0.
    pub foreground_cpu_percent: Option<f64>,
    /// PID del primer plano; `null` pasa a 0.
    pub foreground_pid: Option<i32>,
    /// Nombre del proceso; contexto, no decide nada.
    pub foreground_exe: Option<String>,
    /// Si el usuario tocó algo; `null` pasa a falso.
    pub user_active: Option<bool>,
    /// Segundos de inactividad; `null` pasa a 0.
    pub idle_seconds: Option<f64>,
    /// Brillo del panel; `null` pasa a `-1`.
    pub brightness_percent: Option<i32>,
    /// Temperatura; si el firmware no expone la zona, no existe.
    pub temperature_c: Option<f64>,
    /// Motivos de limitación del firmware.
    pub throttle_reasons: Option<u32>,
    /// Si hay una lectura de motivos de limitación.
    pub throttle_known: bool,
    /// Cola de hilos listos del procesador.
    pub cpu_queue_length: Option<f64>,
    /// Porcentaje de tiempo en DPC.
    pub dpc_percent: Option<f64>,
    /// Procesos vivos; solo contexto.
    pub process_count: Option<u32>,
}

impl SampleSensors {
    /// Snapshot con el que decide el gobernador: los `null` caen al defecto
    /// documentado del oráculo (batería, `-1`, pid 0).
    #[must_use]
    pub fn to_snapshot(&self) -> Sensors {
        Sensors {
            source: self.source,
            battery_percent: self.battery_percent.unwrap_or(-1),
            discharge_rate_mw: self.discharge_rate_mw,
            cpu_total_percent: self.cpu_total_percent.unwrap_or(0.0),
            foreground_cpu_percent: self.foreground_cpu_percent.unwrap_or(0.0),
            foreground_pid: self.foreground_pid.unwrap_or(0),
            foreground_exe: self.foreground_exe.clone(),
            foreground_path: None,
            user_active: self.user_active.unwrap_or(false),
            idle_seconds: self.idle_seconds.unwrap_or(0.0),
            brightness_percent: self.brightness_percent.unwrap_or(-1),
            temperature_c: self.temperature_c,
            throttle_reasons: self.throttle_reasons,
            throttle_known: self.throttle_known,
            cpu_queue_length: self.cpu_queue_length,
            dpc_percent: self.dpc_percent,
            process_count: self.process_count,
        }
    }
}

impl SampleSensors {
    /// Inverso de `to_snapshot`, con las mismas reglas que `CorpusSensors.From`
    /// del oraculo: los centinelas de sin-dato (bateria y brillo en -1, pid 0 o
    /// negativo) se escriben como null, los motivos de limitacion solo van si
    /// hay lectura, y todo flotante no finito se graba como null (JSON no
    /// admite NaN ni infinitos).
    #[must_use]
    pub fn from_snapshot(s: &Sensors) -> Self {
        fn finite(v: f64) -> Option<f64> {
            if v.is_finite() { Some(v) } else { None }
        }
        Self {
            source: s.source,
            battery_percent: (s.battery_percent >= 0).then_some(s.battery_percent),
            discharge_rate_mw: s.discharge_rate_mw,
            cpu_total_percent: finite(s.cpu_total_percent),
            foreground_cpu_percent: finite(s.foreground_cpu_percent),
            foreground_pid: (s.foreground_pid > 0).then_some(s.foreground_pid),
            foreground_exe: s.foreground_exe.clone(),
            user_active: Some(s.user_active),
            idle_seconds: finite(s.idle_seconds),
            brightness_percent: (s.brightness_percent >= 0).then_some(s.brightness_percent),
            temperature_c: s.temperature_c.and_then(finite),
            throttle_reasons: if s.throttle_known {
                s.throttle_reasons
            } else {
                None
            },
            throttle_known: s.throttle_known,
            cpu_queue_length: s.cpu_queue_length.and_then(finite),
            dpc_percent: s.dpc_percent.and_then(finite),
            process_count: s.process_count,
        }
    }

    /// Objeto sensors de una linea de muestra, con el orden y los nombres
    /// del oraculo en el `JSONL` (`CorpusSensors`).
    #[must_use]
    pub fn to_json(&self) -> String {
        fn opt_i32(v: Option<i32>) -> String {
            v.map_or_else(|| "null".to_string(), |x| x.to_string())
        }
        fn opt_u32(v: Option<u32>) -> String {
            v.map_or_else(|| "null".to_string(), |x| x.to_string())
        }
        fn opt_f64(v: Option<f64>) -> String {
            v.map_or_else(|| "null".to_string(), |x| format!("{x}"))
        }
        fn opt_bool(v: Option<bool>) -> String {
            v.map_or_else(|| "null".to_string(), |x| x.to_string())
        }
        let source = match self.source {
            Some(Source::Ac) => "\"Ac\"",
            Some(Source::Battery) => "\"Battery\"",
            None => "null",
        };
        format!(
            "{{\"source\":{},\"batteryPercent\":{},\"dischargeRateMw\":{},\"cpuTotalPercent\":{},\"foregroundCpuPercent\":{},\"foregroundPid\":{},\"foregroundExe\":{},\"userActive\":{},\"idleSeconds\":{},\"brightnessPercent\":{},\"temperatureC\":{},\"throttleReasons\":{},\"throttleKnown\":{},\"cpuQueueLength\":{},\"dpcPercent\":{},\"processCount\":{}}}",
            source,
            opt_i32(self.battery_percent),
            opt_u32(self.discharge_rate_mw),
            opt_f64(self.cpu_total_percent),
            opt_f64(self.foreground_cpu_percent),
            opt_i32(self.foreground_pid),
            crate::json::opt_str(&self.foreground_exe),
            opt_bool(self.user_active),
            opt_f64(self.idle_seconds),
            opt_i32(self.brightness_percent),
            opt_f64(self.temperature_c),
            opt_u32(self.throttle_reasons),
            self.throttle_known,
            opt_f64(self.cpu_queue_length),
            opt_f64(self.dpc_percent),
            opt_u32(self.process_count),
        )
    }
}

/// Modo que veía el gobernador antes de decidir.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Automático.
    #[default]
    Auto,
    /// Rendimiento.
    Performance,
    /// Ahorro.
    Eco,
    /// En pausa.
    Pause,
}

impl Mode {
    /// Modo desde una cadena; acepta los nombres del panel sin distinguir
    /// mayúsculas y los valores numéricos del enum del oráculo.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.eq_ignore_ascii_case("Auto") || text == "0" {
            Some(Self::Auto)
        } else if text.eq_ignore_ascii_case("Performance") || text == "1" {
            Some(Self::Performance)
        } else if text.eq_ignore_ascii_case("Eco") || text == "2" {
            Some(Self::Eco)
        } else if text.eq_ignore_ascii_case("Pause") || text == "3" {
            Some(Self::Pause)
        } else {
            None
        }
    }

    /// Cadena exacta del oráculo.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Performance => "Performance",
            Self::Eco => "Eco",
            Self::Pause => "Pause",
        }
    }
}

/// Decisión congelada de una muestra, campo a campo, como en `CorpusDecision`.
#[derive(Clone, Debug, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct Decision {
    /// Modo del tick.
    pub mode: Mode,
    /// Perfil vigente al empezar.
    pub profile: String,
    /// Perfil deseado por el gobernador.
    pub desired_profile: String,
    /// Nivel de fluidez.
    pub fluidity: String,
    /// Brillo objetivo; `null` si Aura cede el control.
    pub brightness_target: Option<i32>,
    /// Si se aplicó el brillo en este tick.
    pub brightness_applied: bool,
    /// Si el control del brillo es manual.
    pub brightness_manual: bool,
    /// Si el `EcoQoS` de fondo se pidió.
    pub eco_qos_enabled: bool,
    /// Si el `EcoQoS` quedó bajo presión.
    pub eco_qos_under_pressure: bool,
    /// Si el primer plano pidió prioridad.
    pub boost_wanted: bool,
    /// Nivel de prioridad configurado.
    pub boost_level: String,
    /// Si se pidió hibernación.
    pub hibernate_requested: bool,
    /// Motivo exacto, sin reformatear.
    pub reason: String,
    /// Llamadas al actuador, en orden.
    pub actuator_calls: Vec<String>,
}

impl Decision {
    /// Pares campo/valor en el orden de `Describe()` del oráculo.
    #[must_use]
    pub fn describe(&self) -> [(&'static str, String); 14] {
        [
            ("mode", self.mode.as_str().to_string()),
            ("profile", self.profile.clone()),
            ("desiredProfile", self.desired_profile.clone()),
            ("fluidity", self.fluidity.clone()),
            (
                "brightnessTarget",
                self.brightness_target
                    .map_or_else(|| "null".to_string(), |v| v.to_string()),
            ),
            ("brightnessApplied", self.brightness_applied.to_string()),
            ("brightnessManual", self.brightness_manual.to_string()),
            ("ecoQosEnabled", self.eco_qos_enabled.to_string()),
            (
                "ecoQosUnderPressure",
                self.eco_qos_under_pressure.to_string(),
            ),
            ("boostWanted", self.boost_wanted.to_string()),
            ("boostLevel", self.boost_level.clone()),
            ("hibernateRequested", self.hibernate_requested.to_string()),
            ("reason", self.reason.clone()),
            ("actuatorCalls", self.actuator_calls.join("|")),
        ]
    }
}

/// Una línea de muestra del corpus.
#[derive(Clone, Debug)]
pub struct Sample {
    /// Índice 0-based de la muestra.
    pub index: u32,
    /// Nanosegundos de época de la muestra.
    pub at_ns: i128,
    /// Modo vigente del tick.
    pub input_mode: Mode,
    /// Sensores de la muestra.
    pub sensors: SampleSensors,
    /// Decisión grabada.
    pub decision: Decision,
}

/// Un corpus completo: cabecera y muestras.
#[derive(Clone, Debug)]
pub struct Corpus {
    /// Configuración incrustada en la cabecera.
    pub config: Config,
    /// Muestras en el orden del archivo.
    pub samples: Vec<Sample>,
}

/// Comparación de un campo a lo largo de todo el corpus.
#[derive(Clone, Debug)]
pub struct FieldCompare {
    /// Nombre del campo, tal como `Describe()`.
    pub field: &'static str,
    /// Muestras en que se comparó.
    pub compared: u32,
    /// Desaciertos en ese campo.
    pub mismatches: u32,
}

/// Primer desacierto, con los dos valores exactos.
#[derive(Clone, Debug)]
pub struct Mismatch {
    /// Índice de la muestra.
    pub index: u32,
    /// Nombre del campo.
    pub field: &'static str,
    /// Valor grabado.
    pub expected: String,
    /// Valor recalculado.
    pub actual: String,
}

/// Resultado del replay sobre todo el corpus.
#[derive(Clone, Debug)]
pub struct Replay {
    /// Muestras comparadas.
    pub samples: u32,
    /// Comparaciones por campo, en el orden de `Describe()`.
    pub fields: Vec<FieldCompare>,
    /// Desaciertos en total.
    pub total_mismatches: u32,
    /// Primer desacierto, si existe.
    pub first_mismatch: Option<Mismatch>,
}

impl Replay {
    /// Si no hubo ningún desacierto.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.total_mismatches == 0
    }

    /// JSON exacto del contrato de paridad:
    /// `{"v":1,"samples":600,"fields":[...],"totalMismatches":0,"passed":true,"firstMismatch":null}`.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(256 + self.fields.len() * 40);
        let _ = write!(out, r#"{{"v":1,"samples":{},"fields":["#, self.samples);
        for (i, field) in self.fields.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(
                out,
                r#"{{"field":"{}","compared":{},"mismatches":{}}}"#,
                field.field, field.compared, field.mismatches
            );
        }
        out.push(']');
        match &self.first_mismatch {
            Some(m) => {
                let _ = write!(
                    out,
                    r#","totalMismatches":{},"passed":false,"firstMismatch":{{"index":{},"field":"{}","expected":"{}","actual":"{}"}}"#,
                    self.total_mismatches,
                    m.index,
                    m.field,
                    crate::json::escape(&m.expected),
                    crate::json::escape(&m.actual),
                );
            }
            None => {
                let _ = write!(
                    out,
                    r#","totalMismatches":{},"passed":true,"firstMismatch":null"#,
                    self.total_mismatches
                );
            }
        }
        out.push('}');
        out
    }
}

/// Lee un corpus JSONL por línea.
///
/// # Errores
///
/// Devuelve un mensaje si una línea no empieza con `{`, si la primera línea
/// no es la cabecera o si falta el campo `at` en una muestra.
pub fn load(text: &str) -> Result<Corpus, String> {
    let mut corpus = Corpus {
        config: Config::default(),
        samples: Vec::new(),
    };
    let mut has_header = false;

    for (line_no, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if !line.starts_with('{') {
            return Err(format!(
                "línea {}: no empieza con un objeto JSON",
                line_no + 1
            ));
        }

        if !has_header {
            let kind = string_of(line, "kind");
            if kind.as_deref() != Some("header") {
                return Err(format!(
                    "línea {}: la primera línea debe ser la cabecera (kind es {kind:?})",
                    line_no + 1
                ));
            }
            has_header = true;
            parse_header(line, &mut corpus.config);
            continue;
        }

        corpus.samples.push(parse_sample(line, line_no)?);
    }

    if !has_header {
        return Err("el archivo no contiene una cabecera".to_string());
    }

    Ok(corpus)
}

fn parse_header(line: &str, config: &mut Config) {
    let Some(config_span) = object_of(line, "config") else {
        return;
    };

    config.ac_brightness = int_of(config_span, "acBrightness").unwrap_or(config.ac_brightness);
    config.dc_brightness = int_of(config_span, "dcBrightness").unwrap_or(config.dc_brightness);
    config.idle_dim_brightness =
        int_of(config_span, "idleDimBrightness").unwrap_or(config.idle_dim_brightness);
    config.idle_dim_after_ms =
        duration_ms(config_span, "idleDimAfter").unwrap_or(config.idle_dim_after_ms);
    config.demand_enter_foreground_cpu_percent =
        int_of(config_span, "demandEnterForegroundCpuPercent")
            .unwrap_or(config.demand_enter_foreground_cpu_percent);
    config.demand_enter_total_cpu_percent = int_of(config_span, "demandEnterTotalCpuPercent")
        .unwrap_or(config.demand_enter_total_cpu_percent);
    config.demand_enter_after_ms =
        duration_ms(config_span, "demandEnterAfter").unwrap_or(config.demand_enter_after_ms);
    config.demand_release_after_ms =
        duration_ms(config_span, "demandReleaseAfter").unwrap_or(config.demand_release_after_ms);
    config.battery_eco_percent =
        int_of(config_span, "batteryEcoPercent").unwrap_or(config.battery_eco_percent);
    config.battery_critical_percent =
        int_of(config_span, "batteryCriticalPercent").unwrap_or(config.battery_critical_percent);
    config.thermal_throttle_c =
        num_of(config_span, "thermalThrottleC").unwrap_or(config.thermal_throttle_c);
    config.thermal_recover_c =
        num_of(config_span, "thermalRecoverC").unwrap_or(config.thermal_recover_c);
    config.reconcile_every_ms =
        duration_ms(config_span, "reconcileEvery").unwrap_or(config.reconcile_every_ms);
    config.drift_grace_ms = duration_ms(config_span, "driftGrace").unwrap_or(config.drift_grace_ms);
    if let Some(v) = bool_of(config_span, "enableEcoQos") {
        config.enable_eco_qos = v;
    }
    if let Some(boost) = string_of(config_span, "foregroundBoost") {
        config.foreground_boost = boost;
    }
    config.pressure_elevated_queue_length = num_of(config_span, "pressureElevatedQueueLength")
        .unwrap_or(config.pressure_elevated_queue_length);
    config.pressure_critical_queue_length = num_of(config_span, "pressureCriticalQueueLength")
        .unwrap_or(config.pressure_critical_queue_length);
    config.pressure_elevated_dpc_percent = num_of(config_span, "pressureElevatedDpcPercent")
        .unwrap_or(config.pressure_elevated_dpc_percent);
    config.pressure_critical_dpc_percent = num_of(config_span, "pressureCriticalDpcPercent")
        .unwrap_or(config.pressure_critical_dpc_percent);
    config.pressure_enter_dwell_ms =
        duration_ms(config_span, "pressureEnterDwell").unwrap_or(config.pressure_enter_dwell_ms);
    config.pressure_release_dwell_ms = duration_ms(config_span, "pressureReleaseDwell")
        .unwrap_or(config.pressure_release_dwell_ms);
    if let Some(hash) = string_of(line, "configHash") {
        config.config_hash = hash;
    }
}

fn parse_sample(line: &str, line_no: usize) -> Result<Sample, String> {
    let index = int_of(line, "i").unwrap_or(0) as u32;
    let at_ns = string_of(line, "at")
        .and_then(|text| parse_iso8601(&text))
        .ok_or_else(|| format!("línea {}: el campo at no es ISO-8601", line_no + 1))?;

    let input_span = object_of(line, "input").unwrap_or(line);
    let input_mode = Mode::parse(string_of(input_span, "mode").as_deref().unwrap_or("Auto"))
        .unwrap_or(Mode::Auto);

    let mut sensors = SampleSensors::default();
    if let Some(span) = object_of(line, "sensors") {
        sensors.source = match string_of(span, "source").as_deref() {
            Some("Ac") => Some(Source::Ac),
            Some("Battery") => Some(Source::Battery),
            _ => None,
        };
        sensors.battery_percent = int_of(span, "batteryPercent");
        sensors.discharge_rate_mw = uint_of(span, "dischargeRateMw");
        sensors.cpu_total_percent = num_of(span, "cpuTotalPercent");
        sensors.foreground_cpu_percent = num_of(span, "foregroundCpuPercent");
        sensors.foreground_pid = int_of(span, "foregroundPid");
        sensors.foreground_exe = string_of(span, "foregroundExe");
        sensors.user_active = bool_of(span, "userActive");
        sensors.idle_seconds = num_of(span, "idleSeconds");
        sensors.brightness_percent = int_of(span, "brightnessPercent");
        sensors.temperature_c = num_of(span, "temperatureC");
        sensors.throttle_reasons = uint_of(span, "throttleReasons");
        sensors.throttle_known = bool_of(span, "throttleKnown").unwrap_or(false);
        sensors.cpu_queue_length = num_of(span, "cpuQueueLength");
        sensors.dpc_percent = num_of(span, "dpcPercent");
        sensors.process_count = uint_of(span, "processCount");
    }

    let mut decision = Decision::default();
    if let Some(span) = object_of(line, "decision") {
        decision.mode =
            Mode::parse(string_of(span, "mode").as_deref().unwrap_or("Auto")).unwrap_or(Mode::Auto);
        decision.profile = string_of(span, "profile").unwrap_or_default();
        decision.desired_profile = string_of(span, "desiredProfile").unwrap_or_default();
        decision.fluidity = string_of(span, "fluidity").unwrap_or_default();
        decision.brightness_target = int_of(span, "brightnessTarget");
        decision.brightness_applied = bool_of(span, "brightnessApplied").unwrap_or(false);
        decision.brightness_manual = bool_of(span, "brightnessManual").unwrap_or(false);
        decision.eco_qos_enabled = bool_of(span, "ecoQosEnabled").unwrap_or(false);
        decision.eco_qos_under_pressure = bool_of(span, "ecoQosUnderPressure").unwrap_or(false);
        decision.boost_wanted = bool_of(span, "boostWanted").unwrap_or(false);
        decision.boost_level = string_of(span, "boostLevel").unwrap_or_default();
        decision.hibernate_requested = bool_of(span, "hibernateRequested").unwrap_or(false);
        decision.reason = string_of(span, "reason").unwrap_or_default();
        decision.actuator_calls = strings_of(span, "actuatorCalls");
    }

    Ok(Sample {
        index,
        at_ns,
        input_mode,
        sensors,
        decision,
    })
}

/// Busca la clave exacta `"key":` y devuelve la posición del inicio del valor.
fn find_key(text: &str, key: &str) -> Option<usize> {
    let needle = format!(r#""{key}":"#);
    let pos = text.find(&needle)?;
    // pos points to the opening quote of the key.
    // Skip past: "key":  →  pos + key.len() + 3  (quote + key + quote + colon)
    let skip = key.len() + 3;
    Some(pos + skip)
}

pub(crate) fn string_of(text: &str, key: &str) -> Option<String> {
    let start = find_key(text, key)?;
    let value = &text[start..];
    let bytes = value.as_bytes();
    // Skip any whitespace before the value.
    let ws = bytes
        .iter()
        .take_while(|b| **b == b' ' || **b == b'\t')
        .count();
    let value = &value[ws..];
    let bytes = value.as_bytes();
    let first = *bytes.first()?;
    if first == b'n' {
        return None; // null
    }
    if first == b'"' {
        return Some(read_string(value));
    }
    let mut end = 0;
    while end < bytes.len() && !matches!(bytes[end], b',' | b'}' | b']') {
        end += 1;
    }
    Some(value[..end].to_string())
}
/// Lee una cadena JSON empezando en la comilla de apertura, resolviendo escapes.
///
/// Los caracteres no ASCII (UTF-8 multi-byte) se manejan correctamente: la entrada
/// ya es `&str` válida, así que se recorre por caracteres, no por bytes sueltos.
fn read_string(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 1usize; // pasa la comilla de apertura
    while i < chars.len() {
        match chars[i] {
            '"' => break,
            '\\' => {
                i += 1;
                if i >= chars.len() {
                    break;
                }
                match chars[i] {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'b' => out.push('\u{0008}'),
                    'f' => out.push('\u{000c}'),
                    '/' => out.push('/'),
                    'u' => {
                        if i + 4 >= chars.len() {
                            out.push('?');
                            break;
                        }
                        let hex: String = chars[i + 1..=i + 4].iter().collect();
                        if let Ok(code) = u32::from_str_radix(&hex, 16) {
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                        i += 4;
                    }
                    _ => {}
                }
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

fn int_of(text: &str, key: &str) -> Option<i32> {
    string_of(text, key).and_then(|v| v.parse::<i32>().ok())
}

pub(crate) fn num_of(text: &str, key: &str) -> Option<f64> {
    string_of(text, key).and_then(|v| v.parse::<f64>().ok())
}

pub(crate) fn bool_of(text: &str, key: &str) -> Option<bool> {
    string_of(text, key).map(|v| v == "true")
}

fn uint_of(text: &str, key: &str) -> Option<u32> {
    string_of(text, key).and_then(|v| v.parse::<u32>().ok())
}

/// Devuelve el rango del bloque objeto de la clave `key`.
fn object_of<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let start = find_key(text, key)?;
    let value = &text[start..];
    let bytes = value.as_bytes();
    if bytes.first()? != &b'{' {
        return None;
    }
    let mut depth = 0;
    let mut in_string = false;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => in_string = !in_string,
            b'\\' if in_string => i += 1,
            b'{' if !in_string => depth += 1,
            b'}' if !in_string => {
                depth -= 1;
                if depth == 0 {
                    return Some(&value[..=i]);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Devuelve los elementos de una matriz de cadenas de la clave `key`.
fn strings_of(text: &str, key: &str) -> Vec<String> {
    let Some(start) = find_key(text, key) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = start;
    while i < bytes.len() && bytes[i] != b'[' {
        i += 1;
    }
    if i >= bytes.len() {
        return out;
    }
    i += 1;
    while i < bytes.len() {
        match bytes[i] {
            b']' => return out,
            b'"' => {
                let value = read_string(&text[i..]);
                let len = value.len();
                out.push(value);
                i += len + 2;
            }
            _ => i += 1,
        }
    }
    out
}

pub(crate) fn duration_ms(span: &str, key: &str) -> Option<i128> {
    let text = string_of(span, key)?;
    let parts: Vec<&str> = text.trim_matches('"').split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let hours = parts[0].parse::<i128>().ok()?;
    let minutes = parts[1].parse::<i128>().ok()?;
    let seconds = parts[2].parse::<i128>().ok()?;
    Some(hours * 3_600_000 + minutes * 60_000 + seconds * 1_000)
}

/// ISO-8601 con desplazamiento a nanosegundos de época (algoritmo civil de Hinnant).
pub(crate) fn parse_iso8601(text: &str) -> Option<i128> {
    let text = text.trim();
    let (main, offset_ns) = split_offset(text)?;
    let main = main.trim();
    if main.len() < 19 {
        return None;
    }

    let year = main[..4].parse::<i64>().ok()?;
    let month = main[5..7].parse::<i32>().ok()?;
    let day = main[8..10].parse::<i32>().ok()?;
    let hour = main[11..13].parse::<i32>().ok()?;
    let minute = main[14..16].parse::<i32>().ok()?;
    let second = main[17..19].parse::<i32>().ok()?;

    let mut frac_ns = 0i128;
    if main.len() > 19 && main.as_bytes()[19] == b'.' {
        let digits = &main[20..];
        let mut acc = 0i128;
        let mut count = 0i128;
        for c in digits.chars().take(9) {
            let d = i128::from(c.to_digit(10)?);
            acc = acc * 10 + d;
            count += 1;
        }
        // Normalizar a nanosegundos (9 decimales).
        if count > 9 {
            let div = 10i128.pow((count - 9) as u32);
            frac_ns = acc / div;
        } else {
            let mul = 10i128.pow((9 - count) as u32);
            frac_ns = acc * mul;
        }
    }

    let days = civil_day_number(year, month, day)?;
    let local_ns = i128::from(days) * 86_400_000_000_000
        + i128::from(hour) * 3_600_000_000_000
        + i128::from(minute) * 60_000_000_000
        + i128::from(second) * 1_000_000_000
        + frac_ns;
    // UTC = local - offset (offset negativo para zonas al oeste de UTC).
    Some(local_ns - offset_ns)
}
/// Separa la parte principal del desplazamiento `±hh:mm` o `Z`.
/// Carácteres que marcan el inicio del desplazamiento horario en ISO-8601.
const OFFSET_MARKERS: [char; 4] = ['+', '-', 'Z', 'z'];

fn split_offset(text: &str) -> Option<(String, i128)> {
    let ts = text.rfind(['T', 't'])?;
    let rest = &text[ts + 1..];
    let pos = rest.find(OFFSET_MARKERS).unwrap_or(rest.len());
    let main_part = &text[..ts + 1 + pos];
    if pos >= rest.len() {
        return Some((main_part.to_string(), 0));
    }
    let off = &rest[pos..];
    let sign_char = off.chars().next()?;
    let sign: i128 = if sign_char == '-' { -1 } else { 1 };
    let digits = off.trim_start_matches(['+', '-', 'z', 'Z']);
    let hours = digits
        .get(0..2)
        .and_then(|s| s.parse::<i128>().ok())
        .unwrap_or(0);
    let minutes = digits
        .get(3..5)
        .and_then(|s| s.parse::<i128>().ok())
        .unwrap_or(0);
    Some((
        main_part.to_string(),
        sign * (hours * 3_600_000_000_000 + minutes * 60_000_000_000),
    ))
}

/// Días desde 1970-01-01 al civil (year, month, day), algoritmo de Hinnant.
fn civil_day_number(year: i64, month: i32, day: i32) -> Option<i64> {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = i32::try_from(y.rem_euclid(400)).ok()?;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + yoe / 400;
    Some(era * 146_097 + i64::from(doe + doy) - 719_468)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_with_negative_offset_matches_utc_equivalent() {
        let v = parse_iso8601("2026-12-07T22:22:27.7283547-03:00").unwrap();
        let expected = parse_iso8601("2026-12-08T01:22:27.7283547+00:00").unwrap();
        assert_eq!(v, expected);
    }

    #[test]
    fn iso_utc_z() {
        let v = parse_iso8601("2026-12-08T01:22:27.728Z").unwrap();
        let v2 = parse_iso8601("2026-12-08T01:22:27.728+00:00").unwrap();
        assert_eq!(v, v2);
        assert!(v > 0);
    }

    #[test]
    fn iso_epoch() {
        assert_eq!(parse_iso8601("1970-01-01T00:00:00Z").unwrap(), 0);
        assert_eq!(
            parse_iso8601("1970-01-01T00:00:01Z").unwrap(),
            1_000_000_000
        );
        assert_eq!(parse_iso8601("1970-01-01T00:00:00.000000001Z").unwrap(), 1);
    }

    #[test]
    fn duration_parsing() {
        assert_eq!(
            duration_ms(r#"{"idleDimAfter":"00:02:00"}"#, "idleDimAfter"),
            Some(120_000)
        );
        assert_eq!(duration_ms(r#"{"x":"00:00:02"}"#, "x"), Some(2_000));
        assert_eq!(duration_ms(r#"{"x":"01:00:00"}"#, "x"), Some(3_600_000));
    }

    #[test]
    fn load_a_minimal_corpus() {
        let jsonl = concat!(
            r#"{"v":1,"kind":"header","aura":"Aura","auraVersion":"0.0.1","startedAt":"2026-12-07T22:22:27.5325705-03:00","hz":1,"dryRun":true,"sensorSource":"SystemSensorSource","configHash":"sha256:abc","config":{"acBrightness":90,"dcBrightness":55,"idleDimBrightness":30,"idleDimAfter":"00:02:00","demandEnterForegroundCpuPercent":20,"demandEnterTotalCpuPercent":50,"demandEnterAfter":"00:00:02","demandReleaseAfter":"00:00:20","batteryEcoPercent":25,"batteryCriticalPercent":5,"thermalThrottleC":90,"thermalRecoverC":80,"reconcileEvery":"00:01:00","driftGrace":"00:00:30","enableEcoQos":true,"foregroundBoost":"above","pressureElevatedQueueLength":4,"pressureCriticalQueueLength":8,"pressureElevatedDpcPercent":5,"pressureCriticalDpcPercent":12,"pressureEnterDwell":"00:00:03","pressureReleaseDwell":"00:00:15","processRules":null,"hibernateInStandby":true,"hibernateAfter":"00:20:00"},"hardware":{"cpu":"i9","physicalCores":8,"logicalProcessors":16,"ramGb":32,"machine":"Dell","os":"Win11","osBuild":"26100","host":"pc"},"notes":"x"}"#,
            "\n",
            r#"{"v":1,"kind":"sample","i":0,"at":"2026-12-07T22:22:27.7283547-03:00","input":{"mode":"Auto"},"sensors":{"source":"Ac","batteryPercent":100,"dischargeRateMw":null,"cpuTotalPercent":0,"foregroundCpuPercent":0,"foregroundPid":2640,"foregroundExe":"Traycer","userActive":true,"idleSeconds":0.062,"brightnessPercent":90,"temperatureC":null,"throttleReasons":null,"throttleKnown":false,"cpuQueueLength":null,"dpcPercent":null,"processCount":198},"decision":{"mode":"Auto","profile":"Performance","desiredProfile":"Performance","fluidity":"Calm","brightnessTarget":90,"brightnessApplied":true,"brightnessManual":false,"ecoQosEnabled":false,"ecoQosUnderPressure":false,"boostWanted":true,"boostLevel":"AboveNormal","hibernateRequested":false,"reason":"Auto · Ac → Performance","actuatorCalls":["overlay:ded574b5-45a0-4f42-8737-46345c09c238","brightness:90"]},"cost":{"sensorMs":23.514,"tickMs":13.038},"errors":null}"#
        );
        let corpus = load(jsonl).unwrap();
        assert_eq!(corpus.config.ac_brightness, 90);
        assert_eq!(corpus.config.idle_dim_after_ms, 120_000);
        assert_eq!(corpus.config.demand_enter_after_ms, 2_000);
        assert_eq!(corpus.config.pressure_enter_dwell_ms, 3_000);
        assert!(corpus.config.enable_eco_qos);
        assert_eq!(corpus.config.foreground_boost, "above");
        assert_eq!(corpus.samples.len(), 1);
        let s = &corpus.samples[0];
        assert_eq!(s.index, 0);
        assert_eq!(s.input_mode, Mode::Auto);
        assert_eq!(s.sensors.to_snapshot().battery_percent, 100);
        assert_eq!(s.decision.brightness_target, Some(90));
        assert_eq!(s.decision.boost_level, "AboveNormal");
        assert_eq!(s.decision.actuator_calls.len(), 2);
        assert_eq!(
            s.decision.actuator_calls[0],
            "overlay:ded574b5-45a0-4f42-8737-46345c09c238"
        );
        assert_eq!(s.decision.reason, "Auto · Ac → Performance");
    }

    #[test]
    fn null_sensors_default() {
        let jsonl = concat!(
            r#"{"v":1,"kind":"header","configHash":"sha256:x","config":{}}"#,
            "\n",
            r#"{"v":1,"kind":"sample","i":0,"at":"2026-12-07T22:22:27.728Z","input":{"mode":"Auto"},"sensors":{"source":null,"batteryPercent":null,"dischargeRateMw":null,"cpuTotalPercent":null,"foregroundCpuPercent":null,"foregroundPid":null,"foregroundExe":null,"userActive":null,"idleSeconds":null,"brightnessPercent":null,"temperatureC":null,"throttleReasons":null,"throttleKnown":false,"cpuQueueLength":null,"dpcPercent":null,"processCount":null},"decision":{"mode":"Auto","profile":"Eco","desiredProfile":"Eco","fluidity":"Calm","brightnessTarget":null,"brightnessApplied":false,"brightnessManual":false,"ecoQosEnabled":false,"ecoQosUnderPressure":false,"boostWanted":false,"boostLevel":"AboveNormal","hibernateRequested":false,"reason":"inicio","actuatorCalls":[]},"cost":{"sensorMs":0,"tickMs":0},"errors":null}"#
        );
        let corpus = load(jsonl).unwrap();
        let snap = corpus.samples[0].sensors.to_snapshot();
        assert_eq!(snap.source, None);
        assert_eq!(snap.battery_percent, -1);
        assert_eq!(snap.foreground_pid, 0);
        assert!(!snap.user_active);
        assert_eq!(snap.brightness_percent, -1);
    }

    #[test]
    fn replay_real_corpus_file() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../artifacts/corpus/aura-corpus-2026-12-08-ac-600s.jsonl"
        );
        let text = std::fs::read_to_string(path).expect("corpus file");
        let corpus = load(&text).expect("parse corpus");
        assert_eq!(corpus.samples.len(), 600);
        // Verify sample 0 key fields
        let s0 = &corpus.samples[0];
        assert_eq!(s0.index, 0);
        assert_eq!(s0.input_mode, Mode::Auto);
        assert_eq!(s0.decision.brightness_target, Some(90));
        assert_eq!(s0.decision.boost_level, "AboveNormal");
        assert_eq!(s0.decision.actuator_calls.len(), 2);
        assert_eq!(s0.decision.reason, "Auto · Ac → Performance");
        // Verify header config
        assert_eq!(corpus.config.ac_brightness, 90);
        assert_eq!(corpus.config.idle_dim_after_ms, 120_000);
        assert_eq!(corpus.config.pressure_enter_dwell_ms, 3_000);
        assert!(corpus.config.enable_eco_qos);
        assert_eq!(corpus.config.foreground_boost, "above");
    }

    #[test]
    fn replay_full_corus_parity() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../artifacts/corpus/aura-corpus-2026-12-08-ac-600s.jsonl"
        );
        let text = std::fs::read_to_string(path).expect("corpus file");
        let replay = crate::engine::replay::replay_text(&text).expect("replay");
        eprintln!("total_mismatches = {}", replay.total_mismatches);
        for f in &replay.fields {
            if f.mismatches > 0 {
                eprintln!("  {} : {} / {}", f.field, f.mismatches, f.compared);
            }
        }
        if let Some(m) = &replay.first_mismatch {
            eprintln!(
                "first: index={} field={} expected={:?} actual={:?}",
                m.index, m.field, m.expected, m.actual
            );
        }
        assert!(
            replay.passed(),
            "replay has mismatches: {}",
            replay.total_mismatches
        );
    }

    #[test]
    fn replay_json_shape() {
        let replay = Replay {
            samples: 600,
            fields: vec![FieldCompare {
                field: "profile",
                compared: 600,
                mismatches: 0,
            }],
            total_mismatches: 0,
            first_mismatch: None,
        };
        assert_eq!(
            replay.to_json(),
            r#"{"v":1,"samples":600,"fields":[{"field":"profile","compared":600,"mismatches":0}],"totalMismatches":0,"passed":true,"firstMismatch":null}"#
        );
        let with_mismatch = Replay {
            samples: 1,
            fields: vec![FieldCompare {
                field: "reason",
                compared: 1,
                mismatches: 1,
            }],
            total_mismatches: 1,
            first_mismatch: Some(Mismatch {
                index: 0,
                field: "reason",
                expected: "a".into(),
                actual: "b".into(),
            }),
        };
        let json = with_mismatch.to_json();
        assert!(json.contains(r#""passed":false"#));
        assert!(json.contains(r#""firstMismatch":{"index":0,"field":"reason","#));
    }
}
