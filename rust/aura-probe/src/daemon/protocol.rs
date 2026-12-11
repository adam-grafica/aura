//! Protocolo del pipe v1, con el mismo JSON que `AuraIpc` del oráculo.
//!
//! Una línea JSON por petición y otra por respuesta. La lista de comandos es
//! cerrada (`status` y `mode`); cualquier otra cosa se rechaza sin ejecutar nada.
//! El JSON se escribe a mano porque el esquema es fijo y pequeño: no se añade
//! `serde` al binario por dos cadenas.

#![forbid(unsafe_code)]

use std::fmt::Write as _;

use crate::corpus::Mode;
use crate::engine::{Fluidity, PowerProfile};
use crate::json;
use crate::snapshot::{Sensors, Source};

/// Petición ya validada del panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Request {
    /// Comando tal como llegó, sin normalizar.
    pub(crate) command: String,
    /// Argumento opcional del comando.
    pub(crate) argument: Option<String>,
}

/// Resultado de una petición: estado o error con el texto del oráculo.
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    /// Petición atendida, con el estado que publica el panel.
    Status(Status),
    /// Petición rechazada; el texto se muestra en el panel.
    Error(String),
}

/// Estado que el daemon publica, campo a campo como `AuraStatus` del oráculo.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    /// Origen de energía (`Ac` o `Battery`).
    pub source: Source,
    /// Carga de la batería 0–100; `-1` si no hay dato.
    pub battery_percent: i32,
    /// Carga restante en mWh.
    pub remaining_mwh: Option<u32>,
    /// Capacidad de carga completa en mWh.
    pub full_charge_mwh: Option<u32>,
    /// Descarga instantánea en mW.
    pub discharge_rate_mw: Option<u32>,
    /// Modo del gobernador.
    pub mode: Mode,
    /// Perfil de energía vigente.
    pub profile: PowerProfile,
    /// Nivel de fluidez.
    pub fluidity: Fluidity,
    /// Longitud de la cola de CPU.
    pub queue_length: Option<f64>,
    /// Porcentaje de DPC.
    pub dpc_percent: Option<f64>,
    /// Brillo del panel 0–100; `-1` si no hay dato.
    pub brightness_percent: i32,
    /// Temperatura de la zona térmica.
    pub temperature_c: Option<f64>,
    /// Limitación térmica activa.
    pub thermal_throttling: bool,
    /// Hay una lectura de motivos de limitación.
    pub thermal_known: bool,
    /// Segundos desde la última entrada del usuario, redondeados a 0,1.
    pub idle_seconds: f64,
    /// PID de la ventana en primer plano.
    pub foreground_pid: i32,
    /// Nombre del proceso en primer plano, sin ruta ni extensión.
    pub foreground_name: Option<String>,
    /// Segundos que lleva vivo el daemon.
    pub daemon_uptime_seconds: i32,
    /// CPU total, redondeada a 0,1.
    pub cpu_total_percent: f64,
    /// CPU del primer plano, redondeada a 0,1.
    pub foreground_cpu_percent: f64,
}

/// Datos que necesita el estado; se agrupan para no arrastrar ocho argumentos.
pub(crate) struct StatusInput<'a> {
    /// Últimos sensores leídos.
    pub(crate) sensors: &'a Sensors,
    /// Modo vigente en el daemon.
    pub(crate) mode: Mode,
    /// Perfil que decidió el gobernador.
    pub(crate) profile: PowerProfile,
    /// Nivel de fluidez decidido.
    pub(crate) fluidity: Fluidity,
    /// Segundos de vida del daemon.
    pub(crate) daemon_uptime_seconds: i32,
    /// Capacidad restante leída al atender la petición.
    pub(crate) remaining_mwh: Option<u32>,
    /// Capacidad completa leída al atender la petición.
    pub(crate) full_charge_mwh: Option<u32>,
}

