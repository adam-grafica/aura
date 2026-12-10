# R2 — Motor de decisión en Rust: informe de paridad

Fecha: 2026-12-08 · R2 cerrada para el **corpus**. El .NET sigue como oráculo vivo; el
cambio de testigo al daemon es R3–R5.

## Qué se construyó

- `rust/aura-probe/src/corpus.rs`: lector JSONL sin crates nuevos: cabecera, 25 claves de
  config, 16 campos de sensor y 14 de decisión, reloj ISO-8601 a nanosegundos de época.
- `rust/aura-probe/src/engine/governor.rs`: porte del Gobernador + FluidityGuard .NET sobre
  un reloj en `i128` ns; histéresis, dwells, demanda, brillo, EcoQoS, boost y hibernación.
- `rust/aura-probe/src/engine/sampler.rs`: hilo de muestreo a 2 s sobre la decisión en
  caché. Variable de condición (sin sondeo), primera muestra inmediata, reanclaje si un tick
  se pasa del plazo y parada instantánea.
- `rust/aura-probe/src/engine/replay.rs` + `replay --corpus [--json]`: recomputa el corpus y
  compara campo a campo contra la decisión grabada.
- `bench --decision`: mide el tick del gobernador sobre sensores reales fijos.
- `docs/superpowers/specs/2026-12-08-r2-contrato-decision.md`: 14 campos con semántica,
  orden de evaluación, dwells, histéresis, formatos exactos y 13 trampas.
- `scripts/r2-parity.ps1`: oráculo .NET contra motor Rust, campo a campo.
- `src/Aura.Core/Corpus/CorpusDeriver.cs` + `corpus --from <ruta> --derive ...`: genera un
  corpus derivado recalculando la decisión con el Gobernador real, cubriendo ramas que el
  corpus original (todo `Ac`) no alcanzó.

## Cifras

| Medida | Valor | Límite | Estado |
|---|---|---|---|
| Paridad AC (600 × 14) | **0 / 8.400** | 0 | ✅ |
| Paridad DC derivada (600 × 14) | **0 / 8.400** | 0 | ✅ |
| Paridad crítica, inactiva, térmica (3 × 600 × 14) | **0 / 25.200** | 0 | ✅ |
| Tick de decisión (100.000) | media **0,51 µs**, p95 **0,6 µs** | ≤ 50 µs | ✅ 1/83 |
| Muestreo completo (50) | media **736 µs**, p95 **1.296 ms** | ≤ 2 ms | ✅ 2/5 |
| Núcleo ocupado por muestreo | **0,037 %** de media, **0,065 %** p95 cada 2 s | ≤ 0,4 % | ✅ |
| Pruebas Rust / .NET | 44 / 182 | 0 fallos | ✅ |
| Brillo sin caché (justifica hilo lento de 5 s) | **8,9 ms** por lectura | — | medido |

Cinco corpus, 126.000 comparaciones de campo, 0 desaciertos. La mutación a mano de un
`profile` en el corpus produce 1 desacierto y salida 1: la comparación no es decorativa.

## Cobertura de ramas, no de línea

El corpus original es todo `Ac`: 600/600 `Performance`, `ecoQosEnabled` 0/600. Derivando a
batería y forzando lo que faltaba, cada rama quedó ejercitada con oráculo real:

| Corpus | Forzado | `profile` | `brightnessTarget` | `hibernate` |
|---|---|---|---|---|
| `dc-derivado` | batería | Eco 405 / Perf 195 | 55, null | false |
| `dc-critico` | batería 5 % | Eco | 55 | **true 600/600** |
| `dc-inactivo` | inactividad 200 s | Eco / Perf | **30** | false |
| `dc-termico` | 95 °C + bit 0x01 | **Balanced 594/600** | 55 | false |

El bit térmico es `0x01`, dentro de `ThermalMask = 0x09` (`Domain.cs:25`).

## Defectos encontrados en revisión

1. **Reconciliación 1000× antes de lo debido.** El intervalo se sumaba en ms sobre un reloj
   en ns. Prueba de regresión: **falla sin el arreglo, pasa con él**.
2. **Muestreo con sondeo de 50 ms.** Deriva, hasta 2 s de latencia de parada y requisito
   `&'static`. Reescrito con variable de condición y plazo exacto.

## Puertas

- `rust-gate.ps1`: **`PUERTA OK`** (fmt, clippy pedante `-D warnings`, nextest 44, doctests,
  MSRV 1.85, una sola dependencia de ejecución, cargo audit, cargo deny).
- `r2-parity.ps1`: **`PARIDAD R2: OK`** en los 5 corpus.
- P3 (RSS del daemon y arranque) no es medible hasta que R3/R4 unan muestreo, decisión y
  actuadores en un solo proceso.
- P2 (sombra 72 h) y P5 (reversión tras 3 fallos) requieren el daemon Rust: R3–R5.

## Reproducible desde un clon

El corpus congelado se versionó a propósito (excepción en `.gitignore`): es la única prueba
física de la medición. Los derivados se regeneran:

```powershell
Aura.Cli.exe corpus --from artifacts\corpus\aura-corpus-2026-12-08-ac-600s.jsonl `
  --derive battery --battery 5 --out artifacts\corpus\x.jsonl
aura-probe.exe replay --corpus x.jsonl      # 600 muestras, 0 desaciertos
pwsh -File scripts\r2-parity.ps1 -Corpus x.jsonl
```

SHA-256 (2026-12-08):

```
a5dee73b50123e7b3aefd595d3fd844fb984f7d8d32f28ad641ef2e178d842ae  ac-600s (congelado)
9f1e44468cf518208f245192329d1fceba9230563fdeefdcfd255b6b7f7f04a6  dc-derivado
0ec7f4ea61c402cd1a84e163ae1426f1a1d4331894c596896d9e56906e2a536e  dc-critico
73c35af92a2efb2f143542b93a9d461fe368105e528cd155a79e5ba71e3ac071  dc-inactivo
1012c1538547bcc529e521cbbc1a9d940648fc124eabf1a6352916f1403d8c1e  dc-termico
```

## Lo que no se demuestra aquí

- 72 h de sombra ni los fallos en 24 h del plan de reversión: requieren el daemon Rust.
- El segundo equipo no existe; todo se mide en este.
- RSS del proceso unido: R3/R4.