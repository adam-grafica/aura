# Aura — Estado del proyecto

> Documento vivo · Última actualización: **2026-12-09**
>
> Responde tres preguntas: qué se construyó, qué falta y qué conviene hacer después.
> La evidencia está en `docs/reports/`; el diseño de producto, en
> `docs/superpowers/specs/2026-12-07-aura-producto-design.md`; la hoja de ruta Rust, en
> `docs/reports/2026-12-08-migracion-total-rust.md`.

## 1. Resumen ejecutivo

Aura existe hoy en **dos pistas que no deben confundirse**:

| Pista | Qué es | Estado |
|---|---|---|
| **Producto instalable** | Aura 0.0.1: .NET 8 + WPF, ZIP portable, tarea al logon, rollback | **Instalado y en uso en este equipo**. Es lo que un usuario puede ejecutar hoy. |
| **Motor Rust** | Sensores, decisión, actuadores, daemon, CLI y, después, panel e instalador nativos | **R1–R4 implementadas y verificadas**. R4 probada en dry-run; la puerta formal sigue pendiente. Todavía no sustituye al producto. |

El objetivo final es **100 % Rust** (R8): sin runtime .NET, sin WPF, sin WebView2, con un ZIP
≤ 15 MB y un daemon con RSS ≤ 8 MB. La migración no se declara terminada hasta R8 verificado
en una máquina sin .NET.

Lo ya demostrado:

- Paridad de decisión: **126.000 comparaciones, 0 desaciertos**.
- Decisión y muestreo muy por debajo de presupuesto: **0,51 µs** de tick y **736 µs** de
  muestreo medio.
- Actuadores reales verificados: overlay, brillo, boost y modo remoto.
- Daemon nativo con pipe v1, mutex, latido, diario y snapshot de solo lectura.
- **99 pruebas Rust** y `PUERTA OK`.

Lo que falta:

- Puerta formal de R4: panel WPF contra el daemon Rust, reinicio real y reversión destructiva.
- R5: sombra de 72 h con ambos motores.
- R6: panel Rust.
- R7: instalador Rust y paquete final.
- R8: retirar .NET.
- F2: detección de hardware y auto-afinación sin LLM.
- F3/F4: primera ejecución, donación, soak y publicación.

**Decisión vigente:** no se toca el producto instalado (`C:\Program Files\Aura`, tarea
`Aura Agent`, `%ProgramData%\Aura\snapshot.json`) fuera de una ventana coordinada. El .NET
sigue siendo el oráculo hasta que R5 lo autorice.

## 2. Qué es Aura

Agente autónomo de energía y fluidez para Windows 11 x64. Gobierna el plan y el overlay de
energía, el brillo y la prioridad del primer plano según la fuente de alimentación, la batería,
la carga de CPU, la app activa y la inactividad. Todo es reversible; no hay telemetría; solo se
usan APIs documentadas.

| Objetivo de producto | Estado |
|---|---|
| Instalable en Windows 11 x64 | Producto .NET 0.0.1 instalado; motor Rust R4 implementado |
| Gratuito con donación opcional | Licencia MIT; botón/enlace de donación pendiente (F3) |
| Motor 100 % Rust | R1–R4 hechas; faltan R5–R8 |
| Auto-afinación sin LLM | Pendiente (F2); hoy el gobernador usa `Config::default` |
| Sin telemetría y reversible | Sí en el producto actual; la regla se mantiene en Rust |
| Traycer nunca se domestica | Lista blanca dura, también en Rust |

La clave de OpenAI queda para la versión 1.1, opcional, apagada por defecto y leyendo solo
informes exportados. No hay LLM en el motor 1.0.

## 3. Lo que ya está hecho

### 3.1 Producto .NET 0.0.1 (instalado)

