//! Servidor del pipe v1: un cliente a la vez, una línea JSON por petición y otra
//! por respuesta, como `AuraIpcServer` del oráculo.
//!
//! La DACL se construye con SDDL: el usuario actual puede leer y escribir,
//! Administradores tiene control total y la etiqueta de integridad media permite
//! que el panel no elevado escriba aunque el daemon corra elevado. Si algo falla,
//! se cae a la seguridad predeterminada y se anota; el pipe sigue funcionando.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write as _};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, HLOCAL, LocalFree,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_TYPE_BYTE,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{PCWSTR, PWSTR};

use super::protocol::{Reply, Request, parse_request, reply_json};

/// Servidor en un hilo propio; se para desconectando el cliente actual.
pub(crate) struct IpcServer {
    name: String,
    stop: Arc<AtomicBool>,
    current: Arc<Mutex<isize>>,
    handle: Option<JoinHandle<()>>,
}

impl IpcServer {
    /// Arranca el servidor en un hilo. El nombre es el del pipe, sin `\\.\pipe\`.
    pub(crate) fn start<H>(name: &str, handler: H) -> Self
    where
        H: Fn(Request) -> Reply + Send + 'static,
    {
        let stop = Arc::new(AtomicBool::new(false));
        let current = Arc::new(Mutex::new(0isize));

        let thread_name = name.to_string();
        let stop_thread = Arc::clone(&stop);
        let current_thread = Arc::clone(&current);

        let handle = thread::spawn(move || {
            run_server(&thread_name, &stop_thread, &current_thread, &handler);
        });

        Self {
            name: name.to_string(),
            stop,
            current,
            handle: Some(handle),
        }
    }

    /// Pide parar, desconecta al cliente actual y espera al hilo.
    ///
    /// El hilo puede estar entre dos pipes: se reintenta el cliente efímero hasta
    /// que termina. Si aun así no acaba, se deja el hilo al cierre del proceso en
    /// vez de bloquear la salida del daemon.
    pub(crate) fn stop(&mut self) {
        if self.handle.is_none() {
            return;
        }
        self.stop.store(true, Ordering::SeqCst);

        // Un cliente efímero despierta un `ConnectNamedPipe` pendiente. Si el pipe
        // está ocupado por un cliente real, se desconecta ese handle (fuera del
        // mutex del slot) y el siguiente intento conecta el cliente efímero.
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if OpenOptions::new()
                .read(true)
                .write(true)
                .open(pipe_path(&self.name))
                .is_err()
            {
                let current_handle = self.current.lock().ok().map_or(0, |slot| *slot);
                if current_handle != 0 {
                    // SAFETY: el handle sigue abierto porque el hilo no lo cierra
                    // mientras no vacíe `current`, y esta llamada solo lo desconecta.
                    unsafe {
                        let _ =
                            DisconnectNamedPipe(HANDLE(current_handle as *mut core::ffi::c_void));
                    }
                }
            }
            if self.handle.as_ref().is_some_and(JoinHandle::is_finished) {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }

        if let Some(handle) = self.handle.take() {
            if handle.is_finished() {
                let _ = handle.join();
            } else {
                eprintln!(
                    "pipe: el hilo no terminó a tiempo; se suelta para no bloquear la salida"
                );
            }
        }
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_server<H>(name: &str, stop: &AtomicBool, current: &Mutex<isize>, handler: &H)
where
    H: Fn(Request) -> Reply,
{
    while !stop.load(Ordering::SeqCst) {
        let handle = match create_pipe(name) {
            Ok(handle) => handle,
            Err(code) => {
                eprintln!("pipe: no se pudo crear (error {code}); reintento en 2 s");
                thread::sleep(Duration::from_secs(2));
                continue;
            }
        };

        if let Ok(mut slot) = current.lock() {
            *slot = handle.0 as isize;
        }

        if stop.load(Ordering::SeqCst) {
            close_handle(handle);
            clear_current(current);
            break;
        }

        if !connect(handle) {
            close_handle(handle);
            clear_current(current);
            continue;
        }

        if stop.load(Ordering::SeqCst) {
            close_handle(handle);
            clear_current(current);
            break;
        }

        // SAFETY: `handle` lo devolvió `CreateNamedPipeW` y nadie más lo posee;
        // `File` se cierra al salir de este bloque.
        let pipe = unsafe { File::from_raw_handle(handle.0) };
        serve(&pipe, handler);

        // SAFETY: el handle sigue abierto dentro de `pipe`; desconectar no lo cierra.
        unsafe {
            let _ = DisconnectNamedPipe(HANDLE(pipe.as_raw_handle()));
        }
        clear_current(current);
    }
}

fn serve<H>(mut pipe: &File, handler: &H)
where
    H: Fn(Request) -> Reply,
{
    let Ok(reader_file) = pipe.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reader_file);
    let mut line = String::new();

    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }

