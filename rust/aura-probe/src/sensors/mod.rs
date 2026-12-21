//! Lectura de sensores. El hilo de muestreo llama a [`SensorReader::read`]; los contadores
//! caros (cola de CPU, zona térmica, brillo) se cachean y se refrescan fuera del camino caliente.

pub mod battery;
pub mod brightness;
pub mod cpu;
pub mod cpu_usage;
pub mod foreground;
pub mod pressure;
pub mod proc_stats;
pub mod self_proc;
pub mod slow;
pub mod thermal;
pub mod wmi;

use std::time::{Duration, Instant};

pub use crate::snapshot::{Sensors, Source};

use cpu_usage::CpuUsage;

/// Sensores con estado entre muestras (deltas de contadores, cachés y refrescos en segundo plano).
pub struct SensorReader {
    cpu: CpuUsage,
    cores: u32,
    hardware: cpu::CpuInfo,
    ram_total: Option<u64>,
    design_mwh: Option<u32>,
    pressure: pressure::Pressure,
    thermal: thermal::Thermal,
    foreground_pid: u32,
    foreground_ticks: u64,
    slow: slow::Slow,
    last_read: Instant,
}

impl Default for SensorReader {
    fn default() -> Self {
        Self::new()
    }
}

impl SensorReader {
    /// Lector con todos los sensores, incluida la capacidad de diseño de la batería
    /// (una consulta de `SetupAPI` que se paga una sola vez).
    #[must_use]
    pub fn new() -> Self {
        Self::build(true)
    }

    /// Sin consulta de capacidad de diseño, para separar su coste del resto de sensores.
    #[must_use]
    pub fn without_design() -> Self {
        Self::build(false)
    }

    fn build(with_design: bool) -> Self {
        let hardware = cpu::cpu();
        let cores = hardware.logical.unwrap_or(1).max(1);

        Self {
            cpu: CpuUsage::default(),
            cores,
            hardware,
            ram_total: cpu::ram_total(),
            design_mwh: with_design.then(battery::design_capacity_mwh).flatten(),
            pressure: pressure::Pressure::new(),
            thermal: thermal::Thermal::new(),
            foreground_pid: 0,
            foreground_ticks: 0,
            slow: slow::Slow::new(),
            last_read: Instant::now(),
        }
    }

    /// Arranca los refrescos en segundo plano y fija la base de los contadores de tasa.
    pub fn warmup(&mut self) {
        self.pressure.start();
        self.thermal.start();
        self.slow.start();
        self.read();
    }

    /// Hardware detectado: núcleos físicos/lógicos y RAM total.
    #[must_use]
    pub fn hardware(&self) -> (cpu::CpuInfo, Option<u64>) {
        (self.hardware, self.ram_total)
    }

    /// Espera a que los contadores lentos publiquen su primer valor. Devuelve lo esperado.
    #[must_use]
    pub fn wait_ready(&self, timeout: Duration) -> Duration {
        let started = Instant::now();
        while started.elapsed() < timeout {
            if self.pressure.sample().known() && self.thermal.sample().known() && self.slow.ready()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        started.elapsed()
    }

    /// Lee los 16 campos. Recuerda los contadores para calcular los deltas de la próxima vez.
    pub fn read(&mut self) -> Sensors {
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.last_read).as_secs_f64();
        self.last_read = now;

        let battery = battery::read_cached(self.design_mwh);
        let foreground = foreground::read();
        let cpu_total = cpu::system_times().map_or(0.0, |times| self.cpu.add(times));

        let pid = foreground.pid.unwrap_or(0);
        let foreground_cpu = self.foreground_share(pid, foreground.cpu_ticks, elapsed);

        let pressure = self.pressure.sample();
        let thermal = self.thermal.sample();
        let idle = cpu::idle_seconds().unwrap_or(0.0);
        let slow = self.slow.sample();

        let source = if battery.ac_online == Some(true) {
            Source::Ac
        } else {
            Source::Battery
        };

        Sensors {
            source: Some(source),
            battery_percent: battery.percent.map_or(-1, i32::from),
            discharge_rate_mw: if source == Source::Battery {
                slow.rate_mw.or(battery.rate_mw)
            } else {
                None
            },
            cpu_total_percent: cpu_total,
            foreground_cpu_percent: foreground_cpu,
            foreground_pid: i32::try_from(pid).unwrap_or(-1),
            foreground_exe: foreground.exe,
            foreground_path: foreground.path,
            user_active: idle < 2.0,
            idle_seconds: idle,
            brightness_percent: slow
                .brightness
                .map_or(-1, |v| i32::try_from(v).unwrap_or(-1)),
            temperature_c: thermal.temperature_c,
            throttle_reasons: thermal.throttle_reasons,
            throttle_known: thermal.throttle_reasons.is_some(),
            cpu_queue_length: pressure.queue,
            dpc_percent: pressure.dpc,
            process_count: proc_stats::process_count(),
        }
    }

    /// Último valor cacheado de presión (no refresca nada).
    #[must_use]
    pub fn pressure_sample(&self) -> pressure::PressureSample {
        self.pressure.sample()
    }

    /// Último valor cacheado de la zona térmica.
    #[must_use]
    pub fn thermal_sample(&self) -> thermal::ThermalSample {
        self.thermal.sample()
    }

    fn foreground_share(&mut self, pid: u32, ticks: Option<u64>, elapsed: f64) -> f64 {
        let Some(ticks) = ticks else {
            self.foreground_pid = pid;
            self.foreground_ticks = 0;
            return 0.0;
        };

        // Cambio de ventana o primer valor: solo se fija la base.
        if pid != self.foreground_pid || self.foreground_ticks == 0 {
            self.foreground_pid = pid;
            self.foreground_ticks = ticks;
            return 0.0;
        }

        let share = cpu_usage::process_share(self.foreground_ticks, ticks, elapsed, self.cores);
        self.foreground_ticks = ticks;
        share
    }
}