| Fase | Contenido | Evidencia |
|---|---|---|
| v0 | Dominio, sensores, gobernador, actuadores, snapshot, CLI, daemon, benchmarks, instalación y rollback | `docs/reports/2026-12-02-v0-report.md`: 51 pruebas; −2,65 W y +18,8 % de autonomía en uso ligero |
| W2 fluidez | Domesticación del fondo con histéresis; EcoQoS ampliado bajo presión | p95 de latencia 27–35 ms → **7 ms** bajo carga; tirones 8–19 % → 0,04 % (`2026-12-05-w2-fluidity.md`) |
| W3 latencia AC | Boost `AboveNormal` al primer plano en corriente alterna | p95 18,7–20 ms → **2,1 ms**; +89 % (`2026-12-05-w3-ac-latency.md`) |
| W4 panel | Panel WPF, bandeja, pipe v1, proyección de autonomía | 150 pruebas en ese momento; oculto **0,25 % CPU**, 45 MB privados (`2026-12-05-w4-panel.md`) |
| F0 fiabilidad | Latido, vigilante, `ensure`, tarea de vigilancia, rotación de diario | `2026-12-07-aura-0.0.1-f0-f1.md`; cerrado 2026-12-08 |
| Distribución | ZIP portable, scripts install/uninstall/publish, README, MIT | `artifacts/dist/Aura-0.0.1-win-x64.zip`: **94,4 MB** |

Estado del producto instalado en este equipo (solo lectura, 2026-12-09): procesos `Aura`
PID 7708 y `Aura.App` PID 9676; tarea `Aura Agent` en `Running`; `C:\Program Files\Aura`
presente. No se detuvo ni se modificó.

### 3.2 Motor Rust (R1–R4)

| Fase | Contenido | Estado | Evidencia |
|---|---|---|---|
| **R1** sensores | CPU, RAM, batería, primer plano, presión PDH, térmica, brillo, procesos | **Cerrada** | Lectura completa 438 µs media / 609 µs p95; brillo 4,9 ms en hilo lento (`2026-12-08-r1-sensores-rust.md`) |
| **R2** decisión | Gobernador sobre estado cacheado, sampler de 2 s, fluidez, modos | **Cerrada** | 5 corpus × 600 muestras × 14 campos = **126.000 comparaciones, 0 desaciertos**; decisión 0,51 µs media / 0,6 µs p95; muestreo 736 µs / 1,296 ms p95; **0,037 %** de un núcleo (`2026-12-08-r2-decision-rust.md`) |
| **R3** actuadores | Overlay por GUID, brillo WMI, EcoQoS, boost, modo remoto, snapshot | **Cerrada salvo reversión destructiva** | Brillo 90 → `set(90)` → 90; boost `0x0020` → `0x8000` → `0x0020`; remoto `systemRequired`/`displayRequired`; snapshot con GUID crudo (`2026-12-09-r3-actuadores-rust.md`) |
| **R4** daemon | Pipe v1 (22 campos), mutex, latido, diario, snapshot de solo lectura, `remote.json`, CLI `daemon` y `remote --persist` | **Implementada; puerta formal pendiente** | `PUERTA OK`, **99 pruebas**, clippy `-D warnings`, doctests, MSRV 1.85, audit/deny; smokes de pipe, snapshot y guardas 2/3 (`2026-12-09-r4-daemon-rust.md`) |

Detalle de R4 ya probado:

- `status` y `mode` por pipe; el cambio de modo se refleja en la respuesta; `state.json` se
  escribe cada segundo.
- Instancia única: la segunda instancia sale con **código 2** y el texto del oráculo.
- `--apply` sin elevación: **código 3** y el texto del oráculo.
- Snapshot real copiado a un directorio temporal: plan `3f145968…` cargado; el original no se
  tocó.
- `remote --persist` / `--off`: `remote.json` escrito y borrado; la solicitud de energía se
  libera al morir el proceso.

### 3.3 Documentación y puertas

- `scripts\rust-gate.ps1`: formato, clippy, nextest, doctests, MSRV, presupuesto de
  dependencias, `cargo audit` y `cargo deny`. Última ejecución: **`PUERTA OK`**, 99 pruebas.
- Informes por fase en `docs/reports/`; corpus congelado en `artifacts/corpus/` (5 archivos de
  600 muestras).
- `LICENSE` MIT y `scripts\publish-portable.ps1`.
- Este documento es el mapa vivo; los informes son la evidencia con fecha.

## 4. Evidencia acumulada

