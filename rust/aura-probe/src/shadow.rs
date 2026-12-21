//! Supervisor de sombra R5: el motor Rust decide en seco (dry-run) a 1 Hz sobre
//! los sensores reales y escribe una traza en formato corpus v1; el ejecutable
//! instalado del oraculo .NET la verifica sobre entradas identicas con
//! "corpus --from <traza> --verify". Si el oraculo recalcula la misma decision
//! campo a campo (14 campos), no hay divergencia. Nada aqui aplica cambios al
//! sistema: el gobernador de la sombra usa el actuador de prueba y el oraculo
//! solo lee la traza.
//!
//! Limitaciones honestas de esta primera version:
//! - Modo Auto fijo: el sampler de la sombra no recibe cambios de modo del panel.
//! - Configuracion por defecto del oraculo (`Config::default` en Rust, con los dos
//!   campos Hibernate* fijados a los valores documentados de `AuraConfig`).
//! - La cabecera reproduce la serializacion canonica del oraculo para que el
//!   hash de configuracion salga integro; hay un test con el vector del corpus
//!   smoke del repo que lo bloquea.

use std::fmt::Write as _;
use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::corpus::{Config, Decision as CorpusDecision, SampleSensors};
use crate::engine::governor::Decision as GovernorDecision;
use crate::engine::sampler::Sampler;
use crate::snapshot::Sensors;

/// Opciones del supervisor de sombra.
#[derive(Clone, Debug)]
pub struct ShadowOptions {
    /// Duracion total en segundos (72 h por defecto: 259200).
    pub seconds: u64,
    /// Ruta del ejecutable del oraculo instalado para verificar la traza.
    pub oracle: PathBuf,
    /// Directorio de salida (traza, diario y resumen).
    pub out_dir: PathBuf,
    /// Muestras entre verificaciones con el oraculo (300 = cada 5 min a 1 Hz).
    pub verify_every: u32,
}