impl Status {
    /// Construye el estado con las reglas de redondeo del oráculo.
    #[must_use]
    pub(crate) fn new(input: &StatusInput<'_>) -> Self {
        let sensors = input.sensors;
        Self {
            source: sensors.source.unwrap_or(Source::Battery),
            battery_percent: sensors.battery_percent,
            remaining_mwh: input.remaining_mwh,
            full_charge_mwh: input.full_charge_mwh,
            discharge_rate_mw: sensors.discharge_rate_mw,
            mode: input.mode,
            profile: input.profile,
            fluidity: input.fluidity,
            queue_length: sensors.cpu_queue_length,
            dpc_percent: sensors.dpc_percent,
            brightness_percent: sensors.brightness_percent,
            temperature_c: sensors.temperature_c,
            thermal_throttling: sensors.throttle_reasons.unwrap_or(0) & 0x09 != 0,
            thermal_known: sensors.throttle_known,
            idle_seconds: round(sensors.idle_seconds, 1),
            foreground_pid: sensors.foreground_pid,
            foreground_name: sensors.foreground_exe.clone(),
            daemon_uptime_seconds: input.daemon_uptime_seconds,
            cpu_total_percent: round(sensors.cpu_total_percent, 1),
            foreground_cpu_percent: round(sensors.foreground_cpu_percent, 1),
        }
    }

    /// Objeto `Status` con el orden exacto de `AuraStatus`.
    #[must_use]
    pub(crate) fn to_json(&self) -> String {
        let projected = match (self.remaining_mwh, self.discharge_rate_mw) {
            (Some(remaining), Some(rate)) if rate > 0 && remaining > 0 => {
                Some(round(f64::from(remaining) / f64::from(rate), 2))
            }
            _ => None,
        };
        let watts = self
            .discharge_rate_mw
            .map(|rate| round(f64::from(rate) / 1000.0, 2));

        let mut out = String::with_capacity(420);
        let _ = write!(
            out,
            "{{\"Source\":\"{}\",\"BatteryPercent\":{},\"RemainingMwh\":{},\
             \"FullChargeMwh\":{},\"DischargeRateMw\":{},\"Mode\":\"{}\",\
             \"Profile\":\"{}\",\"Fluidity\":\"{}\",\"QueueLength\":{},\
             \"DpcPercent\":{},\"BrightnessPercent\":{},\"TemperatureC\":{},\
             \"ThermalThrottling\":{},\"ThermalKnown\":{},\"IdleSeconds\":{},\
             \"ForegroundPid\":{},\"ForegroundName\":{},\"DaemonUptimeSeconds\":{},\
             \"CpuTotalPercent\":{},\"ForegroundCpuPercent\":{},\"ProjectedHours\":{},\
             \"Watts\":{}}}",
            self.source.as_str(),
            self.battery_percent,
            opt_u32(self.remaining_mwh),
            opt_u32(self.full_charge_mwh),
            opt_u32(self.discharge_rate_mw),
            self.mode.as_str(),
            self.profile.as_str(),
            self.fluidity.as_str(),
            opt_f64(self.queue_length),
            opt_f64(self.dpc_percent),
            self.brightness_percent,
            opt_f64(self.temperature_c),
            self.thermal_throttling,
            self.thermal_known,
            self.idle_seconds,
            self.foreground_pid,
            json::opt_str(&self.foreground_name),
            self.daemon_uptime_seconds,
            self.cpu_total_percent,
            self.foreground_cpu_percent,
            opt_f64(projected),
            opt_f64(watts),
        );
        out
    }
}

/// Respuesta completa del pipe, con los nombres de `AuraReply`.
#[must_use]
pub(crate) fn reply_json(reply: &Reply) -> String {
    match reply {
        Reply::Status(status) => format!(
            "{{\"Ok\":true,\"Error\":null,\"Status\":{}}}",
            status.to_json()
        ),
        Reply::Error(error) => format!(
            "{{\"Ok\":false,\"Error\":\"{}\",\"Status\":null}}",
            json::escape(error)
        ),
    }
}

