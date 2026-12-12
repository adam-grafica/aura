//! aura-probe: CLI delgado sobre la librería de sensores.
//!
//! - `probe` emite una línea con el bloque `sensors` del oráculo .NET.
//! - `stream` emite una línea por tick, con marca de tiempo, para el arnés de paridad.
//! - `bench` mide el coste de cada sensor por separado, el de la lectura completa y,
//!   con `--decision`, el del tick del gobernador.
//! - `version` informa la cadena de compilación.

#![forbid(unsafe_code)]

use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aura_probe::actuators::remote::RemoteHold;
use aura_probe::corpus::Config;
use aura_probe::daemon::remote_store::{self, RemoteIntent};
use aura_probe::daemon::{DaemonError, DaemonExit, DaemonOptions, default_data_dir};
use aura_probe::engine::governor::Governor;
use aura_probe::sensors::{
    SensorReader, battery, brightness, cpu, foreground, pressure, proc_stats, slow, thermal,
};

fn main() {
    let t0 = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map_or("probe", String::as_str);

    let code = match command {
        "probe" | "--probe" => probe(&args, t0),
        "self" | "self-proc" => self_proc(&args),
        "bench" => bench(&args),
        "stream" => stream(&args),
        "replay" => replay(&args),
        "remote" => remote(&args),
        "daemon" => daemon(&args),
        "install" => install(&args),
        "uninstall" => uninstall(&args),
        "ensure" => ensure(&args),
        "config" => config_cmd(&args),
        "shadow" => shadow(&args),
        "version" | "--version" | "-V" => version(),
        other => {
            eprintln!("subcomando desconocido: {other}");
            eprintln!(
                "uso: aura-probe [probe [--no-design] [--wait-ms N] | self [--sensors] \
                 [--no-design] [--only slow,pressure,thermal,design] [--wait-ms N] \
                 [--seconds N] | bench [--iters N] [--decision] | \
                 stream [--hz N] [--seconds N] [--wait-ms N] | replay --corpus <ruta> [--json] \
                 | remote [--seconds N] [--no-display] [--persist] [--off] [--data-dir PATH] \
                 | daemon [--dry-run|--apply] [--pipe NAME] [--mutex NAME] [--data-dir PATH] \
                   [--seconds N] [--stats] | config [--data-dir PATH] | install [--prefix PATH] [--data-dir PATH] [--from PATH] [--dry-run] [--skip-tasks] [--skip-run] [--skip-plan] [--skip-start] | uninstall [--prefix PATH] [--data-dir PATH] [--dry-run] [--purge-data] [--skip-restore] | ensure [--data-dir PATH] [--dry-run] | shadow [--seconds N] [--oracle PATH] [--out-dir PATH] [--verify-every N] | version]"
            );
            2
        }
    };

    std::process::exit(code);
}

/// Escribe una única línea y vacía el buffer antes de salir.
fn write_line(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(line.as_bytes());
    let _ = out.write_all(b"\n");
    let _ = out.flush();
}

fn probe(args: &[String], t0: Instant) -> i32 {
    let wait_ms = value_of(args, "--wait-ms")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0)
        .min(30_000);

    let mut reader = if has_flag(args, "--no-design") {
        SensorReader::without_design()
    } else {
        SensorReader::new()
    };

    reader.warmup();

    let waited = if wait_ms == 0 {
        Duration::ZERO
    } else {
        reader.wait_ready(Duration::from_millis(wait_ms))
    };

    let snapshot = reader.read();
    let (hardware, ram) = reader.hardware();
    let internal = t0.elapsed().as_secs_f64() * 1000.0;

    let line = format!(
        "{{\"sensors\":{},\"probe\":{{\"internalMs\":{},\"waitedMs\":{},\"physicalCores\":{},\
         \"logicalProcessors\":{},\"ramTotalBytes\":{}}}}}",
        snapshot.to_json(),
        round3(internal),
        round3(waited.as_secs_f64() * 1000.0),
        opt_number(hardware.physical.map(u64::from)),
        opt_number(hardware.logical.map(u64::from)),
        opt_number(ram),
    );

    write_line(&line);
    0
}

