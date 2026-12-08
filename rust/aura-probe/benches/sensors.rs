//! Presupuestos de R1. El objetivo es medir, no lucirse:
//!
//! - lectura completa de sensores: ≤ 2 ms p95
//! - reloj de CPU: unos microsegundos
//! - brillo WMI: milisegundos, por eso se cachea cinco segundos
//!
//! `cargo bench` compara contra la ejecución anterior guardada en `target/criterion`.

use std::hint::black_box;

use aura_probe::sensors::{SensorReader, brightness, cpu, foreground, proc_stats};
use criterion::{Criterion, criterion_group, criterion_main};

fn sensors(c: &mut Criterion) {
    let mut group = c.benchmark_group("sensors");

    group.bench_function("full_read", |b| {
        let mut reader = SensorReader::new();
        reader.warmup();
        b.iter(|| black_box(reader.read()));
    });

    group.bench_function("cpu_times", |b| {
        b.iter(|| black_box(cpu::system_times()));
    });

    group.bench_function("foreground", |b| {
        b.iter(|| black_box(foreground::read()));
    });

    group.bench_function("process_count", |b| {
        b.iter(|| black_box(proc_stats::process_count()));
    });

    group.bench_function("brightness_wmi", |b| {
        b.iter(|| black_box(brightness::read()));
    });

    group.finish();
}

criterion_group!(benches, sensors);
criterion_main!(benches);
