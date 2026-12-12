//! Instalador y desinstalador nativos (R7), paridad con el ciclo de vida del
//! oraculo .NET: snapshot reutilizable del estado original, plan propio Aura
//! Dynamic por duplicado de Equilibrado con los valores estaticos del oraculo,
//! tareas Aura Agent (logon, retraso 10 s, reinicio 3x1 min) y Aura Ensure
//! (vigilante cada 10 min), VBS oculto para el daemon, panel en la clave Run
//! del usuario y entrada de desinstalacion. Ante cualquier fallo a mitad de
//! instalacion se restaura el snapshot y se retira lo creado (rollback).
//!
//! La elevacion se pide una sola vez relanzando el proceso con UAC cuando la
//! instalacion toca Program Files, tareas o el plan; en dry-run no se toca
//! nada y no hace falta elevacion.

use std::collections::HashMap;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use windows::Win32::Foundation::{CloseHandle, HINSTANCE, HWND};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Power::{PowerWriteACValueIndex, PowerWriteDCValueIndex};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{GUID, PCWSTR, PWSTR};

use crate::actuators::overlay::OverlayActuator;
use crate::actuators::snapshot::{ActuatorSnapshot, format_scheme, parse_scheme, scheme_exists};
use crate::corpus::{Config, parse_iso8601};
use crate::daemon::journal::Journal;
use crate::daemon::snapshot_store::{self, LoadOutcome, StoredSnapshot};
use crate::daemon::{default_data_dir, is_elevated};
use crate::time::system_time_to_iso8601;

/// Version de producto que escribe la entrada de desinstalacion.
pub const PRODUCT_VERSION: &str = "0.0.1";

const AURA_PLAN_NAME: &str = "Aura Dynamic";
const BALANCED_GUID: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
const TASK_AGENT: &str = "Aura Agent";
const TASK_ENSURE: &str = "Aura Ensure";
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Aura Panel";
const UNINSTALL_KEY: &str = r"HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\Aura";
const STALE_SECONDS: i128 = 600;
const ECO_OVERLAY_GUID: &str = "961cc777-2547-4f9d-8174-7d86181b8a7a";

mod ids {
    pub const SUB_PROCESSOR: &str = "54533251-82be-4824-96c1-47b60b740d00";
    pub const SUB_SLEEP: &str = "238c9fa8-0aad-41ed-83f4-97be242c8f20";
    pub const SUB_BUTTONS: &str = "4f971e89-eebd-4455-a8de-9e59040e7347";
    pub const SUB_VIDEO: &str = "7516b95f-f776-4464-8c53-06167f40cc99";
    pub const SUB_WIRELESS: &str = "19cbb8fa-5279-450e-9fac-8a3d5fedd0c1";
    pub const WIRELESS_POWER_MODE: &str = "12bbebe6-58d6-4636-95bb-3217ef867c1a";
    pub const PROCESSOR_MIN: &str = "893dee8e-2bef-41e0-89c6-b55d0929964c";
    pub const PROCESSOR_MAX: &str = "bc5038f7-23e0-4960-96da-33abaf5935ec";
    pub const ENERGY_PERF_PREFERENCE: &str = "36687f9e-e3a5-4dbf-b1dc-15eb381c6863";
    pub const PERFORMANCE_BOOST_MODE: &str = "be337238-0d82-4146-a960-4f3749d470c7";
    pub const PERFORMANCE_BOOST_POLICY: &str = "45bcc044-d885-43e2-8605-ee0ec6e96b59";
    pub const CORE_PARKING_MIN: &str = "0cc5b647-c1df-4637-891a-dec35c318583";
    pub const CORE_PARKING_MAX: &str = "ea062031-0e34-4ff1-9b6d-eb1059334028";
    pub const VIDEO_IDLE: &str = "3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e";
    pub const STANDBY_IDLE: &str = "29f6c1db-86da-48c5-9fdb-f2b67b1f44da";
    pub const HIBERNATE_IDLE: &str = "9d7815a6-7ee4-497e-8888-515a05f02364";
    pub const RTC_WAKE: &str = "bd3b718a-0680-4d9d-8ab2-e1d2b4ac806d";
    pub const BATTERY_LEVEL_LOW: &str = "8183ba9a-e910-48da-8769-14ae6dc1170a";
    pub const BATTERY_ACTION_CRITICAL: &str = "637ea02f-bbcb-4015-8e2c-a1c7b9c0b546";
}

/// Registro de progreso compartido (porcentaje + etiqueta por paso).
pub type ProgressLog = std::sync::Arc<std::sync::Mutex<Vec<(u8, String)>>>;

/// Opciones de instalacion.
#[derive(Clone, Debug)]
#[allow(clippy::struct_excessive_bools)]
pub struct InstallOptions {
    /// Carpeta destino (Program Files\Aura por defecto).
    pub prefix: PathBuf,
    /// Datos del daemon (snapshot, estado, diarios).
    pub data_dir: PathBuf,
    /// Raiz del payload de origen; por defecto, la carpeta del ejecutable.
    pub payload_root: Option<PathBuf>,
    /// Solo imprimir lo que se haria.
    pub dry_run: bool,
    /// No crear las tareas programadas.
    pub skip_tasks: bool,
    /// No escribir la clave Run del panel.
    pub skip_run: bool,
    /// No crear ni activar el plan Aura (pruebas).
    pub skip_plan: bool,
    /// No arrancar el agente ni el panel al terminar.
    pub skip_start: bool,
    /// No escribir el modo de ahorro del adaptador inalambrico en el plan.
    pub skip_network: bool,
    /// No escribir los valores DC (bateria) del plan; solo AC.
    pub skip_battery: bool,
    /// Ejecutable del daemon de origen si no es el proceso actual (el
    /// asistente autocontenido lo extrae de su payload incrustado).
    pub source_exe: Option<PathBuf>,
    /// Registro de progreso (porcentaje + etiqueta por paso) para asistentes.
    pub progress: Option<ProgressLog>,
    /// Marca interna: este proceso ya es la copia relanzada con UAC.
    pub elevated: bool,
}

/// Opciones de desinstalacion.
#[derive(Clone, Debug)]
#[allow(clippy::struct_excessive_bools)]
pub struct UninstallOptions {
    /// Carpeta instalada a retirar.
    pub prefix: PathBuf,
    /// Datos del daemon.
    pub data_dir: PathBuf,
    /// Solo imprimir lo que se haria.
    pub dry_run: bool,
    /// No tocar las tareas programadas.
    pub skip_tasks: bool,
    /// No borrar la clave Run del panel.
    pub skip_run: bool,
    /// No restaurar el snapshot (ni activar el plan original ni tocar brillo/overlay).
    pub skip_restore: bool,
    /// Borrar tambien el directorio de datos tras restaurar.
    pub purge_data: bool,
    /// Marca interna de relanzamiento elevado.
    pub elevated: bool,
}

/// Opciones del vigilante.
#[derive(Clone, Debug)]
pub struct EnsureOptions {
    /// Datos del daemon (de ahi se lee state.json).
    pub data_dir: PathBuf,
    /// Solo decidir e imprimir, sin tocar tareas.
    pub dry_run: bool,
}

