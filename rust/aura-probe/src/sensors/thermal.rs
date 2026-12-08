//! Zona térmica ACPI vía PDH: temperatura y motivos de limitación del procesador.
//!
//! En este Latitude 5400 el proveedor WMI `MSAcpi_ThermalZoneTemperature` no expone instancias
//! (el oráculo .NET devuelve `null`), pero el contador PDH sí responde: 298 K y 0 motivos.
//! El contador usa comodín de instancia, así que se lee con la variante de array.
//!
//! Abrir estos contadores cuesta segundos, por eso se abren una vez y se refrescan cada cinco
//! minutos en un hilo aparte: la limitación térmica de un procesador de 15 W dura minutos.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::Builder;
use std::time::Duration;

use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterW,
    PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
    PdhRemoveCounter,
};
use windows::core::PCWSTR;

const TEMPERATURE_PATH: &str = r"\Thermal Zone Information(*)\Temperature";
const THROTTLE_PATH: &str = r"\Thermal Zone Information(*)\Throttle Reasons";
const REFRESH: Duration = Duration::from_secs(300);

/// PDH devuelve este código cuando el buffer de un contador con comodín es pequeño.
const PDH_MORE_DATA: u32 = 0x8000_07D2;

/// Rango plausible para descartar lecturas absurdas de un sensor averiado.
const MIN_CELSIUS: f64 = -20.0;
const MAX_CELSIUS: f64 = 150.0;

/// Temperatura y motivos de limitación del firmware.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ThermalSample {
    /// Temperatura de la zona térmica en grados.
    pub temperature_c: Option<f64>,
    /// Máscara de bits de `Throttle Reasons`: cero es "sin limitación", `None` es "sin dato".
    pub throttle_reasons: Option<u32>,
}

impl ThermalSample {
    /// Verdadero si al menos una de las dos señales tiene lectura.
    #[must_use]
    pub fn known(self) -> bool {
        self.temperature_c.is_some() || self.throttle_reasons.is_some()
    }
}

/// Sensor con refresco en segundo plano. Clonar comparte el estado.
#[derive(Clone)]
pub struct Thermal {
    shared: Arc<Mutex<ThermalSample>>,
    started: Arc<AtomicBool>,
}

impl Default for Thermal {
    fn default() -> Self {
        Self::new()
    }
}

impl Thermal {
    /// Sensor vacío; el hilo de refresco arranca en la primera muestra.
    #[must_use]
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Mutex::new(ThermalSample::default())),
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
            .name("aura-thermal".into())
            .spawn(move || refresher(&shared))
            .is_err()
        {
            self.started.store(false, Ordering::SeqCst);
        }
    }

    /// Último valor conocido. Arranca el refresco si nadie lo hizo.
    #[must_use]
    pub fn sample(&self) -> ThermalSample {
        self.start();
        *self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn refresher(shared: &Mutex<ThermalSample>) {
    let temperature = Counter::open(TEMPERATURE_PATH);
    let throttle = Counter::open(THROTTLE_PATH);

    let mut sample = ThermalSample::default();

    loop {
        if let Some(counter) = &temperature {
            sample.temperature_c = counter.read_first_array_value().and_then(to_celsius);
        }
        if let Some(counter) = &throttle {
            sample.throttle_reasons = counter.read_first_array_value().and_then(to_reasons);
        }

        // Un pánico en otro hilo envenena el mutex; el valor sigue siendo válido, así que se
        // recupera en vez de dejar de publicar muestras en silencio.
        *shared.lock().unwrap_or_else(PoisonError::into_inner) = sample;

        std::thread::sleep(REFRESH);
    }
}

fn to_celsius(kelvin: f64) -> Option<f64> {
    // El contador da décimas de kelvin; se redondea a dos decimales para no arrastrar el ruido
    // binario de la resta (24.850000000000023 en vez de 24.85).
    let celsius = ((kelvin - 273.15) * 100.0).round() / 100.0;
    (MIN_CELSIUS..=MAX_CELSIUS)
        .contains(&celsius)
        .then_some(celsius)
}

fn to_reasons(raw: f64) -> Option<u32> {
    let rounded = raw.round();
    if !(0.0..=f64::from(u32::MAX)).contains(&rounded) {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some(rounded as u32)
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

        // SAFETY: identificadores válidos y punteros a locales inicializadas. El nombre se pide
        // en inglés, la vía documentada para equipos con Windows en otro idioma.
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }

            if PdhAddEnglishCounterW(query, PCWSTR(wide.as_ptr()), 0, &mut counter) != 0 {
                let _ = PdhCloseQuery(query);
                return None;
            }

            let _ = PdhCollectQueryData(query);
        }

        Some(Self { query, counter })
    }

    /// Primera instancia del contador con comodín. Se pide primero el tamaño del buffer.
    fn read_first_array_value(&self) -> Option<f64> {
        // SAFETY: se consulta el tamaño antes de escribir y el buffer queda alineado a 8 bytes.
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }

            let mut size = 0u32;
            let mut items = 0u32;
            let status = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut items,
                None,
            );
            if status != PDH_MORE_DATA || size == 0 || items == 0 {
                return None;
            }

            let words = (size as usize).div_ceil(8);
            let mut buffer = vec![0u64; words];
            let status = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut items,
                Some(buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>()),
            );
            if status != 0 || items == 0 {
                return None;
            }

            let first = &*buffer.as_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if first.FmtValue.CStatus != 0 {
                return None;
            }

            Some(first.FmtValue.Anonymous.doubleValue.max(0.0))
        }
    }
}

impl Drop for Counter {
    fn drop(&mut self) {
        // SAFETY: se liberan los identificadores abiertos por `open`, una sola vez.
        unsafe {
            let _ = PdhRemoveCounter(self.counter);
            let _ = PdhCloseQuery(self.query);
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}
