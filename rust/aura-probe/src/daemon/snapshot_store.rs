//! Lectura y escritura de `snapshot.json` con el esquema exacto de `AuraSnapshot`.
//!
//! El daemon solo **lee** al arrancar para conocer el plan de Aura; capturar y
//! restaurar sigue siendo un paso explícito. La escritura existe para las pruebas
//! y para la futura captura, y es atómica (temporal + renombrado), como
//! `JsonSnapshotStore` del oráculo.
//!
//! Un archivo ilegible no puede tumbar al agente: se aparta como
//! `snapshot.json.bad-AAAAMMDD-HHMMSS` y se sigue como si no hubiera estado
//! original. Las claves desconocidas se ignoran y `AdaptiveBrightnessDc` ausente
//! vale `u32::MAX`, igual que el parámetro opcional del record de .NET.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::json;

/// Contenido de `snapshot.json`, campo a campo como `AuraSnapshot`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredSnapshot {
    /// Plan activo cuando se capturó.
    pub original_scheme: String,
    /// Plan creado por Aura; `None` si no se creó.
    pub aura_scheme: Option<String>,
    /// Overlay original como GUID crudo.
    pub original_overlay: Option<String>,
    /// Brillo original del panel.
    pub original_brightness: Option<i32>,
    /// Último brillo aplicado por Aura.
    pub last_aura_brightness: Option<i32>,
    /// Suspensión DC original en segundos.
    pub hibernate_idle_dc: u32,
    /// Espera DC original en segundos.
    pub standby_idle_dc: u32,
    /// Apagado de pantalla DC original en segundos.
    pub video_idle_dc: u32,
    /// Momento de la captura, ISO-8601.
    pub created_at: String,
    /// Brillo adaptativo DC original.
    pub adaptive_brightness_dc: u32,
}

/// Resultado de leer el snapshot: ausente, válido o dañado (ya apartado).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadOutcome {
    /// No existe el archivo.
    Missing,
    /// Se leyó y validó.
    Loaded(StoredSnapshot),
    /// Existía pero no se pudo interpretar; se intentó apartar.
    Corrupt,
}

/// Lee el snapshot de la ruta dada. Nunca propaga errores.
#[must_use]
pub fn load(path: &Path) -> LoadOutcome {
    if !path.exists() {
        return LoadOutcome::Missing;
    }

    let Ok(text) = fs::read_to_string(path) else {
        quarantine(path);
        return LoadOutcome::Corrupt;
    };

    if let Some(snapshot) = parse(&text) {
        LoadOutcome::Loaded(snapshot)
    } else {
        quarantine(path);
        LoadOutcome::Corrupt
    }
}

/// Escribe el snapshot de forma atómica. El directorio se crea si falta.
pub fn save(path: &Path, snapshot: &StoredSnapshot) -> std::io::Result<()> {
    let Some(directory) = path.parent() else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "ruta sin directorio",
        ));
    };
    fs::create_dir_all(directory)?;

    let temporary = path.with_extension("tmp");
    fs::write(&temporary, to_json(snapshot))?;
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(())
}

/// Serializa con los nombres, el orden y los tipos de `AuraSnapshot`.
#[must_use]
pub fn to_json(snapshot: &StoredSnapshot) -> String {
    format!(
        concat!(
            "{{\n",
            "  \"OriginalScheme\": \"{}\",\n",
            "  \"AuraScheme\": {},\n",
            "  \"OriginalOverlay\": {},\n",
            "  \"OriginalBrightness\": {},\n",
            "  \"LastAuraBrightness\": {},\n",
            "  \"HibernateIdleDc\": {},\n",
            "  \"StandbyIdleDc\": {},\n",
            "  \"VideoIdleDc\": {},\n",
            "  \"CreatedAt\": \"{}\",\n",
            "  \"AdaptiveBrightnessDc\": {}\n",
            "}}"
        ),
        json::escape(&snapshot.original_scheme),
        opt_guid(snapshot.aura_scheme.as_deref()),
        opt_guid(snapshot.original_overlay.as_deref()),
        opt_i32(snapshot.original_brightness),
        opt_i32(snapshot.last_aura_brightness),
        snapshot.hibernate_idle_dc,
        snapshot.standby_idle_dc,
        snapshot.video_idle_dc,
        json::escape(&snapshot.created_at),
        snapshot.adaptive_brightness_dc,
    )
}