| Métrica | Valor | Fuente |
|---|---|---|
| Paridad de decisión | 126.000 comparaciones, 0 desaciertos | R2 |
| Tick de decisión | 0,51 µs media / 0,6 µs p95 (presupuesto 50 µs) | R2 |
| Muestreo completo | 736 µs media / 1,296 ms p95 (presupuesto 2 ms) | R2 |
| Núcleo ocupado por muestreo | 0,037 % media / 0,065 % p95 (presupuesto 0,4 %) | R2 |
| Lectura R1 completa | 438 µs media / 609 µs p95 | R1 |
| Latencia W3 en AC | p95 2,1 ms con `AboveNormal` vs 18,7–20 ms normal | W3 |
| Latencia W2 bajo carga | p95 7 ms vs 27–35 ms libre | W2 |
| Autonomía v0 | −2,65 W y +18,8 % en uso ligero | v0 |
| Panel WPF oculto | 0,25 % CPU; 45 MB privados | W4 |
| Daemon Rust en reposo (release, dry-run, 40 s) | **18,35 MB working set**, **8,36 MB privados**, 263 handles, 12 hilos; CPU < 0,1 % de un núcleo (resolución 10 s) | medición 2026-12-09 |
| Pruebas Rust | **99** | `rust-gate.ps1` |
| Pruebas .NET | **182** (última medición registrada; no reejecutadas hoy: falta SDK 8) | R3 |
| ZIP actual | 94,4 MB (96.663 KB) | `artifacts/dist/` |
| Binario Rust release | 297 KB | `target/release/aura-probe.exe` |
| Objetivo de paquete | ≤ 15 MB con daemon y panel | R7 |

El working set incluye páginas compartidas de DLLs; la memoria privada es la exclusiva del
proceso. El presupuesto P3 del proyecto está definido como **working set ≤ 8 MB** en
`2026-12-08-rust-probe.md`. El daemon actual incumple ese presupuesto; ver §10.

## 5. Estado por componente

| Componente | Hoy | Destino | Estado |
|---|---|---|---|
| Sensores | Rust R1 | Rust | ✅ |
| Decisión | Rust R2 | Rust | ✅ |
| Actuadores | Rust R3 | Rust | ✅ salvo reversión destructiva |
| Daemon / IPC | Rust R4 (pipe v1, mutex, latido, diario, remoto) | Rust | ✅ implementado; falta panel WPF y reinicio real |
| Snapshot | Lectura y cuarentena en Rust; captura/restauración en .NET | Rust | ⏳ captura/restauración viva en R5 |
| CLI | .NET `Aura.exe`; Rust `aura-probe daemon/remote` | Rust `aura` | ⏳ falta CLI completa Rust |
| Panel | WPF (.NET) | Rust R6 | ⏳ prototipo medido pendiente |
| Instalador | .NET + ZIP | Rust R7 | ⏳ |
| Arranque / tarea | .NET (tarea `Aura Agent` + watchdog) | Rust | ⏳ COM del Programador de tareas en R7 |
| Detección de hardware y perfiles | Solo metadatos de corpus; el gobernador usa `Config::default` | Derivar umbrales por hardware | ⏳ F1/F2 |
| Auto-afinación (AuraLab) | No implementada | A/B medido y reversible | ⏳ F2 |
| Primer arranque / donación | Parcial (README, ZIP) | F3 | ⏳ |
| Firma / CI | Sin firma; sin remoto | Firma + CI | ⏳ |

## 6. Qué falta

### 6.1 Puerta formal de R4 (ventana coordinada)

R4 está implementada, pero la puerta de la hoja de ruta exige:

1. El **panel WPF actual** funciona contra el daemon Rust sin cambios.
2. **Reinicio real** probado: matar el daemon, la tarea lo levanta, estado consistente.
3. Ruta `--apply` real con boost sobre el primer plano.
4. `capture → cambiar → restore` con respaldo previo del snapshot.

No se puede hacer mientras el producto instalado está activo. Requiere detener la tarea,
respaldar `snapshot.json` y restaurar después.

### 6.2 R5 — sombra de 72 h

- Ambos motores en paralelo: el .NET gobierna, el Rust solo decide (dry-run).
- Cero divergencias de decisión en 72 h; si hay 3 fallos en 24 h, se revierte solo.
- Requiere una traza de decisión exportable por ambos lados y un supervisor que compare.
- El .NET no se retira hasta pasar esta puerta.

