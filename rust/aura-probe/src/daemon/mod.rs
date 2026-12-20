//! Daemon nativo: instancia única, pipe v1, latido, diario, gobernador y modo remoto.
//!
//! El bucle principal late una vez por segundo y delega la decisión en el hilo de
//! muestreo (`Sampler`), que lee sensores cada 2 s y publica la última decisión. El
//! pipe solo expone estado y cambio de modo; la lista de comandos es cerrada.
//!
//! Seguridad: `run` arranca en modo de prueba salvo que `apply` sea verdadero, y
//! `apply` exige un token elevado. El daemon nunca captura ni restaura el snapshot
//! por su cuenta: lee `AuraScheme` para conocer el plan que Aura debería tener y, solo
//! en modo real, lo reactiva si dejó de ser el activo (cada 60 s, como el oráculo).

pub mod client;
pub mod config_store;
pub mod heartbeat;
pub mod journal;
pub mod lock;
pub mod pipe;
pub mod protocol;
pub mod remote_store;
pub mod snapshot_store;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, TRUE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{BOOL, GUID};

use crate::actuators::boost::BoostActuator;
use crate::actuators::overlay::OverlayActuator;
use crate::actuators::remote::RemoteHold;
use crate::actuators::snapshot::{ensure_active_scheme, format_scheme, parse_scheme};
use crate::corpus::Mode;
use crate::engine::governor::{
    BoostLevel, Decision, DryRunActuator, Governor, PowerActuator, PowerProfile,
    SAMPLER_INTERVAL_MS,
};
use crate::engine::live::LiveActuator;
use crate::engine::sampler::{SampledState, Sampler};
use crate::sensors::{battery, self_proc};

use self::heartbeat::Heartbeat;
use self::journal::Journal;
use self::lock::SingleInstance;
use self::pipe::IpcServer;
use self::protocol::{Reply, Request, Status, StatusInput};

/// Marca de parada que pone el manejador de Ctrl+C.
static STOP: AtomicBool = AtomicBool::new(false);

/// Opciones del daemon. En producción se usan los valores de [`DaemonOptions::production`];
/// las pruebas aíslan pipe, mutex y directorio de datos.
#[derive(Clone, Debug)]
pub struct DaemonOptions {
    /// Nombre del pipe, sin `\\.\pipe\`.
    pub pipe_name: String,
    /// Nombre del mutex de instancia única.
    pub mutex_name: String,
    /// Directorio de datos (`snapshot.json`, `state.json`, `remote.json`, `logs`).
    pub data_dir: PathBuf,
    /// Aplicar cambios reales; falso es modo de prueba.
    pub apply: bool,
    /// Duración máxima para pruebas; `None` en producción.
    pub run_for: Option<Duration>,
    /// Imprimir el consumo del proceso cada segundo (línea `stats` en JSON).
    pub stats: bool,
}

impl DaemonOptions {
    /// Opciones de producción. El modo real exige elevación; el de prueba no.
    #[must_use]
    pub fn production(apply: bool) -> Self {
        Self {
            pipe_name: "Aura.Agent.v1".to_string(),
            mutex_name: r"Global\Aura.Agent".to_string(),
            data_dir: default_data_dir(),
            apply,
            run_for: None,
            stats: false,
        }
    }
}

/// Directorio de datos del producto: `%ProgramData%\Aura`.
#[must_use]
pub fn default_data_dir() -> PathBuf {
    std::env::var_os("ProgramData")
        .map_or_else(|| PathBuf::from(r"C:\ProgramData"), PathBuf::from)
        .join("Aura")
}

/// Resultado normal de una ejecución.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DaemonExit {
    /// Ya había otro daemon con el mismo mutex; no se tocó nada.
    AlreadyRunning,
    /// El bucle terminó por Ctrl+C o por la duración de prueba.
    Stopped,
}

/// Errores que impiden arrancar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DaemonError {
    /// No se pudo crear el mutex; lleva el código de Win32.
    Mutex(u32),
    /// Se pidió aplicar cambios sin token elevado.
    ElevationRequired,
}

