//! Actuador de perfil de energía vía la API documentada de overlays de `powrprof.dll`.
//!
//! Paridad con `PowerOverlayActuator` del oráculo .NET: el mismo `PowerProfile` se traduce
//! al mismo GUID y las lecturas de overlay real/efectivo son las mismas. El estado no se
//! guarda: cada consulta va al sistema.
//!
//! Las funciones `PowerSetActiveOverlayScheme`, `PowerGetActualOverlayScheme` y
//! `PowerGetEffectiveOverlayScheme` no están proyectadas por el crate `windows` 0.101,
//! así que se declaran aquí directamente como FFI sobre `powrprof.dll`.

use windows::core::GUID;

use crate::engine::governor::{PowerProfile, overlay_guids};

// SAFETY: los símbolos están en powrprof.dll (Windows 10+).
// Los punteros deben apuntar a GUID válidos durante la llamada.
use windows_powrprof::{
    OverlayGuid, PowerGetActualOverlayScheme, PowerGetEffectiveOverlayScheme,
    PowerSetActiveOverlayScheme,
};

/// Convierte un `GUID` de `windows::core` a `OverlayGuid` de `windows-powrprof`.
///
/// Se compone byte a byte con el orden de campos del GUID de Windows: los tres
/// primeros campos en little-endian y los ocho últimos tal cual. Sin `unsafe` y sin
/// depender del diseño en memoria de dos tipos de crates distintos.
fn to_overlay_guid(guid: &GUID) -> OverlayGuid {
    let mut data = [0u8; 16];
    data[0..4].copy_from_slice(&guid.data1.to_le_bytes());
    data[4..6].copy_from_slice(&guid.data2.to_le_bytes());
    data[6..8].copy_from_slice(&guid.data3.to_le_bytes());
    data[8..16].copy_from_slice(&guid.data4);
    OverlayGuid { data }
}

/// Convierte un `OverlayGuid` de `windows-powrprof` a `GUID` de `windows::core`.
fn from_overlay_guid(og: &OverlayGuid) -> GUID {
    let d1 = u32::from_le_bytes([og.data[0], og.data[1], og.data[2], og.data[3]]);
    let d2 = u16::from_le_bytes([og.data[4], og.data[5]]);
    let d3 = u16::from_le_bytes([og.data[6], og.data[7]]);
    let mut d4 = [0u8; 8];
    d4.copy_from_slice(&og.data[8..16]);
    GUID::from_values(d1, d2, d3, d4)
}

/// Actuador de overlay. Sin estado: las llamadas van directo a `powrprof.dll`.
#[derive(Clone, Copy, Debug, Default)]
pub struct OverlayActuator;

impl OverlayActuator {
    /// Cambia el overlay de energía al perfil dado.
    ///
    /// `Ok(())` si se aplicó. `Err` con el código de `powrprof.dll` si falló (sin
    /// permisos, GUID no admitido, etc.). Mismo criterio que `Set` del oráculo.
    pub fn set_overlay(&self, profile: PowerProfile) -> Result<(), u32> {
        self.set_guid(&to_guid(profile))
    }

    /// Cambia el overlay de energía al GUID exacto, sin reducirlo a los tres perfiles
    /// conocidos. Es lo que usa la restauración del snapshot, como `SetGuid` del oráculo.
    pub fn set_guid(&self, guid: &GUID) -> Result<(), u32> {
        // SAFETY: el GUID es propio y válido durante la llamada; la función de `powrprof.dll`
        // no retiene la referencia.
        let og = to_overlay_guid(guid);
        let code = unsafe { PowerSetActiveOverlayScheme(&og) };
        if code == 0 { Ok(()) } else { Err(code) }
    }

    /// GUID exacto del overlay real del sistema, o `None` si no hay ninguno fijado.
    ///
    /// Es el valor que guarda el snapshot: un GUID desconocido también se puede restaurar.
    #[must_use]
    pub fn actual_guid(&self) -> Option<GUID> {
        read_actual()
    }

    /// Overlay de energía real del sistema, o `None` si no hay ninguno fijado o no es
    /// uno de los tres perfiles conocidos.
    #[must_use]
    pub fn get_actual(&self) -> Option<PowerProfile> {
        from_guid(read_actual())
    }

    /// Overlay de energía efectivo del sistema, o `None` si no hay ninguno fijado.
    #[must_use]
    pub fn get_effective(&self) -> Option<PowerProfile> {
        from_guid(read_effective())
    }
}

