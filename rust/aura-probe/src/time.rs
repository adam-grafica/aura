//! Reloj y formato ISO-8601 UTC sin dependencias externas.
//!
//! El oráculo escribe `DateTimeOffset` con siete decimales. Aquí se usa la misma
//! resolución (100 ns) y se marca la zona como UTC con `Z`, que `System.Text.Json`
//! acepta al leer. El formato es estable y no depende de la configuración regional.

#![forbid(unsafe_code)]

use std::time::{SystemTime, UNIX_EPOCH};

/// Nanosegundos desde la época Unix, saturados a `i128`.
#[must_use]
pub(crate) fn now_epoch_ns() -> i128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            let nanos = elapsed.as_nanos();
            if nanos > u128::from(u64::MAX) {
                i128::MAX
            } else {
                i128::try_from(nanos).unwrap_or(i128::MAX)
            }
        })
}

/// Formatea un instante en nanosegundos de época como ISO-8601 UTC con siete decimales.
#[must_use]
pub(crate) fn epoch_ns_to_iso8601(ns: i128) -> String {
    let seconds = ns.div_euclid(1_000_000_000);
    let nanos = ns.rem_euclid(1_000_000_000);
    let days = seconds.div_euclid(86_400);
    let second_of_day = seconds.rem_euclid(86_400);

    let (year, month, day) = civil_from_days(days);
    let hour = second_of_day / 3_600;
    let minute = (second_of_day % 3_600) / 60;
    let second = second_of_day % 60;
    // DateTimeOffset guarda 100 ns; se descarta lo que no cabe.
    let fraction = nanos / 100;

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{fraction:07}Z")
}

/// Formatea un `SystemTime` como ISO-8601 UTC.
#[must_use]
pub(crate) fn system_time_to_iso8601(time: SystemTime) -> String {
    let ns = time.duration_since(UNIX_EPOCH).map_or(0, |elapsed| {
        let nanos = elapsed.as_nanos();
        if nanos > u128::from(u64::MAX) {
            i128::MAX
        } else {
            i128::try_from(nanos).unwrap_or(i128::MAX)
        }
    });
    epoch_ns_to_iso8601(ns)
}

/// Días desde la época a año, mes y día del calendario civil (algoritmo de Hinnant).
fn civil_from_days(days: i128) -> (i128, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = u32::try_from(z - era * 146_097).unwrap_or(0);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = i128::from(year_of_era) + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    let year = if month <= 2 { year + 1 } else { year };
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::epoch_ns_to_iso8601;

    #[test]
    fn formats_the_unix_epoch() {
        assert_eq!(epoch_ns_to_iso8601(0), "1970-01-01T00:00:00.0000000Z");
    }

    #[test]
    fn formats_a_leap_day() {
        // 2000-02-29T00:00:00Z
        assert_eq!(
            epoch_ns_to_iso8601(951_782_400_000_000_000),
            "2000-02-29T00:00:00.0000000Z"
        );
    }

    #[test]
    fn keeps_100_nanosecond_resolution() {
        assert_eq!(
            epoch_ns_to_iso8601(1_234_567_890),
            "1970-01-01T00:00:01.2345678Z"
        );
    }
}