### 6.3 R6 — panel Rust

- Prototipo de 3 pantallas (estado, batería/consumo, fluidez) con egui/eframe vs Win32 nativo
  vs Slint.
- Puerta: RSS ≤ 40 MB, arranque ≤ 300 ms, bandeja, DPI, teclado y accesibilidad básica.
- Tauri descartado por WebView2; WPF es lo que se retira.

### 6.4 R7 — instalador Rust y paquete final

- `aura install`/`uninstall` nativo, tarea al logon por COM, ZIP ≤ 15 MB.
- Instalar, reiniciar y desinstalar en una **VM limpia** sin dejar rastro.
- Firma de código (coste estimado 300–400 €/año) y CI.

### 6.5 R8 — retirar .NET

- Mover `src/`, `tests/` y artefactos .NET a `legacy/`.
- Verificar el producto en una máquina sin .NET instalado.

### 6.6 Producto (F2–F4)

- **F2 auto-afinación:** detección de hardware, umbrales derivados, presupuesto de energía,
  A/B y adopción; sin LLM.
- **F3 primera ejecución:** panel en Inicio, donación, README con cifras reales, ZIP < 160 MB
  (objetivo interno ≤ 15 MB).
- **F4 soak:** 72 h, 2–3 equipos, informe final y publicación.

### 6.7 Deuda transversal

- Reversión destructiva y hibernación con opt-in.
- EcoQoS coordinado en el daemon Rust (R4 lo difiere).
- Presupuesto de memoria P3: 18,35 MB de working set frente a 8 MB.
- Vatios de W2 sin medir; soak térmico W3 pendiente; cuelgue de 47 h sin reproducir.
- Segundo equipo, CI/remoto, firma y SDK .NET 8 en el entorno de desarrollo.

## 7. Riesgos y bloqueos

1. **Producto instalado activo.** Cualquier prueba real de aplicación o reversión choca con el
   daemon .NET y el snapshot del usuario. Mitigación: ventana coordinada con respaldo.
2. **Sin elevación en la sesión actual.** `--apply`, boost real y `powercfg /requests` no se
   pueden verificar aquí.
3. **Sin SDK .NET 8.** Solo hay runtimes; las 182 pruebas del oráculo no se pueden reejecutar
   sin instalar el SDK 8.0.0. El producto instalado sigue funcionando.
4. **Presupuesto de memoria P3 incumplido.** 18,35 MB de working set y 8,36 MB privados frente
   a ≤ 8 MB. Es el mayor riesgo para la promesa de producto ligero.
5. **Un solo equipo.** WMI, brillo, térmica y batería varían por hardware; falta validación en
   2–3 equipos.
6. **Sin firma ni CI.** SmartScreen avisará; no hay puerta remota.
7. **Cuelgue de 47 h sin reproducir.** El watchdog .NET lo cubre, pero la causa raíz no está
   identificada.

## 8. Cómo verificar hoy

~~~powershell
# Puerta Rust (no toca el producto)
pwsh -File scripts\rust-gate.ps1

# Replay de paridad (0 desaciertos)
rust\aura-probe\target\release\aura-probe.exe replay --corpus artifacts\corpus\aura-corpus-2026-12-08-ac-600s.jsonl

# Daemon en dry-run aislado
rust\aura-probe\target\release\aura-probe.exe daemon --dry-run --pipe Aura.Test --mutex Aura.Test --data-dir $env:TEMP\aura-test --seconds 10

# Producto instalado (solo lectura)
Aura.exe status
~~~

No ejecutar `apply`, `restore` ni `daemon --apply` contra el producto activo sin la ventana
coordinada.

## 9. Próximo paso recomendado

| Orden | Acción | Por qué | Riesgo |
|---|---|---|---|
| 1 | **P3 memoria del daemon** (§10) | Único presupuesto P3 incumplido; no toca el producto | Bajo |
| 2 | Ventana coordinada R4 | Cierra la puerta formal: panel WPF, reinicio, `--apply`, reversión | Medio; requiere respaldo |
| 3 | R5 sombra 72 h | Autoriza el cambio de testigo | Medio; necesita traza |
| 4 | R6 panel Rust | Sustituye WPF y fija el presupuesto de UI | Medio |
| 5 | R7 instalador + VM + firma | Producto instalable sin .NET | Alto (VM/firma) |
| 6 | R8 retirar .NET | Cierra el 100 % Rust | Bajo tras R7 |

