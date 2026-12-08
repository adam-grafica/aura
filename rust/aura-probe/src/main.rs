//! aura-probe: esqueleto mínimo de sensores del futuro daemon en Rust.
//!
//! Solo APIs de consulta de Windows: sin escrituras, sin servicios, sin elevación.
//! Subcomandos:
//!   probe [--json]  -> una línea JSON con la foto del sistema
//!   bench [--iters N] -> coste de la lectura completa de sensores
//!   version         -> versión y cadena de compilación

mod json;
mod sensors;

use std::io::Write;
use std::time::Instant;

use sensors::{Sensors, battery, cpu, foreground, proc_stats, self_proc};

fn main() {
    // Ancla de medida interna: desde la primera instrucción de main hasta el JSON.
    let t0 = Instant::now();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("probe");

    match cmd {
        "probe" | "--probe" => {
            // --no-design omite la consulta estática de capacidad de diseño
            // (SetupAPI + IOCTL) para separar su coste del resto de sensores.
            let no_design = args.iter().any(|a| a == "--no-design");
            let design = if no_design {
                None
            } else {
                battery::design_capacity_mwh()
            };
            let s = Sensors::collect(design);
            let internal_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let line = s.to_json(internal_ms);
            write_line(&line);
        }
        "bench" => {
            let iters = parse_iters(&args);
            let out = bench(iters);
            write_line(&out);
        }
        "version" | "--version" | "-V" => {
            write_line(&format!(
                "{{\"name\":\"aura-probe\",\"version\":\"{}\",\"target\":\"{}\"}}",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::ARCH
            ));
        }
        other => {
            eprintln!("subcomando desconocido: {other}");
            eprintln!("uso: aura-probe [probe [--no-design]|bench [--iters N]|version]");
            std::process::exit(2);
        }
    }
}

/// Escribe una única línea y vacía el buffer antes de salir.
fn write_line(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(line.as_bytes());
    let _ = out.write_all(b"\n");
    let _ = out.flush();
}

fn parse_iters(args: &[String]) -> usize {
    for (i, a) in args.iter().enumerate() {
        if a == "--iters"
            && let Some(v) = args.get(i + 1).and_then(|v| v.parse::<usize>().ok())
        {
            return v.clamp(1, 10_000);
        }
        if let Some(v) = a
            .strip_prefix("--iters=")
            .and_then(|v| v.parse::<usize>().ok())
        {
            return v.clamp(1, 10_000);
        }
    }
    50
}

/// Mide el coste de cada sensor por separado y el de la lectura completa.
fn bench(iters: usize) -> String {
    let design = battery::design_capacity_mwh();

    // Calentamiento: saca el coste de primer acceso (páginas, DLLs, caché).
    for _ in 0..5 {
        std::hint::black_box(Sensors::collect(design));
    }

    let mut total = Vec::with_capacity(iters);
    let mut b_bat = Vec::with_capacity(iters);
    let mut b_fg = Vec::with_capacity(iters);
    let mut b_idle = Vec::with_capacity(iters);
    let mut b_proc = Vec::with_capacity(iters);
    let mut b_proc_enum = Vec::with_capacity(iters);
    let mut b_cpu = Vec::with_capacity(iters);
    let mut b_self = Vec::with_capacity(iters);

    for _ in 0..iters {
        let t = Instant::now();
        std::hint::black_box(battery::read());
        b_bat.push(micros(t));

        let t = Instant::now();
        std::hint::black_box(foreground::read());
        b_fg.push(micros(t));

        let t = Instant::now();
        std::hint::black_box(cpu::idle_seconds());
        b_idle.push(micros(t));

        let t = Instant::now();
        std::hint::black_box(proc_stats::process_count());
        b_proc.push(micros(t));

        let t = Instant::now();
        std::hint::black_box(proc_stats::process_count_enum());
        b_proc_enum.push(micros(t));

        let t = Instant::now();
        std::hint::black_box(cpu::hardware());
        b_cpu.push(micros(t));

        let t = Instant::now();
        std::hint::black_box(self_proc::read());
        b_self.push(micros(t));

        let t = Instant::now();
        std::hint::black_box(Sensors::collect(design));
        total.push(micros(t));
    }

    let mut s = String::from("{\"schema\":1,\"bench\":{");
    s.push_str(&format!("\"iters\":{iters},"));
    s.push_str("\"total_us\":");
    s.push_str(&stats_json(&total));
    for (name, v) in [
        ("battery", &b_bat),
        ("foreground", &b_fg),
        ("idle", &b_idle),
        ("process_count", &b_proc),
        ("process_count_enum", &b_proc_enum),
        ("cpu_ram", &b_cpu),
        ("self_proc", &b_self),
    ] {
        s.push_str(&format!(",\"{name}_us\":"));
        s.push_str(&stats_json(v));
    }
    s.push_str("}}");
    s
}

fn micros(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1_000_000.0
}

/// min / mediana / p95 / media en microsegundos.
fn stats_json(v: &[f64]) -> String {
    let mut sorted = v.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = sorted.len();
    let min = sorted[0];
    let max = sorted[n - 1];
    let median = if n % 2 == 1 {
        sorted[n / 2]
    } else {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
    };
    let idx = (((n as f64 - 1.0) * 0.95).round() as usize).min(n - 1);
    let p95 = sorted[idx];
    let mean = sorted.iter().sum::<f64>() / n as f64;
    format!(
        "{{\"min\":{:.3},\"median\":{:.3},\"p95\":{:.3},\"mean\":{:.3},\"max\":{:.3}}}",
        min, median, p95, mean, max
    )
}