        let reply = match parse_request(&line) {
            Some(request) => handler(request),
            None => Reply::Error("Petición inválida.".to_string()),
        };
        let text = reply_json(&reply);

        if pipe.write_all(text.as_bytes()).is_err() || pipe.write_all(b"\n").is_err() {
            return;
        }
    }
}

/// Crea el pipe con la DACL; si el sistema rechaza la etiqueta de integridad
/// (error 1314), reintenta solo con la DACL, como hace el oráculo.
fn create_pipe(name: &str) -> Result<HANDLE, u32> {
    let path: Vec<u16> = pipe_path(name)
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    if let Some(descriptor) = security_descriptor(true) {
        match create_with(&path, Some(&descriptor)) {
            Ok(handle) => return Ok(handle),
            Err(1314) => {}
            Err(code) => return Err(code),
        }
    }

    if let Some(descriptor) = security_descriptor(false) {
        return create_with(&path, Some(&descriptor));
    }

    create_with(&path, None)
}

fn create_with(path: &[u16], descriptor: Option<&SecurityDescriptor>) -> Result<HANDLE, u32> {
    let mut attributes = descriptor.map(|descriptor| SECURITY_ATTRIBUTES {
        nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(0),
        lpSecurityDescriptor: descriptor.0.0,
        bInheritHandle: windows::Win32::Foundation::FALSE,
    });

    // SAFETY: el nombre y los atributos viven hasta que la llamada termina; el
    // descriptor queda vivo en el llamante mientras se crea el pipe.
    let handle = unsafe {
        CreateNamedPipeW(
            PCWSTR(path.as_ptr()),
            PIPE_ACCESS_DUPLEX,
            // Byte, lectura byte y espera son cero: basta con el tipo.
            PIPE_TYPE_BYTE,
            1,
            0,
            0,
            0,
            attributes
                .as_mut()
                .map(|attributes| attributes as *const SECURITY_ATTRIBUTES),
        )
    };

    if handle.is_invalid() {
        // SAFETY: solo se lee el último error del hilo; no hay punteros.
        return Err(unsafe { GetLastError() }.0);
    }

    Ok(handle)
}

fn connect(handle: HANDLE) -> bool {
    // SAFETY: el handle es un pipe creado por `create_pipe` y no se usa en paralelo.
    match unsafe { ConnectNamedPipe(handle, None) } {
        Ok(()) => true,
        Err(error) => {
            let code = error.code().0 as u32 & 0xFFFF;
            code == ERROR_PIPE_CONNECTED.0
        }
    }
}

fn clear_current(current: &Mutex<isize>) {
    if let Ok(mut slot) = current.lock() {
        *slot = 0;
    }
}

fn close_handle(handle: HANDLE) {
    // SAFETY: el handle se creó en este hilo y no se usa después.
    unsafe {
        let _ = CloseHandle(handle);
    }
}

fn pipe_path(name: &str) -> String {
    format!(r"\\.\pipe\{name}")
}

/// Descriptor de seguridad con la DACL del oráculo y etiqueta media.
struct SecurityDescriptor(PSECURITY_DESCRIPTOR);

impl Drop for SecurityDescriptor {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            // SAFETY: el descriptor lo asignó `ConvertStringSecurityDescriptor...`
            // y se libera exactamente una vez con `LocalFree`.
            unsafe {
                let _ = LocalFree(Some(HLOCAL(self.0.0)));
            }
        }
    }
}