F2, F3 y F4 pueden avanzar en paralelo cuando sus dependencias estén listas: F2 necesita el
motor y el panel; F3 el instalador; F4 la sombra y 2–3 equipos.

## 10. Mejora propuesta: presupuesto de memoria y wakeups del daemon

**Hallazgo.** El daemon Rust en release, dry-run y 40 s estables usa **18,35 MB de working
set** y **8,36 MB privados**, con 263 handles y 12 hilos. El presupuesto P3 del proyecto es
**RSS ≤ 8 MB** (working set). La CPU no es el problema: está por debajo de la resolución de
10 s (< 0,1 % de un núcleo) y la decisión es 0,51 µs. **El coste real es memoria.**

**Hipótesis, en orden de probabilidad:**

1. **WMI/COM.** `sensors::wmi::Services::open` crea `IWbemLocator` + `ConnectServer` en cada
   lectura; el hilo lento lo repite cada 5 s para brillo y tasa de descarga. Los proxies COM
   (`wbemprox`, `fastprox`, `wbemcomn`, `ole32`, `rpcrt4`) y sus heaps explican buena parte del
   working set.
2. **DACL/seguridad del pipe.** El descriptor SDDL se construye y convierte en cada instancia
   del pipe; se puede construir una vez y reutilizarlo mientras vive el servidor.
3. **Hilos.** 12 hilos con stacks por defecto (1 MB reservados); los stacks tocados y las
   páginas de guarda suman. `thread::Builder::stack_size(256 KiB)` para sampler, pipe y slow es
   una prueba barata.
4. **Arranque del sampler.** `SensorReader::new()` + `warmup()` carga todos los sensores; el
   `probe` de una sola lectura no paga el mismo pico.

**Experimento (medible y reversible):**

1. Añadir `aura-probe daemon --stats` (o `bench daemon --seconds N --json`) que reporte working
   set, privados, pico, handles, hilos, CPU y número de módulos. Usar `GetProcessMemoryInfo` y
   `GetProcessTimes`, ya presentes en `self_proc`.
2. Medir 3 corridas de 10 min en AC y 3 en batería; guardar p50/p95.
3. Aplicar una hipótesis por vez: reutilizar `Services` por hilo/namespace; construir la DACL
   una vez; reducir stacks; evitar abrir `ROOT\CIMV2` si no se usa.
4. Puerta: working set ≤ 8 MB o, si el suelo de DLLs compartidas lo impide, **redefinir
   explícitamente** el presupuesto a memoria privada ≤ 8 MB con la medición del suelo delante.
   No cambiar la métrica en silencio.
5. Añadir un smoke de 60 s a `rust-gate.ps1` y un soak manual de 1 h; el soak de 72 h queda
   para F4.
6. Criterio secundario: handles ≤ 150 y wakeups ≤ 1/s; medir wakeups con ETW o
   `powercfg /energy` (admin).

**Por qué esta mejora y no otra:**

- La promesa de Aura es gastar menos de lo que ahorra. Un daemon de 18 MB cuando el presupuesto
  dice 8 MB debilita esa promesa, sobre todo en equipos de 8 GB.
- La CPU y la decisión ya están muy por debajo del presupuesto; seguir optimizando el tick de
  0,51 µs es ruido.
- Es de bajo riesgo, no toca el producto instalado y prepara R6 (panel ≤ 40 MB) y R7
  (ZIP ≤ 15 MB).
- Deja el sistema en mejor posición para R5: un daemon más ligero puede convivir 72 h con el
  producto .NET sin competir por memoria.

**Lo que no haría todavía:** micro-optimizar el gobernador, cambiar el protocolo del pipe o
añadir async/tokio. Ninguno mueve la aguja; el presupuesto que falla es memoria.

## 11. Registro de este documento

- **2026-12-09:** primera versión. Cierra R4 en lo verificable y fija el orden R5–R8.
- Próxima revisión: al cerrar la puerta formal de R4 o al terminar el experimento P3.