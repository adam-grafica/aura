//! FFI para `powrprof.dll`: las tres funciones de overlay no proyectadas
//! por el crate `windows` 0.101.

/// GUID como estructura de 16 bytes, compatible con la de `windows::core::GUID`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OverlayGuid {
    /// Datos del GUID.
    pub data: [u8; 16],
}

// SAFETY: los punteros deben apuntar a OverlayGuid válidos durante la llamada.
#[link(name = "powrprof", kind = "raw-dylib")]
extern "system" {
    pub fn PowerSetActiveOverlayScheme(overlay_scheme: *const OverlayGuid) -> u32;

    pub fn PowerGetActualOverlayScheme(overlay_scheme: *mut OverlayGuid) -> u32;

    pub fn PowerGetEffectiveOverlayScheme(overlay_scheme: *mut OverlayGuid) -> u32;
}