/// Consumo del propio proceso, con sensores opcionales para aislar el coste de COM/PDH.
///
/// Sin `--seconds` imprime una línea y termina. Con segundos, imprime la primera línea,
/// espera y emite la última: sirve para distinguir el pico de arranque del estado estable.
fn self_proc(args: &[String]) -> i32 {
    let with_sensors = has_flag(args, "--sensors");
    let no_design = has_flag(args, "--no-design");
    let only = value_of(args, "--only");
    let wait_ms = value_of(args, "--wait-ms")
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0)
        .min(30_000);
    let seconds = value_of(args, "--seconds")
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0)
        .min(3_600);

    if let Some(list) = only {
        start_selected_sensors(list, Duration::from_millis(wait_ms.max(3_000)));
    }

    let mut reader = (with_sensors && only.is_none()).then(|| {
        if no_design {
            SensorReader::without_design()
        } else {
            SensorReader::new()
        }
    });
    if let Some(reader) = reader.as_mut() {
        reader.warmup();
        if wait_ms > 0 {
            let _ = reader.wait_ready(Duration::from_millis(wait_ms));
        }
    }

    write_line(&format!(
        "{{\"self\":{}}}",
        aura_probe::sensors::self_proc::read().to_json()
    ));

    if seconds > 0 {
        std::thread::sleep(Duration::from_secs(seconds));
        write_line(&format!(
            "{{\"self\":{},\"afterSeconds\":{seconds}}}",
            aura_probe::sensors::self_proc::read().to_json()
        ));
    }

    // Mantiene vivos los hilos lentos hasta después de la última medida.
    drop(reader);
    0
}

/// Arranca solo los subsistemas pedidos en `--only`, separados por comas.
///
/// Los hilos lentos quedan vivos hasta que termina el proceso: el diagnóstico mide
/// su coste real, no el de una estructura vacía.
fn start_selected_sensors(list: &str, timeout: Duration) {
    for item in list.split(',') {
        match item.trim() {
            "slow" => {
                let sensor = slow::Slow::new();
                sensor.start();
                wait_until(|| sensor.ready(), timeout);
            }
            "pressure" => {
                let sensor = pressure::Pressure::new();
                sensor.start();
                wait_until(|| sensor.sample().known(), timeout);
            }
            "thermal" => {
                let sensor = thermal::Thermal::new();
                sensor.start();
                wait_until(|| sensor.sample().known(), timeout);
            }
            "design" => {
                let _ = battery::design_capacity_mwh();
            }
            "brightness" => {
                let _ = brightness::read();
            }
            "foreground" => {
                let _ = foreground::read();
            }
            "processes" => {
                let _ = proc_stats::process_count();
            }
            "cpu" => {
                let _ = cpu::system_times();
            }
            other => eprintln!("sensor desconocido en --only: {other}"),
        }
    }
}

fn wait_until(mut ready: impl FnMut() -> bool, timeout: Duration) {
    let started = Instant::now();
    while started.elapsed() < timeout && !ready() {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Emite una muestra por tick en JSONL, con marca de tiempo en milisegundos desde la época.
///
/// Es el lado Rust del arnés de paridad: la misma cadencia que el grabador del oráculo, para
/// que las dos series se puedan emparejar por tiempo. La cadencia usa instantes absolutos, así
/// que el coste de leer los sensores no arrastra el siguiente tick.
fn stream(args: &[String]) -> i32 {
    let hz = value_of(args, "--hz")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(1)
        .clamp(1, 50);
    let seconds = value_of(args, "--seconds")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(60)
        .clamp(1, 3_600);
    let wait_ms = value_of(args, "--wait-ms")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0)
        .min(30_000);

    let mut reader = SensorReader::new();
    reader.warmup();
    if wait_ms > 0 {
        let _ = reader.wait_ready(Duration::from_millis(wait_ms));
    }

    let interval = Duration::from_millis(1_000 / hz);
    let start = Instant::now();
    let ticks = seconds * hz;

    for index in 0..ticks {
        let snapshot = reader.read();
        write_line(&format!(
            "{{\"v\":1,\"kind\":\"sample\",\"i\":{},\"atMs\":{},\"sensors\":{}}}",
            index,
            epoch_ms(),
            snapshot.to_json(),
        ));

        // Instante absoluto del siguiente tick: la deriva de la lectura no se acumula.
        let next = start + interval * u32::try_from(index + 1).unwrap_or(u32::MAX);
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        }
    }

    0
}

/// Milisegundos desde la época Unix. El reloj del sistema es la única fuente de tiempo común
/// entre este proceso y el grabador .NET.
fn epoch_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis())
}

