//! Consultas WMI mínimas, compartidas por los sensores que Windows solo publica por COM.
//!
//! Dos detalles aprendidos midiendo en este equipo y que no son obvios:
//!
//! - `CoInitializeSecurity` es de proceso y hay que llamarla aunque la consulta se abra sin
//!   error; sin ella el primer `Next` devuelve `WBEM_E_ACCESS_DENIED` (0x80041003).
//! - el proxy necesita nivel de suplantación `IMPERSONATE` para que el proveedor lea datos del
//!   panel o de la batería en nombre de este usuario.
//!
//! El coste medido de abrir una consulta es de decenas de milisegundos (la primera, más), así
//! que quien la use debe cachear el valor: aquí solo se ofrece la vía, no la política de caché.

use std::cell::Cell;
use std::sync::Once;

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    CoInitializeSecurity, CoSetProxyBlanket, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_AUTHN_LEVEL_DEFAULT, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::{
    VARIANT, VT_BOOL, VT_BSTR, VT_I2, VT_I4, VT_UI1, VT_UI4, VariantClear,
};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_FLAG_RETURN_WBEM_COMPLETE, WBEM_INFINITE,
};
use windows::core::{BSTR, GUID, IUnknown, Interface, PCWSTR};

/// CLSID del localizador WMI, confirmado en el registro de este equipo:
/// `HKCR\CLSID\{4590F811-1D3A-11D0-891F-00AA004B2E24}\InprocServer32` = `wbemprox.dll`.
const CLSID_WBEM_LOCATOR: GUID = GUID::from_u128(0x4590_F811_1D3A_11D0_891F_00AA_004B_2E24);

thread_local! {
    static COM_READY: Cell<bool> = const { Cell::new(false) };
}

/// `CoInitializeSecurity` es del proceso: se llama una sola vez en toda la vida del proceso.
static SECURITY: Once = Once::new();

/// Conexión a un espacio de nombres WMI. Se libera al salir del ámbito.
pub struct Services {
    inner: IWbemServices,
}

impl Services {
    /// Abre el espacio de nombres (por ejemplo `ROOT\WMI`) y fija el proxy seguro.
    #[must_use]
    pub fn open(namespace: &str) -> Option<Self> {
        ensure_com()?;

        // SAFETY: cada interfaz se libera al salir del ámbito, los BSTR son propios y el proxy
        // se configura antes de usarlo.
        unsafe {
            let locator: IWbemLocator =
                CoCreateInstance(&CLSID_WBEM_LOCATOR, None, CLSCTX_INPROC_SERVER).ok()?;

            let inner = locator
                .ConnectServer(
                    &BSTR::from(namespace),
                    &BSTR::new(),
                    &BSTR::new(),
                    &BSTR::new(),
                    0,
                    &BSTR::new(),
                    None,
                )
                .ok()?;

            let proxy: IUnknown = inner.cast().ok()?;
            CoSetProxyBlanket(
                &proxy,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )
            .ok()?;

            Some(Self { inner })
        }
    }

    /// Primer objeto que devuelve la consulta WQL, o `None` si no hay filas.
    #[must_use]
    pub fn first(&self, query: &str) -> Option<IWbemClassObject> {
        // SAFETY: la enumeración se libera al salir y solo se toma una fila.
        unsafe {
            let enumerator = self
                .inner
                .ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from(query),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .ok()?;

            let mut objects: [Option<IWbemClassObject>; 1] = [None];
            let mut returned = 0u32;
            if enumerator
                .Next(WBEM_INFINITE, &mut objects, &mut returned)
                .is_err()
                || returned == 0
            {
                return None;
            }

            objects[0].take()
        }
    }

    /// Obtiene un objeto por ruta (una clase o una instancia), o `None` si no existe.
    #[must_use]
    pub fn object(&self, path: &str) -> Option<IWbemClassObject> {
        let mut object: Option<IWbemClassObject> = None;

        // SAFETY: `object` recibe el puntero de salida; la interfaz se libera al salir.
        unsafe {
            self.inner
                .GetObject(
                    &BSTR::from(path),
                    WBEM_FLAG_RETURN_WBEM_COMPLETE,
                    None,
                    Some(&mut object as *mut Option<IWbemClassObject>),
                    None,
                )
                .ok()?;
        }

        object
    }