fn opt_guid(value: Option<&str>) -> String {
    value.map_or_else(
        || "null".to_string(),
        |text| format!("\"{}\"", json::escape(text)),
    )
}

fn opt_i32(value: Option<i32>) -> String {
    value.map_or_else(|| "null".to_string(), |number| number.to_string())
}

/// Valores de primer nivel que interesan al esquema.
enum Value {
    Text(String),
    Number(i64),
    Null,
    Other,
}

/// Parsea el objeto de primer nivel. Devuelve `None` si falta un campo obligatorio
/// o un tipo no encaja.
fn parse(text: &str) -> Option<StoredSnapshot> {
    let fields = top_level(text)?;

    let original_scheme = text_of(&fields, "OriginalScheme")?;
    if !is_guid(&original_scheme) {
        return None;
    }

    let aura_scheme = opt_text(&fields, "AuraScheme");
    if aura_scheme.as_deref().is_some_and(|guid| !is_guid(guid)) {
        return None;
    }
    let original_overlay = opt_text(&fields, "OriginalOverlay");
    if original_overlay
        .as_deref()
        .is_some_and(|guid| !is_guid(guid))
    {
        return None;
    }

    let created_at = text_of(&fields, "CreatedAt")?;

    Some(StoredSnapshot {
        original_scheme,
        aura_scheme,
        original_overlay,
        original_brightness: opt_i32_of(&fields, "OriginalBrightness").ok()?,
        last_aura_brightness: opt_i32_of(&fields, "LastAuraBrightness").ok()?,
        hibernate_idle_dc: u32_of(&fields, "HibernateIdleDc")?,
        standby_idle_dc: u32_of(&fields, "StandbyIdleDc")?,
        video_idle_dc: u32_of(&fields, "VideoIdleDc")?,
        created_at,
        adaptive_brightness_dc: u32_of(&fields, "AdaptiveBrightnessDc").unwrap_or(u32::MAX),
    })
}

fn text_of(fields: &BTreeMap<String, Value>, key: &str) -> Option<String> {
    match fields.get(key)? {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    }
}

fn opt_text(fields: &BTreeMap<String, Value>, key: &str) -> Option<String> {
    match fields.get(key) {
        Some(Value::Text(text)) => Some(text.clone()),
        _ => None,
    }
}

fn opt_i32_of(fields: &BTreeMap<String, Value>, key: &str) -> Result<Option<i32>, ()> {
    match fields.get(key) {
        Some(Value::Null) | None => Ok(None),
        Some(Value::Number(number)) => i32::try_from(*number).map(Some).map_err(|_| ()),
        Some(_) => Err(()),
    }
}

fn u32_of(fields: &BTreeMap<String, Value>, key: &str) -> Option<u32> {
    match fields.get(key)? {
        Value::Number(number) => u32::try_from(*number).ok(),
        _ => None,
    }
}

