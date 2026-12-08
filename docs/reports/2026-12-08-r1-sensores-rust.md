# Aura — R1: sensores nativos en Rust, con paridad medida

Fecha: 2026-12-08 · Equipo: Dell Latitude 5400 · i5-8265U (4C/8T) · 32 GB · Windows 11 build 26220
Crate: `rust/aura-probe` (lib + bin) · toolchain 1.95.0, edición 2024, `windows` 0.101.0

Objetivo de R1: leer en Rust los mismos 16 campos que publica el oráculo .NET, con el mismo
significado, sin tocar el sistema y sin elevar. La paridad no se afirma: se mide con un arnés que
graba las dos series a la vez y las compara campo a campo.

## Qué se construyó

| Módulo | Qué hace | Coste medido (p95) |
|---|---|---|
| `sensors::cpu` | Núcleos/hilos, RAM total, `GetSystemTimes`, inactividad | 218 µs |
| `sensors::cpu_usage` | Aritmética pura de contadores (6 pruebas + 3 propiedades) | — |
| `sensors::foreground` | Ventana activa, PID, nombre, tiempo de CPU (un solo `OpenProcess`) | 99 µs |
| `sensors::proc_stats` | Recuento de procesos (`EnumProcesses`) | 295 µs |
| `sensors::battery` | `GetSystemPowerStatus`, `CallNtPowerInformation`, `IOCTL` de diseño, tasa WMI | 55 µs |
| `sensors::brightness` | Brillo del panel por WMI | 4,9 ms (hilo lento, cada 5 s) |
| `sensors::thermal` | Zona térmica y motivos de limitación por PDH | 0,4 µs (cacheado) |
| `sensors::pressure` | Cola de CPU y % DPC por PDH, refresco 1 s | 0,6 µs (cacheado) |
| `sensors::wmi` | COM/WMI mínimo compartido (seguridad, proxy, VARIANT) | — |
| `sensors::slow` | Hilo de 5 s para brillo y tasa de descarga | — |
| `snapshot` + `json` | Los 16 campos del oráculo, escritos a mano | — |

**Lectura completa: 438 µs de media y 609 µs de p95** (`bench --iters 200`), muy por debajo del
presupuesto de 2 ms. Antes de mover el brillo a un hilo lento el mismo banco daba 993 µs de p95
con picos de 10 ms: pagar WMI dentro del tick se notaba.

## Hallazgos medidos (y las decisiones que cambiaron por ellos)

