//! Cliente del pipe v1 para el panel: una conexion persistente, una linea
//! JSON por peticion y otra por respuesta, el mismo contrato que el servidor.
//!
//! Sin `unsafe`: en Windows `OpenOptions` abre pipes nombrados, y la
//! reconexion se limita a reintentar la apertura hasta agotar el plazo.
//! El bucle de reconexion con backoff vive en el panel, no aqui: este cliente
//! solo conecta (con plazo) y pide estado o cambio de modo.

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::time::{Duration, Instant};

use crate::json;

use super::protocol::{Reply, ReplyParseError, Status, parse_reply};

/// Fallo del cliente del pipe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientError {
    /// Nadie escuchaba en el pipe al agotar el plazo de conexion.
    ConnectTimeout(String),
    /// Fallo de E/S o cierre de la conexion por el daemon.
    Io(String),
    /// El daemon rechazo la peticion; trae su texto exacto.
    Server(String),
    /// La respuesta no era el JSON esperado.
    Malformed(String),
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConnectTimeout(name) => write!(f, "sin daemon en el pipe {name}"),
            Self::Io(msg) => write!(f, "pipe: {msg}"),
            Self::Server(msg) => write!(f, "{msg}"),
            Self::Malformed(msg) => write!(f, "respuesta invalida del daemon: {msg}"),
        }
    }
}

impl std::error::Error for ClientError {}

/// Cliente conectado al pipe de un daemon.
pub struct PipeClient {
    reader: BufReader<File>,
    writer: File,
    pipe_name: String,
}

