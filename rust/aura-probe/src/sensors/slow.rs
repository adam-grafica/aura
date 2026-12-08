//! Valores caros y lentos de cambiar: brillo del panel y tasa de descarga del driver.
//!
//! Las dos consultas son WMI: cuestan milisegundos (brillo ~8 ms, batería ~20 ms medidos aquí) y
//! el valor cambia como mucho cuando el usuario toca el brillo o el firmware reajusta la carga.
//! El oráculo .NET las paga dentro del tick cada cinco segundos; aquí se refrescan en un hilo
//! aparte y el camino caliente solo copia el último valor. Es la misma política de caché con
//! distinto sitio donde pagar el coste: la lectura completa deja de tener picos de 20 ms.
//!
//! La tasa de descarga solo se consulta cuando el equipo está en batería: en corriente alterna
//! el campo se descarta de todos modos.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::Builder;
use std::time::Duration;

use crate::sensors::{battery, brightness};

/// Cinco segundos: el mismo intervalo que usa el oráculo .NET.
const REFRESH: Duration = Duration::from_secs(5);

/// Lo que el hilo lento publica.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlowSample {
    /// Brillo del panel 0–100, o `None` si WMI no lo expone.
    pub brightness: Option<u32>,
    /// Descarga en mW; `None` en corriente alterna o si no hay lectura.
    pub rate_mw: Option<u32>,
}

/// Refresco en segundo plano. Clonar no duplica el hilo: comparte el estado.
#[derive(Clone)]
pub struct Slow {
    shared: Arc<Mutex<SlowSample>>,
    started: Arc<AtomicBool>,
    ready: Arc<AtomicBool>,
}

impl Default for Slow {
    fn default() -> Self {
        Self::new()
    }
}

impl Slow {
    /// Sensor vacío; el hilo arranca en la primera muestra.
    #[must_use]
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Mutex::new(SlowSample::default())),
            started: Arc::new(AtomicBool::new(false)),
            ready: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Arranca el refresco una sola vez. No bloquea.
    pub fn start(&self) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }

        let shared = Arc::clone(&self.shared);
        let ready = Arc::clone(&self.ready);
        if Builder::new()
            .name("aura-slow".into())
            .spawn(move || refresher(&shared, &ready))
            .is_err()
        {
            self.started.store(false, Ordering::SeqCst);
        }
    }

    /// Último valor conocido. Arranca el refresco si nadie lo hizo.
    #[must_use]
    pub fn sample(&self) -> SlowSample {
        self.start();
        *self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Verdadero en cuanto el hilo completó una pasada, tenga datos o no.
    #[must_use]
    pub fn ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }
}

fn refresher(shared: &Mutex<SlowSample>, ready: &AtomicBool) {
    loop {
        let sample = SlowSample {
            brightness: brightness::read(),
            rate_mw: discharge_rate(),
        };

        // Un pánico en otro hilo envenena el mutex; el valor sigue siendo válido, así que se
        // recupera en vez de dejar de publicar muestras en silencio.
        *shared.lock().unwrap_or_else(PoisonError::into_inner) = sample;
        ready.store(true, Ordering::SeqCst);

        std::thread::sleep(REFRESH);
    }
}

/// Tasa de descarga solo si el equipo está en batería; en corriente alterna no se consulta.
fn discharge_rate() -> Option<u32> {
    if battery::read().ac_online == Some(true) {
        return None;
    }

    battery::wmi_discharge_rate_mw()
}

#[cfg(test)]
mod tests {
    use super::SlowSample;

    #[test]
    fn default_has_no_data() {
        let sample = SlowSample::default();
        assert_eq!(sample.brightness, None);
        assert_eq!(sample.rate_mw, None);
    }
}