impl std::fmt::Display for DaemonError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Mutex(code) => write!(formatter, "no se pudo crear el mutex (error {code})"),
            Self::ElevationRequired => {
                formatter.write_str("Esta acción requiere una consola elevada (Administrador).")
            }
        }
    }
}

impl std::error::Error for DaemonError {}

/// Arranca el daemon y no vuelve hasta que termina.
pub fn run(options: &DaemonOptions) -> Result<DaemonExit, DaemonError> {
    if options.apply {
        if !is_elevated() {
            return Err(DaemonError::ElevationRequired);
        }
        run_inner(options, LiveActuator::new())
    } else {
        run_inner(options, DryRunActuator::new())
    }
}

// Arranque y bucle en un flujo lineal: separarlo en helpers escondería el orden
// de adquisición y liberación (mutex, pipe, sampler, boost, energía).
#[allow(clippy::too_many_lines)]
fn run_inner<A: PowerActuator + 'static>(
    options: &DaemonOptions,
    actuator: A,
) -> Result<DaemonExit, DaemonError> {
    let Some(_instance) =
        SingleInstance::acquire(&options.mutex_name).map_err(DaemonError::Mutex)?
    else {
        return Ok(DaemonExit::AlreadyRunning);
    };

    STOP.store(false, Ordering::SeqCst);
    let journal = Arc::new(Journal::new(options.data_dir.join("logs"), false));
    journal.write(if options.apply {
        "Aura daemon iniciado (real)."
    } else {
        "Aura daemon iniciado (dry-run)."
    });

    install_ctrl_handler(&journal);

    let snapshot_path = options.data_dir.join("snapshot.json");
    let aura_plan = match snapshot_store::load(&snapshot_path) {
        snapshot_store::LoadOutcome::Loaded(snapshot) => {
            match &snapshot.aura_scheme {
                Some(scheme) => journal.write(&format!("Snapshot cargado: plan Aura {scheme}.")),
                None => journal.write("Snapshot cargado sin plan Aura."),
            }
            snapshot.aura_scheme.as_deref().and_then(parse_scheme)
        }
        snapshot_store::LoadOutcome::Corrupt => {
            journal.write("Snapshot ilegible: se apartó y se sigue sin estado original.");
            None
        }
        snapshot_store::LoadOutcome::Missing => {
            journal.write("No hay snapshot guardado.");
            None
        }
    };

    let remote_path = options.data_dir.join("remote.json");
    let remote_intent = remote_store::load(&remote_path);
    let _remote = if remote_intent.enabled {
        if let Some(hold) = RemoteHold::acquire("Aura: modo remoto", remote_intent.keep_display_on)
        {
            journal.write(&format!(
                "Modo remoto activo (pantalla {}).",
                if hold.display_required() {
                    "encendida"
                } else {
                    "sin bloquear"
                }
            ));
            Some(hold)
        } else {
            journal.write("Modo remoto pedido, pero la solicitud de energía falló.");
            None
        }
    } else {
        None
    };

    let mode = Arc::new(Mutex::new(Mode::Auto));
    let user_config = config_store::load(&options.data_dir);
    if config_store::config_path(&options.data_dir).is_file() {
        journal.write("Configuracion de usuario cargada (config.json).");
    }
    let autonomous = Arc::new(Mutex::new(user_config.autonomous_work));
    let governor = Governor::with_actuator(user_config, actuator);
    let mut sampler = Sampler::start_with_governor(
        governor,
        SAMPLER_INTERVAL_MS,
        Some(Arc::clone(&mode)),
        Some(Arc::clone(&autonomous)),
    );
    let state = sampler.handle();

    let started = Instant::now();
    let handler_journal = Arc::clone(&journal);
    let handler_mode = Arc::clone(&mode);
    let handler_state = Arc::clone(&state);
    let mut server = IpcServer::start(&options.pipe_name, move |request| {
        handle_request(
            &request,
            &handler_state,
            &handler_mode,
            &handler_journal,
            started,
        )
    });
    journal.write(&format!("Pipe escuchando en {}.", options.pipe_name));

    let boost = options.apply.then(BoostActuator::new);
    let mut boosted_pid = 0u32;
    let mut boosted_level = BoostLevel::AboveNormal;
    let mut last_seq = 0u64;
    let mut last_profile: Option<PowerProfile> = None;
    let mut heartbeat = Heartbeat::new(options.data_dir.join("state.json"));
    let mut last_plan_check: Option<Instant> = None;

    loop {
        if STOP.load(Ordering::SeqCst) {
            break;
        }

        let elapsed = started.elapsed();
        if options.run_for.is_some_and(|limit| elapsed >= limit) {
            break;
        }

        if let Some(sample) = state.lock().ok().map(|guard| guard.clone()) {
            if sample.seq != last_seq {
                last_seq = sample.seq;
                if let Some(decision) = &sample.decision {
                    if last_profile != Some(decision.profile) {
                        journal.write(&format!(
                            "Overlay {} ({}).",
                            decision.profile.as_str(),
                            decision.reason
                        ));
                        last_profile = Some(decision.profile);
                    }

                    if let (Some(boost), Some(sensors)) = (boost.as_ref(), sample.sensors.as_ref())
                    {
                        apply_boost(
                            boost,
                            &mut boosted_pid,
                            &mut boosted_level,
                            sensors.foreground_pid,
                            decision,
                            &journal,
                        );
                    }
                }
            }
        }

        heartbeat.beat("reconcile");

        // Plan base y overlay: en modo real, cada 60 s se corrige cualquier
        // desvio externo (el usuario o Windows cambio el plan/el overlay, p. ej.
        // el Ahorro de bateria). En dry-run no se toca el sistema.
        if options.apply {
            let due = last_plan_check.is_none_or(|t| t.elapsed() >= Duration::from_secs(60));
            if due {
                last_plan_check = Some(Instant::now());
                if let Some(plan) = aura_plan.as_ref() {
                    match ensure_active_scheme(plan) {
                        Ok(true) => journal
                            .write(&format!("Plan Aura reactivado ({}).", format_scheme(plan))),
                        Ok(false) => {}
                        Err(code) => journal.write(&format!(
                            "No se pudo reactivar el plan Aura ({}): código {code}.",
                            format_scheme(plan)
                        )),
                    }
                }
                enforce_overlay(&state, &journal);
                // Trabajo autonomo: recarga config.json (<=60 s tras el
                // toggle del panel) y aplica/restaura los timeouts.
                let enabled = config_store::load(&options.data_dir).autonomous_work;
                if let Ok(mut slot) = autonomous.lock() {
                    *slot = enabled;
                }
                match crate::actuators::autonomous::enforce(
                    &options.data_dir,
                    enabled,
                    aura_plan.as_ref(),
                ) {
                    Ok(true) => journal.write(if enabled {
                        "Trabajo autonomo activado: pantalla, suspension e hibernacion nunca (CA y CC)."
                    } else {
                        "Trabajo autonomo desactivado: timeouts restaurados."
                    }),
                    Ok(false) => {}
                    Err(error) => journal.write(&format!("Trabajo autonomo: {error}")),
                }
            }
        }

        if options.stats {
            print_stats(started);
        }

        let remaining = options.run_for.map_or(Duration::from_secs(1), |limit| {
            limit.saturating_sub(elapsed)
        });
        std::thread::sleep(remaining.min(Duration::from_secs(1)));
    }

    if options.stats {
        print_stats(started);
    }

    server.stop();
    if let Some(boost) = boost.as_ref() {
        let _ = boost.release();
    }
    sampler.stop();
    journal.write("Aura daemon detenido.");
    Ok(DaemonExit::Stopped)
}

