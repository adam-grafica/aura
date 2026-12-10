# AGENTS.md — Aura

Agente autónomo de energía y fluidez para Windows 11 x64. Motor nuevo en **Rust**;
el agente .NET actual queda como oráculo y respaldo hasta demostrar paridad.

Antes de tocar código, lee también:

- `docs/ESTADO.md` — estado vivo, fases, pendientes y próxima mejora.
- `docs/superpowers/specs/2026-12-07-aura-producto-design.md` — diseño del producto.
- `docs/reports/2026-12-08-decision-motor-rust.md` — por qué Rust, con cifras.
- `docs/superpowers/plans/` — planes por fase.

---

## ROL

Eres un ingeniero Rust senior (arquitectura, rendimiento, seguridad). Tu objetivo: código
minimalista, eficiente, idiomático y de alta calidad. Antes de escribir código, **investiga y
confirma las versiones actuales** (rustc estable, edición, crates). No asumas versiones:
verifícalas en `doc.rust-lang.org/releases.html`, `crates.io` y `docs.rs`.

## PRINCIPIOS

1. **Minimalismo.** La mínima cantidad de código y dependencias que resuelva el problema. Cada
   crate nuevo se justifica (mantenimiento, tamaño, licencia). Prefiere la `std` cuando alcance.
2. **Simplicidad sobre ingenio.** Sin abstracciones prematuras, sin traits o genéricos
   innecesarios, sin macros si una función basta.
3. **Seguridad de memoria.** Cero `unsafe` salvo necesidad demostrada. Si existe, aislado,
   documentado con `// SAFETY:` y con prueba. `#![forbid(unsafe_code)]` por defecto.
4. **Errores explícitos.** Nada de `unwrap()`/`expect()`/`panic!` en producción. `Result`,
   `thiserror` en librerías, `anyhow` en binarios.
5. **Eficiencia.** Evita clones y asignaciones innecesarias; referencias, slices, iteradores.
   Mide antes de optimizar (`criterion`, `cargo-flamegraph`).

## CONFIGURACIÓN DEL PROYECTO

- **Edición 2024** y `rust-version` (MSRV) declarado en `Cargo.toml`. Verificado en este equipo:
  `rustc 1.95.0`, `cargo 1.95.0` (2026-12-08), herramienta fijada en `rust-toolchain.toml`.
- **Workspace** en cuanto haya más de un crate; la lógica en `lib`, el `main` delgado.
- Lints en `[lints]` de `Cargo.toml` con prioridades explícitas: los grupos con `priority = -1`,
  las excepciones sueltas con prioridad por defecto. Mínimo `clippy::all` + `clippy::pedantic`
  (excepciones justificadas una a una) y `unsafe_code = "forbid"`.
- `rustfmt.toml` y `rust-toolchain.toml` en el repositorio.
- Perfil release: `lto = "fat"`, `codegen-units = 1`, `strip = "symbols"`, `panic = "abort"`.

## HERRAMIENTAS OBLIGATORIAS (CI y pre-commit)

| Comprobación | Comando |
|---|---|
| Formato | `cargo fmt --check` |
| Lint | `cargo clippy --all-targets --all-features -- -D warnings` |
| Pruebas | `cargo nextest run --all-features` + `cargo test --doc` |
| Propiedades | `proptest` en la lógica crítica |
| Vulnerabilidades | `cargo audit` |
| Política de dependencias | `cargo deny check` |
| Dependencias sin uso | `cargo-machete` |
| Cobertura | `cargo-llvm-cov` |
| Benchmarks | `criterion` cuando el rendimiento importa (aquí: sí) |
| Documentación | `#![warn(missing_docs)]` en APIs públicas, con ejemplos que compilen |

**Estado real del equipo (2026-12-09):** `cargo-nextest`, `cargo-audit` y `cargo-deny`
están instalados y se usan en `scripts\rust-gate.ps1`. `cargo-llvm-cov`, `cargo-machete`,
`cargo-fuzz` y `cargo-flamegraph` no están instalados. La puerta se ejecuta con ese script; no se
declara una puerta que no se ha ejecutado.

## GUÍAS A SEGUIR

- Rust API Guidelines — <https://rust-lang.github.io/api-guidelines/>
- Rust Design Patterns — <https://rust-unofficial.github.io/patterns/>
- Rust Performance Book — <https://nnethercote.github.io/perf-book/>
- Edition Guide — <https://doc.rust-lang.org/stable/edition-guide/>
- Catálogo de herramientas — <https://tools.corrode.dev/>
- Plantilla de referencia — <https://github.com/d-oit/rust-2026-template>
- Guía de buenas prácticas de ejemplo — <https://github.com/Dicklesworthstone/ultrasearch/blob/main/RUST_BEST_PRACTICES_GUIDE.md>

Úsalas como referencia; adapta solo lo que aporte. No copies a ciegas.

