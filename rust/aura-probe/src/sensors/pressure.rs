//! Presión del procesador vía PDH: longitud de la cola de CPU y tiempo en DPC.
//!
//! En este Latitude 5400 los contadores tardan en abrir (la cola, ~6 s la primera vez), así que
//! se abren y refrescan en un hilo aparte. El camino caliente solo copia el último valor
//! conocido; si aún no hay dato devuelve `None` y el gobernador no limita (fail-open): es
//! preferible no actuar a congelar el bucle.
//!
//! El refresco es de un segundo, no de dos: la longitud de la cola es un valor **instantáneo**
//! y con dos segundos de caché se separa del oráculo en los picos (medido: 25 frente a 65 en el
//! mismo par). Leerla cuesta ~2,8 ms; una vez por segundo es el 0,28 % de un núcleo.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::Builder;
use std::time::Duration;

use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterW,
    PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterValue, PdhOpenQueryW,
    PdhRemoveCounter,
};
use windows::core::PCWSTR;

const QUEUE_PATH: &str = r"\System\Processor Queue Length";
const DPC_PATH: &str = r"\Processor Information(_Total)\% DPC Time";
const REFRESH: Duration = Duration::from_secs(1);

/// Una lectura de presión. Cada señal es independiente.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PressureSample {
    /// Hilos listos esperando CPU (instantáneo).
    pub queue: Option<f64>,
    /// Porcentaje de tiempo en DPC desde el refresco anterior.
    pub dpc: Option<f64>,
}

impl PressureSample {
    /// Verdadero si al menos una de las dos señales tiene lectura.
    #[must_use]
    pub fn known(self) -> bool {
        self.queue.is_some() || self.dpc.is_some()
    }
}

/// Sensor con refresco en segundo plano. Clonar no duplica el hilo: comparte el estado.
#[derive(Clone)]
pub struct Pressure {
    shared: Arc<Mutex<PressureSample>>,
    started: Arc<AtomicBool>,
}

impl Default for Pressure {
    fn default() -> Self {
        Self::new()
    }
}

impl Pressure {
    /// Sensor vacío; el hilo de refresco arranca en la primera muestra.
    #[must_use]
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Mutex::new(PressureSample::default())),
            started: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Arranca el refresco una sola vez. No bloquea.
    pub fn start(&self) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }

        let shared = Arc::clone(&self.shared);
        if Builder::new()
            .name("aura-pressure".into())
            .spawn(move || refresher(&shared))
            .is_err()
        {
            self.started.store(false, Ordering::SeqCst);
        }
    }

    /// Último valor conocido. Arranca el refresco si nadie lo hizo.
    #[must_use]
    pub fn sample(&self) -> PressureSample {
        self.start();
        *self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn refresher(shared: &Mutex<PressureSample>) {
    // DPC primero: abre en milisegundos y deja una señal útil mientras la cola calienta.
    let dpc = Counter::open(DPC_PATH);
    let mut sample = PressureSample::default();

    if let Some(dpc) = &dpc {
        sample.dpc = dpc.read();
    }
    store(shared, sample);

    let queue = Counter::open(QUEUE_PATH);

    loop {
        if let Some(dpc) = &dpc {
            sample.dpc = dpc.read();
        }
        if let Some(queue) = &queue {
            sample.queue = queue.read();
        }
        store(shared, sample);
        std::thread::sleep(REFRESH);
    }
}

fn store(shared: &Mutex<PressureSample>, sample: PressureSample) {
    if let Ok(mut slot) = shared.lock() {
        *slot = sample;
    }
}

struct Counter {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

impl Counter {
    fn open(path: &str) -> Option<Self> {
        let wide = wide(path);
        let mut query = PDH_HQUERY::default();
        let mut counter = PDH_HCOUNTER::default();

        // SAFETY: se pasan identificadores válidos y punteros a variables locales inicializadas.
        // Los contadores se piden por nombre en inglés, que es la vía documentada para equipos
        // con Windows en otro idioma.
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }

            if PdhAddEnglishCounterW(query, PCWSTR(wide.as_ptr()), 0, &mut counter) != 0 {
                let _ = PdhCloseQuery(query);
                return None;
            }

            // Contador de tasa: la primera recolección solo fija la base.
            let _ = PdhCollectQueryData(query);
        }

        Some(Self { query, counter })
    }

    fn read(&self) -> Option<f64> {
        // SAFETY: los identificadores siguen siendo válidos mientras `Counter` vive y solo se
        // usan desde el hilo que lo creó.
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }

            let mut value = PDH_FMT_COUNTERVALUE::default();
            if PdhGetFormattedCounterValue(self.counter, PDH_FMT_DOUBLE, None, &mut value) != 0 {
                return None;
            }

            // CStatus distinto de cero = muestra no válida (habitual en la primera lectura).
            if value.CStatus != 0 {
                return None;
            }

            Some(value.Anonymous.doubleValue.max(0.0))
        }
    }
}

impl Drop for Counter {
    fn drop(&mut self) {
        // SAFETY: se liberan los identificadores que abrió `open`, una sola vez.
        unsafe {
            let _ = PdhRemoveCounter(self.counter);
            let _ = PdhCloseQuery(self.query);
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}