/// Ejecuta la sombra. Devuelve 0 si termino sin divergencias, 3 si se detuvo
/// por divergencias (3 rondas en 24 h) y 1 ante cualquier error operativo.
#[must_use]
#[allow(clippy::too_many_lines)] // bucle principal con su contabilidad de rondas, como run_inner del daemon
pub fn run(options: &ShadowOptions) -> i32 {
    if !options.oracle.is_file() {
        eprintln!(
            "shadow: no existe el oraculo en {}",
            options.oracle.display()
        );
        return 1;
    }
    if let Err(error) = std::fs::create_dir_all(&options.out_dir) {
        eprintln!(
            "shadow: no se pudo crear {}: {error}",
            options.out_dir.display()
        );
        return 1;
    }

    let config = Config::default();
    let started_ns = now_ns();
    let trace_path = options
        .out_dir
        .join(format!("shadow-{}.jsonl", started_ns / 1_000_000_000));
    let trace_file = match File::create(&trace_path) {
        Ok(file) => file,
        Err(error) => {
            eprintln!("shadow: no se pudo crear la traza: {error}");
            return 1;
        }
    };
    drop(trace_file); // truncada y cerrada; las muestras van con append_line
    let header = header_to_json(&config, started_ns);
    if append_line(&trace_path, &header).is_err() {
        eprintln!("shadow: no se pudo escribir la cabecera de la traza");
        return 1;
    }
    log_line(
        &options.out_dir,
        &format!(
            "sombra iniciada: duracion {} s, oraculo {}, traza {}",
            options.seconds,
            options.oracle.display(),
            trace_path.display()
        ),
    );

    let mut sampler = Sampler::start_with(&config, 1000);
    let state = sampler.handle();
    let deadline = Instant::now() + Duration::from_secs(options.seconds);

    let mut last_seq: u64 = 0;
    let mut index: u32 = 0;
    let mut since_verify: u32 = 0;
    let mut samples: u32 = 0;
    let mut verify_rounds: u32 = 0;
    let mut divergence_rounds: u32 = 0;
    let mut mismatches_total: u64 = 0;
    let mut divergence_times: Vec<Instant> = Vec::new();
    let mut stopped_early = false;
    let mut io_error = false;

    'outer: loop {
        if Instant::now() >= deadline {
            break;
        }
        let snapshot = state.lock().ok().map(|guard| guard.clone());
        if let Some(sampled) = snapshot {
            if sampled.seq != last_seq && sampled.seq > 0 {
                last_seq = sampled.seq;
                if let (Some(sensors), Some(decision)) = (&sampled.sensors, &sampled.decision) {
                    let line = build_sample(index, sampled.at_ns, sensors, decision);
                    if append_line(&trace_path, &line).is_err() {
                        log_line(
                            &options.out_dir,
                            "error de escritura en la traza; se detiene",
                        );
                        io_error = true;
                        break 'outer;
                    }
                    index += 1;
                    samples += 1;
                    since_verify += 1;
                }
            }
        }

        if since_verify >= options.verify_every && samples > 0 {
            match verify_round(&options.oracle, &trace_path, &options.out_dir) {
                Ok(0) => {
                    log_line(
                        &options.out_dir,
                        &format!("verificacion OK: {samples} muestras, 0 desaciertos"),
                    );
                }
                Ok(n) => {
                    mismatches_total += u64::from(n);
                    divergence_times.push(Instant::now());
                    log_line(
                        &options.out_dir,
                        &format!(
                            "DIVERGENCIA: {samples} muestras, {n} desaciertos (detalle en verify-last.txt)"
                        ),
                    );
                }
                Err(error) => {
                    divergence_times.push(Instant::now());
                    log_line(
                        &options.out_dir,
                        &format!("verificacion sin veredicto: {error}"),
                    );
                }
            }
            verify_rounds += 1;
            since_verify = 0;
            divergence_rounds = count_recent(&divergence_times);
            if divergence_rounds >= 3 {
                stopped_early = true;
                log_line(
                    &options.out_dir,
                    "3 rondas con divergencia en 24 h: la sombra se detiene sola",
                );
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    // Verificacion final si queda una cola sin verificar.
    if !io_error && samples > 0 && since_verify > 0 {
        match verify_round(&options.oracle, &trace_path, &options.out_dir) {
            Ok(0) => log_line(&options.out_dir, "verificacion final OK: 0 desaciertos"),
            Ok(n) => {
                mismatches_total += u64::from(n);
                divergence_times.push(Instant::now());
                log_line(
                    &options.out_dir,
                    &format!("DIVERGENCIA final: {n} desaciertos (detalle en verify-last.txt)"),
                );
            }
            Err(error) => {
                divergence_times.push(Instant::now());
                log_line(
                    &options.out_dir,
                    &format!("verificacion final sin veredicto: {error}"),
                );
            }
        }
        verify_rounds += 1;
        divergence_rounds = count_recent(&divergence_times);
        if divergence_rounds >= 3 {
            stopped_early = true;
        }
    }

    sampler.stop();
    // Sin escritor retenido: append_line abre y cierra la traza por muestra.

    let code = if io_error {
        1
    } else if stopped_early {
        3
    } else {
        0
    };
    let _ = std::fs::write(
        options.out_dir.join("shadow-summary.json"),
        summary_json(
            samples,
            verify_rounds,
            divergence_rounds,
            mismatches_total,
            stopped_early,
            &trace_path,
        ),
    );
    log_line(
        &options.out_dir,
        &format!(
            "sombra terminada: {samples} muestras, {verify_rounds} verificaciones, {divergence_rounds} rondas con divergencia, codigo {code}"
        ),
    );
    code
}

/// Rondas con divergencia dentro de las ultimas 24 h.
fn count_recent(times: &[Instant]) -> u32 {
    let window = Duration::from_secs(24 * 60 * 60);
    times.iter().filter(|t| t.elapsed() <= window).count() as u32
}

/// Una ronda de verificacion contra el oraculo instalado. Devuelve el numero
/// de desaciertos que reporta, o un error si no hubo veredicto legible. La
/// salida completa queda en verify-last.txt para inspeccion.
fn verify_round(oracle: &Path, trace: &Path, out_dir: &Path) -> Result<u32, String> {
    let output = Command::new(oracle)
        .arg("corpus")
        .arg("--from")
        .arg(trace)
        .arg("--verify")
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| format!("no se pudo ejecutar el oraculo: {e}"))?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    let _ = std::fs::write(out_dir.join("verify-last.txt"), &text);
    parse_verify_mismatches(&text)
        .ok_or_else(|| format!("sin linea de desaciertos (exit {:?})", output.status.code()))
}

/// Extrae el total de desaciertos de la salida de "corpus --verify".
fn parse_verify_mismatches(output: &str) -> Option<u32> {
    let key = "desaciertos:";
    let start = output.find(key)? + key.len();
    let rest = &output[start..];
    let digits: String = rest
        .chars()
        .skip_while(|c| c.is_whitespace())
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// Linea de muestra corpus v1 con la decision del gobernador Rust.
fn build_sample(index: u32, at_ns: i128, sensors: &Sensors, decision: &GovernorDecision) -> String {
    let sample_sensors = SampleSensors::from_snapshot(sensors);
    let corpus_decision = decision_from_governor(decision);
    sample_to_json(index, at_ns, &sample_sensors, &corpus_decision)
}

fn sample_to_json(index: u32, at_ns: i128, sensors: &SampleSensors, d: &CorpusDecision) -> String {
    format!(
        "{{\"v\":1,\"kind\":\"sample\",\"i\":{index},\"at\":\"{}\",\"input\":{{\"mode\":\"{}\"}},\"sensors\":{},\"decision\":{},\"cost\":{{\"sensorMs\":0,\"tickMs\":0}},\"errors\":null}}",
        format_iso8601(at_ns),
        d.mode.as_str(),
        sensors.to_json(),
        decision_to_json(d),
    )
}

fn decision_from_governor(d: &GovernorDecision) -> CorpusDecision {
    CorpusDecision {
        mode: d.mode,
        profile: d.profile.as_str().to_string(),
        desired_profile: d.desired_profile.as_str().to_string(),
        fluidity: d.fluidity.as_str().to_string(),
        brightness_target: d.brightness_target,
        brightness_applied: d.brightness_applied,
        brightness_manual: d.brightness_manual,
        eco_qos_enabled: d.eco_qos_enabled,
        eco_qos_under_pressure: d.eco_qos_under_pressure,
        boost_wanted: d.boost_wanted,
        // BoostLevel::as_str es privado del gobernador; describe() es la fuente exacta.
        boost_level: d.describe()[10].1.clone(),
        hibernate_requested: d.hibernate_requested,
        reason: d.reason.clone(),
        actuator_calls: d.actuator_calls.clone(),
    }
}

fn decision_to_json(d: &CorpusDecision) -> String {
    fn quoted(s: &str) -> String {
        format!("\"{}\"", crate::json::escape(s))
    }
    fn quoted_list(items: &[String]) -> String {
        let mut out = String::from("[");
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&quoted(item));
        }
        out.push(']');
        out
    }
    let target = d
        .brightness_target
        .map_or_else(|| "null".to_string(), |v| v.to_string());
    format!(
        "{{\"mode\":{},\"profile\":{},\"desiredProfile\":{},\"fluidity\":{},\"brightnessTarget\":{},\"brightnessApplied\":{},\"brightnessManual\":{},\"ecoQosEnabled\":{},\"ecoQosUnderPressure\":{},\"boostWanted\":{},\"boostLevel\":{},\"hibernateRequested\":{},\"reason\":{},\"actuatorCalls\":{}}}",
        quoted(d.mode.as_str()),
        quoted(&d.profile),
        quoted(&d.desired_profile),
        quoted(&d.fluidity),
        target,
        d.brightness_applied,
        d.brightness_manual,
        d.eco_qos_enabled,
        d.eco_qos_under_pressure,
        d.boost_wanted,
        quoted(&d.boost_level),
        d.hibernate_requested,
        quoted(&d.reason),
        quoted_list(&d.actuator_calls),
    )
}

