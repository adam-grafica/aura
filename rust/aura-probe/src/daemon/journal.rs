//! Diario append-only por día, con el formato de `FileJournal` del oráculo.
//!
//! Escribir nunca lanza: el agente no puede morir porque el disco esté lleno o
//! porque falten permisos. La fecha y la hora son locales, como en .NET.

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Mutex;

use windows::Win32::System::SystemInformation::GetLocalTime;

/// Diario de texto con una línea por suceso.
pub(crate) struct Journal {
    directory: PathBuf,
    echo: bool,
    gate: Mutex<()>,
}

impl Journal {
    /// Crea el diario en el directorio dado; `echo` replica a la consola.
    pub(crate) fn new(directory: PathBuf, echo: bool) -> Self {
        Self {
            directory,
            echo,
            gate: Mutex::new(()),
        }
    }

    /// Escribe una línea con la hora local. No propaga errores.
    pub(crate) fn write(&self, message: &str) {
        // SAFETY: `GetLocalTime` solo rellena una estructura local; no retiene punteros.
        let now = unsafe { GetLocalTime() };
        let stamp = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
        );
        let line = format!("{stamp}  {message}");

        if self.echo {
            println!("{line}");
        }

        // Un solo escritor a la vez: el pipe y el bucle comparten el diario.
        let _guard = self.gate.lock();

        if fs::create_dir_all(&self.directory).is_err() {
            return;
        }

        let path = self.directory.join(format!(
            "aura-{:04}{:02}{:02}.log",
            now.wYear, now.wMonth, now.wDay
        ));
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Journal;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir() -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |value| value.as_nanos());
        std::env::temp_dir().join(format!("aura-journal-{}-{nanos}", std::process::id()))
    }

    #[test]
    fn writes_a_daily_file_with_the_message() {
        let directory = temp_dir();
        let journal = Journal::new(directory.clone(), false);
        journal.write("daemon iniciado");

        let mut found = None;
        for entry in std::fs::read_dir(&directory).expect("directorio del diario") {
            let path = entry.expect("entrada").path();
            if path.extension().is_some_and(|extension| extension == "log") {
                found = Some(std::fs::read_to_string(path).expect("diario legible"));
            }
        }

        let text = found.expect("archivo aura-YYYYMMDD.log");
        assert!(text.contains("daemon iniciado"));
        assert!(text.len() > "daemon iniciado".len());

        let _ = std::fs::remove_dir_all(&directory);
    }
}