/// Escribe una línea JSON con el consumo del proceso, para `daemon --stats`.
///
/// Va a la salida estándar, no al diario: es una herramienta de medición y no
/// debe quedar registrada en el producto.
fn print_stats(started: Instant) {
    use std::io::Write as _;

    let uptime_ms = started.elapsed().as_millis();
    let mut out = std::io::stdout().lock();
    let _ = writeln!(
        out,
        "{{\"stats\":{{\"uptimeMs\":{uptime_ms},\"proc\":{}}}}}",
        self_proc::read().to_json()
    );
    let _ = out.flush();
}

/// Aplica o suelta el boost del primer plano según la última decisión.
/// Corrige el overlay si Windows o el usuario lo han cambiado contra el
/// perfil vigente: se lee el real, se compara con el deseado y se reaplica
/// avisando en el diario (una linea por correccion; la propia correccion
/// deja el sistema alineado, sin bucle de peleas).
fn enforce_overlay(state: &Arc<Mutex<SampledState>>, journal: &Journal) {
    let Some(profile) = state
        .lock()
        .ok()
        .and_then(|g| g.decision.as_ref().map(|d| d.profile))
    else {
        return;
    };
    let actuator = OverlayActuator;
    let desired = crate::actuators::overlay::to_guid(profile);
    let Some(actual) = actuator.actual_guid() else {
        return;
    };
    if overlay_mismatch(Some(actual), desired) {
        let before = actuator
            .get_actual()
            .map_or_else(|| "?".to_string(), |p| p.as_str().to_string());
        match actuator.set_guid(&desired) {
            Ok(()) => journal.write(&format!(
                "Overlay corregido a {} (el sistema tenia {}; posible ajuste manual de Windows o Ahorro de bateria).",
                profile.as_str(),
                before
            )),
            Err(code) => journal.write(&format!(
                "No se pudo corregir el overlay a {}: codigo {code}.",
                profile.as_str()
            )),
        }
    }
}

