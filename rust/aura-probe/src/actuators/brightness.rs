//! Actuador de brillo del panel interno vía WMI, con paridad exacta con `BrightnessActuator`
//! del oráculo .NET.
//!
//! La vía es WMI (clases `WmiMonitorBrightnessLevel` y `WmiMonitorBrightnessMethods` del
//! espacio `ROOT\WMI`), no la API de configuración de monitor: los paneles eDP internos de
//! este equipo no implementan MCCS y la API devuelve FALSE. El oráculo usa la misma vía.
//!
//! No hay estado: cada llamada va directo al sistema. La lectura usa la caché de 5 s del
//! sensor de brillo (misma política que el oráculo); la escritura es inmediata con timeout
//! de 1 s.

use std::ffi::c_void;

use windows::Win32::System::Variant::{VARIANT, VT_I4, VariantClear};
use windows::Win32::System::Wmi::IWbemClassObject;

use crate::sensors::{brightness, wmi};

/// Timeout en segundos de la llamada `WmiSetBrightness`, como el oráculo.
const SET_TIMEOUT: i32 = 1;

/// Nombre de la clase WMI de métodos de brillo.
const BRIGHTNESS_METHODS: &str = "WmiMonitorBrightnessMethods";

/// Nombre del método WMI que fija el brillo.
const WMI_SET_BRIGHTNESS: &str = "WmiSetBrightness";

/// Actuador de brillo. Sin estado: las llamadas van directo a WMI.
#[derive(Clone, Copy, Debug, Default)]
pub struct BrightnessActuator;

impl BrightnessActuator {
    /// Lee el brillo actual del panel interno (0-100), o `None` si WMI no lo expone
    /// (monitor externo, `DisplayLink`, panel sin control WMI).
    ///
    /// Usa la caché de 5 s del sensor: la primera lectura abre la consulta WMI y las
    /// siguientes dentro de la ventana devuelven el valor en memoria.
    #[must_use]
    pub fn read(&self) -> Option<i32> {
        brightness::read().and_then(|v| i32::try_from(v).ok())
    }

    /// Intenta fijar el brillo al porcentaje dado (0-100).
    ///
    /// Devuelve `true` si se aplicó, `false` si el panel no soporta WMI o la llamada
    /// falló. No propaga errores: el actuador decide, el código llama y continúa.
    #[must_use]
    pub fn set(&self, percent: i32) -> bool {
        // Se clampa al rango 0-100 para no pasarle un valor inválido a WMI.
        let value = percent.clamp(0, 100);

        let Some(services) = wmi::Services::open(r"ROOT\WMI") else {
            return false;
        };
        let Some(instance) = services.first(&wmi::select("*", BRIGHTNESS_METHODS)) else {
            return false;
        };
        set_on_instance(&instance, value, SET_TIMEOUT)
    }
}

/// Llama a `WmiSetBrightness` en el objeto WMI y devuelve si se aplicó.
fn set_on_instance(instance: &IWbemClassObject, value: i32, timeout: i32) -> bool {
    // El oráculo llama a `WmiSetBrightness` con Timeout=1 y Brightness=value.
    //
    // La API `IWbemClassObject::InvokeMethod` no está proyectada por el crate
    // `windows` 0.101, así que se declara aquí como FFI sobre la vtable COM del
    // objeto.
    //
    // SAFETY: el objeto WMI es válido durante la llamada; el BSTR es la propia
    // matriz `Vec<u16>` (no se libera: WMI `InvokeMethod` no lo modifica); la
    // matriz de `VARIANT` se libera con `VariantClear` al salir del bloque.
    let mut name = wide(WMI_SET_BRIGHTNESS);
    let mut params = build_params(&[timeout, value]);

    // El índice 9 de la vtable de `IWbemClassObject` corresponde a
    // `InvokeMethod` según la jerarquía COM (`IUnknown` = 3 funciones, más 6
    // funciones de `IWbemClassObject` antes de `InvokeMethod`).
    //
    // SAFETY: `obj_ptr` es el puntero COM del objeto WMI; la vtable está en la
    // posición 0 del objeto y `InvokeMethod` está en el índice 9 de la vtable.
    // Los punteros son válidos durante la llamada. `name` es la propia matriz
    // `Vec<u16>` (BSTR válido, no se libera porque WMI no la modifica).
    // `params` se limpia al salir.
    unsafe {
        let obj_ptr = windows::core::Interface::as_raw(instance);
        let vtbl = *(obj_ptr as *const *const c_void);
        // SAFETY: la vtable de COM es un array de punteros a funciones
        // `extern "system"`. `std::mem::transmute` convierte el puntero a la
        // firma esperada.
        let fn_ptr: *const c_void = *(vtbl as *const *const c_void).add(9);
        let invoke_fn: unsafe extern "system" fn(
            *const c_void,
            u32,
            *mut u16,
            u32,
            *mut VARIANT,
            *mut VARIANT,
            *mut u32,
        ) -> windows::core::HRESULT = std::mem::transmute(fn_ptr);

        let result = invoke_fn(
            obj_ptr,
            0, // lFlags
            name.as_mut_ptr(),
            0, // lLocale
            params.as_mut_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );

        // SAFETY: cada `VARIANT` se limpia una sola vez al salir del bloque.
        for p in &mut params {
            let _ = VariantClear(p);
        }

        result.is_ok()
    }
}

/// Construye una matriz de `VARIANT` para los parámetros enteros del método.
fn build_params(values: &[i32]) -> Vec<VARIANT> {
    values
        .iter()
        .map(|v| {
            let mut variant = VARIANT::default();
            // La unión de `VARIANT` tiene `vt` como discriminante; se usa
            // `write` para asignar al campo correcto sin destruir el valor anterior.
            unsafe {
                let inner = &mut variant.Anonymous.Anonymous;
                inner.vt = VT_I4;
                *std::ptr::addr_of_mut!(inner.Anonymous.lVal) = *v;
            }
            variant
        })
        .collect()
}

/// Convierte una cadena UTF-8 a una matriz de UTF-16 con nul al final.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}