/// Destino por defecto: Program Files\Aura.
#[must_use]
pub fn default_prefix() -> PathBuf {
    std::env::var_os("ProgramFiles")
        .map_or_else(|| PathBuf::from(r"C:\Program Files"), PathBuf::from)
        .join("Aura")
}

/// Datos por defecto del producto instalado.
#[must_use]
pub fn product_data_dir() -> PathBuf {
    default_data_dir()
}

// ---------------------------------------------------------------------------
// Utilidades de procesos externos (powercfg, schtasks, reg, whoami)

fn run_capture(program: &str, args: &[&str]) -> Result<(i32, String), String> {
    let output = Command::new(program)
        .args(args)
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|error| format!("no se pudo iniciar {program}: {error}"))?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Ok((output.status.code().unwrap_or(-1), text))
}

fn run_ok(program: &str, args: &[&str], label: &str) -> Result<(), String> {
    let (code, output) = run_capture(program, args)?;
    if code == 0 {
        Ok(())
    } else {
        Err(format!("{label} fallo ({code}): {}", output.trim()))
    }
}

fn is_guid_at(bytes: &[u8], i: usize) -> bool {
    (0..36).all(|o| match o {
        8 | 13 | 18 | 23 => bytes[i + o] == b'-',
        _ => bytes[i + o].is_ascii_hexdigit(),
    })
}

/// Localiza GUIDs con su nombre entre parentesis, como imprime powercfg /list.
fn find_guids(text: &str) -> Vec<(String, String)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 36 <= bytes.len() {
        if is_guid_at(bytes, i) {
            let guid = text[i..i + 36].to_ascii_lowercase();
            let rest = &text[i + 36..];
            let name = rest
                .trim_start()
                .strip_prefix('(')
                .and_then(|r| r.split(')').next())
                .unwrap_or("")
                .trim()
                .to_string();
            out.push((guid, name));
            i += 36;
        } else {
            i += 1;
        }
    }
    out
}

fn list_schemes() -> Result<Vec<(GUID, String)>, String> {
    let (code, output) = run_capture("powercfg.exe", &["/list"])?;
    if code != 0 {
        return Ok(Vec::new());
    }
    Ok(find_guids(&output)
        .into_iter()
        .filter_map(|(g, name)| parse_scheme(&g).map(|guid| (guid, name)))
        .collect())
}

// ---------------------------------------------------------------------------
// Plan de energia Aura

fn ensure_aura_plan() -> Result<(GUID, bool), String> {
    for (guid, name) in list_schemes()? {
        if name.eq_ignore_ascii_case(AURA_PLAN_NAME) {
            return Ok((guid, false));
        }
    }
    let (code, output) = run_capture("powercfg.exe", &["/duplicatescheme", BALANCED_GUID])?;
    let guid_text = find_guids(&output)
        .into_iter()
        .next()
        .map(|(g, _)| g)
        .filter(|_| code == 0)
        .ok_or_else(|| format!("No se pudo duplicar el plan Equilibrado (código {code})."))?;
    let _ = run_capture(
        "powercfg.exe",
        &[
            "/changename",
            &guid_text,
            AURA_PLAN_NAME,
            "Plan autogestionado por Aura",
        ],
    );
    let guid = parse_scheme(&guid_text).ok_or_else(|| "GUID duplicado ilegible".to_string())?;
    Ok((guid, true))
}

/// Valores estaticos del plan, campo a campo como `ApplyStaticValuesAsync` del
/// oraculo: (subgrupo, ajuste, corriente alterna, bateria).
fn static_values(
    include_network: bool,
    include_battery_dc: bool,
) -> Vec<(&'static str, &'static str, Option<u32>, Option<u32>)> {
    use ids::{
        BATTERY_ACTION_CRITICAL, BATTERY_LEVEL_LOW, CORE_PARKING_MAX, CORE_PARKING_MIN,
        ENERGY_PERF_PREFERENCE, HIBERNATE_IDLE, PERFORMANCE_BOOST_MODE, PERFORMANCE_BOOST_POLICY,
        PROCESSOR_MAX, PROCESSOR_MIN, RTC_WAKE, STANDBY_IDLE, SUB_BUTTONS, SUB_PROCESSOR,
        SUB_SLEEP, SUB_VIDEO, SUB_WIRELESS, VIDEO_IDLE, WIRELESS_POWER_MODE,
    };
    let mut values = vec![
        (SUB_PROCESSOR, PROCESSOR_MIN, Some(5), Some(5)),
        (SUB_PROCESSOR, PROCESSOR_MAX, Some(100), Some(100)),
        (SUB_PROCESSOR, ENERGY_PERF_PREFERENCE, Some(0), Some(70)),
        (SUB_PROCESSOR, PERFORMANCE_BOOST_MODE, Some(2), Some(4)),
        (SUB_PROCESSOR, PERFORMANCE_BOOST_POLICY, Some(60), Some(40)),
        (SUB_PROCESSOR, CORE_PARKING_MIN, Some(100), Some(50)),
        (SUB_PROCESSOR, CORE_PARKING_MAX, Some(100), Some(100)),
        (SUB_VIDEO, VIDEO_IDLE, Some(600), Some(180)),
        (SUB_SLEEP, STANDBY_IDLE, Some(1800), Some(900)),
        (SUB_SLEEP, HIBERNATE_IDLE, Some(0), Some(1200)),
        (SUB_SLEEP, RTC_WAKE, Some(1), Some(0)),
        (SUB_BUTTONS, BATTERY_LEVEL_LOW, None, Some(15)),
        (SUB_BUTTONS, BATTERY_ACTION_CRITICAL, None, Some(2)),
    ];
    if include_network {
        // Adaptador inalambrico siempre en rendimiento maximo (indice 0):
        // sin estados de ahorro de radio que anaden latencia y microcortes.
        // Verificado en la maquina de desarrollo: el DC heredado era 2 (medio).
        values.push((SUB_WIRELESS, WIRELESS_POWER_MODE, Some(0), Some(0)));
    }
    if include_battery_dc {
        values
    } else {
        values
            .into_iter()
            .map(|(sub, setting, ac, _dc)| (sub, setting, ac, None))
            .collect()
    }
}