/// GUID del perfil de overlay tal como `OverlayGuids.For` del oráculo.
pub(crate) fn to_guid(profile: PowerProfile) -> GUID {
    match profile {
        PowerProfile::Performance => parse_guid(overlay_guids::PERFORMANCE),
        PowerProfile::Eco => parse_guid(overlay_guids::ECO),
        PowerProfile::Balanced => GUID::default(),
    }
}

/// Perfil desde el GUID del overlay, o `None` si no es una conocida.
fn from_guid(guid: Option<GUID>) -> Option<PowerProfile> {
    let guid = guid?;
    let balanced = GUID::default();
    let performance = parse_guid(overlay_guids::PERFORMANCE);
    let eco = parse_guid(overlay_guids::ECO);

    match guid {
        g if g == performance => Some(PowerProfile::Performance),
        g if g == eco => Some(PowerProfile::Eco),
        g if g == balanced => Some(PowerProfile::Balanced),
        _ => None,
    }
}

/// Parsea un GUID de cadena fija a constante. Los tres valores son constantes conocidas
/// del oráculo, así que el parseo no puede fallar en tiempo de ejecución; si lo hiciera,
/// se devuelve el GUID vacío para no hacer paniquear el actuador.
fn parse_guid(text: &str) -> GUID {
    let parts: Vec<&str> = text.split('-').collect();
    if parts.len() != 5 {
        return GUID::default();
    }

    let d1 = u32::from_str_radix(parts[0], 16).unwrap_or(0);
    let d2 = u16::from_str_radix(parts[1], 16).unwrap_or(0);
    let d3 = u16::from_str_radix(parts[2], 16).unwrap_or(0);
    let mut d4: [u8; 8] = [0; 8];
    // Los dos últimos grupos del GUID: parts[3] son 2 bytes y parts[4] los 6 restantes.
    for (i, byte) in d4.iter_mut().enumerate() {
        let (text, offset) = if i < 2 {
            (parts[3], i * 2)
        } else {
            (parts[4], (i - 2) * 2)
        };
        let hex = text.get(offset..offset + 2).unwrap_or("00");
        *byte = u8::from_str_radix(hex, 16).unwrap_or(0);
    }

    GUID::from_values(d1, d2, d3, d4)
}

/// Llama a `PowerGetActualOverlayScheme` y devuelve el GUID, o `None` si no hay overlay.
fn read_actual() -> Option<GUID> {
    let mut og = OverlayGuid::default();

    // SAFETY: el GUID es propio y la función no retiene la referencia.
    let code = unsafe { PowerGetActualOverlayScheme(&mut og) };
    (code == 0).then_some(from_overlay_guid(&og))
}

/// Llama a `PowerGetEffectiveOverlayScheme` y devuelve el GUID, o `None` si no hay overlay.
fn read_effective() -> Option<GUID> {
    let mut og = OverlayGuid::default();

    // SAFETY: el GUID es propio y la función no retiene la referencia.
    let code = unsafe { PowerGetEffectiveOverlayScheme(&mut og) };
    (code == 0).then_some(from_overlay_guid(&og))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balanced_is_null_guid() {
        assert_eq!(to_guid(PowerProfile::Balanced), GUID::default());
    }

    #[test]
    fn performance_and_eco_round_trip() {
        assert_eq!(
            from_guid(Some(to_guid(PowerProfile::Performance))),
            Some(PowerProfile::Performance)
        );
        assert_eq!(
            from_guid(Some(to_guid(PowerProfile::Eco))),
            Some(PowerProfile::Eco)
        );
        assert_eq!(
            from_guid(Some(to_guid(PowerProfile::Balanced))),
            Some(PowerProfile::Balanced)
        );
    }

    #[test]
    fn canonical_bytes_match_windows_layout() {
        let guid = to_guid(PowerProfile::Performance);
        let og = to_overlay_guid(&guid);
        assert_eq!(
            og.data,
            [
                0xb5, 0x74, 0xd5, 0xde, 0xa0, 0x45, 0x42, 0x4f, 0x87, 0x37, 0x46, 0x34, 0x5c, 0x09,
                0xc2, 0x38
            ]
        );
        assert_eq!(from_overlay_guid(&og), guid);
    }

    #[test]
    fn balanced_guid_maps_to_balanced() {
        assert_eq!(
            from_guid(Some(GUID::from_u128(0))),
            Some(PowerProfile::Balanced)
        );
    }
}
