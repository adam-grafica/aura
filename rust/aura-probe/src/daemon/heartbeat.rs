//! Latido del daemon: `state.json` con la última vuelta, como `Heartbeat` del oráculo.
//!
//! La escritura es atómica (temporal + renombrado) y nunca propaga errores: si el
//! disco está lleno o faltan permisos, el daemon sigue gobernando sin latido.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use crate::json;
use crate::time::system_time_to_iso8601;

/// Escritor del latido con iteración creciente.
pub(crate) struct Heartbeat {
    path: PathBuf,
    iteration: u64,
    started: Instant,
}

impl Heartbeat {
    /// Crea el escritor para la ruta dada.
    pub(crate) fn new(path: PathBuf) -> Self {
        Self {
            path,
            iteration: 0,
            started: Instant::now(),
        }
    }

    /// Escribe una vuelta completa. Devuelve la iteración alcanzada.
    pub(crate) fn beat(&mut self, phase: &str) -> u64 {
        self.iteration = self.iteration.saturating_add(1);
        let at = system_time_to_iso8601(SystemTime::now());
        let uptime_ms = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let body = format!(
            "{{\"At\":\"{}\",\"Phase\":\"{}\",\"Iteration\":{},\"UptimeMs\":{}}}",
            json::escape(&at),
            json::escape(phase),
            self.iteration,
            uptime_ms,
        );
        write_atomic(&self.path, &body);
        self.iteration
    }
}

/// Escribe el archivo completo y lo mueve encima; un lector nunca ve media línea.
fn write_atomic(path: &Path, body: &str) {
    let Some(directory) = path.parent() else {
        return;
    };
    if fs::create_dir_all(directory).is_err() {
        return;
    }

    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    if fs::write(&temporary, body).is_err() {
        let _ = fs::remove_file(&temporary);
        return;
    }

    if fs::rename(&temporary, path).is_err() {
        let _ = fs::remove_file(&temporary);
    }
}

#[cfg(test)]
mod tests {
    use super::Heartbeat;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path() -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |value| value.as_nanos());
        std::env::temp_dir()
            .join(format!("aura-heartbeat-{}-{nanos}", std::process::id()))
            .join("state.json")
    }

    #[test]
    fn writes_the_oracle_fields_and_increments() {
        let path = temp_path();
        let mut heartbeat = Heartbeat::new(path.clone());

        assert_eq!(heartbeat.beat("reconcile"), 1);
        assert_eq!(heartbeat.beat("reconcile"), 2);

        let text = std::fs::read_to_string(&path).expect("latido escrito");
        assert!(text.contains(r#""Phase":"reconcile""#));
        assert!(text.contains(r#""Iteration":2"#));
        assert!(text.contains(r#""UptimeMs":"#));
        assert!(text.contains(r#""At":""#));

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_bad_path_does_not_panic() {
        let mut heartbeat = Heartbeat::new(std::path::PathBuf::from(""));
        assert_eq!(heartbeat.beat("reconcile"), 1);
    }
}