/// Cabecera corpus v1. El orden de propiedades es el del contrato del oraculo.
fn header_to_json(config: &Config, started_at_ns: i128) -> String {
    format!(
        "{{\"v\":1,\"kind\":\"header\",\"aura\":\"Aura\",\"auraVersion\":\"0.0.1\",\"startedAt\":\"{}\",\"hz\":1,\"dryRun\":true,\"sensorSource\":\"AuraShadowRust\",\"configHash\":\"{}\",\"config\":{},\"notes\":\"Sombra R5: sensores y gobernador Rust en dry-run a 1 Hz; el oraculo .NET verifica esta traza sobre entradas identicas. Modos distintos de Auto fuera de alcance.\"}}",
        format_iso8601(started_at_ns),
        config_hash(config),
        config_to_json(config),
    )
}

/// Serializacion canonica de la configuracion, byte a byte como la del oraculo
/// (orden de `AuraConfig` y formato de `System.Text.Json` con `CamelCase`). Los dos
/// ultimos campos no existen en el Config de Rust: son los valores documentados
/// de `AuraConfig` (`HibernateInStandby` true, `HibernateAfter` 20 min).
#[must_use]
pub fn config_to_json(c: &Config) -> String {
    fn num(v: f64) -> String {
        if v.is_finite() {
            format!("{v}")
        } else {
            "0".to_string()
        }
    }
    fn quoted(s: &str) -> String {
        format!("\"{}\"", crate::json::escape(s))
    }
    format!(
        "{{\"acBrightness\":{},\"dcBrightness\":{},\"idleDimBrightness\":{},\"idleDimAfter\":\"{}\",\"demandEnterForegroundCpuPercent\":{},\"demandEnterTotalCpuPercent\":{},\"demandEnterAfter\":\"{}\",\"demandReleaseAfter\":\"{}\",\"batteryEcoPercent\":{},\"batteryCriticalPercent\":{},\"thermalThrottleC\":{},\"thermalRecoverC\":{},\"reconcileEvery\":\"{}\",\"driftGrace\":\"{}\",\"enableEcoQos\":{},\"foregroundBoost\":{},\"pressureElevatedQueueLength\":{},\"pressureCriticalQueueLength\":{},\"pressureElevatedDpcPercent\":{},\"pressureCriticalDpcPercent\":{},\"pressureEnterDwell\":\"{}\",\"pressureReleaseDwell\":\"{}\",\"processRules\":null,\"hibernateInStandby\":true,\"hibernateAfter\":\"{}\"}}",
        c.ac_brightness,
        c.dc_brightness,
        c.idle_dim_brightness,
        timespan_json(c.idle_dim_after_ms),
        c.demand_enter_foreground_cpu_percent,
        c.demand_enter_total_cpu_percent,
        timespan_json(c.demand_enter_after_ms),
        timespan_json(c.demand_release_after_ms),
        c.battery_eco_percent,
        c.battery_critical_percent,
        num(c.thermal_throttle_c),
        num(c.thermal_recover_c),
        timespan_json(c.reconcile_every_ms),
        timespan_json(c.drift_grace_ms),
        c.enable_eco_qos,
        quoted(&c.foreground_boost),
        num(c.pressure_elevated_queue_length),
        num(c.pressure_critical_queue_length),
        num(c.pressure_elevated_dpc_percent),
        num(c.pressure_critical_dpc_percent),
        timespan_json(c.pressure_enter_dwell_ms),
        timespan_json(c.pressure_release_dwell_ms),
        timespan_json(1_200_000),
    )
}