/// Extrae los pares de primer nivel; los objetos y listas anidados se saltan.
fn top_level(text: &str) -> Option<BTreeMap<String, Value>> {
    let mut parser = Parser {
        bytes: text.as_bytes(),
        position: 0,
    };
    let mut fields = BTreeMap::new();

    parser.skip_whitespace();
    parser.expect(b'{')?;
    parser.skip_whitespace();
    if parser.peek() == Some(b'}') {
        return Some(fields);
    }

    loop {
        parser.skip_whitespace();
        let key = parser.string()?;
        parser.skip_whitespace();
        parser.expect(b':')?;
        parser.skip_whitespace();
        let value = parser.value()?;
        fields.insert(key, value);

        parser.skip_whitespace();
        match parser.peek()? {
            b',' => parser.position += 1,
            b'}' => {
                parser.position += 1;
                break;
            }
            _ => return None,
        }
    }

    parser.skip_whitespace();
    (parser.position == parser.bytes.len()).then_some(fields)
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
            b't' => {
                self.keyword(b"true")?;
                Some(Value::Other)
            }
            b'f' => {
                self.keyword(b"false")?;
                Some(Value::Other)
            }
            b'-' | b'0'..=b'9' => Some(Value::Number(self.integer()?)),
            b'{' | b'[' => {
                self.skip_nested()?;
                Some(Value::Other)
            }
            _ => None,
        }
    }

    fn keyword(&mut self, word: &[u8]) -> Option<()> {
        if self.bytes.get(self.position..self.position + word.len())? == word {
            self.position += word.len();
            Some(())
        } else {
            None
        }
    }

    fn integer(&mut self) -> Option<i64> {
        let start = self.position;
        if self.peek() == Some(b'-') {
            self.position += 1;
        }
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.position += 1;
        }
        std::str::from_utf8(self.bytes.get(start..self.position)?)
            .ok()?
            .parse()
            .ok()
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
                    let start = self.position - 1;
                    let width = utf8_width(byte)?;
                    let end = start + width;
                    out.push_str(std::str::from_utf8(self.bytes.get(start..end)?).ok()?);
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

    /// Salta un objeto o lista completa, respetando cadenas y escapes.
    fn skip_nested(&mut self) -> Option<()> {
        let mut depth = 0usize;
        loop {
            let byte = self.peek()?;
            self.position += 1;
            match byte {
                b'"' => {
                    let mut escaped = false;
                    loop {
                        let inner = self.peek()?;
                        self.position += 1;
                        if escaped {
                            escaped = false;
                        } else if inner == b'\\' {
                            escaped = true;
                        } else if inner == b'"' {
                            break;
                        }
                    }
                }
                b'{' | b'[' => depth += 1,
                b'}' | b']' => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        return Some(());
                    }
                }
                _ => {}
            }
        }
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

/// GUID con guiones en las posiciones canónicas y dígitos hexadecimales.
fn is_guid(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 36
        && [8, 13, 18, 23].iter().all(|index| bytes[*index] == b'-')
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| [8, 13, 18, 23].contains(&index) || byte.is_ascii_hexdigit())
}

/// Aparta el archivo dañado sin borrarlo; si no se puede mover, se ignora.
fn quarantine(path: &Path) {
    let stamp = system_time_to_compact_utc();
    let Some(name) = path.file_name() else {
        return;
    };
    let target = path.with_file_name(format!("{}.bad-{stamp}", name.to_string_lossy()));
    let _ = fs::rename(path, target);
}

fn system_time_to_compact_utc() -> String {
    let ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let seconds = ns / 1_000_000_000;
    let days = i128::try_from(seconds / 86_400).unwrap_or(0);
    let second_of_day = i128::try_from(seconds % 86_400).unwrap_or(0);

    // 1970-01-01 + days, con el algoritmo civil de Hinnant.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = u32::try_from(z - era * 146_097).unwrap_or(0);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = i128::from(year_of_era) + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    let year = if month <= 2 { year + 1 } else { year };

    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        second_of_day / 3_600,
        (second_of_day % 3_600) / 60,
        second_of_day % 60
    )
}