    /// Ejecuta un método de instancia con los parámetros ya construidos.
    #[must_use]
    pub fn exec_method(&self, path: &str, method: &str, params: &IWbemClassObject) -> bool {
        // SAFETY: la ruta y el método son BSTR propios; `params` es un objeto de
        // entrada válido y el resultado no se necesita.
        unsafe {
            self.inner
                .ExecMethod(
                    &BSTR::from(path),
                    &BSTR::from(method),
                    WBEM_FLAG_RETURN_WBEM_COMPLETE,
                    None,
                    params,
                    None,
                    None,
                )
                .is_ok()
        }
    }
}

/// Inicializa COM una vez por hilo y la política de seguridad una vez por proceso.
/// `S_FALSE` (ya inicializado) también es un resultado válido.
fn ensure_com() -> Option<()> {
    COM_READY.with(|ready| {
        if ready.get() {
            return Some(());
        }

        // SAFETY: CoInitializeEx es por hilo e idempotente; el hilo vive hasta el fin del proceso
        // y no se llama a CoUninitialize a propósito para no desmontar COM entre muestras.
        if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
            return None;
        }

        // SAFETY: los parámetros opcionales van nulos; IMPERSONATE es el nivel que necesita el
        // proveedor para actuar en nombre de este usuario. Si otro componente ya fijó la
        // política del proceso, RPC_E_TOO_LATE se ignora.
        SECURITY.call_once(|| unsafe {
            let _ = CoInitializeSecurity(
                None,
                -1,
                None,
                None,
                RPC_C_AUTHN_LEVEL_DEFAULT,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
                None,
            );
        });

        ready.set(true);
        Some(())
    })
}

/// Lee una propiedad entera de un objeto WMI, comprobando el tipo de la VARIANT.
#[must_use]
pub fn u32_field(object: &IWbemClassObject, name: PCWSTR) -> Option<u32> {
    with_field(object, name, |value| {
        // SAFETY: el miembro de la unión se elige según `vt`, que es el discriminante real.
        unsafe {
            let inner = &value.Anonymous.Anonymous;
            match inner.vt {
                VT_UI1 => Some(u32::from(inner.Anonymous.bVal)),
                VT_UI4 => Some(inner.Anonymous.ulVal),
                VT_I4 => u32::try_from(inner.Anonymous.lVal).ok(),
                VT_I2 => u32::try_from(inner.Anonymous.iVal).ok(),
                _ => None,
            }
        }
    })
}

/// Lee una propiedad de texto (`VT_BSTR`) de un objeto WMI.
#[must_use]
pub fn string_field(object: &IWbemClassObject, name: PCWSTR) -> Option<String> {
    with_field(object, name, |value| {
        // SAFETY: `vt` decide qué miembro de la unión es válido.
        unsafe {
            let inner = &value.Anonymous.Anonymous;
            if inner.vt == VT_BSTR {
                Some(String::from_utf16_lossy(&inner.Anonymous.bstrVal))
            } else {
                None
            }
        }
    })
}

/// Lee una propiedad booleana (`VT_BOOL`: distinto de cero es verdadero).
#[must_use]
pub fn bool_field(object: &IWbemClassObject, name: PCWSTR) -> Option<bool> {
    with_field(object, name, |value| {
        // SAFETY: `vt` decide qué miembro de la unión es válido.
        unsafe {
            let inner = &value.Anonymous.Anonymous;
            match inner.vt {
                VT_BOOL => Some(inner.Anonymous.boolVal.as_bool()),
                _ => None,
            }
        }
    })
}

/// Pide una propiedad, la pasa al lector y siempre limpia la VARIANT.
fn with_field<T>(
    object: &IWbemClassObject,
    name: PCWSTR,
    read: impl FnOnce(&VARIANT) -> Option<T>,
) -> Option<T> {
    let mut value = VARIANT::default();

    // SAFETY: el objeto es válido durante la llamada y `value` se limpia con VariantClear.
    let got = unsafe { object.Get(name, 0, &mut value, None, None) }.is_ok();
    let result = if got { read(&value) } else { None };

    // SAFETY: `value` se inicializó con Default y no se vuelve a usar.
    unsafe {
        let _ = VariantClear(&mut value);
    }

    result
}

/// Ayuda para construir la cadena de consulta sin `format!` disperso.
#[must_use]
pub fn select(fields: &str, class: &str) -> String {
    let mut query = String::with_capacity(fields.len() + class.len() + 8);
    query.push_str("SELECT ");
    query.push_str(fields);
    query.push_str(" FROM ");
    query.push_str(class);
    query
}

#[cfg(test)]
mod tests {
    use super::select;

    #[test]
    fn builds_a_wql_query() {
        assert_eq!(
            select("CurrentBrightness", "WmiMonitorBrightness"),
            "SELECT CurrentBrightness FROM WmiMonitorBrightness"
        );
    }
}