/// Hash de la configuracion efectiva, como `ComputeConfigHash` del oraculo.
fn config_hash(config: &Config) -> String {
    format!("sha256:{}", sha256_hex(config_to_json(config).as_bytes()))
}

/// Duracion en ms a formato HH:MM:SS de `TimeSpan` en JSON.
fn timespan_json(ms: i128) -> String {
    let total_seconds = ms / 1000;
    let h = total_seconds / 3600;
    let m = (total_seconds % 3600) / 60;
    let s = total_seconds % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

/// Nanosegundos de epoca a ISO-8601 UTC con 7 digitos fraccionarios (100 ns),
/// la resolucion de `DateTimeOffset` en el oraculo.
fn format_iso8601(at_ns: i128) -> String {
    const DAY_NS: i128 = 86_400_000_000_000;
    let days = at_ns.div_euclid(DAY_NS);
    let rem = at_ns.rem_euclid(DAY_NS);
    let (year, month, day) = civil_from_days(days as i64);
    let hour = rem / 3_600_000_000_000;
    let rem = rem % 3_600_000_000_000;
    let minute = rem / 60_000_000_000;
    let rem = rem % 60_000_000_000;
    let second = rem / 1_000_000_000;
    let frac7 = (rem % 1_000_000_000) / 100;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{frac7:07}Z")
}

/// Dias desde 1970-01-01 a fecha civil (algoritmo de Hinnant, inverso del
/// parser del corpus).
fn civil_from_days(z_days: i64) -> (i64, u32, u32) {
    let z = z_days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = i64::try_from(yoe).expect("yoe <= 400 por construccion") + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { y + 1 } else { y }, month, day)
}

