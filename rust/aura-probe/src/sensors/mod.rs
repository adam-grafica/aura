//! Lectura de sensores. Cada módulo devuelve datos planos, sin estado global.

pub mod battery;
pub mod cpu;
pub mod foreground;
pub mod proc_stats;
pub mod self_proc;

use crate::json;

/// Instantánea completa. Todos los campos son opcionales por sensor:
/// un fallo de una API no invalida el resto.
#[derive(Default)]
pub struct Sensors {
    pub battery: battery::BatterySample,
    pub foreground: foreground::Foreground,
    pub idle_seconds: Option<f64>,
    pub process_count: Option<u32>,
    pub cpu: cpu::CpuInfo,
    pub ram_total_bytes: Option<u64>,
    pub me: self_proc::SelfProc,
}

impl Sensors {
    pub fn collect(design_mwh: Option<u32>) -> Self {
        let hw = cpu::hardware();
        Self {
            battery: battery::read_cached(design_mwh),
            foreground: foreground::read(),
            idle_seconds: cpu::idle_seconds(),
            process_count: proc_stats::process_count(),
            cpu: hw.0,
            ram_total_bytes: hw.1,
            me: self_proc::read(),
        }
    }

    /// Una sola línea JSON, sin saltos internos.
    pub fn to_json(&self, internal_ms: f64) -> String {
        let b = self.battery;
        let f = &self.foreground;
        let me = &self.me;
        format!(
            concat!(
                "{{\"schema\":1,\"battery\":{{",
                "\"percent\":{},\"ac_online\":{},\"charging\":{},",
                "\"design_mwh\":{},\"full_charge_mwh\":{},\"remaining_mwh\":{},\"rate_mw\":{}}},",
                "\"foreground\":{{\"exe\":{},\"pid\":{},\"path\":{}}},",
                "\"idle_seconds\":{},",
                "\"process_count\":{},",
                "\"cpu\":{{\"logical\":{},\"physical\":{}}},",
                "\"ram_total_bytes\":{},",
                "\"self\":{{\"pid\":{},\"rss_bytes\":{},\"peak_rss_bytes\":{},",
                "\"cpu_ms\":{:.3}}},",
                "\"internal_ms\":{:.3}}}"
            ),
            opt(b.percent),
            opt_js(b.ac_online),
            opt_js(b.charging),
            opt(b.design_mwh),
            opt(b.full_charge_mwh),
            opt(b.remaining_mwh),
            opt(b.rate_mw),
            json::opt_str(&f.exe),
            opt(f.pid),
            json::opt_str(&f.path),
            opt_f(self.idle_seconds),
            opt(self.process_count),
            opt(self.cpu.logical),
            opt(self.cpu.physical),
            opt(self.ram_total_bytes),
            opt(me.pid),
            opt(me.rss_bytes),
            opt(me.peak_rss_bytes),
            me.cpu_ms.unwrap_or(0.0),
            internal_ms,
        )
    }
}

fn opt<T: std::fmt::Display>(v: Option<T>) -> String {
    match v {
        Some(x) => x.to_string(),
        None => "null".to_string(),
    }
}

fn opt_js(v: Option<bool>) -> String {
    match v {
        Some(x) => x.to_string(),
        None => "null".to_string(),
    }
}

fn opt_f(v: Option<f64>) -> String {
    match v {
        Some(x) => format!("{x:.3}"),
        None => "null".to_string(),
    }
}
