//! Actuador real del daemon: aplica overlay y brillo con los módulos de R3 y
//! registra cada llamada para el diario y las pruebas.
//!
//! No contiene `unsafe`: toda la interacción con Win32 vive en los actuadores.

use crate::actuators::brightness::BrightnessActuator;
use crate::actuators::overlay::OverlayActuator;
use crate::engine::governor::{PowerActuator, PowerProfile, overlay_guids};

/// Actuador que escribe en el sistema y conserva el registro de llamadas.
#[derive(Debug)]
pub struct LiveActuator {
    overlay: OverlayActuator,
    brightness: BrightnessActuator,
    calls: Vec<String>,
    last_brightness: i32,
}

impl LiveActuator {
    /// Crea el actuador leyendo el brillo actual (si el panel lo expone).
    #[must_use]
    pub fn new() -> Self {
        Self {
            overlay: OverlayActuator,
            brightness: BrightnessActuator,
            calls: Vec::new(),
            last_brightness: BrightnessActuator.read().unwrap_or(50),
        }
    }

    /// GUID fijo del perfil, como `DryRunActuator`.
    fn guid_of(profile: PowerProfile) -> &'static str {
        match profile {
            PowerProfile::Performance => overlay_guids::PERFORMANCE,
            PowerProfile::Balanced => overlay_guids::BALANCED,
            PowerProfile::Eco => overlay_guids::ECO,
        }
    }
}

impl Default for LiveActuator {
    fn default() -> Self {
        Self::new()
    }
}

impl PowerActuator for LiveActuator {
    fn set_overlay(&mut self, profile: PowerProfile) {
        let guid = Self::guid_of(profile);
        match self.overlay.set_overlay(profile) {
            Ok(()) => self.calls.push(format!("overlay:{guid}")),
            Err(code) => self.calls.push(format!("overlay-error:{code}")),
        }
    }

    fn set_brightness(&mut self, percent: i32) {
        if self.brightness.set(percent) {
            self.last_brightness = percent;
            self.calls.push(format!("brightness:{percent}"));
        } else {
            self.calls.push(format!("brightness-error:{percent}"));
        }
    }

    fn actual_overlay(&self) -> Option<PowerProfile> {
        self.overlay.get_actual()
    }

    fn brightness(&self) -> i32 {
        self.last_brightness
    }

    fn calls(&self) -> &[String] {
        &self.calls
    }
}

#[cfg(test)]
mod tests {
    use super::LiveActuator;
    use crate::engine::governor::{PowerProfile, overlay_guids};

    #[test]
    fn maps_profiles_to_the_oracle_guids() {
        assert_eq!(
            LiveActuator::guid_of(PowerProfile::Performance),
            overlay_guids::PERFORMANCE
        );
        assert_eq!(
            LiveActuator::guid_of(PowerProfile::Balanced),
            overlay_guids::BALANCED
        );
        assert_eq!(LiveActuator::guid_of(PowerProfile::Eco), overlay_guids::ECO);
    }
}
