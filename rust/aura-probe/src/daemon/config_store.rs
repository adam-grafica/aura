//! Configuracion del usuario: `config.json` junto a los datos del daemon.
//!
//! Mismo archivo y mismas claves camelCase que el oraculo .NET
//! (`StoragePaths.DataDirectory\config.json`). Si no existe o una clave
//! falta, se usa el valor por defecto del motor. Lo que no esta en el
//! contrato de sensores del Rust (`hibernateInStandby`, `HibernateAfter`,
//! processRules) lo ignora el gobernador y lo aplica el instalador en el
//! plan; ver docs/GUIA-WINDOWS.md.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use crate::corpus::{Config, bool_of, duration_ms, num_of, string_of};

/// Ruta del archivo de configuracion en el directorio de datos.
#[must_use]
pub fn config_path(data_dir: &Path) -> PathBuf {
    data_dir.join("config.json")
}

/// Carga la configuracion del usuario o los valores por defecto.
#[must_use]
pub fn load(data_dir: &Path) -> Config {
    let defaults = Config::default();
    match fs::read_to_string(config_path(data_dir)) {
        Ok(text) => parse_config(&text, defaults),
        Err(_) => defaults,
    }
}

/// Extrae los campos conocidos del texto JSON sobre los valores por defecto.
#[must_use]
pub fn parse_config(text: &str, defaults: Config) -> Config {
    let num_i = |key: &str, fallback: i32| num_of(text, key).map_or(fallback, |v| v.round() as i32);
    let num_f = |key: &str, fallback: f64| {
        num_of(text, key)
            .filter(|v| v.is_finite())
            .unwrap_or(fallback)
    };
    let dur = |key: &str, fallback: i128| duration_ms(text, key).unwrap_or(fallback);
    Config {
        ac_brightness: num_i("acBrightness", defaults.ac_brightness),
        dc_brightness: num_i("dcBrightness", defaults.dc_brightness),
        idle_dim_brightness: num_i("idleDimBrightness", defaults.idle_dim_brightness),
        idle_dim_after_ms: dur("idleDimAfter", defaults.idle_dim_after_ms),
        demand_enter_foreground_cpu_percent: num_i(
            "demandEnterForegroundCpuPercent",
            defaults.demand_enter_foreground_cpu_percent,
        ),
        demand_enter_total_cpu_percent: num_i(
            "demandEnterTotalCpuPercent",
            defaults.demand_enter_total_cpu_percent,
        ),
        demand_enter_after_ms: dur("demandEnterAfter", defaults.demand_enter_after_ms),
        demand_release_after_ms: dur("demandReleaseAfter", defaults.demand_release_after_ms),
        battery_eco_percent: num_i("batteryEcoPercent", defaults.battery_eco_percent),
        battery_critical_percent: num_i(
            "batteryCriticalPercent",
            defaults.battery_critical_percent,
        ),
        thermal_throttle_c: num_f("thermalThrottleC", defaults.thermal_throttle_c),
        thermal_recover_c: num_f("thermalRecoverC", defaults.thermal_recover_c),
        reconcile_every_ms: dur("reconcileEvery", defaults.reconcile_every_ms),
        drift_grace_ms: dur("driftGrace", defaults.drift_grace_ms),
        enable_eco_qos: bool_of(text, "enableEcoQos").unwrap_or(defaults.enable_eco_qos),
        foreground_boost: string_of(text, "foregroundBoost").unwrap_or(defaults.foreground_boost),
        pressure_elevated_queue_length: num_f(
            "pressureElevatedQueueLength",
            defaults.pressure_elevated_queue_length,
        ),
        pressure_critical_queue_length: num_f(
            "pressureCriticalQueueLength",
            defaults.pressure_critical_queue_length,
        ),
        pressure_elevated_dpc_percent: num_f(
            "pressureElevatedDpcPercent",
            defaults.pressure_elevated_dpc_percent,
        ),
        pressure_critical_dpc_percent: num_f(
            "pressureCriticalDpcPercent",
            defaults.pressure_critical_dpc_percent,
        ),
        pressure_enter_dwell_ms: dur("pressureEnterDwell", defaults.pressure_enter_dwell_ms),
        pressure_release_dwell_ms: dur("pressureReleaseDwell", defaults.pressure_release_dwell_ms),
        autonomous_work: bool_of(text, "autonomousWork").unwrap_or(defaults.autonomous_work),
        game_mode: bool_of(text, "gameMode").unwrap_or(defaults.game_mode),
        config_hash: defaults.config_hash,
    }
}

#[cfg(test)]
mod tests {
    use super::{load, parse_config};
    use crate::corpus::Config;

    #[test]
    fn autonomous_work_parses_and_defaults_false() {
        let on = parse_config(r#"{"autonomousWork":true}"#, Config::default());
        assert!(on.autonomous_work);
        let off = parse_config(r#"{"autonomousWork":false}"#, Config::default());
        assert!(!off.autonomous_work);
        let absent = parse_config(r#"{"dcBrightness":33}"#, Config::default());
        assert!(!absent.autonomous_work);
    }

    #[test]
    fn game_mode_parses_and_defaults_true() {
        let on = parse_config(r#"{"gameMode":true}"#, Config::default());
        assert!(on.game_mode);
        let off = parse_config(r#"{"gameMode":false}"#, Config::default());
        assert!(!off.game_mode);
        let absent = parse_config(r#"{"dcBrightness":33}"#, Config::default());
        assert!(absent.game_mode, "el modo juego viene encendido");
    }

    #[test]
    fn full_override_applies() {
        let text = r#"{"acBrightness":80,"dcBrightness":40,"batteryEcoPercent":30,"enableEcoQos":false,"foregroundBoost":"high","idleDimAfter":"00:03:00","thermalThrottleC":85.5}"#;
        let cfg = parse_config(text, Config::default());
        assert_eq!(cfg.ac_brightness, 80);
        assert_eq!(cfg.dc_brightness, 40);
        assert_eq!(cfg.battery_eco_percent, 30);
        assert!(!cfg.enable_eco_qos);
        assert_eq!(cfg.foreground_boost, "high");
        assert_eq!(cfg.idle_dim_after_ms, 180_000);
        assert!((cfg.thermal_throttle_c - 85.5).abs() < 1e-9);
    }

    #[test]
    fn partial_and_garbage_keep_defaults() {
        let cfg = parse_config(r#"{"dcBrightness":33}"#, Config::default());
        assert_eq!(cfg.dc_brightness, 33);
        assert_eq!(cfg.ac_brightness, Config::default().ac_brightness);
        let garbage = parse_config("esto no es json", Config::default());
        assert_eq!(garbage.ac_brightness, Config::default().ac_brightness);
        assert_eq!(garbage.battery_critical_percent, 5);
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = std::env::temp_dir().join("aura-config-test-inexistente");
        let cfg = load(&dir);
        assert_eq!(cfg.ac_brightness, Config::default().ac_brightness);
        assert_eq!(cfg.foreground_boost, "above");
    }
}