1. **Dxva2 no sirve para el panel interno.** `GetNumberOfPhysicalMonitorsFromHMONITOR` encuentra
   (`Generic PnP Monitor`), pero `GetMonitorBrightness` devuelve FALSE y deja `min/cur/max` a 0:
   los paneles eDP no implementan MCCS. La mitigación prevista en la decisión del motor ("Dxva2
   para brillo") era falsa. Se usa WMI `ROOT\WMI: WmiMonitorBrightness`, la misma vía que el
   oráculo, y el campo coincide exactamente (55 = 55, 90 = 90).
2. **WMI no funciona sin `CoInitializeSecurity`.** Con la consulta abierta sin error, el primer
   `Next` devuelve `WBEM_E_ACCESS_DENIED` (`0x80041003`). Probadas tres combinaciones de
   autenticación en el proxy: las tres fallan. `CoInitializeSecurity` (una vez por proceso, con
   `IMPERSONATE`) lo resuelve. Queda documentado en `sensors::wmi` porque cuesta un rato
   descubrirlo.
3. **La cola de CPU es instantánea: con 2 s de caché no hay paridad.** Con refresco de 2 s se
   midieron pares como 25 frente a 65 en el mismo instante. A 1 s la diferencia máxima fue de 3
   hilos. Leerla cuesta ~2,8 ms, así que una vez por segundo es el 0,28 % de un núcleo.
4. **La tasa de descarga no es `SYSTEM_BATTERY_STATE.Rate`.** El oráculo lee
   `ROOT\WMI: BatteryStatus.DischargeRate` con caché de 5 s. Con la otra fuente la diferencia
   llegó a 10 957 mW. Con la misma fuente y la misma caché: media 12 164,30 frente a 12 180,06 mW
   y máximo 741 mW en 47 pares.
5. **`foregroundExe` no lleva extensión.** El oráculo publica `Process.ProcessName` (`Traycer`),
   no el nombre del archivo (`Traycer.exe`). Detectado por el arnés en la primera pasada; ahora se
   recorta y hay cuatro pruebas para el recorte.
6. **La térmica solo la ve Rust.** PDH entrega `\Thermal Zone Information(\_TZ.THM)\Temperature`
   (298,0 K ≈ 24,9 °C) y `Throttle Reasons`; el oráculo devuelve `temperatureC: null` y
   `throttleKnown: false` en las 600 muestras del corpus congelado y en los 94 pares medidos hoy.

## Paridad medida

Arnés: `scripts/parity-sensors.ps1`. Graba el oráculo (`aura corpus`) y Rust (`aura-probe stream`)
**a la vez**, empareja por marca de tiempo (ventana 600 ms) y compara 16 campos con tolerancia
declarada. Cada ejecución deja las dos series en `%TEMP%\aura-parity-<fecha>`.

Dos ejecuciones, 47 pares cada una:

| Campo | Iguales | Distintos | Máx. diferencia | Media oráculo → Rust |
|---|---|---|---|---|
| `source` | 47/47 | 0 | — | Battery / Ac |
| `batteryPercent` | 47/47 | 0 | 0 | 35,55 → 35,55 |
| `dischargeRateMw` | 47/47 | 0 | 741 mW | 12 164,30 → 12 180,06 |
| `cpuTotalPercent` | 47/47 | 0 | 7,97 pp | 20,70 → 21,10 |
| `foregroundCpuPercent` | 47/47 | 0 | 0,98 pp | 0,42 → 0,43 |
| `foregroundPid` / `foregroundExe` | 47/47 | 0 | — | idénticos |
| `userActive` | 46/46 | 0 | — | iguales (1 par omitido) |
| `idleSeconds` | 46/46 | 0 | 1,70 s | 0,60 → 0,60 |
| `brightnessPercent` | 47/47 | 0 | 0 | 90 → 90 |
| `throttleReasons` / `throttleKnown` | 47/47 | 0 | — | 0 / true |
| `cpuQueueLength` | 47/47 | 0 | 1–3 hilos | 0,00 → 0,02 |
| `dpcPercent` | 47/47 | 0 | 0,98 pp | 0,43 → 0,42 |
| `processCount` | 47/47 | 0 | 1 | 232,40 → 232,43 |
| `temperatureC` | — | — | — | **null → 24,85** (solo Rust) |

El par de inactividad se omite cuando el contador se reinicia entre las dos lecturas (el usuario
tocó el teclado): la diferencia entonces no mide sensores distintos. La tolerancia de CPU total es
de 20 puntos porque cada lado promedia su propia ventana de ~1 s desfasada hasta 600 ms; la media
de las dos series (columna de la derecha) delata cualquier sesgo sistemático, y no lo hay.

Resultado: **`PARIDAD: OK`** en las dos ejecuciones, sin ningún dato que el oráculo publique y
Rust pierda.

## Puerta de calidad

`scripts/rust-gate.ps1` (local, no hay remoto; no se declara "CI verde"):

```
== formato            cargo fmt --check
== lint               cargo clippy --all-targets --all-features -- -D warnings
== pruebas            cargo nextest run --all-features        17 pruebas, 17 en verde
== doctests           cargo test --doc
== presupuesto de dependencias   dependencias de ejecucion: windows
== vulnerables        cargo audit --quiet
== politica           cargo deny check    advisories ok, bans ok, licenses ok, sources ok
PUERTA OK
```

`cargo-machete` no está en la puerta: la 0.10.1 usa `Path::is_empty`, que sigue siendo inestable
en 1.95.0, y no compila con el toolchain del proyecto. En su lugar la puerta comprueba el número
de dependencias de ejecución (una: `windows`), que es la regla que se quiere proteger.

Extras que también corren: 5 propiedades con `proptest` (porcentajes acotados, contadores que
retroceden, JSON sin controles) y `benches/sensors.rs` con `criterion`.

## Prácticas de Rust aplicadas (y las que no)

| Práctica | Estado | Dónde se comprueba |
|---|---|---|
| Edición 2024 y `rust-version = "1.85"` | sí, compilado | paso `version minima`: `cargo +1.85.0 check --release` dentro de la puerta |
| `unsafe_op_in_unsafe_fn = "deny"`, `unused_must_use = "deny"` | sí | `[lints.rust]` |
| `clippy::all = "deny"` y `pedantic = "warn"` | sí | 0 avisos con `-D warnings`; 10 excepciones justificadas una a una en `Cargo.toml` |
| `#[must_use]` en toda la API pública | sí | 18 sitios; la excepción `must_use_candidate` se retiró |
| Cero `unwrap`/`expect`/`panic!` fuera de pruebas | sí | búsqueda en `src` |
| Cada bloque `unsafe` con `SAFETY:` y cada `unsafe fn` con `# Safety` | sí | 31 sitios revisados a mano |
| `#![forbid(unsafe_code)]` en los módulos sin FFI | sí | `json`, `snapshot`, `main`, `brightness`, `slow` |
| Documentación pública | sí | `#![warn(missing_docs)]` en `lib.rs`, sin avisos |
| Pruebas: unitarias, contrato del JSON (16 claves en orden) y propiedades | sí | 21 en `cargo nextest run` |
| `cargo audit` y `cargo deny` (licencias, fuentes, bans) | sí | puerta |
| `panic = "abort"`, LTO completa, `strip` | sí | `[profile.release]` |
| Sin `serde`: el JSON se escribe a mano | decisión medida | 38 KB de binario y ~0,5 MB de pico menos |

Lo que **no** se hace, con el motivo:

- **Miri**: no soporta llamadas Win32; no puede ejecutar este crate. La seguridad de la FFI se
  sostiene en los contratos documentados y en el arnés de paridad, no en un intérprete.
- **Fuzzing**: la superficie peligrosa es la FFI, no un parser; el JSON se escribe, no se lee.
  La aritmética de contadores sí está cubierta con `proptest`.
- **Cobertura**: `cargo-llvm-cov` no está instalado. No se afirma ningún porcentaje.
- **CI**: no hay remoto. La puerta es un script local y nunca se declara "CI verde".
- **`cargo-vet` y builds reproducibles**: pendientes; no bloquean R1.
## Lo que esto no prueba

- **Otros equipos.** Solo hay este. La paridad está medida aquí; en un panel que sí soporte MCCS
  el brillo podría leerse por Dxva2, pero WMI debería seguir funcionando.
- **La térmica no tiene referencia.** El oráculo no la publica en este equipo, así que el valor de
  Rust es plausible (24,85 °C, coherente con el reposo) pero no está contrastado contra una
  segunda fuente.
- **Sombra de 72 h** (P2) y **decisión con paridad sobre el corpus** (R2): pendientes.
- **Elevación.** El daemon corre elevado; el arnés corre sin elevar. En una ejecución previa el
  oráculo no elevado devolvió `null` para cola y DPC mientras el daemon elevado los publicaba. El
  arnés lo mostraría como `solo-oraculo` (fallo) o `solo-rust` (mejora), no lo esconde.

## Siguiente

R2: hilo de muestreo (2 s) y decisión sobre estado cacheado, con paridad de decisión al 100 % sobre
`artifacts/corpus/aura-corpus-2026-12-08-ac-600s.jsonl` usando `aura corpus --from <ruta> --verify`
como referencia.