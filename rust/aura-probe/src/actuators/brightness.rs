//! Actuador de brillo del panel interno vía WMI, con paridad con `BrightnessActuator`
//! del oráculo .NET.
//!
//! La vía es WMI (clases `WmiMonitorBrightnessLevel` y `WmiMonitorBrightnessMethods` del
//! espacio `ROOT\WMI`), no la API de configuración de monitor: los paneles eDP internos de
//! este equipo no implementan MCCS y la API devuelve FALSE. El oráculo usa la misma vía.
//!
//! No hay estado: cada llamada va directo al sistema. La lectura usa la caché de 5 s del
//! sensor de brillo (misma política que el oráculo); la escritura es inmediata con timeout
//! de 1 s.
//!
//! La escritura se hace con `IWbemServices::ExecMethod` sobre la ruta de la instancia.
//! Los parámetros se construyen a partir de la firma del método (`GetMethod` +
//! `SpawnInstance` + `Put`). `Brightness` se envía como `VT_UI1`; `Timeout` se envía
//! como `VT_I4` porque el proveedor rechaza `VT_UI4` con `WBEM_E_TYPE_MISMATCH`
//! (0x80041005) aunque el metadato de la clase diga `UInt32`. El oráculo .NET asigna un
//! `int` y funciona. Llamar a un índice de la vtable a mano era un error: el índice 9 de
//! `IWbemClassObject` es `Next`, no `InvokeMethod`.

use windows::Win32::System::Variant::{VARIANT, VT_I4, VT_UI1, VariantClear};
use windows::Win32::System::Wmi::IWbemClassObject;
use windows::core::{PCWSTR, w};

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
        let Some(path) = wmi::string_field(&instance, w!("__PATH")) else {
            return false;
        };
        let Some(class) = services.object(BRIGHTNESS_METHODS) else {
            return false;
        };

        set_on_instance(&services, &class, &path, value, SET_TIMEOUT)
    }
}

/// Llama a `WmiSetBrightness` sobre la instancia y devuelve si se aplicó.
fn set_on_instance(
    services: &wmi::Services,
    class: &IWbemClassObject,
    path: &str,
    value: i32,
    timeout: i32,
) -> bool {
    let Ok(brightness) = u8::try_from(value) else {
        return false;
    };

    let mut in_signature: Option<IWbemClassObject> = None;
    let mut out_signature: Option<IWbemClassObject> = None;

    // SAFETY: `class` es un objeto de clase WMI válido; los punteros de salida
    // apuntan a locales que viven hasta el final de la función.
    let got_signature = unsafe {
        class.GetMethod(
            w!("WmiSetBrightness"),
            0,
            &mut in_signature as *mut Option<IWbemClassObject>,
            &mut out_signature as *mut Option<IWbemClassObject>,
        )
    };
    if got_signature.is_err() {
        return false;
    }
    let Some(in_signature) = in_signature else {
        return false;
    };

    // SAFETY: la firma de entrada es un objeto de clase válido y `SpawnInstance`
    // devuelve una instancia propia que se libera al salir de la función.
    let Ok(params) = (unsafe { in_signature.SpawnInstance(0) }) else {
        return false;
    };

    let mut timeout_variant = variant_i4(timeout);
    let mut brightness_variant = variant_ui1(brightness);
    let timeout_name = wide("Timeout");
    let brightness_name = wide("Brightness");

    // `cim_type = 0` conserva el tipo que ya declara la firma del método.
    let applied = put(&params, PCWSTR(timeout_name.as_ptr()), &timeout_variant, 0)
        && put(
            &params,
            PCWSTR(brightness_name.as_ptr()),
            &brightness_variant,
            0,
        )
        && services.exec_method(path, WMI_SET_BRIGHTNESS, &params);

    // SAFETY: cada VARIANT se limpia una sola vez y no se vuelve a usar.
    unsafe {
        let _ = VariantClear(&mut timeout_variant);
        let _ = VariantClear(&mut brightness_variant);
    }

    applied
}

/// Escribe un `VARIANT` en una propiedad de la instancia de parámetros.
fn put(object: &IWbemClassObject, name: PCWSTR, value: &VARIANT, cim_type: i32) -> bool {
    // SAFETY: `name` apunta a una cadena UTF-16 terminada en NUL y `value` es un
    // VARIANT válido; `Put` copia el valor en el objeto.
    unsafe { object.Put(name, 0, value, cim_type) }.is_ok()
}

/// `VARIANT` con el tipo CIM `sint32`, compatible con el `Timeout` del proveedor.
fn variant_i4(value: i32) -> VARIANT {
    let mut variant = VARIANT::default();
    // SAFETY: se fija el discriminante antes de escribir el miembro de la unión.
    unsafe {
        let inner = &mut variant.Anonymous.Anonymous;
        inner.vt = VT_I4;
        *std::ptr::addr_of_mut!(inner.Anonymous.lVal) = value;
    }
    variant
}

/// `VARIANT` con el tipo CIM `uint8`, el de `Brightness`.
fn variant_ui1(value: u8) -> VARIANT {
    let mut variant = VARIANT::default();
    // SAFETY: se fija el discriminante antes de escribir el miembro de la unión.
    unsafe {
        let inner = &mut variant.Anonymous.Anonymous;
        inner.vt = VT_UI1;
        *std::ptr::addr_of_mut!(inner.Anonymous.bVal) = value;
    }
    variant
}

/// Convierte una cadena UTF-8 a una matriz de UTF-16 con NUL al final.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::{variant_i4, variant_ui1};
    use windows::Win32::System::Variant::{VT_I4, VT_UI1};

    #[test]
    fn variants_use_the_types_the_provider_accepts() {
        let i4 = variant_i4(1);
        let ui1 = variant_ui1(90);

        // SAFETY: se lee el miembro que corresponde al discriminante que se acaba
        // de fijar en cada VARIANT.
        unsafe {
            assert_eq!(i4.Anonymous.Anonymous.vt, VT_I4);
            assert_eq!(i4.Anonymous.Anonymous.Anonymous.lVal, 1);
            assert_eq!(ui1.Anonymous.Anonymous.vt, VT_UI1);
            assert_eq!(ui1.Anonymous.Anonymous.Anonymous.bVal, 90);
        }
    }
}