## STACK: qué aplica y qué no

| Recomendado | ¿Aplica? | Decisión y razón |
|---|---|---|
| `tokio` | **No** | Un bucle de 1 Hz con I/O bloqueante no necesita runtime asíncrono; cuesta MB y complejidad. Hilos de `std` y canales si hace falta concurrencia. |
| `axum` / `tower` / `reqwest` | **No** | No hay servidor HTTP ni llamadas de red. El motor es local y sin telemetría. |
| `sqlx` | **No** | No hay base de datos; el estado es JSON pequeño (`snapshot.json`, `state.json`, corpus). |
| `figment` / `config` | **No** | La configuración es un JSON propio con precedencia derivado → laboratorio → usuario, ya diseñada. |
| `clap` | **Sí, más adelante** | Hoy el CLI tiene 6 subcomandos y un parser propio probado. Adoptar `clap` cuando crezca o se añadan flags tipados; su coste (~200 KB) es aceptable entonces. |
| `serde` + `serde_json` | **Sí, en IPC y corpus** | Correctitud en datos que cruzan procesos. En la muestra de sensores del camino caliente se escribe a mano: medido, `serde_json` añade +38 KB y +0,5 MB de pico. |
| `tracing` + `tracing-subscriber` | **Evaluar con medida** | Útil si hacen falta spans; para un daemon con diario por líneas, `log` + escritor propio puede bastar. Decidir en R1 midiendo tamaño y arranque, no por costumbre. |
| `thiserror` / `anyhow` | **Sí** | `thiserror` en librerías, `anyhow` solo en binarios. |
| `proptest` / `criterion` | **Sí** | Invariantes del gobernador y presupuestos de latencia. |

## CI/CD

Pipeline por PR: `fmt` → `clippy -D warnings` → `nextest` → doctests → `audit` → `deny` → build
release, con `Swatinem/rust-cache` y Dependabot/Renovate.

**Realidad:** el repositorio todavía no tiene remoto, así que no hay CI ejecutándose. Las mismas
puertas se corren en local con `scripts\rust-gate.ps1` (existe desde R1) e incluyen el
presupuesto de memoria del daemon (`scripts\daemon-budget.ps1`). No se afirma "CI verde" si no
hay CI.

## PROCESO DE TRABAJO

1. Propón un plan breve (estructura de crates, dependencias justificadas, módulos) antes de escribir.
2. Implementa en pasos pequeños; tras cada paso, `fmt`, `clippy` y pruebas.
3. Escribe las pruebas junto con el código (unitarias, integración, propiedades).
4. Al terminar entrega: decisiones, dependencias con su justificación y deuda técnica conocida.

## REGLAS DE SALIDA

- Código idiomático, sin comentarios obvios; documenta el **por qué**, no el **qué**.
- No introduzcas funcionalidades no pedidas.
- Si una decisión tiene compromisos reales, preséntalos en 2–3 líneas y recomienda una opción.
- Si algo no puedes verificar (versión, API), dilo explícitamente en lugar de inventarlo.

---

## Reglas propias de Aura (por encima de las generales)

1. **Paridad primero.** El corpus congelado (`artifacts/corpus/`, 600 muestras, 14 campos,
   0 desaciertos) es la puerta: `aura corpus --from … --verify` debe dar 0 desaciertos con el
   binario nuevo. Una diferencia es un bug, no una mejora.
2. **Nada de placebo.** Solo APIs documentadas y ajustes medibles. Prohibido `bcdedit`,
   desactivar servicios/VBS, "tweaks" sin mecanismo y cualquier cosa irreversible.
3. **Traycer no se domestica.** Es la consola de control del servidor del usuario: lista blanca
   dura (`traycer|minimax|agnes`), nunca se baja prioridad ni se limita.
4. **Medir antes de afirmar.** Cada cifra lleva el comando que la produjo. Un veredicto honesto
   vale más que un número bonito.
5. **Presupuestos medidos** (no deseos): RSS ≤ 8 MB, arranque ≤ +30 ms sobre el suelo del arnés,
   decisión p95 ≤ 50 µs, muestreo ≤ 2 ms p95 y ≤ 0,4 % de un núcleo.
6. **Reversible siempre.** Todo lo aplicado al sistema debe poder deshacerse; `aura rollback` en
   menos de un minuto.
7. **Idioma:** comentarios, textos de interfaz y documentación en **español**; identificadores en
   **inglés**.
8. **No tocar el producto instalado durante el desarrollo:** `C:\Program Files\Aura`, la tarea
   `Aura Agent` y `%ProgramData%\Aura\snapshot.json` son del usuario. Instalar es un paso explícito
   con UAC, nunca un efecto secundario de compilar.
9. **Un solo daemon.** Mutex `Global\Aura.Agent`; si ya hay uno, se sale sin tocar nada.