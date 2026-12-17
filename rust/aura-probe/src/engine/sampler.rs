//! Hilo de muestreo a 2 s para el daemon: lee los sensores, decide sobre el estado
//! en caché y publica la última decisión. El hilo no decide ni aplica nada por sí
//! solo: solo calcula y publica.
//!
//! Sin `unsafe`: el estado se protege con un `Mutex` y la parada usa una variable
//! de condición. El hilo duerme hasta el instante exacto de la próxima muestra —sin
//! sondeo ni retraso acumulado— y despierta al instante cuando se le pide parar.

use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::corpus::{Config, Mode};
use crate::engine::governor::{Governor, PowerActuator, SAMPLER_INTERVAL_MS};
use crate::snapshot::Sensors;

/// Estado publicado por el hilo de muestreo, accesible desde el daemon.
#[derive(Clone, Debug, Default)]
pub struct SampledState {
    /// Últimos sensores leídos.
    pub sensors: Option<Sensors>,
    /// Última decisión calculada sobre esos sensores.
    pub decision: Option<crate::engine::governor::Decision>,
    /// Nanosegundos desde la época de la última muestra.
    pub at_ns: i128,
    /// Número de muestra, en crecimiento.
    pub seq: u64,
}

/// Hilo de muestreo que decide cada 2 s sobre el estado en caché.
pub struct Sampler {
    state: Arc<Mutex<SampledState>>,
    stop: Arc<(Mutex<bool>, Condvar)>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Sampler {
    /// Arranca el hilo de muestreo con la cadencia fija de 2 s.
    ///
    /// La configuración se copia: el hilo no toma prestado nada del llamante. El
    /// hilo termina al llamar a [`Sampler::stop`] o al descartar la estructura.
    #[must_use]
    pub fn start(config: &Config) -> Self {
        Self::start_with(config, SAMPLER_INTERVAL_MS)
    }

    /// Arranca el hilo de muestreo con una cadencia dada, en milisegundos.
    #[must_use]
    pub fn start_with(config: &Config, interval_ms: u64) -> Self {
        Self::start_with_governor(Governor::new(config.clone()), interval_ms, None, None)
    }

    /// Arranca el hilo con un gobernador ya construido y un modo compartido opcional.
    ///
    /// El daemon usa esta variante para gobernar con `LiveActuator` y recibir los
    /// cambios de modo del pipe. El hilo aplica el modo nuevo en la siguiente muestra.
    #[must_use]
    pub fn start_with_governor<A: PowerActuator + 'static>(
        mut governor: Governor<A>,
        interval_ms: u64,
        shared_mode: Option<Arc<Mutex<Mode>>>,
        shared_autonomous: Option<Arc<Mutex<bool>>>,
    ) -> Self {
        let state = Arc::new(Mutex::new(SampledState::default()));
        let stop = Arc::new((Mutex::new(false), Condvar::new()));

        let state_handle = Arc::clone(&state);
        let stop_handle = Arc::clone(&stop);

        let handle = thread::spawn(move || {
            // La capacidad de diseño no forma parte del contrato de sensores; el daemon
            // no la usa y evita cargar SetupAPI en el arranque.
            let mut reader = crate::sensors::SensorReader::without_design();
            reader.warmup();

            let interval = Duration::from_millis(interval_ms);
            // Primera muestra inmediata: el panel no espera 2 s a tener estado, y es
            // lo mismo que hace el daemon .NET (tick y después espera).
            let mut deadline = Instant::now();
            let mut seq: u64 = 0;

            loop {
                if !wait_until(&stop_handle, deadline) {
                    break;
                }

                if let Some(shared) = &shared_mode {
                    if let Ok(mode) = shared.lock() {
                        governor.set_mode(*mode);
                    }
                }
                if let Some(shared) = &shared_autonomous {
                    if let Ok(enabled) = shared.lock() {
                        governor.set_autonomous_work(*enabled);
                    }
                }

                let snapshot = reader.read();
                let at_ns = crate::time::now_epoch_ns();
                let decision = governor.tick(&snapshot, at_ns);
                seq += 1;

                if let Ok(mut guard) = state_handle.lock() {
                    guard.sensors = Some(snapshot);
                    guard.decision = Some(decision);
                    guard.at_ns = at_ns;
                    guard.seq = seq;
                }

                // Reancla si un tick se pasó del plazo en vez de acumular retraso.
                deadline += interval;
                let now = Instant::now();
                if deadline <= now {
                    deadline = now + interval;
                }
            }
        });

        Self {
            state,
            stop,
            handle: Some(handle),
        }
    }

    /// Última muestra publicada por el hilo.
    #[must_use]
    pub fn latest(&self) -> Option<SampledState> {
        self.state.lock().ok().map(|g| g.clone())
    }

    /// Estado compartido, para que el pipe lea la última muestra sin bloquear al hilo.
    #[must_use]
    pub fn handle(&self) -> Arc<Mutex<SampledState>> {
        Arc::clone(&self.state)
    }

    /// Pide que el hilo termine y espera a que lo haga.
    pub fn stop(&mut self) {
        let (lock, cvar) = &*self.stop;
        if let Ok(mut stopped) = lock.lock() {
            *stopped = true;
        }
        cvar.notify_all();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Duerme hasta `deadline`. Devuelve `false` si le pidieron parar.
///
/// `wait_timeout` puede despertar sin que venza el plazo, así que se vuelve a
/// comprobar el reloj: la cadencia no depende de la puntualidad del sistema.
fn wait_until(stop: &(Mutex<bool>, Condvar), deadline: Instant) -> bool {
    let (lock, cvar) = stop;
    let Ok(mut stopped) = lock.lock() else {
        return false;
    };
    while !*stopped {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        stopped = match cvar.wait_timeout(stopped, deadline - now) {
            Ok((guard, _)) => guard,
            Err(_) => return false,
        };
    }
    !*stopped
}

#[cfg(test)]
mod tests {
    use super::Sampler;
    use crate::corpus::Config;
    use std::time::{Duration, Instant};

    #[test]
    fn publishes_the_first_sample_without_waiting_the_interval() {
        // 5 s de cadencia: si la primera muestra esperase al intervalo, la prueba
        // se quedaría sin muestra dentro del margen de 4 s.
        let sampler = Sampler::start_with(&Config::default(), 5_000);
        let started = Instant::now();
        let mut published = None;
        while started.elapsed() < Duration::from_secs(4) {
            if let Some(state) = sampler.latest() {
                if state.seq >= 1 {
                    published = Some(state);
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let published = published.expect("no publicó la primera muestra");
        assert!(published.decision.is_some(), "muestra sin decisión");
        assert!(published.sensors.is_some(), "muestra sin sensores");
        assert!(published.at_ns > 0, "marca de tiempo sin valor");
    }

    #[test]
    fn stop_does_not_wait_for_the_interval() {
        let mut sampler = Sampler::start_with(&Config::default(), 10_000);
        std::thread::sleep(Duration::from_millis(200));
        let before = Instant::now();
        sampler.stop();
        let elapsed = before.elapsed();
        assert!(
            elapsed < Duration::from_secs(2),
            "parar tardó {elapsed:?} con una cadencia de 10 s"
        );
    }
}