fn now_ns() -> i128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i128::try_from(d.as_nanos()).unwrap_or(0))
}

/// Abre la traza, escribe una linea y la cierra. A 1 Hz el coste es nulo y,
/// sobre todo, el oraculo puede abrir el archivo para verificar mientras la
/// sombra sigue muestreando (con el handle abierto, .NET lo rechaza).
fn append_line(path: &Path, line: &str) -> std::io::Result<()> {
    let mut file = OpenOptions::new().append(true).open(path)?;
    file.write_all(line.as_bytes())?;
    file.write_all(b"\n")
}

fn log_line(out_dir: &Path, msg: &str) {
    let line = format!("{} {}", format_iso8601(now_ns()), msg);
    println!("{line}");
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(out_dir.join("shadow.log"))
    {
        let _ = writeln!(file, "{line}");
    }
}

fn summary_json(
    samples: u32,
    verify_rounds: u32,
    divergence_rounds: u32,
    mismatches_total: u64,
    stopped_early: bool,
    trace_path: &Path,
) -> String {
    let trace_name = trace_path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    format!(
        "{{\"samples\":{samples},\"verifyRounds\":{verify_rounds},\"divergenceRounds\":{divergence_rounds},\"mismatchesTotal\":{mismatches_total},\"stoppedEarly\":{stopped_early},\"trace\":\"{}\"}}",
        crate::json::escape(&trace_name)
    )
}