/// true si el overlay real no es el deseado para el perfil.
fn overlay_mismatch(actual: Option<GUID>, desired: GUID) -> bool {
    actual.is_some_and(|a| a != desired)
}

/// Verdadero si hay que conservar la elevacion actual en lugar de cambiar de objetivo.
///
/// Un juego ya elevado a `High` no se reemplaza por el `AboveNormal` de otra
/// ventana: el primer plano parpadea (escritorio, barra de tareas, panel) y el
/// juego perdia la prioridad cada pocos segundos en plena partida. Se suelta en
/// cuanto el proceso desaparece o el gobernador deja de querer boost.
fn keep_elevated_game(
    boosted_pid: u32,
    boosted_level: BoostLevel,
    decision: &Decision,
    alive: bool,
) -> bool {
    decision.boost_wanted
        && boosted_level == BoostLevel::High
        && decision.boost_level != BoostLevel::High
        && boosted_pid > 4
        && alive
}

fn apply_boost(
    boost: &BoostActuator,
    boosted_pid: &mut u32,
    boosted_level: &mut BoostLevel,
    foreground_pid: i32,
    decision: &Decision,
    journal: &Journal,
) {
    let pid = u32::try_from(foreground_pid.max(0)).unwrap_or(0);
    if decision.boost_wanted && pid > 4 {
        if keep_elevated_game(
            *boosted_pid,
            *boosted_level,
            decision,
            BoostActuator::alive(*boosted_pid),
        ) {
            return;
        }
        if *boosted_pid != pid && boost.hold(pid, decision.boost_level) {
            journal.write(&format!(
                "Primer plano priorizado (PID {pid}, {:?}).",
                decision.boost_level
            ));
            *boosted_pid = pid;
            *boosted_level = decision.boost_level;
        }
    } else if *boosted_pid != 0 {
        let _ = boost.release();
        journal.write("Prioridad del primer plano restaurada.");
        *boosted_pid = 0;
        *boosted_level = BoostLevel::AboveNormal;
    }
}

/// Atiende una petición del panel con la última muestra y el modo vigente.
fn handle_request(
    request: &Request,
    state: &Mutex<SampledState>,
    mode: &Mutex<Mode>,
    journal: &Journal,
    started: Instant,
) -> Reply {
    match request.command.to_ascii_lowercase().as_str() {
        "status" => Reply::Status(build_status(state, mode, started)),
        "mode" => {
            let Some(parsed) = request.argument.as_deref().and_then(Mode::parse) else {
                return Reply::Error("Modo inválido (Auto, Performance, Eco o Pause).".to_string());
            };

            if let Ok(mut current) = mode.lock() {
                *current = parsed;
            }
            journal.write(&format!("Modo desde el panel: {}.", parsed.as_str()));
            Reply::Status(build_status(state, mode, started))
        }
        _ => Reply::Error(format!("Comando no permitido: {}.", request.command)),
    }
}