fn apply_static_values(
    plan: &GUID,
    journal: &Journal,
    include_network: bool,
    include_battery_dc: bool,
) -> Result<(), String> {
    // El oraculo desestima el bool de cada escritura: un ajuste que Windows no
    // encuentra en ese subgrupo no debe abortar la instalacion. Se avisa en el
    // diario y se continua (el plan conserva el valor del duplicado).
    let mut failures = 0u32;
    for (sub, setting, ac, dc) in static_values(include_network, include_battery_dc) {
        let sub_guid = parse_scheme(sub).ok_or("GUID de subgrupo invalido")?;
        let set_guid = parse_scheme(setting).ok_or("GUID de ajuste invalido")?;
        if let Some(value) = ac {
            // SAFETY: GUID propios y validos durante la llamada; powrprof no los retiene.
            let code = unsafe {
                PowerWriteACValueIndex(None, plan, Some(&sub_guid), Some(&set_guid), value)
            };
            if code.0 != 0 {
                failures += 1;
                journal.write(&format!(
                    "Aviso: ajuste {setting} en AC no aplicado (codigo {}); el plan conserva el valor duplicado.",
                    code.0
                ));
            }
        }
        if let Some(value) = dc {
            // SAFETY: idem corriente alterna.
            let code = unsafe {
                PowerWriteDCValueIndex(None, plan, Some(&sub_guid), Some(&set_guid), value)
            };
            if code != 0 {
                failures += 1;
                journal.write(&format!(
                    "Aviso: ajuste {setting} en DC no aplicado (codigo {code}); el plan conserva el valor duplicado."
                ));
            }
        }
    }
    if failures > 0 {
        journal.write(&format!(
            "{failures} ajustes estaticos no se pudieron aplicar al plan."
        ));
    }
    Ok(())
}

fn activate_plan(plan: &GUID) -> Result<(), String> {
    run_ok(
        "powercfg.exe",
        &["/setactive", &format_scheme(plan)],
        "powercfg /setactive",
    )
}

// ---------------------------------------------------------------------------
// Snapshot: conversion entre lo capturado y lo persistido

fn stored_from_capture(captured: &ActuatorSnapshot, aura_plan: Option<String>) -> StoredSnapshot {
    let suspend = |key: &str| {
        captured
            .suspend_values
            .get(key)
            .copied()
            .unwrap_or(u32::MAX)
    };
    StoredSnapshot {
        original_scheme: captured
            .active_plan
            .as_ref()
            .map(format_scheme)
            .unwrap_or_default(),
        aura_scheme: aura_plan,
        original_overlay: captured.overlay_active.as_ref().map(format_scheme),
        original_brightness: captured.brightness,
        last_aura_brightness: captured.last_aura_brightness,
        hibernate_idle_dc: suspend("hibernate-idle"),
        standby_idle_dc: suspend("standby-idle"),
        video_idle_dc: suspend("video-idle"),
        created_at: system_time_to_iso8601(SystemTime::now()),
        adaptive_brightness_dc: suspend("adaptive-brightness"),
    }
}

fn actuator_from_stored(stored: &StoredSnapshot) -> ActuatorSnapshot {
    let mut suspend_values: HashMap<String, u32> = HashMap::new();
    for (key, value) in [
        ("hibernate-idle", stored.hibernate_idle_dc),
        ("standby-idle", stored.standby_idle_dc),
        ("video-idle", stored.video_idle_dc),
        ("adaptive-brightness", stored.adaptive_brightness_dc),
    ] {
        if value != u32::MAX {
            suspend_values.insert(key.to_string(), value);
        }
    }
    ActuatorSnapshot {
        active_plan: parse_scheme(&stored.original_scheme),
        aura_plan: stored.aura_scheme.as_deref().and_then(parse_scheme),
        overlay_active: stored.original_overlay.as_deref().and_then(parse_scheme),
        brightness: stored.original_brightness,
        last_aura_brightness: stored.last_aura_brightness,
        suspend_values,
        captured_at: 0,
    }
}

// ---------------------------------------------------------------------------
// Tareas programadas (XML como el oraculo: schtasks /create /xml)

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn current_user_sid() -> String {
    if let Ok((code, output)) = run_capture("whoami.exe", &["/user"]) {
        if code == 0 {
            if let Some(i) = output.find("S-1-5-") {
                let sid: String = output[i..]
                    .chars()
                    .take_while(|c| !c.is_whitespace())
                    .collect();
                if !sid.is_empty() {
                    return sid;
                }
            }
        }
    }
    "S-1-5-32-544".to_string()
}

/// Ruta del VBS oculto que lanza el daemon (mismo contenido que instala el
/// arranque oculto del producto, con el subcomando Rust).
fn vbs_content() -> String {
    [
        "Option Explicit",
        "Dim shell, fso, base, exe",
        "Set fso = CreateObject(\"Scripting.FileSystemObject\")",
        "base = fso.GetParentFolderName(WScript.ScriptFullName)",
        "exe = fso.BuildPath(base, \"Aura.exe\")",
        "If Not fso.FileExists(exe) Then WScript.Quit 2",
        "Set shell = CreateObject(\"WScript.Shell\")",
        "shell.CurrentDirectory = base",
        "shell.Run \"\"\"\" & exe & \"\"\" daemon --apply\", 0, False",
        "",
    ]
    .join("\r\n")
}

fn agent_task_xml(prefix: &Path, sid: &str) -> String {
    let vbs = prefix.join("Aura.hidden.vbs");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\n<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\n  <RegistrationInfo>\n    <Description>Agente autonomo de energia y fluidez Aura</Description>\n    <URI>\\Aura Agent</URI>\n  </RegistrationInfo>\n  <Triggers>\n    <LogonTrigger>\n      <Enabled>true</Enabled>\n      <Delay>PT10S</Delay>\n    </LogonTrigger>\n  </Triggers>\n  <Principals>\n    <Principal id=\"Author\">\n      <UserId>{}</UserId>\n      <LogonType>InteractiveToken</LogonType>\n      <RunLevel>HighestAvailable</RunLevel>\n    </Principal>\n  </Principals>\n  <Settings>\n    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>\n    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\n    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\n    <AllowHardTerminate>true</AllowHardTerminate>\n    <StartWhenAvailable>true</StartWhenAvailable>\n    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>\n    <RestartOnFailure>\n      <Interval>PT1M</Interval>\n      <Count>3</Count>\n    </RestartOnFailure>\n    <IdleSettings>\n      <StopOnIdleEnd>false</StopOnIdleEnd>\n      <RestartOnIdle>false</RestartOnIdle>\n    </IdleSettings>\n  </Settings>\n  <Actions Context=\"Author\">\n    <Exec>\n      <Command>C:\\Windows\\System32\\wscript.exe</Command>\n      <Arguments>//B //Nologo \"{}\"</Arguments>\n      <WorkingDirectory>{}</WorkingDirectory>\n    </Exec>\n  </Actions>\n</Task>",
        xml_escape(sid),
        xml_escape(&vbs.display().to_string()),
        xml_escape(&prefix.display().to_string()),
    )
}