/// SHA-256 clasico (FIPS 180-4), sin dependencias: solo se usa para el hash de
/// configuracion de la cabecera. Probado con los vectores conocidos y con el
/// hash del corpus smoke del repo.
#[allow(clippy::too_many_lines)] // tabla de constantes + compresion: es una sola pieza inseparable
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut va, mut vb, mut vc, mut vd, mut ve, mut vf, mut vg, mut vh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = ve.rotate_right(6) ^ ve.rotate_right(11) ^ ve.rotate_right(25);
            let ch = (ve & vf) ^ ((!ve) & vg);
            let t1 = vh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = va.rotate_right(2) ^ va.rotate_right(13) ^ va.rotate_right(22);
            let maj = (va & vb) ^ (va & vc) ^ (vb & vc);
            let t2 = s0.wrapping_add(maj);
            vh = vg;
            vg = vf;
            vf = ve;
            ve = vd.wrapping_add(t1);
            vd = vc;
            vc = vb;
            vb = va;
            va = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(va);
        h[1] = h[1].wrapping_add(vb);
        h[2] = h[2].wrapping_add(vc);
        h[3] = h[3].wrapping_add(vd);
        h[4] = h[4].wrapping_add(ve);
        h[5] = h[5].wrapping_add(vf);
        h[6] = h[6].wrapping_add(vg);
        h[7] = h[7].wrapping_add(vh);
    }

    let mut out = String::with_capacity(64);
    for value in h {
        let _ = write!(out, "{value:08x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        build_sample, config_hash, format_iso8601, header_to_json, parse_verify_mismatches,
        sha256_hex,
    };
    use crate::corpus::Config;
    use crate::engine::governor::Decision as GovernorDecision;
    use crate::snapshot::{Sensors, Source};

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn default_config_hash_matches_oracle_corpus_vector() {
        // Vector real: cabecera de artifacts/corpus/smoke.jsonl, grabada por el
        // oraculo .NET con la configuracion por defecto.
        assert_eq!(
            config_hash(&Config::default()),
            "sha256:3f09c4aed3fe63f0a3274bc1cb34afe17d96cbebc735957e5bda893bb2cd31bd"
        );
    }

    #[test]
    fn iso8601_format_known_instants() {
        assert_eq!(format_iso8601(0), "1970-01-01T00:00:00.0000000Z");
        assert_eq!(
            format_iso8601(1_000_000_000),
            "1970-01-01T00:00:01.0000000Z"
        );
        assert_eq!(format_iso8601(123_456_700), "1970-01-01T00:00:00.1234567Z");
    }

    #[test]
    fn verify_output_parsing() {
        assert_eq!(
            parse_verify_mismatches("  campos comparados: 14 · desaciertos: 0\n"),
            Some(0)
        );
        assert_eq!(parse_verify_mismatches("desaciertos: 17"), Some(17));
        assert_eq!(parse_verify_mismatches("sin veredicto"), None);
    }

    fn synthetic_sensors() -> Sensors {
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
            idle_seconds: 0.5,
            brightness_percent: 90,
            temperature_c: None,
            throttle_reasons: None,
            throttle_known: false,
            cpu_queue_length: Some(0.25),
            dpc_percent: None,
            process_count: Some(200),
        }
    }

    #[test]
    fn generated_trace_loads_back_through_corpus_parser() {
        let sensors = synthetic_sensors();
        let decision = GovernorDecision::initial();
        let line = build_sample(0, 1_700_000_000_123_456_700, &sensors, &decision);
        let text = format!("{}\n{}\n", header_to_json(&Config::default(), 0), line);
        let corpus = crate::corpus::load(&text).expect("traza legible para el parser");
        assert_eq!(corpus.samples.len(), 1);
        assert_eq!(corpus.samples[0].index, 0);
        assert_eq!(corpus.samples[0].at_ns, 1_700_000_000_123_456_700);
        assert_eq!(corpus.samples[0].sensors.battery_percent, Some(100));
        assert_eq!(corpus.config.config_hash, config_hash(&Config::default()));
    }

    #[test]
    fn sentinel_values_become_null_in_corpus_sensors() {
        let mut sensors = synthetic_sensors();
        sensors.battery_percent = -1;
        sensors.brightness_percent = -1;
        sensors.foreground_pid = -1;
        sensors.throttle_reasons = Some(4);
        sensors.throttle_known = false;
        let sample = crate::corpus::SampleSensors::from_snapshot(&sensors);
        assert_eq!(sample.battery_percent, None);
        assert_eq!(sample.brightness_percent, None);
        assert_eq!(sample.foreground_pid, None);
        assert_eq!(sample.throttle_reasons, None);
        assert_eq!(sample.user_active, Some(true));
    }
}
