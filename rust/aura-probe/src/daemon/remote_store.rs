//! Intención persistente del modo remoto: `remote.json` en el directorio de datos.
//!
//! El oráculo .NET no tiene modo remoto; esta pieza es propia de Rust. Guardar la
//! intención permite que un reinicio del daemon recupere el bloqueo de suspensión
//! en vez de dejarlo caer en silencio. La solicitud real (`RemoteHold`) no se
//! serializa: se vuelve a pedir al arrancar y el sistema la libera si el proceso muere.

#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

/// Lo que el usuario pidió: mantener el equipo despierto y, opcionalmente, la pantalla.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RemoteIntent {
    /// Mantener el sistema fuera de la suspensión automática.
    pub enabled: bool,
    /// Mantener la pantalla encendida.
    pub keep_display_on: bool,
}

/// Lee la intención; ausente o ilegible equivale a desactivada.
#[must_use]
pub fn load(path: &Path) -> RemoteIntent {
    let Ok(text) = fs::read_to_string(path) else {
        return RemoteIntent::default();
    };
    parse(&text).unwrap_or_default()
}

/// Guarda la intención de forma atómica.
pub fn save(path: &Path, intent: RemoteIntent) -> std::io::Result<()> {
    let Some(directory) = path.parent() else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "ruta sin directorio",
        ));
    };
    fs::create_dir_all(directory)?;

    let temporary = path.with_extension("tmp");
    fs::write(&temporary, to_json(intent))?;
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(())
}

/// Desactiva la intención y borra el archivo, si existe.
pub fn clear(path: &Path) {
    let _ = fs::remove_file(path);
}

/// JSON con los dos campos, en `PascalCase` como el resto de archivos de estado.
#[must_use]
pub fn to_json(intent: RemoteIntent) -> String {
    format!(
        "{{\"Enabled\":{},\"KeepDisplayOn\":{}}}",
        intent.enabled, intent.keep_display_on
    )
}

fn parse(text: &str) -> Option<RemoteIntent> {
    let stripped: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if !stripped.starts_with('{') || !stripped.ends_with('}') {
        return None;
    }

    Some(RemoteIntent {
        enabled: field(&stripped, "Enabled")?,
        keep_display_on: field(&stripped, "KeepDisplayOn").unwrap_or(false),
    })
}

/// Busca `"Clave":true|false` sin aceptar prefijos de otras claves.
fn field(text: &str, key: &str) -> Option<bool> {
    let needle = format!("\"{key}\":");
    let start = text.find(&needle)? + needle.len();
    let rest = &text[start..];
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{RemoteIntent, clear, load, save};

    fn temp_path() -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |value| value.as_nanos());
        std::env::temp_dir()
            .join(format!("aura-remote-{}-{nanos}", std::process::id()))
            .join("remote.json")
    }

    #[test]
    fn round_trips_the_intent() {
        let path = temp_path();
        let intent = RemoteIntent {
            enabled: true,
            keep_display_on: true,
        };
        save(&path, intent).expect("escritura");
        assert_eq!(load(&path), intent);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn missing_or_corrupt_means_disabled() {
        let path = temp_path();
        assert_eq!(load(&path), RemoteIntent::default());

        std::fs::create_dir_all(path.parent().unwrap()).expect("directorio");
        std::fs::write(&path, "{roto").expect("archivo");
        assert_eq!(load(&path), RemoteIntent::default());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn clear_removes_the_file() {
        let path = temp_path();
        save(
            &path,
            RemoteIntent {
                enabled: true,
                keep_display_on: false,
            },
        )
        .expect("escritura");
        clear(&path);
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn json_has_pascal_case_fields() {
        let text = super::to_json(RemoteIntent {
            enabled: true,
            keep_display_on: false,
        });
        assert_eq!(text, r#"{"Enabled":true,"KeepDisplayOn":false}"#);
    }
}