fn ensure_task_xml(prefix: &Path, sid: &str) -> String {
    let exe = prefix.join("Aura.exe");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\n<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\n  <RegistrationInfo>\n    <Description>Vigilante de Aura: levanta el agente si deja de latir</Description>\n    <URI>\\Aura Ensure</URI>\n  </RegistrationInfo>\n  <Principals>\n    <Principal id=\"Author\">\n      <UserId>{}</UserId>\n      <LogonType>InteractiveToken</LogonType>\n      <RunLevel>HighestAvailable</RunLevel>\n    </Principal>\n  </Principals>\n  <Settings>\n    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\n    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\n    <ExecutionTimeLimit>PT5M</ExecutionTimeLimit>\n    <Hidden>true</Hidden>\n    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>\n    <StartWhenAvailable>true</StartWhenAvailable>\n    <IdleSettings>\n      <StopOnIdleEnd>false</StopOnIdleEnd>\n      <RestartOnIdle>false</RestartOnIdle>\n    </IdleSettings>\n  </Settings>\n  <Triggers>\n    <CalendarTrigger>\n      <StartBoundary>2024-01-01T00:00:00</StartBoundary>\n      <Repetition>\n        <Interval>PT10M</Interval>\n        <Duration>P1D</Duration>\n      </Repetition>\n      <ScheduleByDay>\n        <DaysInterval>1</DaysInterval>\n      </ScheduleByDay>\n    </CalendarTrigger>\n  </Triggers>\n  <Actions Context=\"Author\">\n    <Exec>\n      <Command>{}</Command>\n      <Arguments>ensure</Arguments>\n      <WorkingDirectory>{}</WorkingDirectory>\n    </Exec>\n  </Actions>\n</Task>",
        xml_escape(sid),
        xml_escape(&exe.display().to_string()),
        xml_escape(&prefix.display().to_string()),
    )
}

fn now_ns() -> i128 {
    SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i128::try_from(d.as_nanos()).unwrap_or(0))
}

fn create_task(name: &str, xml: &str) -> Result<(), String> {
    let path = std::env::temp_dir().join(format!("aura-task-{}.xml", now_ns()));
    let mut bytes = vec![0xFF, 0xFE];
    for unit in xml.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    fs::write(&path, &bytes).map_err(|e| format!("no se pudo escribir el XML temporal: {e}"))?;
    let result = run_ok(
        "schtasks.exe",
        &[
            "/create",
            "/tn",
            name,
            "/xml",
            &path.to_string_lossy(),
            "/f",
        ],
        &format!("schtasks /create {name}"),
    );
    let _ = fs::remove_file(&path);
    result
}

fn schtasks_end(name: &str) {
    let _ = run_capture("schtasks.exe", &["/end", "/tn", name]);
}

fn schtasks_delete(name: &str) {
    let _ = run_capture("schtasks.exe", &["/delete", "/tn", name, "/f"]);
}

// ---------------------------------------------------------------------------
// Elevacion (auto-relanzamiento con UAC, como RequireElevation pero directo)

fn needs_elevation(prefix: &Path, skip_tasks: bool, skip_plan: bool) -> bool {
    if !skip_tasks || !skip_plan {
        return true;
    }
    match std::env::var_os("ProgramFiles") {
        Some(pf) => prefix.starts_with(Path::new(&pf)),
        None => false,
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn quote_arg(arg: &str) -> String {
    if arg.contains(' ') || arg.contains('"') {
        format!("\"{}\"", arg.replace('"', "%22"))
    } else {
        arg.to_string()
    }
}

/// Relanza este proceso elevado con UAC y espera su codigo. Devuelve Err(codigo)
/// siempre: el llamante debe terminar con ese codigo.
fn relaunch_elevated(raw_args: &[String]) -> Result<(), i32> {
    let exe = std::env::current_exe().map_err(|_| 1)?;
    let exe_text = exe.to_string_lossy().into_owned();
    // raw_args llega con el subcomando en [0] (install/uninstall): se conserva entero.
    let mut params: Vec<String> = raw_args.iter().map(|a| quote_arg(a)).collect();
    params.push("--elevated".to_string());
    let params_text = params.join(" ");
    let dir_text = exe
        .parent()
        .map_or_else(|| ".".to_string(), |p| p.display().to_string());
    let file_w = wide(&exe_text);
    let verb_w = wide("runas");
    let params_w = wide(&params_text);
    let dir_w = wide(&dir_text);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(std::mem::size_of::<SHELLEXECUTEINFOW>()).unwrap_or(0),
        fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: HWND::default(),
        lpVerb: PCWSTR(verb_w.as_ptr()),
        lpFile: PCWSTR(file_w.as_ptr()),
        lpParameters: PCWSTR(params_w.as_ptr()),
        lpDirectory: PCWSTR(dir_w.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        hInstApp: HINSTANCE::default(),
        ..Default::default()
    };
    if let Err(error) = unsafe { ShellExecuteExW(&mut info) } {
        eprintln!("installer: no se pudo elevar (UAC denegado o cancelado): {error}");
        return Err(3);
    }
    let process = info.hProcess;
    if process.0.is_null() {
        return Ok(());
    }
    // SAFETY: el handle viene de ShellExecuteExW con SEE_MASK_NOCLOSEPROCESS
    // y es nuestro; se espera y se cierra una sola vez.
    unsafe {
        let _ = WaitForSingleObject(process, u32::MAX);
        let mut code = 1u32;
        let _ = GetExitCodeProcess(process, &mut code);
        let _ = CloseHandle(process);
        Err(i32::try_from(code).unwrap_or(1))
    }
}

fn gate_elevation(needs: bool, elevated_flag: bool, raw_args: &[String]) -> Result<(), i32> {
    if !needs || is_elevated() {
        return Ok(());
    }
    if elevated_flag {
        eprintln!("installer: el proceso relanzado sigue sin elevacion");
        return Err(3);
    }
    relaunch_elevated(raw_args)
}

// ---------------------------------------------------------------------------
// Instalacion

#[allow(clippy::struct_excessive_bools)]
struct InstallCtx {
    prefix: PathBuf,
    files_copied: bool,
    prefix_existed: bool,
    task_created: bool,
    run_set: bool,
    uninst_key_set: bool,
    created_scheme: Option<GUID>,
    activated_plan: bool,
    original_scheme: Option<GUID>,
    daemon_backup: Option<PathBuf>,
    vbs_backup: Option<PathBuf>,
    vbs_existed: bool,
    created_config: bool,
}

fn snapshot_path(data_dir: &Path) -> PathBuf {
    data_dir.join("snapshot.json")
}

/// Termina los procesos que ejecutan exactamente el destino (el daemon
/// anterior ocupando el binario a sobrescribir, p. ej. al migrar desde el
/// producto .NET cuyo lanzador VBS deja el daemon huerfano y schtasks /end
/// no lo alcanza). En el hijo elevado tiene permiso; sin el, se omite.
fn terminate_processes_for_path(target: &Path) {
    let own = std::process::id();
    // SAFETY: snapshot de procesos de solo lectura; los handles se cierran siempre.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: u32::try_from(std::mem::size_of::<PROCESSENTRY32W>()).unwrap_or(0),
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let pid = entry.th32ProcessID;
                if pid != own {
                    if let Ok(Some(path)) = query_image_name(pid) {
                        if same_path(&path, target) {
                            terminate_pid(pid);
                        }
                    }
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
}

fn query_image_name(pid: u32) -> Result<Option<PathBuf>, ()> {
    // SAFETY: handle de consulta temporal, cerrado en todas las rutas.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).map_err(|_| ())?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let result = QueryFullProcessImageNameW(
            handle,
            windows::Win32::System::Threading::PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        result.map_err(|_| ())?;
        Ok(Some(PathBuf::from(String::from_utf16_lossy(
            &buf[..len as usize],
        ))))
    }
}

fn terminate_pid(pid: u32) {
    // SAFETY: handle con acceso de terminacion sobre un pid del snapshot;
    // se espera un maximo de 5 s y el handle se cierra siempre.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) else {
            return;
        };
        let _ = TerminateProcess(handle, 1);
        let _ = WaitForSingleObject(handle, 5000);
        let _ = CloseHandle(handle);
    }
}

