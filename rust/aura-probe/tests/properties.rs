//! Propiedades de la lógica que decide con números. No prueban Windows: prueban que la
//! aritmética no puede salirse de rango, dar NaN ni inventar porcentajes imposibles.

use aura_probe::json::escape;
use aura_probe::sensors::cpu_usage::{CpuTimes, percent, process_share};
use proptest::prelude::*;

proptest! {
    #[test]
    fn cpu_percent_always_bounded(
        idle in 0u64..1_000_000_000,
        kernel in 0u64..1_000_000_000,
        user in 0u64..1_000_000_000,
        delta in 0u64..1_000_000_000,
    ) {
        let previous = CpuTimes { idle, kernel, user };
        let current = CpuTimes {
            idle: idle + delta,
            kernel: kernel + delta,
            user: user + delta,
        };

        let value = percent(previous, current);
        prop_assert!(value.is_finite());
        prop_assert!((0.0..=100.0).contains(&value));
    }

    #[test]
    fn cpu_percent_ignores_backwards_counters(
        idle in 1_000_000_000u64..2_000_000_000,
        kernel in 1_000_000_000u64..2_000_000_000,
        user in 1_000_000_000u64..2_000_000_000,
    ) {
        let previous = CpuTimes { idle, kernel, user };
        let current = CpuTimes { idle: idle / 2, kernel: kernel / 2, user: user / 2 };
        prop_assert!((percent(previous, current) - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn process_share_always_bounded(
        previous in 0u64..1_000_000_000,
        delta in 0u64..1_000_000_000,
        elapsed in 1u32..1000,
        cores in 1u32..64,
    ) {
        let value = process_share(previous, previous + delta, f64::from(elapsed), cores);
        prop_assert!(value.is_finite());
        prop_assert!((0.0..=100.0).contains(&value));
    }

    #[test]
    fn escaped_json_has_no_raw_controls(text in ".*") {
        let escaped = escape(&text);
        prop_assert!(escaped.chars().all(|c| c >= ' '));
    }

    #[test]
    fn every_quote_in_escaped_json_is_escaped(text in ".*") {
        let escaped = escape(&text);
        let bytes = escaped.as_bytes();
        for (index, byte) in bytes.iter().enumerate() {
            if *byte == b'"' {
                prop_assert!(index > 0);
                prop_assert_eq!(bytes[index - 1], b'\\');
            }
        }
    }
}