fn security_descriptor(with_label: bool) -> Option<SecurityDescriptor> {
    let sid = current_user_sid()?;
    let sddl = if with_label {
        format!("D:(A;;GA;;;BA)(A;;GRGW;;;{sid})(S:(ML;;NW;;;ME))")
    } else {
        format!("D:(A;;GA;;;BA)(A;;GRGW;;;{sid})")
    };
    let wide: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();

    // SAFETY: la cadena está terminada en cero y el puntero de salida apunta a un
    // local inicializado; el descriptor devuelto se libera en `SecurityDescriptor`.
    match unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(wide.as_ptr()),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
    } {
        Ok(()) => Some(SecurityDescriptor(descriptor)),
        Err(_) => None,
    }
}

/// SID del usuario actual en formato SDDL (`S-1-5-...`).
fn current_user_sid() -> Option<String> {
    // SAFETY: el token se abre para consulta y se cierra en todas las rutas; los
    // búferes son locales y se dimensionan con la longitud que devuelve la API.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;

        let mut length = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut length);
        if length == 0 {
            let _ = CloseHandle(token);
            return None;
        }

        let mut buffer = vec![0u8; length as usize];
        let result = GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            length,
            &mut length,
        );
        let _ = CloseHandle(token);
        result.ok()?;

        // El búfer es de bytes: se copia con alineación explícita.
        let user = std::ptr::read_unaligned(buffer.as_ptr().cast::<TOKEN_USER>());
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text).ok()?;
        let value = text.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        value
    }
}

#[cfg(test)]
mod tests {
    use super::{IpcServer, current_user_sid, pipe_path};
    use crate::corpus::Mode;
    use crate::daemon::protocol::{Reply, Request, Status, StatusInput};
    use crate::engine::{Fluidity, PowerProfile};
    use crate::snapshot::Sensors;
    use std::fs::File;
    use std::io::{BufRead, BufReader, Write};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    fn unique_name() -> String {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |value| value.as_nanos());
        format!("Aura.Test.{}.{nanos}", std::process::id())
    }

    fn handler(request: &Request) -> Reply {
        match request.command.to_ascii_lowercase().as_str() {
            "status" => Reply::Status(Status::new(&StatusInput {
                sensors: &Sensors::default(),
                mode: Mode::Auto,
                profile: PowerProfile::Eco,
                fluidity: Fluidity::Calm,
                daemon_uptime_seconds: 1,
                remaining_mwh: None,
                full_charge_mwh: None,
            })),
            other => Reply::Error(format!("Comando no permitido: {other}.")),
        }
    }

    fn connect(name: &str) -> File {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(pipe_path(name))
            {
                Ok(file) => return file,
                Err(error) if Instant::now() < deadline => {
                    let _ = error;
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(error) => panic!("no se pudo conectar al pipe de prueba: {error}"),
            }
        }
    }

    fn ask(reader: &mut BufReader<File>, writer: &mut File, request: &str) -> String {
        writer.write_all(request.as_bytes()).expect("escritura");
        writer.write_all(b"\n").expect("fin de línea");
        let mut line = String::new();
        reader.read_line(&mut line).expect("respuesta");
        line
    }

    #[test]
    fn serves_status_and_rejects_unknown_or_malformed_requests() {
        let name = unique_name();
        let mut server = IpcServer::start(&name, |request| handler(&request));
        let file = connect(&name);
        let mut writer = file.try_clone().expect("clon de escritura");
        let mut reader = BufReader::new(file);

        let status = ask(&mut reader, &mut writer, r#"{"Command":"status"}"#);
        assert!(status.contains(r#""Ok":true"#), "respuesta: {status}");
        assert!(status.contains(r#""Status":{"#), "respuesta: {status}");
        assert!(
            status.contains(r#""DaemonUptimeSeconds":1"#),
            "respuesta: {status}"
        );

        let unknown = ask(&mut reader, &mut writer, r#"{"Command":"kill"}"#);
        assert!(unknown.contains(r#""Ok":false"#), "respuesta: {unknown}");
        assert!(
            unknown.contains("Comando no permitido: kill."),
            "respuesta: {unknown}"
        );

        let malformed = ask(&mut reader, &mut writer, "{no es json");
        assert!(
            malformed.contains("Petición inválida."),
            "respuesta: {malformed}"
        );

        drop(reader);
        drop(writer);
        server.stop();
    }

    #[test]
    fn the_current_user_has_a_sddl_sid() {
        let sid = current_user_sid().expect("SID del usuario actual");
        assert!(sid.starts_with("S-1-"), "SID inesperado: {sid}");
    }
}