/// Parsea una petición de una línea. Devuelve `None` si el JSON no es un objeto
/// plano con `Command` de texto no vacío y `Argument` de texto o `null`.
#[must_use]
pub(crate) fn parse_request(line: &str) -> Option<Request> {
    let mut parser = Parser {
        bytes: line.as_bytes(),
        position: 0,
    };

    parser.skip_whitespace();
    parser.expect(b'{')?;

    let mut command: Option<String> = None;
    let mut argument: Option<Option<String>> = None;

    parser.skip_whitespace();
    if parser.peek() == Some(b'}') {
        parser.position += 1;
    } else {
        loop {
            parser.skip_whitespace();
            let key = parser.string()?;
            parser.skip_whitespace();
            parser.expect(b':')?;
            parser.skip_whitespace();
            let value = parser.value()?;

            if key.eq_ignore_ascii_case("Command") {
                command = match value {
                    Value::Text(text) => Some(text),
                    Value::Null => None,
                };
            } else if key.eq_ignore_ascii_case("Argument") {
                argument = Some(match value {
                    Value::Text(text) => Some(text),
                    Value::Null => None,
                });
            }

            parser.skip_whitespace();
            match parser.peek() {
                Some(b',') => parser.position += 1,
                Some(b'}') => {
                    parser.position += 1;
                    break;
                }
                _ => return None,
            }
        }
    }

    parser.skip_whitespace();
    if parser.position != parser.bytes.len() {
        return None;
    }

    let command = command?;
    if command.trim().is_empty() {
        return None;
    }

    Some(Request {
        command,
        argument: argument.unwrap_or(None),
    })
}

/// Valor JSON completo para leer las respuestas del pipe del lado cliente.
/// Solo lo que una respuesta puede contener: objetos, arreglos, texto,
/// numeros, booleanos y null. Los numeros conservan su texto crudo para
/// parsear los enteros exactos de `Status` sin pasar por flotantes.
#[derive(Clone, Debug, PartialEq)]
enum JsonValue {
    Null,
    Bool(bool),
    Number(String),
    Text(String),
    Object(Vec<(String, JsonValue)>),
    Array(Vec<JsonValue>),
}

/// Error al leer una respuesta del pipe: el servidor rechazo la peticion
/// (Ok:false) o la linea no era una respuesta valida.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ReplyParseError {
    /// El daemon respondio Ok:false; trae su texto exacto.
    Server(String),
    /// La linea no era una respuesta del protocolo.
    Malformed(String),
}

/// Parsea una respuesta de una linea del pipe, lado cliente. Acepta el mismo
/// JSON que escribe `reply_json`.
pub(crate) fn parse_reply(line: &str) -> Result<Reply, ReplyParseError> {
    let mut parser = Parser {
        bytes: line.as_bytes(),
        position: 0,
    };
    parser.skip_whitespace();
    let value = parser
        .full_value()
        .ok_or_else(|| ReplyParseError::Malformed("la respuesta no es JSON valido".to_string()))?;
    parser.skip_whitespace();
    if parser.position != parser.bytes.len() {
        return Err(ReplyParseError::Malformed(
            "datos extra tras la respuesta".to_string(),
        ));
    }
    let JsonValue::Object(members) = value else {
        return Err(ReplyParseError::Malformed(
            "la respuesta no es un objeto".to_string(),
        ));
    };
    let get = |key: &str| members.iter().find(|(k, _)| k == key).map(|(_, v)| v);
    match get("Ok") {
        Some(JsonValue::Bool(true)) => {
            let status = get("Status").and_then(status_from_value).ok_or_else(|| {
                ReplyParseError::Malformed("Status incompleto o invalido".to_string())
            })?;
            Ok(Reply::Status(status))
        }
        Some(JsonValue::Bool(false)) => match get("Error") {
            Some(JsonValue::Text(text)) => Err(ReplyParseError::Server(text.clone())),
            _ => Err(ReplyParseError::Malformed(
                "error del servidor sin texto".to_string(),
            )),
        },
        _ => Err(ReplyParseError::Malformed(
            "la respuesta no trae Ok booleano".to_string(),
        )),
    }
}

