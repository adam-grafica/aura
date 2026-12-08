//! Aritmética de contadores de CPU. Pura: sin Windows, sin estado global, comprobable.
#![forbid(unsafe_code)]

/// Contadores acumulados de `GetSystemTimes`, en unidades de 100 ns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTimes {
    /// Tiempo acumulado en reposo.
    pub idle: u64,
    /// Tiempo acumulado en modo núcleo (incluye el reposo).
    pub kernel: u64,
    /// Tiempo acumulado en modo usuario.
    pub user: u64,
}

/// Uso del equipo entre dos muestras. La primera muestra solo fija la base.
#[derive(Debug, Default)]
pub struct CpuUsage {
    previous: Option<CpuTimes>,
}

impl CpuUsage {
    /// Añade una muestra y devuelve el uso 0–100 desde la anterior (0 en la primera).
    pub fn add(&mut self, current: CpuTimes) -> f64 {
        let value = self
            .previous
            .map_or(0.0, |previous| percent(previous, current));
        self.previous = Some(current);
        value
    }
}

/// Porcentaje de CPU ocupada entre dos muestras, en 0–100.
///
/// `kernel` incluye el tiempo ocioso (documentado en `GetSystemTimes`), por eso el total es
/// `kernel + user` y el ocioso se resta del total en lugar de sumarse aparte.
#[must_use]
pub fn percent(previous: CpuTimes, current: CpuTimes) -> f64 {
    let idle = current.idle.saturating_sub(previous.idle);
    let kernel = current.kernel.saturating_sub(previous.kernel);
    let user = current.user.saturating_sub(previous.user);

    let total = kernel + user;
    if total == 0 {
        return 0.0;
    }

    let busy = total.saturating_sub(idle);
    (busy as f64 * 100.0 / total as f64).clamp(0.0, 100.0)
}

/// Parte de un proceso sobre el total del equipo.
///
/// `previous` y `current` son tiempos de proceso en unidades de 100 ns; el resultado se
/// normaliza por el número de procesadores lógicos, igual que el oráculo.
#[must_use]
pub fn process_share(previous: u64, current: u64, elapsed_secs: f64, cores: u32) -> f64 {
    if elapsed_secs <= 0.0 || cores == 0 {
        return 0.0;
    }

    let delta = current.saturating_sub(previous) as f64 / 10_000_000.0;
    (delta / (elapsed_secs * f64::from(cores)) * 100.0).clamp(0.0, 100.0)
}

#[cfg(test)]
mod tests {
    use super::{CpuTimes, CpuUsage, percent, process_share};

    #[test]
    fn first_sample_only_fixes_the_base() {
        let mut usage = CpuUsage::default();
        assert!(
            usage
                .add(CpuTimes {
                    idle: 10,
                    kernel: 20,
                    user: 5
                })
                .abs()
                < f64::EPSILON
        );
    }

    #[test]
    fn half_idle_is_fifty_percent() {
        let previous = CpuTimes {
            idle: 0,
            kernel: 0,
            user: 0,
        };
        let current = CpuTimes {
            idle: 50,
            kernel: 100,
            user: 0,
        };
        assert!((percent(previous, current) - 50.0).abs() < 1e-9);
    }

    #[test]
    fn identical_samples_report_zero_not_nan() {
        let times = CpuTimes {
            idle: 7,
            kernel: 9,
            user: 3,
        };
        assert!(percent(times, times).abs() < f64::EPSILON);
    }

    #[test]
    fn counters_that_go_backwards_do_not_underflow() {
        let previous = CpuTimes {
            idle: 900,
            kernel: 900,
            user: 900,
        };
        let current = CpuTimes {
            idle: 100,
            kernel: 100,
            user: 100,
        };
        assert!(percent(previous, current).abs() < f64::EPSILON);
    }

    #[test]
    fn process_share_is_normalized_by_cores() {
        // Un segundo de CPU en un segundo, con cuatro núcleos, es el 25 % del equipo.
        let share = process_share(0, 10_000_000, 1.0, 4);
        assert!((share - 25.0).abs() < 1e-9);
    }

    #[test]
    fn process_share_of_zero_elapsed_is_zero() {
        assert!(process_share(0, 10_000_000, 0.0, 4).abs() < f64::EPSILON);
    }
}