impl PipeClient {
    /// Conecta al pipe `\\.\pipe\<nombre>` reintentando hasta `timeout`.
    /// El nombre es el del pipe, sin la ruta.
    pub fn connect(pipe_name: &str, timeout: Duration) -> Result<Self, ClientError> {
        let path = format!(r"\\.\pipe\{pipe_name}");
        let deadline = Instant::now() + timeout;
        loop {
            match OpenOptions::new().read(true).write(true).open(&path) {
                Ok(file) => {
                    let writer = file
                        .try_clone()
                        .map_err(|e| ClientError::Io(e.to_string()))?;
                    return Ok(Self {
                        reader: BufReader::new(file),
                        writer,
                        pipe_name: pipe_name.to_string(),
                    });
                }
                Err(error) if Instant::now() < deadline => {
                    let _ = error;
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(_) => return Err(ClientError::ConnectTimeout(pipe_name.to_string())),
            }
        }
    }

    /// Nombre del pipe conectado, sin la ruta.
    #[must_use]
    pub fn pipe_name(&self) -> &str {
        &self.pipe_name
    }

    /// Estado actual del daemon.
    pub fn status(&mut self) -> Result<Status, ClientError> {
        self.request("status", None)
    }

    /// Cambia el modo del gobernador y devuelve el estado resultante.
    pub fn set_mode(&mut self, mode: &str) -> Result<Status, ClientError> {
        self.request("mode", Some(mode))
    }

    fn request(&mut self, command: &str, argument: Option<&str>) -> Result<Status, ClientError> {
        let argument_json = argument.map_or_else(
            || "null".to_string(),
            |a| format!("\"{}\"", json::escape(a)),
        );
        let line = format!(
            "{{\"Command\":\"{}\",\"Argument\":{}}}\n",
            json::escape(command),
            argument_json
        );
        self.writer
            .write_all(line.as_bytes())
            .and_then(|()| self.writer.flush())
            .map_err(|e| ClientError::Io(e.to_string()))?;

        let mut response = String::new();
        let read = self
            .reader
            .read_line(&mut response)
            .map_err(|e| ClientError::Io(e.to_string()))?;
        if read == 0 {
            return Err(ClientError::Io("el daemon cerro la conexion".to_string()));
        }
        match parse_reply(&response) {
            Ok(Reply::Status(status)) => Ok(status),
            Ok(Reply::Error(error)) | Err(ReplyParseError::Server(error)) => {
                Err(ClientError::Server(error))
            }
            Err(ReplyParseError::Malformed(error)) => Err(ClientError::Malformed(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ClientError, PipeClient};
    use crate::corpus::Mode;
    use crate::daemon::pipe::IpcServer;
    use crate::daemon::protocol::{Reply, Status, StatusInput};
    use crate::engine::{Fluidity, PowerProfile};
    use crate::snapshot::{Sensors, Source};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    fn test_sensors() -> Sensors {
        Sensors {
            source: Some(Source::Ac),
            battery_percent: 100,
            discharge_rate_mw: None,
            cpu_total_percent: 12.5,
            foreground_cpu_percent: 3.25,
            foreground_pid: 1234,
            foreground_exe: Some("opencode-desktop".to_string()),
            foreground_path: None,
            user_active: true,
            idle_seconds: 1.5,
            brightness_percent: 90,
            temperature_c: None,
            throttle_reasons: None,
            throttle_known: false,
            cpu_queue_length: Some(0.25),
            dpc_percent: None,
            process_count: Some(200),
        }
    }

    fn unique_pipe() -> String {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        format!("Aura.Test.Client.{}.{}", std::process::id(), n)
    }

    #[test]
    fn status_mode_and_server_error_roundtrip() {
        let name = unique_pipe();
        let sensors = test_sensors();
        let mut server = IpcServer::start(&name, move |request| {
            let status_for = |mode: Mode| {
                Reply::Status(Status::new(&StatusInput {
                    sensors: &sensors,
                    mode,
                    profile: PowerProfile::Performance,
                    fluidity: Fluidity::Calm,
                    daemon_uptime_seconds: 7,
                    remaining_mwh: Some(50_000),
                    full_charge_mwh: Some(60_000),
                }))
            };
            match request.command.to_ascii_lowercase().as_str() {
                "status" => status_for(Mode::Auto),
                "mode" => match request.argument.as_deref().and_then(Mode::parse) {
                    Some(mode) => status_for(mode),
                    None => Reply::Error("Modo no valido.".to_string()),
                },
                other => Reply::Error(format!("Comando no permitido: {other}.")),
            }
        });

        let mut client =
            PipeClient::connect(&name, Duration::from_secs(3)).expect("conexion al pipe");
        assert_eq!(client.pipe_name(), name);

        let status = client.status().expect("status");
        assert_eq!(status.mode, Mode::Auto);
        assert_eq!(status.profile, PowerProfile::Performance);
        assert_eq!(status.fluidity, Fluidity::Calm);
        assert_eq!(status.battery_percent, 100);
        assert_eq!(status.brightness_percent, 90);
        assert_eq!(status.foreground_pid, 1234);
        assert_eq!(status.foreground_name.as_deref(), Some("opencode-desktop"));
        assert_eq!(status.daemon_uptime_seconds, 7);
        assert_eq!(status.remaining_mwh, Some(50_000));
        assert!((status.cpu_total_percent - 12.5).abs() < 1e-9);
        assert_eq!(status.queue_length, Some(0.25));
        assert_eq!(status.temperature_c, None);

        let eco = client.set_mode("eco").expect("cambio de modo");
        assert_eq!(eco.mode, Mode::Eco);

        let rejected = client.set_mode("turbo");
        assert!(
            matches!(rejected, Err(ClientError::Server(ref msg)) if msg.contains("no valido")),
            "rechazo inesperado: {rejected:?}"
        );

        drop(client);
        server.stop();
    }

    #[test]
    fn connect_times_out_without_a_server() {
        let name = format!("Aura.Test.Client.Ausente.{}", std::process::id());
        let error = PipeClient::connect(&name, Duration::from_millis(150))
            .err()
            .expect("sin servidor debe fallar");
        assert_eq!(error, ClientError::ConnectTimeout(name));
    }
}