fn copy_with_retry(source: &Path, target: &Path) -> Result<(), String> {
    for attempt in 0..=20 {
        match fs::copy(source, target) {
            Ok(_) => return Ok(()),
            Err(error) if attempt < 20 => {
                let _ = error;
                std::thread::sleep(Duration::from_millis(250));
            }
            Err(error) => {
                return Err(format!(
                    "no se pudo copiar {} -> {}: {error}",
                    source.display(),
                    target.display()
                ));
            }
        }
    }
    Ok(())
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy()
        .eq_ignore_ascii_case(&b.to_string_lossy())
}

fn report(options: &InstallOptions, percent: u8, label: &str) {
    if let Some(log) = &options.progress {
        if let Ok(mut entries) = log.lock() {
            entries.push((percent, label.to_string()));
        }
    }
    println!("[{percent}%] {label}");
}

fn journal_new(data_dir: &Path) -> Journal {
    Journal::new(data_dir.join("logs"), false)
}

fn prepare_snapshot(
    options: &InstallOptions,
    journal: &Journal,
) -> Result<(StoredSnapshot, Option<GUID>, Option<GUID>), String> {
    let path = snapshot_path(&options.data_dir);
    if let LoadOutcome::Loaded(existing) = snapshot_store::load(&path) {
        if let Some(guid) = existing.aura_scheme.as_deref().and_then(parse_scheme) {
            if scheme_exists(&guid) {
                journal
                    .write("Snapshot existente reutilizado; no se sobrescribe el estado original.");
                return Ok((existing, Some(guid), None));
            }
        }
    }
    let captured = ActuatorSnapshot::capture();
    if captured.active_plan.is_none() {
        return Err(
            "No se pudo leer el plan activo al capturar el snapshot; instalacion abortada sin tocar el sistema."
                .to_string(),
        );
    }
    let (aura_plan, created_scheme) = if options.skip_plan {
        (None, None)
    } else {
        let (guid, created) = ensure_aura_plan()?;
        let made = if created { Some(guid) } else { None };
        (Some(guid), made)
    };
    let aura_text = aura_plan.as_ref().map(format_scheme);
    let stored = stored_from_capture(&captured, aura_text);
    fs::create_dir_all(&options.data_dir)
        .map_err(|e| format!("no se pudo crear {}: {e}", options.data_dir.display()))?;
    snapshot_store::save(&path, &stored)
        .map_err(|e| format!("no se pudo guardar el snapshot: {e}"))?;
    Ok((stored, aura_plan, created_scheme))
}

/// true si el overlay activo ahora mismo es el Eco (961cc777...): sintoma
/// de que el Ahorro de bateria de Windows o el modo manual estan forzando.
fn overlay_is_eco(active: Option<GUID>) -> bool {
    active.is_some_and(|g| parse_scheme(ECO_OVERLAY_GUID).is_some_and(|eco| g == eco))
}

fn rollback_install(ctx: &InstallCtx, journal: &Journal, options: &InstallOptions) {
    // Solo se deshace lo que ESTA instalacion cambio: tareas y claves creadas,
    // la activacion del plan (vuelve al original capturado), el plan si lo creo
    // esta instalacion, y los archivos copiados (con el binario previo
    // respaldado antes de sobrescribir). El snapshot y los planes ajenos no se
    // tocan: restaurar el snapshot aqui borraria un plan preexistente.
    journal.write("Revirtiendo la instalacion fallida...");
    if ctx.task_created && !options.skip_tasks {
        schtasks_delete(TASK_AGENT);
        schtasks_delete(TASK_ENSURE);
    }
    if ctx.run_set && !options.skip_run {
        let _ = run_capture("reg.exe", &["delete", RUN_KEY, "/v", RUN_VALUE, "/f"]);
    }
    if ctx.uninst_key_set {
        let _ = run_capture("reg.exe", &["delete", UNINSTALL_KEY, "/f"]);
    }
    if ctx.activated_plan {
        if let Some(original) = ctx.original_scheme.as_ref() {
            let _ = activate_plan(original);
        }
    }
    if let Some(created) = ctx.created_scheme.as_ref() {
        let _ = run_capture("powercfg.exe", &["/delete", &format_scheme(created)]);
    }
    if ctx.created_config {
        let _ = fs::remove_file(options.data_dir.join("config.json"));
    }
    if let Some(backup) = &ctx.vbs_backup {
        let _ = fs::copy(backup, ctx.prefix.join("Aura.hidden.vbs"));
        let _ = fs::remove_file(backup);
    } else if ctx.files_copied && !ctx.vbs_existed {
        let _ = fs::remove_file(ctx.prefix.join("Aura.hidden.vbs"));
    }
    if ctx.files_copied {
        if ctx.daemon_backup.is_none() && !ctx.prefix_existed {
            let _ = fs::remove_dir_all(&ctx.prefix);
        } else {
            if let Some(backup) = &ctx.daemon_backup {
                let _ = fs::copy(backup, ctx.prefix.join("Aura.exe"));
                let _ = fs::remove_file(backup);
            } else {
                let _ = fs::remove_file(ctx.prefix.join("Aura.exe"));
            }
            let _ = fs::remove_file(ctx.prefix.join("panel").join("Aura.Panel.exe"));
            let _ = fs::remove_file(ctx.prefix.join("panel").join("aura.ico"));
        }
    }
    journal.write("Reversion completada.");
}

