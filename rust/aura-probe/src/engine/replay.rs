//! Replay de paridad: recalcular el corpus con el motor de Rust y comparar campo a
//! campo con lo que el oráculo .NET grabó. Si no hay desaciertos, la decisión se
//! demostró función pura de sensores + reloj, que es lo que una reescritura tiene
//! que reproducir.

use crate::corpus::{Corpus, FieldCompare, Mismatch, Replay, Sample, load};
use crate::engine::governor::Governor;

/// Pares campo/valor de la decisión grabada, en el orden de `Describe()`.
fn expected_fields(sample: &Sample) -> [(&'static str, String); 14] {
    sample.decision.describe()
}

/// Pares campo/valor de la decisión recalculada, en el mismo orden.
fn actual_fields(decision: &crate::engine::governor::Decision) -> [(&'static str, String); 14] {
    decision.describe()
}

/// Nombres de campo en el orden exacto de `Describe()`.
const FIELD_NAMES: [&str; 14] = [
    "mode",
    "profile",
    "desiredProfile",
    "fluidity",
    "brightnessTarget",
    "brightnessApplied",
    "brightnessManual",
    "ecoQosEnabled",
    "ecoQosUnderPressure",
    "boostWanted",
    "boostLevel",
    "hibernateRequested",
    "reason",
    "actuatorCalls",
];

/// Recalcula todo el corpus y lo compara campo a campo con lo grabado.
///
/// Devuelve el [`Replay`] con el primer desacierto, si existe. El `corpus` ya debe
/// haber sido leído y su `Config` es el de la cabecera incrustada.
#[must_use]
pub fn replay(corpus: &Corpus) -> Replay {
    let mut governor = Governor::new(corpus.config.clone());
    let mut compared: [u32; 14] = [0; 14];
    let mut mismatches: [u32; 14] = [0; 14];
    let mut total: u32 = 0;
    let mut first: Option<Mismatch> = None;

    for sample in &corpus.samples {
        let expected = expected_fields(sample);

        governor.set_mode(sample.input_mode);
        let snapshot = sample.sensors.to_snapshot();
        let calls_before = governor.actuator_calls().len();
        let decision = governor.tick(&snapshot, sample.at_ns);
        let _calls = governor
            .actuator_calls()
            .get(calls_before..)
            .unwrap_or(&[])
            .to_vec();

        let actual = actual_fields(&decision);

        for (i, name) in FIELD_NAMES.iter().enumerate() {
            let exp_value = &expected[i].1;
            let act_value = &actual[i].1;
            compared[i] += 1;
            if exp_value == act_value {
                continue;
            }
            mismatches[i] += 1;
            total += 1;
            if first.is_none() {
                first = Some(Mismatch {
                    index: sample.index,
                    field: name,
                    expected: exp_value.clone(),
                    actual: act_value.clone(),
                });
            }
        }
    }

    let fields = (0..14)
        .map(|i| FieldCompare {
            field: FIELD_NAMES[i],
            compared: compared[i],
            mismatches: mismatches[i],
        })
        .collect();

    Replay {
        samples: corpus.samples.len() as u32,
        fields,
        total_mismatches: total,
        first_mismatch: first,
    }
}

/// Lee un corpus desde su contenido y lo recalcula de una vez.
pub fn replay_text(text: &str) -> Result<Replay, String> {
    let corpus = load(text)?;
    Ok(replay(&corpus))
}

/// Corroboración rápida: lee un corpus y dice si el replay lo reproduce sin
/// desaciertos. Devuelve el [`Replay`] completo.
pub fn verify(corpus_text: &str) -> Result<Replay, String> {
    replay_text(corpus_text)
}