/// Mantiene una solicitud de energía activa mientras el proceso viva.
///
/// Sin `--seconds` no termina: está pensado para el daemon o para dejarlo
/// corriendo en segundo plano. Ctrl+C termina el proceso y Windows libera la
/// solicitud aunque `Drop` no llegue a ejecutarse.
fn remote(args: &[String]) -> i32 {
    let seconds = value_of(args, "--seconds")
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0);
    let keep_display_on = !has_flag(args, "--no-display");
    let data_dir = value_of(args, "--data-dir").map_or_else(default_data_dir, PathBuf::from);
    let intent_path = data_dir.join("remote.json");

    if has_flag(args, "--off") {
        remote_store::clear(&intent_path);
        write_line("{\"remote\":{\"persisted\":false}}");
        return 0;
    }

    if has_flag(args, "--persist") {
        let intent = RemoteIntent {
            enabled: true,
            keep_display_on,
        };
        if let Err(error) = remote_store::save(&intent_path, intent) {
            eprintln!("no se pudo guardar remote.json: {error}");
            return 1;
        }
        write_line("{\"remote\":{\"persisted\":true}}");
    }

    let Some(hold) = RemoteHold::acquire("Aura: modo remoto", keep_display_on) else {
        eprintln!("no se pudo crear la solicitud de energía");
        return 1;
    };

    write_line(&format!(
        "{{\"remote\":{{\"systemRequired\":{},\"displayRequired\":{},\
         \"reason\":\"Aura: modo remoto\"}}}}",
        hold.system_required(),
        hold.display_required(),
    ));

    if let Some(seconds) = seconds {
        std::thread::sleep(Duration::from_secs(seconds));
        drop(hold);
        write_line("{\"remote\":{\"active\":false}}");
    } else {
        loop {
            std::thread::park();
        }
    }

    0
}

/// Daemon nativo. Sin `--apply` usa nombres de desarrollo y un directorio aparte:
/// así una prueba nunca pisa el estado del producto instalado.
fn shadow(args: &[String]) -> i32 {
    let seconds = value_of(args, "--seconds")
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(259_200);
    let oracle = value_of(args, "--oracle").map_or_else(
        || PathBuf::from(r"C:\Program Files\Aura\Aura.exe"),
        PathBuf::from,
    );
    let out_dir = value_of(args, "--out-dir").map_or_else(
        || {
            std::env::current_dir()
                .unwrap_or_default()
                .join("artifacts")
                .join("shadow")
        },
        PathBuf::from,
    );
    let verify_every = value_of(args, "--verify-every")
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(300);
    aura_probe::shadow::run(&aura_probe::shadow::ShadowOptions {
        seconds,
        oracle,
        out_dir,
        verify_every,
    })
}

fn config_cmd(args: &[String]) -> i32 {
    let data_dir = value_of(args, "--data-dir")
        .map_or_else(aura_probe::install::product_data_dir, PathBuf::from);
    let cfg = aura_probe::daemon::config_store::load(&data_dir);
    println!("{}", aura_probe::shadow::config_to_json(&cfg));
    0
}

fn install(args: &[String]) -> i32 {
    let options = aura_probe::install::InstallOptions {
        prefix: value_of(args, "--prefix")
            .map_or_else(aura_probe::install::default_prefix, PathBuf::from),
        data_dir: value_of(args, "--data-dir")
            .map_or_else(aura_probe::install::product_data_dir, PathBuf::from),
        payload_root: value_of(args, "--from").map(PathBuf::from),
        dry_run: has_flag(args, "--dry-run"),
        skip_tasks: has_flag(args, "--skip-tasks"),
        skip_run: has_flag(args, "--skip-run"),
        skip_plan: has_flag(args, "--skip-plan"),
        skip_start: has_flag(args, "--skip-start"),
        skip_network: has_flag(args, "--skip-network"),
        skip_battery: has_flag(args, "--skip-battery"),
        open_guide: !has_flag(args, "--no-guide"),
        source_exe: None,
        elevated: has_flag(args, "--elevated"),
    };
    aura_probe::install::run_install(&options, args)
}