/// Ejecuta la instalacion. `raw_args` son los argumentos del subcomando tal
/// como llegaron (para el relanzamiento elevado).
#[must_use]
pub fn run_install(options: &InstallOptions, raw_args: &[String]) -> i32 {
    let source_exe = match &options.source_exe {
        Some(p) => p.clone(),
        None => match std::env::current_exe() {
            Ok(p) => p,
            Err(error) => {
                eprintln!("installer: no se pudo resolver el ejecutable: {error}");
                return 1;
            }
        },
    };
    let payload_root = options
        .payload_root
        .clone()
        .or_else(|| source_exe.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    let panel_source = payload_root.join("panel").join("Aura.Panel.exe");
    let target_exe = options.prefix.join("Aura.exe");

    if options.dry_run {
        if !panel_source.is_file() {
            eprintln!(
                "installer: falta el payload del panel en {} (el ZIP debe traer panel\\Aura.Panel.exe)",
                panel_source.display()
            );
            return 2;
        }
        println!(
            "[dry-run] capturaria snapshot y copiaría {} a {}.",
            source_exe.display(),
            target_exe.display()
        );
        println!(
            "[dry-run] reutilizaria el snapshot y el plan Aura Dynamic si ya existen; si no, duplicaria Equilibrado y aplicaria los valores estaticos."
        );
        println!(
            "[dry-run] activaria el plan Aura, copiaría el payload y escribiria Aura.hidden.vbs."
        );
        println!(
            "[dry-run] crearia las tareas Aura Agent (logon) y Aura Ensure (10 min) via schtasks /xml."
        );
        println!("[dry-run] escribiria la clave Run del panel y la entrada de desinstalacion.");
        return 0;
    }

    if !panel_source.is_file() {
        eprintln!(
            "installer: falta el payload del panel en {}; ejecuta el instalador desde la carpeta del paquete o usa --from",
            panel_source.display()
        );
        return 2;
    }

    let needs = needs_elevation(&options.prefix, options.skip_tasks, options.skip_plan);
    if let Err(code) = gate_elevation(needs, options.elevated, raw_args) {
        return code;
    }

    let journal = journal_new(&options.data_dir);
    let mut ctx = InstallCtx {
        prefix: options.prefix.clone(),
        files_copied: false,
        prefix_existed: options.prefix.exists(),
        task_created: false,
        run_set: false,
        uninst_key_set: false,
        created_scheme: None,
        activated_plan: false,
        original_scheme: None,
        daemon_backup: None,
        vbs_backup: None,
        vbs_existed: false,
        created_config: false,
    };

    let steps = install_steps(
        options,
        &journal,
        &mut ctx,
        &source_exe,
        &panel_source,
        &payload_root,
        &target_exe,
    );
    match steps {
        Ok(()) => 0,
        Err(error) => {
            journal.write(&format!("Instalacion fallida: {error}"));
            eprintln!("installer: {error}");
            rollback_install(&ctx, &journal, options);
            1
        }
    }
}

#[allow(clippy::too_many_lines)] // orquestacion lineal; el rollback vive en el llamante, como run_inner
fn install_steps(
    options: &InstallOptions,
    journal: &Journal,
    ctx: &mut InstallCtx,
    source_exe: &Path,
    panel_source: &Path,
    payload_root: &Path,
    target_exe: &Path,
) -> Result<(), String> {
    report(options, 5, "Preparando tu equipo (snapshot y plan)");
    let (stored, aura_plan, created_scheme) = prepare_snapshot(options, journal)?;
    report(options, 20, "Snapshot guardado y plan listo");
    ctx.created_scheme = created_scheme;
    ctx.original_scheme = parse_scheme(&stored.original_scheme);
    {
        let config_path = options.data_dir.join("config.json");
        if !config_path.is_file() {
            let text = format!("{}\n", crate::shadow::config_to_json(&Config::default()));
            fs::write(&config_path, text)
                .map_err(|e| format!("no se pudo escribir config.json por defecto: {e}"))?;
            ctx.created_config = true;
            journal.write("config.json por defecto creado (ajustable por el usuario).");
        }
    }

    if !options.skip_plan {
        let plan = aura_plan.ok_or("falta el GUID del plan Aura")?;
        apply_static_values(&plan, journal, !options.skip_network, !options.skip_battery)?;
        activate_plan(&plan)?;
        ctx.activated_plan = true;
        report(options, 40, "Plan de energia Aura activo");
    }

    fs::create_dir_all(ctx.prefix.join("panel"))
        .map_err(|e| format!("no se pudo crear {}: {e}", ctx.prefix.display()))?;

    if !same_path(source_exe, target_exe) {
        if !options.skip_tasks {
            schtasks_end(TASK_AGENT);
        }
        terminate_processes_for_path(target_exe);
        if target_exe.is_file() {
            let backup = ctx.prefix.join("Aura.exe.bak-r7");
            fs::copy(target_exe, &backup)
                .map_err(|e| format!("no se pudo respaldar el Aura.exe actual: {e}"))?;
            ctx.daemon_backup = Some(backup);
        }
        report(options, 50, "Copiando Aura.exe (daemon)");
        copy_with_retry(source_exe, target_exe)?;
        ctx.files_copied = true;
    }
    report(options, 62, "Copiando el panel en bandeja");
    terminate_processes_for_path(&ctx.prefix.join("panel").join("Aura.Panel.exe"));
    copy_with_retry(
        panel_source,
        &ctx.prefix.join("panel").join("Aura.Panel.exe"),
    )?;
    ctx.files_copied = true;
    report(options, 70, "Copiando icono y guia de Windows");
    let icon_source = payload_root.join("aura.ico");
    if icon_source.is_file() {
        let _ = fs::copy(&icon_source, ctx.prefix.join("panel").join("aura.ico"));
    }
    {
        let guia_source = payload_root.join("guia");
        if guia_source.is_dir() {
            if let Ok(entries) = fs::read_dir(&guia_source) {
                let guia_target = ctx.prefix.join("guia");
                let _ = fs::create_dir_all(&guia_target);
                for entry in entries.flatten() {
                    let from = entry.path();
                    if from.is_file() {
                        let _ = fs::copy(&from, guia_target.join(entry.file_name()));
                    }
                }
            }
        }
    }
    {
        let vbs_target = ctx.prefix.join("Aura.hidden.vbs");
        ctx.vbs_existed = vbs_target.is_file();
        if ctx.vbs_existed {
            let backup = ctx.prefix.join("Aura.hidden.vbs.bak-r7");
            fs::copy(&vbs_target, &backup)
                .map_err(|e| format!("no se pudo respaldar el VBS actual: {e}"))?;
            ctx.vbs_backup = Some(backup);
        }
        fs::write(&vbs_target, vbs_content())
    }
    .map_err(|e| format!("no se pudo escribir el VBS oculto: {e}"))?;
    report(options, 78, "Lanzador oculto listo");

    if !options.skip_tasks {
        let sid = current_user_sid();
        create_task(TASK_AGENT, &agent_task_xml(&ctx.prefix, &sid))?;
        ctx.task_created = true;
        create_task(TASK_ENSURE, &ensure_task_xml(&ctx.prefix, &sid))?;
        report(options, 88, "Tareas de inicio creadas");
    }

    if !options.skip_run {
        let panel_target = ctx.prefix.join("panel").join("Aura.Panel.exe");
        run_ok(
            "reg.exe",
            &[
                "add",
                RUN_KEY,
                "/v",
                RUN_VALUE,
                "/t",
                "REG_SZ",
                "/d",
                &format!("\"{}\"", panel_target.display()),
                "/f",
            ],
            "reg add Run",
        )?;
        ctx.run_set = true;
        report(options, 93, "Panel registrado en Inicio");
    }

    let under_program_files =
        std::env::var_os("ProgramFiles").is_some_and(|pf| ctx.prefix.starts_with(Path::new(&pf)));
    if under_program_files {
        run_ok(
            "reg.exe",
            &[
                "add",
                UNINSTALL_KEY,
                "/v",
                "DisplayName",
                "/t",
                "REG_SZ",
                "/d",
                "Aura",
                "/f",
            ],
            "reg add DisplayName",
        )?;
        let _ = run_capture(
            "reg.exe",
            &[
                "add",
                UNINSTALL_KEY,
                "/v",
                "DisplayVersion",
                "/t",
                "REG_SZ",
                "/d",
                PRODUCT_VERSION,
                "/f",
            ],
        );
        let _ = run_capture(
            "reg.exe",
            &[
                "add",
                UNINSTALL_KEY,
                "/v",
                "UninstallString",
                "/t",
                "REG_SZ",
                "/d",
                &format!("\"{}\" uninstall", target_exe.display()),
                "/f",
            ],
        );
        ctx.uninst_key_set = true;
    }

    report(
        options,
        if options.skip_start { 97 } else { 94 },
        "Comprobaciones finales",
    );
    if !options.skip_start {
        start_installed(options, journal, target_exe)?;
    }

    match aura_plan {
        Some(plan) => journal.write(&format!(
            "Aura instalado en {} con el plan {}.",
            ctx.prefix.display(),
            format_scheme(&plan)
        )),
        None => journal.write(&format!(
            "Aura instalado en {} (sin plan propio: --skip-plan).",
            ctx.prefix.display()
        )),
    }
    if overlay_is_eco(OverlayActuator.actual_guid()) {
        println!(
            "Aviso: el overlay activo es Eco (961cc777...); si viene del Ahorro de bateria de Windows, desactivalo (abajo la guia). Aura manda en el overlay y lo corregira en segundos, pero el Ahorro puede re-forzarlo al bajar del umbral."
        );
    }
    println!(
        "Recomendacion: en Configuracion de Windows deja el modo de energia en Equilibrado (bateria) y el Ahorro de bateria en Nunca; Aura ya gobierna el ahorro y la fluidez."
    );
    println!(
        "Tu guia de Windows quedo en {}\\guia\\GUIA-WINDOWS.pdf",
        ctx.prefix.display()
    );
    report(options, 100, "Listo");
    Ok(())
}

fn start_installed(
    options: &InstallOptions,
    journal: &Journal,
    target_exe: &Path,
) -> Result<(), String> {
    if options.skip_tasks {
        let vbs = options.prefix.join("Aura.hidden.vbs");
        Command::new("wscript.exe")
            .args(["//B", "//Nologo", &vbs.to_string_lossy()])
            .spawn()
            .map_err(|e| format!("no se pudo lanzar el agente: {e}"))?;
    } else {
        run_ok(
            "schtasks.exe",
            &["/run", "/tn", TASK_AGENT],
            "schtasks /run",
        )?;
    }
    let panel = options.prefix.join("panel").join("Aura.Panel.exe");
    if panel.is_file() {
        let _ = Command::new(panel).spawn();
    }
    let _ = journal;
    let _ = target_exe;
    Ok(())
}

// ---------------------------------------------------------------------------
// Desinstalacion

/// Ejecuta la desinstalacion.
#[must_use]
pub fn run_uninstall(options: &UninstallOptions, raw_args: &[String]) -> i32 {
    if options.dry_run {
        println!(
            "[dry-run] detendria las tareas, restauraria el snapshot, eliminaria las tareas y la carpeta."
        );
        return 0;
    }
    let needs = needs_elevation(&options.prefix, options.skip_tasks, !options.skip_restore);
    if let Err(code) = gate_elevation(needs, options.elevated, raw_args) {
        return code;
    }
    let journal = journal_new(&options.data_dir);

    if !options.skip_tasks {
        schtasks_end(TASK_AGENT);
        schtasks_delete(TASK_AGENT);
        schtasks_delete(TASK_ENSURE);
    }

    if !options.skip_restore {
        match snapshot_store::load(&snapshot_path(&options.data_dir)) {
            LoadOutcome::Loaded(stored) => {
                let snapshot = actuator_from_stored(&stored);
                for message in snapshot.restore() {
                    journal.write(&message);
                }
            }
            LoadOutcome::Missing => {
                journal.write("Sin snapshot guardado: nada que restaurar.");
            }
            LoadOutcome::Corrupt => {
                journal.write("Snapshot ilegible: no se pudo restaurar el estado original.");
            }
        }
    }

    if !options.skip_run {
        let _ = run_capture("reg.exe", &["delete", RUN_KEY, "/v", RUN_VALUE, "/f"]);
    }
    let _ = run_capture("reg.exe", &["delete", UNINSTALL_KEY, "/f"]);

    let current_exe = std::env::current_exe().unwrap_or_default();
    let inside_target = current_exe.starts_with(&options.prefix);
    if !inside_target && options.prefix.exists() {
        if let Err(error) = fs::remove_dir_all(&options.prefix) {
            journal.write(&format!(
                "No se pudo borrar {}: {error}",
                options.prefix.display()
            ));
            eprintln!(
                "installer: no se pudo borrar {}: {error}",
                options.prefix.display()
            );
        }
    }

    journal.write("Aura desinstalado y estado original restaurado.");
    println!("Aura desinstalado y estado original restaurado.");
    if options.purge_data {
        // Lo ultimo: el diario ya escribio su linea final y no recrea nada.
        let _ = fs::remove_dir_all(&options.data_dir);
    }
    0
}

// ---------------------------------------------------------------------------
// Vigilante (ensure): politica pura + accion sobre las tareas

/// Decision del vigilante: (reiniciar, motivo). Paridad con `EnsurePolicy`.
#[must_use]
pub fn ensure_decide(
    heartbeat: Option<(i128, String, u64)>,
    process_alive: bool,
    now_ns: i128,
) -> (bool, String) {
    let Some((at_ns, phase, iteration)) = heartbeat else {
        return (true, "sin latido".to_string());
    };
    if !process_alive {
        let stamp = crate::time::epoch_ns_to_iso8601(at_ns);
        let hhmmss = stamp.get(11..19).unwrap_or("??:??:??");
        return (true, format!("proceso ausente (último latido {hhmmss})"));
    }
    let age_seconds = ((now_ns - at_ns) / 1_000_000_000).max(0);
    if age_seconds > STALE_SECONDS {
        (
            true,
            format!(
                "latido viejo: {age_seconds} s sin avanzar (fase {phase}, iteración {iteration})"
            ),
        )
    } else {
        (false, format!("latido reciente: {age_seconds} s"))
    }
}

fn read_heartbeat(path: &Path) -> Option<(i128, String, u64)> {
    let text = fs::read_to_string(path).ok()?;
    let field = |key: &str| -> Option<String> {
        let needle = format!("\"{key}\":\"");
        let start = text.find(&needle)? + needle.len();
        let rest = &text[start..];
        let end = rest.find('"')?;
        Some(rest[..end].to_string())
    };
    let at = parse_iso8601(&field("At")?)?;
    let phase = field("Phase").unwrap_or_default();
    let iteration = text
        .split('"')
        .position(|part| part == "Iteration")
        .and_then(|_| {
            let needle = "\"Iteration\":";
            let start = text.find(needle)? + needle.len();
            text[start..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse::<u64>()
                .ok()
        })
        .unwrap_or(0);
    Some((at, phase, iteration))
}

fn other_process_alive() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(name) = exe.file_name().map(|n| n.to_string_lossy().to_lowercase()) else {
        return false;
    };
    let own = std::process::id();
    // SAFETY: snapshot de procesos de solo lectura; el handle se cierra siempre.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: u32::try_from(std::mem::size_of::<PROCESSENTRY32W>()).unwrap_or(0),
            ..Default::default()
        };
        let mut found = false;
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let exe_name = String::from_utf16_lossy(&entry.szExeFile)
                    .trim_end_matches('\0')
                    .to_lowercase();
                if entry.th32ProcessID != own && exe_name == name {
                    found = true;
                    break;
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
        found
    }
}