#[cfg(test)]
mod tests {
    use super::{LoadOutcome, StoredSnapshot, is_guid, load, parse, save, to_json};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn sample() -> StoredSnapshot {
        StoredSnapshot {
            original_scheme: "381b4222-f694-41f0-9685-ff5bb260df2e".to_string(),
            aura_scheme: Some("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_string()),
            original_overlay: Some("ded574b5-45a0-4f42-8737-46345c09c238".to_string()),
            original_brightness: Some(90),
            last_aura_brightness: Some(85),
            hibernate_idle_dc: 0,
            standby_idle_dc: 1_200,
            video_idle_dc: 600,
            created_at: "2026-12-09T10:11:12.0000000Z".to_string(),
            adaptive_brightness_dc: u32::MAX,
        }
    }

    fn temp_path() -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |value| value.as_nanos());
        std::env::temp_dir()
            .join(format!("aura-snapshot-{}-{nanos}", std::process::id()))
            .join("snapshot.json")
    }

    #[test]
    fn writes_the_oracle_fields_in_order() {
        let json = to_json(&sample());
        let keys: Vec<&str> = json
            .lines()
            .filter_map(|line| line.trim().strip_prefix('"'))
            .filter_map(|line| line.split('"').next())
            .collect();
        assert_eq!(
            keys,
            [
                "OriginalScheme",
                "AuraScheme",
                "OriginalOverlay",
                "OriginalBrightness",
                "LastAuraBrightness",
                "HibernateIdleDc",
                "StandbyIdleDc",
                "VideoIdleDc",
                "CreatedAt",
                "AdaptiveBrightnessDc",
            ]
        );
        assert!(json.contains("\"HibernateIdleDc\": 0"));
        assert!(json.contains("\"AdaptiveBrightnessDc\": 4294967295"));
    }

    #[test]
    fn round_trips_all_fields() {
        let json = to_json(&sample());
        assert_eq!(parse(&json), Some(sample()));
    }

    #[test]
    fn accepts_nulls_and_missing_optional_fields() {
        let text = r#"{
            "OriginalScheme": "381b4222-f694-41f0-9685-ff5bb260df2e",
            "AuraScheme": null,
            "OriginalOverlay": null,
            "OriginalBrightness": null,
            "LastAuraBrightness": null,
            "HibernateIdleDc": 0,
            "StandbyIdleDc": 0,
            "VideoIdleDc": 0,
            "CreatedAt": "2026-12-09T10:11:12+01:00"
        }"#;
        let parsed = parse(text).expect("snapshot válido");
        assert_eq!(parsed.aura_scheme, None);
        assert_eq!(parsed.original_brightness, None);
        assert_eq!(parsed.adaptive_brightness_dc, u32::MAX);
        assert_eq!(parsed.created_at, "2026-12-09T10:11:12+01:00");
    }

    #[test]
    fn rejects_missing_required_or_invalid_guids() {
        let text = r#"{
            "OriginalScheme": "no-es-un-guid",
            "HibernateIdleDc": 0,
            "StandbyIdleDc": 0,
            "VideoIdleDc": 0,
            "CreatedAt": "2026-12-09T10:11:12Z"
        }"#;
        assert!(parse(text).is_none());

        let text = r#"{
            "OriginalScheme": "381b4222-f694-41f0-9685-ff5bb260df2e",
            "CreatedAt": "2026-12-09T10:11:12Z"
        }"#;
        assert!(parse(text).is_none());
    }

    #[test]
    fn ignores_unknown_and_nested_fields() {
        let text = r#"{
            "Extra": {"a": [1, 2, {"b": "}"}]},
            "OriginalScheme": "381b4222-f694-41f0-9685-ff5bb260df2e",
            "AuraScheme": null,
            "OriginalOverlay": null,
            "OriginalBrightness": 90,
            "LastAuraBrightness": null,
            "HibernateIdleDc": 0,
            "StandbyIdleDc": 1200,
            "VideoIdleDc": 600,
            "CreatedAt": "2026-12-09T10:11:12.0000000Z",
            "AdaptiveBrightnessDc": 1
        }"#;
        let parsed = parse(text).expect("campos desconocidos se ignoran");
        assert_eq!(parsed.original_brightness, Some(90));
        assert_eq!(parsed.adaptive_brightness_dc, 1);
    }

    #[test]
    fn saves_and_loads_atomically() {
        let path = temp_path();
        save(&path, &sample()).expect("escritura");
        assert_eq!(load(&path), LoadOutcome::Loaded(sample()));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn quarantines_a_corrupt_file() {
        let path = temp_path();
        std::fs::create_dir_all(path.parent().unwrap()).expect("directorio");
        std::fs::write(&path, "{ esto no es json").expect("archivo dañado");

        assert_eq!(load(&path), LoadOutcome::Corrupt);
        assert!(!path.exists(), "el archivo dañado debe apartarse");

        let moved = std::fs::read_dir(path.parent().unwrap())
            .expect("directorio")
            .flatten()
            .any(|entry| entry.file_name().to_string_lossy().contains(".bad-"));
        assert!(moved, "debe quedar una copia .bad-AAAAMMDD-HHMMSS");

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn missing_file_is_not_a_corrupt_file() {
        let path = temp_path();
        assert_eq!(load(&path), LoadOutcome::Missing);
    }

    #[test]
    fn guid_validation_is_strict() {
        assert!(is_guid("381b4222-f694-41f0-9685-ff5bb260df2e"));
        assert!(!is_guid("381b4222f69441f09685ff5bb260df2e"));
        assert!(!is_guid("381b4222-f694-41f0-9685-ff5bb260df2g"));
        assert!(!is_guid(""));
    }
}