/// Construye el Status desde el objeto JSON de la respuesta. Las claves
/// extra del oraculo (`ProjectedHours`, `Watts`) se ignoran: son calculos del
/// panel, no del estado.
fn member_get<'a>(members: &'a [(String, JsonValue)], key: &str) -> Option<&'a JsonValue> {
    members.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn value_as_text(v: &JsonValue) -> Option<&str> {
    match v {
        JsonValue::Text(t) => Some(t),
        _ => None,
    }
}

fn value_as_i32(v: &JsonValue) -> Option<i32> {
    match v {
        JsonValue::Number(raw) => raw.parse().ok(),
        _ => None,
    }
}

fn value_as_u32(v: &JsonValue) -> Option<u32> {
    match v {
        JsonValue::Number(raw) => raw.parse().ok(),
        _ => None,
    }
}

fn value_as_f64(v: &JsonValue) -> Option<f64> {
    match v {
        JsonValue::Number(raw) => raw.parse().ok(),
        _ => None,
    }
}

fn value_as_bool(v: &JsonValue) -> Option<bool> {
    match v {
        JsonValue::Bool(b) => Some(*b),
        _ => None,
    }
}

fn opt_u32_field(members: &[(String, JsonValue)], key: &str) -> Result<Option<u32>, ()> {
    match member_get(members, key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(v) => value_as_u32(v).map(Some).ok_or(()),
    }
}

fn opt_f64_field(members: &[(String, JsonValue)], key: &str) -> Result<Option<f64>, ()> {
    match member_get(members, key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(v) => value_as_f64(v).map(Some).ok_or(()),
    }
}

fn opt_text_field(members: &[(String, JsonValue)], key: &str) -> Result<Option<String>, ()> {
    match member_get(members, key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(v) => value_as_text(v).map(|t| Some(t.to_string())).ok_or(()),
    }
}

/// Construye el Status desde el objeto JSON de la respuesta. Las claves
/// extra del oraculo (`ProjectedHours`, `Watts`) se ignoran: son calculos del
/// panel, no del estado.
fn status_from_value(value: &JsonValue) -> Option<Status> {
    let JsonValue::Object(members) = value else {
        return None;
    };
    Some(Status {
        source: match value_as_text(member_get(members, "Source")?)? {
            "Ac" => Source::Ac,
            "Battery" => Source::Battery,
            _ => return None,
        },
        battery_percent: value_as_i32(member_get(members, "BatteryPercent")?)?,
        remaining_mwh: opt_u32_field(members, "RemainingMwh").ok()?,
        full_charge_mwh: opt_u32_field(members, "FullChargeMwh").ok()?,
        discharge_rate_mw: opt_u32_field(members, "DischargeRateMw").ok()?,
        mode: Mode::parse(value_as_text(member_get(members, "Mode")?)?)?,
        profile: PowerProfile::parse(value_as_text(member_get(members, "Profile")?)?)?,
        fluidity: Fluidity::parse(value_as_text(member_get(members, "Fluidity")?)?)?,
        queue_length: opt_f64_field(members, "QueueLength").ok()?,
        dpc_percent: opt_f64_field(members, "DpcPercent").ok()?,
        brightness_percent: value_as_i32(member_get(members, "BrightnessPercent")?)?,
        temperature_c: opt_f64_field(members, "TemperatureC").ok()?,
        thermal_throttling: value_as_bool(member_get(members, "ThermalThrottling")?)?,
        thermal_known: value_as_bool(member_get(members, "ThermalKnown")?)?,
        idle_seconds: value_as_f64(member_get(members, "IdleSeconds")?)?,
        foreground_pid: value_as_i32(member_get(members, "ForegroundPid")?)?,
        foreground_name: opt_text_field(members, "ForegroundName").ok()?,
        daemon_uptime_seconds: value_as_i32(member_get(members, "DaemonUptimeSeconds")?)?,
        cpu_total_percent: value_as_f64(member_get(members, "CpuTotalPercent")?)?,
        foreground_cpu_percent: value_as_f64(member_get(members, "ForegroundCpuPercent")?)?,
    })
}