/// Ejecuta el vigilante una vez (lo invoca la tarea Aura Ensure cada 10 min).
#[must_use]
pub fn run_ensure(options: &EnsureOptions) -> i32 {
    let heartbeat = read_heartbeat(&options.data_dir.join("state.json"));
    let alive = other_process_alive();
    let (restart, reason) = ensure_decide(heartbeat, alive, now_ns());
    if options.dry_run {
        println!("ensure[dry-run]: restart={restart} motivo={reason}");
        return 0;
    }
    if !restart {
        return 0;
    }
    let journal = journal_new(&options.data_dir);
    journal.write(&format!("Vigilante: reiniciando el agente ({reason})."));
    if alive {
        schtasks_end(TASK_AGENT);
    }
    match run_ok(
        "schtasks.exe",
        &["/run", "/tn", TASK_AGENT],
        "schtasks /run",
    ) {
        Ok(()) => 0,
        Err(error) => {
            journal.write(&format!("Vigilante: no se pudo reiniciar: {error}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        StoredSnapshot, actuator_from_stored, agent_task_xml, ensure_decide, ensure_task_xml,
        find_guids, stored_from_capture, vbs_content,
    };
    #[test]
    fn ensure_policy_matches_oracle_rules() {
        let now = 1_700_000_000_000_000_000i128;
        let (restart, reason) = ensure_decide(None, true, now);
        assert!(restart);
        assert_eq!(reason, "sin latido");

        let fresh = Some((now - 60_000_000_000, "reconcile".to_string(), 42u64));
        let (restart, reason) = ensure_decide(fresh.clone(), true, now);
        assert!(!restart, "{reason}");
        assert_eq!(reason, "latido reciente: 60 s");

        let (restart, reason) = ensure_decide(fresh, false, now);
        assert!(restart);
        assert!(reason.starts_with("proceso ausente"), "{reason}");

        let stale = Some((now - 601_000_000_000, "reconcile".to_string(), 7u64));
        let (restart, reason) = ensure_decide(stale, true, now);
        assert!(restart);
        assert!(reason.contains("latido viejo: 601 s"), "{reason}");
        assert!(reason.contains("iteración 7"), "{reason}");
    }

    #[test]
    fn find_guids_reads_powercfg_list_lines() {
        let text = "Guias de esquema de energia (* fija)\r\n381b4222-f694-41f0-9685-ff5bb260df2e  (Equilibrado) *\r\n3f145968-4a13-42e6-b27d-15453dbd871f  (Aura Dynamic)\r\n";
        let found = find_guids(text);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].0, "381b4222-f694-41f0-9685-ff5bb260df2e");
        assert_eq!(found[0].1, "Equilibrado");
        assert_eq!(found[1].1, "Aura Dynamic");
    }

    #[test]
    fn stored_roundtrip_omits_unknown_suspend_values() {
        let stored = StoredSnapshot {
            original_scheme: "381b4222-f694-41f0-9685-ff5bb260df2e".to_string(),
            aura_scheme: Some("3f145968-4a13-42e6-b27d-15453dbd871f".to_string()),
            original_overlay: None,
            original_brightness: Some(100),
            last_aura_brightness: Some(90),
            hibernate_idle_dc: 0,
            standby_idle_dc: 600,
            video_idle_dc: u32::MAX,
            created_at: "2026-12-10T00:00:00-03:00".to_string(),
            adaptive_brightness_dc: u32::MAX,
        };
        let actuator = actuator_from_stored(&stored);
        assert_eq!(actuator.suspend_values.get("hibernate-idle"), Some(&0));
        assert_eq!(actuator.suspend_values.get("standby-idle"), Some(&600));
        assert!(!actuator.suspend_values.contains_key("video-idle"));
        assert!(actuator.aura_plan.is_some());
        let back = stored_from_capture(&actuator, stored.aura_scheme.clone());
        assert_eq!(back.video_idle_dc, u32::MAX);
        assert_eq!(back.standby_idle_dc, 600);
        assert_eq!(back.aura_scheme, stored.aura_scheme);
    }

    #[test]
    fn video_idle_uses_the_video_subgroup() {
        let values = super::static_values(true, true);
        let video = values
            .iter()
            .find(|(_, setting, _, _)| *setting == super::ids::VIDEO_IDLE)
            .expect("video idle presente");
        assert_eq!(video.0, super::ids::SUB_VIDEO);
        let without_network = super::static_values(false, true);
        assert!(
            !without_network
                .iter()
                .any(|(_, s, _, _)| *s == super::ids::WIRELESS_POWER_MODE)
        );
        let without_dc = super::static_values(true, false);
        assert!(without_dc.iter().all(|(_, _, _, dc)| dc.is_none()));
    }

    #[test]
    fn overlay_eco_detection() {
        let eco = super::parse_scheme(super::ECO_OVERLAY_GUID).expect("guid eco");
        assert!(super::overlay_is_eco(Some(eco)));
        assert!(!super::overlay_is_eco(None));
        assert!(!super::overlay_is_eco(Some(windows::core::GUID::default())));
    }

    fn minimal_options() -> super::InstallOptions {
        super::InstallOptions {
            prefix: std::path::PathBuf::from("C:\\Program Files\\Aura"),
            data_dir: std::path::PathBuf::from("C:\\ProgramData\\Aura"),
            payload_root: None,
            dry_run: true,
            skip_tasks: true,
            skip_run: true,
            skip_plan: true,
            skip_network: true,
            skip_battery: true,
            skip_start: true,
            elevated: true,
            source_exe: None,
            progress: None,
        }
    }

    #[test]
    fn report_records_percent_and_label() {
        let mut options = minimal_options();
        let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        options.progress = Some(log.clone());
        super::report(&options, 42, "Copiando el panel");
        let entries = log.lock().expect("log");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, 42);
        assert_eq!(entries[0].1, "Copiando el panel");
    }

    #[test]
    fn task_xml_and_vbs_carry_the_product_commands() {
        let prefix = std::path::Path::new(r"C:\Program Files\Aura");
        let agent = agent_task_xml(prefix, "S-1-5-21-1-2-3-1001");
        assert!(agent.contains("wscript.exe"), "{agent}");
        assert!(agent.contains("Aura.hidden.vbs"), "{agent}");
        assert!(agent.contains("HighestAvailable"), "{agent}");
        assert!(agent.contains("PT10S"), "{agent}");
        let ensure = ensure_task_xml(prefix, "S-1-5-21-1-2-3-1001");
        assert!(ensure.contains("PT10M"), "{ensure}");
        assert!(ensure.contains("<Arguments>ensure</Arguments>"), "{ensure}");
        let vbs = vbs_content();
        assert!(vbs.contains("daemon --apply"), "{vbs}");
    }
}