fn uninstall(args: &[String]) -> i32 {
    let options = aura_probe::install::UninstallOptions {
        prefix: value_of(args, "--prefix")
            .map_or_else(aura_probe::install::default_prefix, PathBuf::from),
        data_dir: value_of(args, "--data-dir")
            .map_or_else(aura_probe::install::product_data_dir, PathBuf::from),
        dry_run: has_flag(args, "--dry-run"),
        skip_tasks: has_flag(args, "--skip-tasks"),
        skip_run: has_flag(args, "--skip-run"),
        skip_restore: has_flag(args, "--skip-restore"),
        purge_data: has_flag(args, "--purge-data"),
        elevated: has_flag(args, "--elevated"),
    };
    aura_probe::install::run_uninstall(&options, args)
}

fn ensure(args: &[String]) -> i32 {
    let options = aura_probe::install::EnsureOptions {
        data_dir: value_of(args, "--data-dir")
            .map_or_else(aura_probe::install::product_data_dir, PathBuf::from),
        dry_run: has_flag(args, "--dry-run"),
    };
    aura_probe::install::run_ensure(&options)
}

fn daemon(args: &[String]) -> i32 {
    let apply = has_flag(args, "--apply") && !has_flag(args, "--dry-run");
    let mut options = if apply {
        DaemonOptions::production(true)
    } else {
        DaemonOptions {
            pipe_name: "Aura.Agent.dev.v1".to_string(),
            mutex_name: r"Local\Aura.Agent.dev".to_string(),
            data_dir: std::env::var_os("LOCALAPPDATA")
                .map_or_else(std::env::temp_dir, PathBuf::from)
                .join("Aura")
                .join("dev"),
            apply: false,
            run_for: None,
            stats: false,
        }
    };

    if let Some(name) = value_of(args, "--pipe") {
        options.pipe_name = name.to_string();
    }
    if let Some(name) = value_of(args, "--mutex") {
        options.mutex_name = name.to_string();
    }
    if let Some(dir) = value_of(args, "--data-dir") {
        options.data_dir = PathBuf::from(dir);
    }
    options.run_for = value_of(args, "--seconds")
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
        .map(Duration::from_secs);
    options.stats = has_flag(args, "--stats");

    match aura_probe::daemon::run(&options) {
        Ok(DaemonExit::Stopped) => 0,
        Ok(DaemonExit::AlreadyRunning) => {
            eprintln!("Aura ya se está ejecutando en esta máquina.");
            2
        }
        Err(error @ DaemonError::ElevationRequired) => {
            eprintln!("{error}");
            3
        }
        Err(error) => {
            eprintln!("Error: {error}");
            1
        }
    }
}

fn version() -> i32 {
    write_line(&format!(
        "{{\"name\":\"aura-probe\",\"version\":\"{}\",\"target\":\"{}\"}}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH
    ));
    0
}

fn replay(args: &[String]) -> i32 {
    let mut corpus_path: Option<&str> = None;
    let mut as_json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--corpus" | "-c" if i + 1 < args.len() => {
                corpus_path = Some(args[i + 1].as_str());
                i += 1;
            }
            "--json" => as_json = true,
            _ => {}
        }
        i += 1;
    }

    let Some(path) = corpus_path else {
        eprintln!("falta --corpus <ruta>");
        return 2;
    };

    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("no se pudo leer {path}: {e}");
            return 2;
        }
    };

    let replay = match aura_probe::engine::replay::replay_text(&text) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error al leer el corpus: {e}");
            return 2;
        }
    };

    if as_json {
        println!("{}", replay.to_json());
    } else {
        println!(
            "replay de {path}: {} muestras, {} desaciertos.",
            replay.samples, replay.total_mismatches
        );
        for field in &replay.fields {
            println!(
                "  {:<22} {} / {} desaciertos",
                field.field, field.mismatches, field.compared
            );
        }
        match &replay.first_mismatch {
            Some(m) => {
                println!(
                    "primer desacierto en la muestra {} ({}) — esperado {:?}, obtiene {:?}",
                    m.index, m.field, m.expected, m.actual
                );
            }
            None => println!("paridad completa: el replay reproduce el corpus."),
        }
    }

    i32::from(!replay.passed())
}