/// Construye `AuraStatus` con la muestra publicada y una lectura fresca de capacidad.
fn build_status(state: &Mutex<SampledState>, mode: &Mutex<Mode>, started: Instant) -> Status {
    let sample = state
        .lock()
        .ok()
        .map(|guard| guard.clone())
        .unwrap_or_default();
    let sensors = sample.sensors.unwrap_or_default();
    let decision = sample.decision.unwrap_or_else(Decision::initial);
    let battery = battery::read();
    let uptime = i32::try_from(started.elapsed().as_secs()).unwrap_or(i32::MAX);

    Status::new(&StatusInput {
        sensors: &sensors,
        mode: mode.lock().map_or(Mode::Auto, |value| *value),
        profile: decision.profile,
        fluidity: decision.fluidity,
        daemon_uptime_seconds: uptime,
        remaining_mwh: battery.remaining_mwh,
        full_charge_mwh: battery.full_charge_mwh,
    })
}

/// Instala el manejador de Ctrl+C; si falla, el daemon sigue y se apaga por el
/// cierre del proceso (el mutex y las solicitudes de energía se liberan igual).
fn install_ctrl_handler(journal: &Journal) {
    // SAFETY: el manejador es una función `extern "system"` con la firma que exige
    // la API y solo escribe un `AtomicBool`. La llamada se hace una vez por arranque.
    if unsafe { SetConsoleCtrlHandler(Some(ctrl_handler), true) }.is_err() {
        journal.write("No se pudo instalar el manejador de Ctrl+C.");
    }
}

/// Manejador de Ctrl+C: pide al bucle que termine y deja que el sistema cierre.
unsafe extern "system" fn ctrl_handler(_ctrl_type: u32) -> BOOL {
    STOP.store(true, Ordering::SeqCst);
    TRUE
}

/// Consulta el token del proceso: un administrador con UAC elevado devuelve verdadero.
pub(crate) fn is_elevated() -> bool {
    // SAFETY: el token se abre para consulta y se cierra en todas las rutas; el
    // búfer de salida es una estructura local del tamaño que la API espera.
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }

        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut length = 0u32;
        let result = GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            u32::try_from(std::mem::size_of::<TOKEN_ELEVATION>()).unwrap_or(0),
            &mut length,
        );
        let _ = CloseHandle(token);

        result.is_ok() && elevation.TokenIsElevated != 0
    }
}

#[cfg(test)]
mod tests {
    use super::keep_elevated_game;
    use crate::engine::governor::{BoostLevel, Decision};

    fn decision(wanted: bool, level: BoostLevel) -> Decision {
        let mut d = Decision::initial();
        d.boost_wanted = wanted;
        d.boost_level = level;
        d
    }

    #[test]
    fn an_elevated_game_survives_foreground_flicker() {
        let other = decision(true, BoostLevel::AboveNormal);
        assert!(keep_elevated_game(9776, BoostLevel::High, &other, true));
    }

    #[test]
    fn the_game_hold_ends_when_the_process_dies() {
        let other = decision(true, BoostLevel::AboveNormal);
        assert!(!keep_elevated_game(9776, BoostLevel::High, &other, false));
    }

    #[test]
    fn the_game_hold_ends_when_boost_is_no_longer_wanted() {
        let idle = decision(false, BoostLevel::AboveNormal);
        assert!(!keep_elevated_game(9776, BoostLevel::High, &idle, true));
    }

    #[test]
    fn a_plain_foreground_switch_still_swaps_targets() {
        let other = decision(true, BoostLevel::AboveNormal);
        assert!(!keep_elevated_game(
            5504,
            BoostLevel::AboveNormal,
            &other,
            true
        ));
    }

