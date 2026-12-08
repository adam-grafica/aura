//! Brillo del panel interno vía WMI (espacio `ROOT\WMI`, clase `WmiMonitorBrightness`).
//!
//! Medido en este Latitude 5400: la API de configuración de monitor (Dxva2) encuentra el panel
//! (`Generic PnP Monitor`) pero `GetMonitorBrightness` devuelve FALSE; los paneles eDP internos
//! no implementan MCCS. WMI es la vía documentada que sí funciona, y es la misma que usa el
//! oráculo .NET, así que el campo coincide exactamente.
//!
//! Una consulta cuesta milisegundos, así que el lector la cachea cinco segundos, igual que el
//! oráculo.

#![forbid(unsafe_code)]

use windows::core::w;

use crate::sensors::wmi;

/// Porcentaje de brillo del panel, o `None` si WMI no lo expone.
#[must_use]
pub fn read() -> Option<u32> {
    let services = wmi::Services::open(r"ROOT\WMI")?;
    let object = services.first(&wmi::select("CurrentBrightness", "WmiMonitorBrightness"))?;
    wmi::u32_field(&object, w!("CurrentBrightness"))
}