fn bench(args: &[String]) -> i32 {
    if has_flag(args, "--decision") {
        return bench_decision(args);
    }

    let iters = parse_iters(args);

    let mut reader = SensorReader::new();
    reader.warmup();

    // Calentamiento: saca el coste de primer acceso (páginas, DLLs, caché de contadores).
    for _ in 0..5 {
        std::hint::black_box(reader.read());
    }

    let mut full = Vec::with_capacity(iters);
    let mut read_cpu = Vec::with_capacity(iters);
    let mut read_foreground = Vec::with_capacity(iters);
    let mut read_processes = Vec::with_capacity(iters);
    let mut read_battery = Vec::with_capacity(iters);
    let mut read_brightness = Vec::with_capacity(iters);
    let mut read_pressure = Vec::with_capacity(iters);
    let mut read_thermal = Vec::with_capacity(iters);

    for _ in 0..iters {
        let t = Instant::now();
        std::hint::black_box(reader.read());
        full.push(micros(t));

        let t = Instant::now();
        std::hint::black_box(cpu::system_times());
        read_cpu.push(micros(t));

        let t = Instant::now();
        std::hint::black_box(foreground::read());
        read_foreground.push(micros(t));

        let t = Instant::now();
        std::hint::black_box(proc_stats::process_count());
        read_processes.push(micros(t));

        let t = Instant::now();
        std::hint::black_box(battery::read());
        read_battery.push(micros(t));

        let t = Instant::now();
        std::hint::black_box(brightness::read());
        read_brightness.push(micros(t));

        let t = Instant::now();
        std::hint::black_box(reader.pressure_sample());
        read_pressure.push(micros(t));

        let t = Instant::now();
        std::hint::black_box(reader.thermal_sample());
        read_thermal.push(micros(t));
    }

    write_line(&format!(
        "{{\"iters\":{iters},\"us\":{{\"full\":{},\"cpu\":{},\"foreground\":{},\
         \"processCount\":{},\"battery\":{},\"brightness\":{},\"pressureCached\":{},\
         \"thermalCached\":{}}}}}",
        stats(&full),
        stats(&read_cpu),
        stats(&read_foreground),
        stats(&read_processes),
        stats(&read_battery),
        stats(&read_brightness),
        stats(&read_pressure),
        stats(&read_thermal),
    ));

    0
}

/// Mide el coste del tick de decisión sobre sensores reales fijos.
///
/// Es el bucle que el daemon corre cada 2 s y el que la puerta P4 limita a p95
/// ≤ 50 µs. Se calienta antes de medir y el reloj avanza 2 s por tick para que
/// histéresis, dwells y reconciliación se comporten como en producción.
fn bench_decision(args: &[String]) -> i32 {
    let iters = value_of(args, "--iters")
        .and_then(|v| v.parse::<usize>().ok())
        .map_or(100_000, |v| v.clamp(1, 10_000_000));

    let mut reader = SensorReader::new();
    reader.warmup();
    let snapshot = reader.read();

    let mut governor = Governor::new(Config::default());
    let mut at_ns: i128 = 0;

    for _ in 0..1_000 {
        std::hint::black_box(governor.tick(&snapshot, at_ns));
        at_ns += 2_000_000_000;
    }

    let mut values = Vec::with_capacity(iters);
    for _ in 0..iters {
        let t = Instant::now();
        std::hint::black_box(governor.tick(&snapshot, at_ns));
        values.push(micros(t));
        at_ns += 2_000_000_000;
    }

    write_line(&format!(
        "{{\"iters\":{iters},\"decisionUs\":{}}}",
        stats(&values)
    ));

    0
}

fn stats(values: &[f64]) -> String {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);

    let average = if sorted.is_empty() {
        0.0
    } else {
        sorted.iter().sum::<f64>() / sorted.len() as f64
    };
    let p95 = percentile(&sorted, 0.95);

    format!("{{\"avg\":{},\"p95\":{}}}", round3(average), round3(p95))
}

fn percentile(sorted: &[f64], fraction: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let index = ((sorted.len() as f64 - 1.0) * fraction).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

fn micros(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1_000_000.0
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn opt_number(value: Option<u64>) -> String {
    value.map_or_else(|| "null".to_string(), |v| v.to_string())
}

fn parse_iters(args: &[String]) -> usize {
    if let Some(value) = value_of(args, "--iters").and_then(|v| v.parse::<usize>().ok()) {
        return value.clamp(1, 10_000);
    }
    50
}

fn has_flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn value_of<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    for (i, arg) in args.iter().enumerate() {
        if arg == name {
            return args.get(i + 1).map(String::as_str);
        }
        if let Some(rest) = arg.strip_prefix(name).and_then(|r| r.strip_prefix('=')) {
            return Some(rest);
        }
    }
    None
}