    use super::{DaemonExit, DaemonOptions, Mode, build_status, default_data_dir, run};
    use crate::engine::sampler::SampledState;
    use std::io::{BufRead, BufReader, Write as _};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn unique(prefix: &str) -> String {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |value| value.as_nanos());
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        format!("{prefix}.{}.{nanos}.{count}", std::process::id())
    }

    fn options() -> DaemonOptions {
        DaemonOptions {
            pipe_name: unique("Aura.Test.Pipe"),
            mutex_name: unique(r"Local\Aura.Test.Mutex"),
            data_dir: std::env::temp_dir().join(unique("aura-daemon")),
            apply: false,
            run_for: Some(Duration::from_millis(1_500)),
            stats: false,
        }
    }

    #[test]
    fn production_uses_the_documented_names() {
        let production = DaemonOptions::production(false);
        assert_eq!(production.pipe_name, "Aura.Agent.v1");
        assert_eq!(production.mutex_name, r"Global\Aura.Agent");
        assert_eq!(production.data_dir, default_data_dir());
    }

    #[test]
    fn status_without_samples_still_has_the_oracle_shape() {
        let state = Mutex::new(SampledState::default());
        let mode = Mutex::new(Mode::Auto);
        let status = build_status(&state, &mode, Instant::now());
        let json = status.to_json();
        assert!(json.contains(r#""Mode":"Auto""#));
        assert!(json.contains(r#""Profile":"Eco""#));
        assert!(json.contains(r#""Fluidity":"Calm""#));
    }

    #[test]
    fn a_second_daemon_exits_without_touching_anything() {
        let first_options = options();
        let mut second_options = first_options.clone();
        second_options.pipe_name = unique("Aura.Test.Pipe.Second");

        let first = std::thread::spawn(move || run(&first_options));
        // Da tiempo a crear el mutex antes de lanzar el segundo.
        std::thread::sleep(Duration::from_millis(350));
        let second = run(&second_options);

        assert_eq!(second, Ok(DaemonExit::AlreadyRunning));
        assert_eq!(
            first.join().expect("hilo del primer daemon"),
            Ok(DaemonExit::Stopped)
        );
    }

    #[test]
    fn overlay_mismatch_only_when_actual_differs() {
        let desired = windows::core::GUID::from_u128(1);
        assert!(!super::overlay_mismatch(Some(desired), desired));
        assert!(super::overlay_mismatch(
            Some(windows::core::GUID::from_u128(2)),
            desired
        ));
        assert!(!super::overlay_mismatch(None, desired));
    }

    #[test]
    fn writes_heartbeat_snapshot_state_and_pipe_status() {
        let options = options();
        let data_dir = options.data_dir.clone();
        let pipe_name = options.pipe_name.clone();
        let daemon = std::thread::spawn(move || run(&options));

        let deadline = Instant::now() + Duration::from_secs(5);
        let state_path = data_dir.join("state.json");
        while !state_path.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(state_path.exists(), "el daemon debe escribir state.json");

        // El pipe responde con el JSON del oráculo.
        let mut connected = None;
        while Instant::now() < deadline {
            match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(format!(r"\\.\pipe\{pipe_name}"))
            {
                Ok(file) => {
                    connected = Some(file);
                    break;
                }
                Err(_) => std::thread::sleep(Duration::from_millis(25)),
            }
        }
        let file = connected.expect("pipe del daemon");
        let mut writer = file.try_clone().expect("clon");
        let mut reader = BufReader::new(file);
        writer
            .write_all(b"{\"Command\":\"status\"}\n")
            .expect("petición");
        let mut line = String::new();
        reader.read_line(&mut line).expect("respuesta");
        assert!(line.contains(r#""Ok":true"#), "respuesta: {line}");
        assert!(line.contains(r#""Status":{"#), "respuesta: {line}");

        writer
            .write_all(b"{\"Command\":\"mode\",\"Argument\":\"eco\"}\n")
            .expect("cambio de modo");
        let mut mode = String::new();
        reader.read_line(&mut mode).expect("respuesta de modo");
        assert!(mode.contains(r#""Mode":"Eco""#), "respuesta: {mode}");

        writer
            .write_all(b"{\"Command\":\"mode\",\"Argument\":\"Turbo\"}\n")
            .expect("modo inválido");
        let mut invalid = String::new();
        reader.read_line(&mut invalid).expect("error de modo");
        assert!(
            invalid.contains("Modo inválido (Auto, Performance, Eco o Pause)."),
            "respuesta: {invalid}"
        );

        drop(reader);
        drop(writer);
        assert_eq!(
            daemon.join().expect("hilo del daemon"),
            Ok(DaemonExit::Stopped)
        );
        let _ = std::fs::remove_dir_all(&data_dir);
    }
}