/// Valor aceptado en un objeto de petición: texto o `null`.
enum Value {
    Text(String),
    Null,
}

struct Parser<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn expect(&mut self, byte: u8) -> Option<()> {
        if self.peek()? == byte {
            self.position += 1;
            Some(())
        } else {
            None
        }
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.position += 1;
        }
    }

    fn value(&mut self) -> Option<Value> {
        match self.peek()? {
            b'"' => Some(Value::Text(self.string()?)),
            b'n' => {
                self.keyword(b"null")?;
                Some(Value::Null)
            }
            _ => None,
        }
    }

    fn full_value(&mut self) -> Option<JsonValue> {
        match self.peek()? {
            b'"' => Some(JsonValue::Text(self.string()?)),
            b'n' => {
                self.keyword(b"null")?;
                Some(JsonValue::Null)
            }
            b't' => {
                self.keyword(b"true")?;
                Some(JsonValue::Bool(true))
            }
            b'f' => {
                self.keyword(b"false")?;
                Some(JsonValue::Bool(false))
            }
            b'{' => self.object_value(),
            b'[' => self.array_value(),
            b'-' | b'0'..=b'9' => self.number_value(),
            _ => None,
        }
    }

    fn object_value(&mut self) -> Option<JsonValue> {
        self.expect(b'{')?;
        let mut members = Vec::new();
        self.skip_whitespace();
        if self.peek() == Some(b'}') {
            self.position += 1;
            return Some(JsonValue::Object(members));
        }
        loop {
            self.skip_whitespace();
            let key = self.string()?;
            self.skip_whitespace();
            self.expect(b':')?;
            self.skip_whitespace();
            let value = self.full_value()?;
            members.push((key, value));
            self.skip_whitespace();
            match self.peek()? {
                b',' => {
                    self.position += 1;
                }
                b'}' => {
                    self.position += 1;
                    return Some(JsonValue::Object(members));
                }
                _ => return None,
            }
        }
    }

    fn array_value(&mut self) -> Option<JsonValue> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.skip_whitespace();
        if self.peek() == Some(b']') {
            self.position += 1;
            return Some(JsonValue::Array(items));
        }
        loop {
            self.skip_whitespace();
            items.push(self.full_value()?);
            self.skip_whitespace();
            match self.peek()? {
                b',' => {
                    self.position += 1;
                }
                b']' => {
                    self.position += 1;
                    return Some(JsonValue::Array(items));
                }
                _ => return None,
            }
        }
    }

    fn number_value(&mut self) -> Option<JsonValue> {
        let start = self.position;
        while matches!(
            self.peek(),
            Some(b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
        ) {
            self.position += 1;
        }
        if self.position == start {
            return None;
        }
        let raw = std::str::from_utf8(self.bytes.get(start..self.position)?).ok()?;
        raw.parse::<f64>().ok()?;
        Some(JsonValue::Number(raw.to_string()))
    }

    fn keyword(&mut self, word: &[u8]) -> Option<()> {
        if self.bytes.get(self.position..self.position + word.len())? == word {
            self.position += word.len();
            Some(())
        } else {
            None
        }
    }

    fn string(&mut self) -> Option<String> {
        self.expect(b'"')?;
        let mut out = String::new();

        loop {
            let byte = self.peek()?;
            self.position += 1;

            match byte {
                b'"' => return Some(out),
                b'\\' => {
                    let escaped = self.peek()?;
                    self.position += 1;
                    match escaped {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => out.push(self.unicode_escape()?),
                        _ => return None,
                    }
                }
                0x00..=0x1F => return None,
                _ => {
                    // La entrada es UTF-8 válida; se reensambla el carácter completo.
                    let start = self.position - 1;
                    let width = utf8_width(byte)?;
                    let end = start + width;
                    let text = std::str::from_utf8(self.bytes.get(start..end)?).ok()?;
                    out.push_str(text);
                    self.position = end;
                }
            }
        }
    }

    fn unicode_escape(&mut self) -> Option<char> {
        let first = self.hex4()?;
        if (0xD800..=0xDBFF).contains(&first) {
            self.expect(b'\\')?;
            self.expect(b'u')?;
            let second = self.hex4()?;
            if (0xDC00..=0xDFFF).contains(&second) {
                let code =
                    0x1_0000 + ((u32::from(first) - 0xD800) << 10) + (u32::from(second) - 0xDC00);
                return char::from_u32(code);
            }
            return Some('\u{FFFD}');
        }
        char::from_u32(u32::from(first))
    }

    fn hex4(&mut self) -> Option<u16> {
        let mut value = 0u16;
        for _ in 0..4 {
            let digit = self.peek()?;
            self.position += 1;
            value = value.checked_mul(16)? + u16::from(hex_value(digit)?);
        }
        Some(value)
    }
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn utf8_width(first: u8) -> Option<usize> {
    match first {
        0x00..=0x7F => Some(1),
        0xC2..=0xDF => Some(2),
        0xE0..=0xEF => Some(3),
        0xF0..=0xF4 => Some(4),
        _ => None,
    }
}

fn round(value: f64, digits: u32) -> f64 {
    let factor = 10f64.powi(i32::try_from(digits).unwrap_or(0));
    // Math.Round(double, digits) de .NET redondea al par más cercano.
    (value * factor).round_ties_even() / factor
}

fn opt_u32(value: Option<u32>) -> String {
    value.map_or_else(|| "null".to_string(), |v| v.to_string())
}

fn opt_f64(value: Option<f64>) -> String {
    value.map_or_else(|| "null".to_string(), |v| format!("{v}"))
}

#[cfg(test)]
mod tests {
    use super::{Reply, Status, StatusInput, parse_request, reply_json};
    use crate::corpus::Mode;
    use crate::engine::{Fluidity, PowerProfile};
    use crate::snapshot::{Sensors, Source};

    fn keys(json: &str) -> Vec<String> {
        let bytes = json.as_bytes();
        let mut out = Vec::new();
        let mut index = 0;
        while index < bytes.len() {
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

    fn status() -> Status {
        Status::new(&StatusInput {
            sensors: &Sensors {
                source: Some(Source::Ac),
                battery_percent: 90,
                discharge_rate_mw: Some(12_340),
                cpu_total_percent: 12.34,
                foreground_cpu_percent: 0.06,
                foreground_pid: 42,
                foreground_exe: Some("Traycer".to_string()),
                idle_seconds: 4.56,
                brightness_percent: 80,
                temperature_c: Some(51.26),
                throttle_reasons: Some(0),
                throttle_known: true,
                ..Sensors::default()
            },
            mode: Mode::Auto,
            profile: PowerProfile::Performance,
            fluidity: Fluidity::Calm,
            daemon_uptime_seconds: 7,
            remaining_mwh: Some(50_000),
            full_charge_mwh: Some(60_000),
        })
    }

    #[test]
    fn parses_the_panel_request_and_the_argument() {
        let request = parse_request(r#"{"Command":"status"}"#).expect("petición válida");
        assert_eq!(request.command, "status");
        assert_eq!(request.argument, None);

        let request = parse_request(r#"{ "argument" : "performance" , "command" : "MODE" }"#)
            .expect("claves sin distinguir mayúsculas");
        assert_eq!(request.command, "MODE");
        assert_eq!(request.argument.as_deref(), Some("performance"));
    }

    #[test]
    fn accepts_null_and_escaped_arguments() {
        let request = parse_request(r#"{"Command":"mode","Argument":null}"#).expect("null válido");
        assert_eq!(request.argument, None);

        let request =
            parse_request(r#"{"Command":"mode","Argument":"Eco\u0020"}"#).expect("escape válido");
        assert_eq!(request.argument.as_deref(), Some("Eco "));
    }

    #[test]
    fn rejects_malformed_or_incomplete_requests() {
        for line in [
            "",
            "{",
            "{}",
            r#"{"Command":""}"#,
            r#"{"Command":1}"#,
            r#"{"Command":"status"]"#,
            r#"{"Command":"status"} basura"#,
            r#"{"Command":"status","X":{"nested":1}}"#,
        ] {
            assert!(parse_request(line).is_none(), "aceptó {line}");
        }
    }

    #[test]
    fn status_has_the_oracle_fields_in_order() {
        assert_eq!(
            keys(&status().to_json()),
            [
                "Source",
                "BatteryPercent",
                "RemainingMwh",
                "FullChargeMwh",
                "DischargeRateMw",
                "Mode",
                "Profile",
                "Fluidity",
                "QueueLength",
                "DpcPercent",
                "BrightnessPercent",
                "TemperatureC",
                "ThermalThrottling",
                "ThermalKnown",
                "IdleSeconds",
                "ForegroundPid",
                "ForegroundName",
                "DaemonUptimeSeconds",
                "CpuTotalPercent",
                "ForegroundCpuPercent",
                "ProjectedHours",
                "Watts",
            ]
        );
    }

    #[test]
    fn status_matches_the_oracle_values_and_nulls() {
        let json = status().to_json();
        assert!(json.contains(r#""Source":"Ac""#));
        assert!(json.contains(r#""BatteryPercent":90"#));
        assert!(json.contains(r#""RemainingMwh":50000"#));
        assert!(json.contains(r#""FullChargeMwh":60000"#));
        assert!(json.contains(r#""DischargeRateMw":12340"#));
        assert!(json.contains(r#""Mode":"Auto""#));
        assert!(json.contains(r#""Profile":"Performance""#));
        assert!(json.contains(r#""Fluidity":"Calm""#));
        assert!(json.contains(r#""ThermalThrottling":false"#));
        assert!(json.contains(r#""ThermalKnown":true"#));
        assert!(json.contains(r#""IdleSeconds":4.6"#));
        assert!(json.contains(r#""ForegroundName":"Traycer""#));
        assert!(json.contains(r#""CpuTotalPercent":12.3"#));
        assert!(json.contains(r#""ForegroundCpuPercent":0.1"#));
        assert!(json.contains(r#""ProjectedHours":4.05"#));
        assert!(json.contains(r#""Watts":12.34"#));
    }

    #[test]
    fn missing_optional_values_are_null() {
        let status = Status::new(&StatusInput {
            sensors: &Sensors::default(),
            mode: Mode::Pause,
            profile: PowerProfile::Eco,
            fluidity: Fluidity::Critical,
            daemon_uptime_seconds: 0,
            remaining_mwh: None,
            full_charge_mwh: None,
        });
        let json = status.to_json();
        assert!(json.contains(r#""RemainingMwh":null"#));
        assert!(json.contains(r#""FullChargeMwh":null"#));
        assert!(json.contains(r#""TemperatureC":null"#));
        assert!(json.contains(r#""ProjectedHours":null"#));
        assert!(json.contains(r#""Watts":null"#));
        assert!(json.contains(r#""Source":"Battery""#));
    }

    #[test]
    fn replies_have_the_oracle_shape() {
        let ok = reply_json(&Reply::Status(status()));
        assert!(ok.starts_with(r#"{"Ok":true,"Error":null,"Status":{"#));

        let error = reply_json(&Reply::Error("Comando no permitido: x.".to_string()));
        assert_eq!(
            error,
            r#"{"Ok":false,"Error":"Comando no permitido: x.","Status":null}"#
        );
    }
}
