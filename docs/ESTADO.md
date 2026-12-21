# Aura — Estado del proyecto

> Documento vivo · Última actualización: **2026-12-10**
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
≤ 15 MB y un daemon con **≤ 18 MB de working set / ≤ 8,6 MB privados** (presupuesto P3
redefinido el 2026-12-10 con la medición del suelo delante; ver §10). La migración no se
declara terminada hasta R8 verificado en una máquina sin .NET.

Lo ya demostrado:

- Paridad de decisión: **126.000 comparaciones, 0 desaciertos**.
- Decisión y muestreo muy por debajo de presupuesto: **0,51 µs** de tick y **736 µs** de
  muestreo medio.
- Actuadores reales verificados: overlay, brillo, boost y modo remoto.
- Daemon nativo con pipe v1, mutex, latido, diario y snapshot de solo lectura.
- Presupuesto de memoria medido y con puerta de regresión: **17,68 MB de working set** y
  **8,43 MB privados** en AC (3×60 s); el suelo lo marca PDH.
- **99 pruebas Rust** y `PUERTA OK`.
- Panel nativo medido: **78–119 ms** de arranque, **16,5 MiB** de working set y **2,4 MiB**
  privados, con bandeja y DPI; falta el panel completo de R6.

Lo que falta:

- Puerta formal de R4: panel WPF contra el daemon Rust, reinicio real y reversión destructiva.
- R5: sombra de 72 h con ambos motores.
- R6: panel Rust completo (el prototipo nativo ya está medido).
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
| Daemon Rust en reposo (release, dry-run, 3×60 s, AC) | **17,68 MB working set**, **8,43 MB privados**, 258 handles, 9 hilos, 38 módulos; CPU < 0,1 % de un núcleo | `2026-12-10-presupuesto-memoria-daemon.md` |
| Panel nativo, prototipo (release, AC) | **78–119 ms** de arranque, **15,7–16,5 MiB working set**, **2,3 MiB privados**, 5 hilos, 36–37 módulos; bandeja y DPI v2 | `2026-12-10-r6-prototipo-panel.md` |
| Pruebas Rust | **99** | `rust-gate.ps1` |
| Pruebas .NET | **182** (última medición registrada; no reejecutadas hoy: falta SDK 8) | R3 |
| ZIP actual | 94,4 MB (96.663 KB) | `artifacts/dist/` |
| Binario Rust release | 434 KB | `target/release/aura-probe.exe` |
| Objetivo de paquete | ≤ 15 MB con daemon y panel | R7 |

El working set incluye páginas compartidas de DLLs; la memoria privada es la exclusiva del
proceso. El presupuesto P3 se redefinió el 2026-12-10 con la medición del suelo delante:
**≤ 18 MB WS / ≤ 8,6 MB privados** como objetivo, **≤ 20 MB / ≤ 9 MB** como puerta de
regresión. Ver §10 y `docs/reports/2026-12-10-presupuesto-memoria-daemon.md`.

## 5. Estado por componente

| Componente | Hoy | Destino | Estado |
|---|---|---|---|
| Sensores | Rust R1 | Rust | ✅ |
| Decisión | Rust R2 | Rust | ✅ |
| Actuadores | Rust R3 | Rust | ✅ salvo reversión destructiva |
| Daemon / IPC | Rust R4 (pipe v1, mutex, latido, diario, remoto) | Rust | ✅ implementado; falta panel WPF y reinicio real |
| Snapshot | Lectura y cuarentena en Rust; captura/restauración en .NET | Rust | ⏳ captura/restauración viva en R5 |
| CLI | .NET `Aura.exe`; Rust `aura-probe daemon/remote` | Rust `aura` | ⏳ falta CLI completa Rust |
| Panel | WPF (.NET); prototipo nativo medido | Rust R6 | ⏳ Win32 elegido; falta panel completo |
| Instalador | .NET + ZIP | Rust R7 | ⏳ |
| Arranque / tarea | .NET (tarea `Aura Agent` + watchdog) | Rust | ⏳ COM del Programador de tareas en R7 |
| Detección de hardware y perfiles | Solo metadatos de corpus; el gobernador usa `Config::default` | Derivar umbrales por hardware | ⏳ F1/F2 |
| Auto-afinación (AuraLab) | No implementada | A/B medido y reversible | ⏳ F2 |
| Primer arranque / donación | Parcial (README, ZIP) | F3 | ⏳ |
| Firma / CI | Sin firma; sin remoto | Firma + CI | ⏳ |

## 6. Qué falta

### 6.1 Puerta formal de R4 (ventana coordinada)

**Ventana ejecutada el 2026-12-10.** El informe con horas, comandos y evidencias está en
[`docs/reports/2026-12-10-r4-ventana.md`](reports/2026-12-10-r4-ventana.md).

- El panel WPF no elevado habla con el daemon Rust: 22 campos, modos Performance/Eco/Auto,
  reconexión y bandeja. La DACL del pipe funciona entre daemon elevado y panel normal.
- El boost real es prioridad de proceso (`AboveNormal`), no una solicitud de energía; el
  guion pedía `powercfg /requests` y se corrigió.
- El modo cambia overlay, brillo y prioridad; el GUID del plan base sigue siendo Aura Dynamic.
- **Hueco cerrado (2026-12-10):** el daemon Rust, solo en modo real (`--apply`), comprueba cada 60 s que el plan Aura siga activo y lo reactiva si cambió (`ensure_active_scheme` en `actuators/snapshot.rs`: existe + no activo → `PowerSetActiveScheme` + diario «Plan Aura reactivado (GUID)»), con paridad al bucle del oráculo .NET; en dry-run no toca el sistema. `parse_scheme` valida el GUID del snapshot antes de usarlo. Verificado: `cargo test` 97+5 en verde (3 tests nuevos) y clippy `-D warnings` limpio. La reversión de la ventana quedó parcialmente histórica: con este cambio, el daemon en marcha habría devuelto el plan a Aura Dynamic.
  `PowerSetActiveScheme` existe en `actuators/snapshot.rs`, pero ningún camino del daemon lo
  llama; el .NET sí lo hace al arrancar. Es requisito para R8.
- Reversión destructiva: plan original + brillo 50 → snapshot restaurado → brillo 90, pero el
  plan base no volvió a Aura con el daemon. El rollback al .NET devolvió plan Aura, brillo 90
  y snapshot intacto.
- **Pendiente:** reinicio real para verificar el disparador de logon. El guion y sus criterios
  corregidos están en [`docs/R4-VENTANA.md`](R4-VENTANA.md).

### 6.2 R5 — sombra de 72 h

- **Supervisor implementado (2026-12-10):** `aura-probe shadow` decide en seco (dry-run) a 1 Hz con los sensores reales y escribe una traza corpus v1 (cabecera integra: SHA-256 y serializacion canonica del oraculo reproducidos, con test contra el vector del corpus smoke). Cada 1800 muestras, el `Aura.exe` instalado verifica esa misma traza con `corpus --verify` (entradas identicas, 14 campos); 3 rondas con desaciertos en 24 h detienen la sombra sola (exit 3). Smoke en vivo: 8 muestras, integra, 0 desaciertos. Tests: 103+5 en verde, clippy limpio.
- **Traspaso a Rust gobernando (2026-12-11):** por decision del usuario el Rust gobierna desde el 2026-12-11 01:54 (-03:00) tras instalarlo elevado (ver informe de traspaso); la sombra continua en paralelo contra la copia respaldada del oraculo .NET hasta el 2026-12-13 22:14:46 (-03:00), con dos trazas por el reinicio de las 00:49 (9233 muestras y 5 rondas OK en la primera) y parada automatica intacta. Detalle y rollback documentados en `docs/reports/2026-12-11-traspaso-rust.md`.
- **Hibrido verificado (2026-12-11 02:24 -03:00):** primera verificacion de la traza post-traspaso contra el oraculo respaldado: 1800 muestras, integra, 0 desaciertos, con el Rust ya gobernando. El analisis de 48 h (fluidez medida p95 20->2,1 ms en W3, protocolo de bateria y criterios de aborto) esta en `docs/reports/2026-12-11-monitoreo-48h.md`.
- **Reloj corriendo:** 2026-12-13 ~22:14. Traza y diario en `%LOCALAPPDATA%\Aura\shadow\run-20261211` (`shadow-1796951685.jsonl`, `shadow.log`, `verify-last.txt` por ronda, `shadow-summary.json` al cierre). Verifica cada 30 min sobre el archivo completo.
- Alcance honesto v1: modo Auto y configuracion por defecto; los cambios de modo desde el panel quedan fuera de esta sombra.
- El .NET no se retira hasta pasar esta puerta (cero desaciertos en las 72 h).

### 6.3 R6 — panel Rust

- **Tecnología decidida por medición: Win32 nativo.** El prototipo (`rust/aura-panel-proto/`)
  arranca en **78–119 ms**, usa **15,7–16,5 MiB de working set** y **2,3 MiB privados**, con
  bandeja y DPI por monitor; el binario pesa 166 KB. La puerta es ≤ 40 MB y ≤ 300 ms.
- egui/eframe y Slint se descartan por coste de dependencias: la opción nativa ya cumple con
  margen y usa el crate `windows` que el proyecto ya tiene.
- **Cliente del pipe v1 implementado (2026-12-10):** `aura_probe::daemon::client::PipeClient` (conexion persistente con plazo, `status`/`set_mode`) y parser publico de `Status`/`Reply` en `protocol.rs` (JSON completo reutilizando las primitivas del parser de peticiones; sin serde). Probado contra el servidor pipe real: ida y vuelta de estado, cambio de modo, error del servidor y timeout sin daemon (2 tests). Suite 105+5 y clippy limpios.
- **Panel completo implementado (2026-12-10):** crate `rust/aura-panel` (Win32): tres pantallas con datos reales del pipe, bandeja con menu de modo y doble clic, arranque oculto, cierre a bandeja, teclado 1/2/3/Tab/Esc, DPI por monitor con GDI cacheado y repintado solo ante cambios. Medido desde fuera: arranque en caliente 91-145 ms, working set 9,1-9,9 MB, privado 1,5 MB (puerta: <=300 ms / <=40 MB). Detalle y limites en `docs/reports/2026-12-10-r6-panel.md`.
- Pendiente de revision visual del usuario (clics reales, escalas 125/150/200 %) e icono incrustado (R7); accesibilidad UIA sigue como riesgo aceptado. Queda por cerrar en este apartado:
  medición final. El prototipo no cierra R6.
- Tauri descartado por WebView2; WPF es lo que se retira.

### 6.4 R7 — instalador Rust y paquete final

- **Instalador nativo implementado (2026-12-10):** subcomandos `install`/`uninstall`/`ensure` en el propio daemon Rust: snapshot reutilizable, plan Aura Dynamic (duplicado de Equilibrado + los valores estaticos del oraculo, GUIDs auditados 16/16), tareas Agent+Ensure por XML+schtasks, VBS oculto, clave Run del panel, entrada de desinstalacion, rollback ante fallos y auto-elevacion UAC. Paquete con `scripts\build-package.ps1`: ZIP de **538957 bytes (0,51 MB)**, SHA-256 `c04fdcbb…` (el producto .NET instalado ocupa ~230 MB). Smoke completo (dry-run, instalacion temporal, ensure en ambos casos, desinstalacion con purga) en verde y produccion intacta; detalle en `docs/reports/2026-12-10-r7-instalador.md`.
- **Instalacion elevada real ejecutada (2026-12-11):** el Rust gobierna desde Program Files (daemon + panel de bandeja) tras el traspaso con respaldo completo del .NET; quedan los restos .bak-r7 y los archivos del panel .NET sin ejecutar para R8. Pendiente: prueba en **VM limpia** (instalar, reiniciar y desinstalar sin rastro), icono incrustado en los .exe (sin rc.exe/Windows SDK en este entorno; el panel ya carga aura.ico junto al exe) y firma de codigo (300-400 EUR/ano, sin signtool aqui) + CI.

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
- Presupuesto de memoria P3: redefinido y con puerta de regresión; el suelo lo marca PDH
  (~6 MB privados). Falta confirmar la línea base en batería.
- Vatios de W2 sin medir; soak térmico W3 pendiente; cuelgue de 47 h sin reproducir.
- Segundo equipo, CI/remoto, firma y SDK .NET 8 en el entorno de desarrollo.

### 6.8 Arranque oculto y branding (2026-12-10)

- `aura-tray-start` compilado, `fmt` y `clippy` limpios; en copia temporal el panel queda
  oculto en **1,15 s** y el proceso sigue vivo con `MainWindowHandle=0`.
- El VBS del daemon se validó con una consola inocua: la ventana existe pero nace
  `visible=False`; es el mecanismo correcto para `Aura.exe --daemon`.
- Icono multirresolución y lockup generados con Pillow; el detalle está en
  [`docs/BRANDING.md`](BRANDING.md).
- `rcedit` y `UpdateResource` truncan el bundle single-file de .NET; quedan descartados y el
  parcheador se niega a tocar PEs con overlay. El icono de los `.exe` .NET espera a R6/R7.
- Instalador `scripts\install-hidden-start.ps1` preparado con respaldo, simulación y
  `-Rollback`. **No aplicado: UAC sin aprobar.** La tarea sigue con
  `Aura.exe --daemon`, no existe el VBS y no se copió el lanzador.
- Detalle y evidencia: [`docs/reports/2026-12-10-arranque-icono.md`](reports/2026-12-10-arranque-icono.md).

## 7. Riesgos y bloqueos

1. **Producto instalado activo.** Cualquier prueba real de aplicación o reversión choca con el
   daemon .NET y el snapshot del usuario. Mitigación: ventana coordinada con respaldo.
2. **Sin elevación en la sesión actual.** `--apply`, boost real y `powercfg /requests` no se
   pueden verificar aquí.
3. **Sin SDK .NET 8.** Solo hay runtimes; las 182 pruebas del oráculo no se pueden reejecutar
   sin instalar el SDK 8.0.0. El producto instalado sigue funcionando.
4. **Presupuesto P3 redefinido, no eliminado.** El objetivo de 8 MB de working set era
   inalcanzable con PDH/WMI documentados; el nuevo objetivo es 18 MB WS / 8,6 MB privados y
   la puerta falla por encima de 20 MB / 9 MB. Falta confirmar la línea base en batería.
5. **Un solo equipo.** WMI, brillo, térmica y batería varían por hardware; falta validación en
   2–3 equipos.
6. **Sin firma ni CI.** SmartScreen avisará; no hay puerta remota.
7. **Cuelgue de 47 h sin reproducir.** El watchdog .NET lo cubre, pero la causa raíz no está
   identificada.
8. **UAC sin aprobar en la sesión actual.** El arranque oculto está preparado y probado en
   copia, pero no se puede escribir en `C:\Program Files\Aura` ni cambiar `Aura Agent` sin
   elevación. No se ha aplicado nada; el producto sigue mostrando la consola al iniciar.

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
| 0 | **Aplicar arranque oculto con UAC** | Elimina la consola visible y deja el panel en bandeja | Bajo; respaldo y rollback listos |
| 1 | **Ventana coordinada R4** (programada) | Cierra la puerta formal: panel WPF, reinicio, `--apply`, reversión | Medio; requiere respaldo |
| 2 | Línea base en batería (3×60 s) | Confirma el presupuesto P3 en el peor caso | Bajo |
| 3 | R5 sombra 72 h | Autoriza el cambio de testigo | Medio; necesita traza |
| 4 | R6 panel completo | Prototipo nativo medido; falta pipe, 3 pantallas, teclado y accesibilidad | Medio |
| 5 | R7 instalador + VM + firma | Producto instalable sin .NET | Alto (VM/firma) |
| 6 | R8 retirar .NET | Cierra el 100 % Rust | Bajo tras R7 |

F2, F3 y F4 pueden avanzar en paralelo cuando sus dependencias estén listas: F2 necesita el
motor y el panel; F3 el instalador; F4 la sombra y 2–3 equipos.

## 10. Mejora aplicada: presupuesto de memoria del daemon

**Hallazgo.** La instrumentación nueva (`daemon --stats`, `self --only` y
`scripts/daemon-budget.ps1`) descompone el consumo. En release, dry-run, AC y 3 corridas de
60 s: **17,68 MB de working set**, **8,43 MB privados**, 258 handles, 9 hilos y 38 módulos.
El proceso Rust vacío ya ocupa 6,70 MB de WS; los sensores obligatorios añaden ~10,5 MB de
WS y ~7 MB privados. **PDH (presión y térmica) es el suelo**: ~6 MB privados que el oráculo
.NET también paga porque usa las mismas APIs documentadas. WMI aporta ~0,5 MB privados y
SetupAPI ~0,16 MB.

**Cambio aplicado.** El daemon ya no consulta la capacidad de diseño de la batería por
SetupAPI: era un dato que nadie leía (no está en el contrato de 16 campos ni lo usa el
gobernador). `SensorReader::without_design()` en el sampler.

| Métrica (mediana de 3×60 s) | Antes | Después | Delta |
|---|---:|---:|---:|
| Working set | 18,48 MB | 17,68 MB | **−0,80 MB (−4,3 %)** |
| Privado | 8,52 MB | 8,43 MB | −0,09 MB (ruido) |
| Handles | 267 | 258 | −9 |
| Módulos | 43 | 38 | −5 |

**Presupuesto P3 redefinido.** El objetivo original de **RSS ≤ 8 MB** se fijó para el `probe`
AOT de una sola lectura, sin PDH ni WMI. No es alcanzable por un daemon con los sensores
que el producto necesita; cambiarlo en silencio sería peor que incumplirlo. Queda así, con
la medición del suelo delante:

| Métrica | Referencia (AC) | Objetivo | Puerta |
|---|---:|---:|---:|
| Working set | 17,68 MB | ≤ 18 MB | ≤ 20 MB |
| Privado | 8,43 MB | ≤ 8,6 MB | ≤ 9 MB |
| Handles | 258 | ≤ 270 | ≤ 280 |
| Hilos | 9 | ≤ 12 | ≤ 14 |
| Módulos | 38 | ≤ 40 | ≤ 45 |

**Puerta de regresión.** `scripts\rust-gate.ps1` compila release y ejecuta
`daemon-budget.ps1 -Seconds 30 -Runs 1`; falla si se supera la columna «Puerta».
`-SkipBudget` omite el paso. Última ejecución: **`PUERTA OK`**, 99 pruebas y
`WS=17,6 MB / privado=8,48 MB / handles=261 / hilos=11 / módulos=38`.

**Descartado.** Reutilizar la conexión WMI por hilo no mejoró el estado estable y empeoró los
picos (hasta 28,7 MB WS y 19,5 MB de commit); se revirtió. Reducir stacks no mueve
`PrivateUsage`. Consolidar las dos consultas PDH queda para después de un perfil que
demuestre búferes por consulta > 0,5 MB: el coste fijo del proveedor es el que manda.

**Siguiente mejora medible.** Confirmar la línea base en batería (3×60 s) y después cerrar
la puerta formal de R4 y la sombra de 72 h. El daemon ya está por debajo del objetivo de
18 MB; seguir micro-optimizando el tick de 0,51 µs o el pipe no mueve la aguja. La memoria
del panel (R6 ≤ 40 MB) y el ZIP (R7 ≤ 15 MB) son los siguientes presupuestos que heredan
esta metodología.

Detalle completo: `docs/reports/2026-12-10-presupuesto-memoria-daemon.md`.

## 11. Verificación WiFi post-fix (2026-12-10, 21:04)

Causa raíz confirmada y corregida el mismo día: el watchdog `WiFi-Watchdog`
(`C:\ProgramData\WiFiRecovery\wifi_autorecover.ps1`, SYSTEM, cada 2 min) ejecutaba
`netsh wlan connect name="Famili adam"` aunque la sesión ya estuviera establecida,
forzando desasociación/reasociación (WLAN 8003, ReasonCode 3) cada ~2 min y cortando las
sesiones SSH. Detalle y reversión (`rollback.ps1`): `docs/reports/2026-12-10-wifi-intermitente.md`.

| Medición (log `wifi_autorecover.log`) | Antes del fix (2026-12-10) | Tras el fix (17:26 → 21:04) |
|---|---:|---:|
| Ciclos del watchdog | 519 | 109 |
| «Conectado a» (reconexión forzada) | 518 | **0** |
| «se OMITE netsh wlan connect» (sesión ya activa) | 0 | **109** |
| WLAN 8003 (3 min) | cada ciclo | 0 (108 de 109 mediciones; la única 1 fue a las 17:26:06, ventana que aún incluía el corte previo de las 17:24) |

Último ciclo verificado: `2026-12-10 21:04:05`, `WLAN 8003 (3 min): 0`, SSID `Famili adam`,
medio conectado. No se tocó el router, el driver, el plan de energía ni Aura: el cambio es
solo la condición «conectar solo si no hay sesión activa» en el watchdog, con respaldo
`wifi_autorecover.ps1.orig-20261210-172550.bak`.

Pendiente (bloqueado por el shell del harness, ver §12): ejecutar `scripts\verify-startup.ps1`
del arranque oculto y commitear el trabajo de branding/icono/arranque + este informe.

## 12. Corrección del shell del harness (2026-12-10, solución documentada)

**Síntoma.** `tools.shell` y la API `session.shell` fallaban siempre: `failed to spawn …\WindowsApps\pwsh.exe: Acceso denegado (os error 5)`.

**Causa.** Sin campo `shell` en la config global, el default en Windows es `pwsh`, resuelto al alias MSIX de WindowsApps, roto en esta máquina: el alias y el `pwsh.exe` interno del paquete (`Microsoft.PowerShell_8wekyb3d8bbwe`) dan `EACCES` a `stat`, y no existe PowerShell 7 MSI (`C:\Program Files\PowerShell\7\pwsh.exe` = ENOENT). Único ejecutable real: `C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe` (454 656 B).

**Fuentes oficiales.** Schema `https://opencode.ai/config.json`: `shell` = «Default shell to use for terminal and shell tool execution» (string). Docs `/docs/config/` §Shell: «Set the shell used by the terminal and shell tools». Docs `/docs/server/`: `GET /api/config/shell` lista shells aceptables (incluye `powershell.EXE` de System32, `acceptable: true`) y `PATCH /api/experimental/config` admite `Config.Patch.shell: string | null`. Reproducción previa por API oficial: `POST /api/session/{id}/shell` → 503 con el mismo EACCES (`service: shell`).

**Cambio aplicado (con OK del usuario).** `PATCH /api/experimental/config` con `{"shell":"C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.EXE"}` → 204; campo presente en disco (`~/.config/opencode/opencode.json`) y en la config efectiva (`GET /api/config`). **Revertir:** `PATCH {"shell": null}`.

**Verificación.** `POST /api/session/{sonda}/shell` → 204 y salida `OPCODE-MARKER-42` en el mensaje shell; `tools.shell` → `PS 5.1.26100.7271`, marcador correcto, exit 0. Los scripts a ejecutar (`verify-startup.ps1`, `install-hidden-start.ps1`) no contienen sintaxis exclusiva de PS7 (0× `??`, 0× `&&`/`||`, 0 ternarios).

**Descartado expresamente.** Reutilizar el watchdog WiFi (cron de 2 min, SYSTEM) como runner: ese patrón periódico ya causó el incidente WiFi y es inaceptable. Shims `pwsh.cmd`: inútiles, el resolver busca el `.exe` del alias. Instalar PS7 MSI: posible mejora futura (apuntar `shell` a `Program Files\PowerShell\7\pwsh.exe`), no necesaria hoy.

**Arranque oculto verificado tras la corrección** (`scripts\verify-startup.ps1`, exit 0): `CONSOLA_VISIBLE=NO`, `PANEL_EN_BANDEJA=SI`, `ARRANQUE_OCULTO=OK`, `PANEL_ARRANQUE=OK`; plan `3f145968-4a13-42e6-b27d-15453dbd871f`, brillo 90, snapshot `F09433AA…0CD4` idéntico a la copia R4.

## 13. Registro de este documento

- **2026-12-09:** primera versión. Cierra R4 en lo verificable y fija el orden R5–R8.
- **2026-12-10:** presupuesto de memoria medido, consulta de diseño eliminada y puerta de
  regresión añadida. P3 redefinido con el suelo de PDH delante.
- **2026-12-10:** prototipo del panel nativo medido (R6): 78–119 ms, 15,7–16,5 MiB y 2,3 MiB
  privados; Win32 nativo elegido frente a egui/Slint por coste.
- **2026-12-10:** arranque oculto preparado y probado en copia; bloqueado por UAC. Icono y
  lockup de marca listos; los PEs single-file de .NET no se parchean.
- **2026-12-10:** WiFi corregido y verificado: 109 ciclos sin reconexión forzada, WLAN 8003 = 0 (informe wifi-intermitente).
- **2026-12-10:** shell del harness corregido por la vía documentada (`shell` = powershell.EXE vía PATCH de config, reversible); verificado por API y `tools.shell`. Arranque oculto verificado (OK) tras el fix.
- **2026-12-10:** hueco de R4 cerrado: el daemon Rust reactiva el plan Aura cada 60 s en modo real (paridad con el oráculo); 97+5 tests y clippy en verde.
- **2026-12-10:** R5 implementada y lanzada (72 h, PID 2208): supervisor `aura-probe shadow` con verificacion del oraculo instalado sobre entradas identicas y parada automatica ante divergencias.
- **2026-12-10:** R6 paso 1 listo: cliente publico del pipe v1 en aura-probe (PipeClient + parser de Status/Reply), probado contra el servidor real; falta la UI.
- **2026-12-10:** R6 panel completo: crate aura-panel (bandeja, 3 pantallas, teclado, DPI) conectado al pipe v1 y medido (arranque ~100 ms, WS ~9,5 MB); informe r6-panel. Pendiente revision visual e icono incrustado.
- **2026-12-10:** R7 instalador Rust implementado (install/uninstall/ensure en el daemon) y paquete ZIP de 0,51 MB verificado con smoke completo; informe r7-instalador. Pendiente: instalacion elevada en ventana, VM limpia, icono incrustado y firma.
- **2026-12-11:** traspaso a Rust gobernando tras tres incidentes del instalador corregidos en directo (relanzamiento sin subcomando, subgrupo de VideoIdle y rollback demasiado amplio con remediacion del plan); sombra R5 relanzada contra el oraculo respaldado. Informe traspaso-rust.
- **2026-12-11:** panel Rust con diseno WPF (anillo, pills, sparkline, barra oscura DWM) instalado en Program Files y recibiendo al usuario en bandeja; linea base de monitoreo 48 h documentada (boosts y presion del diario, protocolo de bateria).
- **2026-12-11:** reinicio real superado por el Rust instalado (daemon y panel arrancan solos; criterio R4 cerrado en maquina real) y medicion en vivo: banco de latencia p95 20,0->1,1 ms, red 866,7 Mbps RSSI -48 / ping internet 12,6 ms, diario sin errores. Sombra por segmentos: ~55900 muestras verificadas, 0 desaciertos.
- **2026-12-11:** prueba en bateria en vivo: al desenchufar, el gobernador paso a Eco (diario 15:14:28), brillo DC 55 %, descarga 8,7-13,9 W segun carga instantanea y autonomia proyectada ~5,5 h en uso ligero; panel con barra oscura DWM ya instalado en Program Files. Detalle en el informe de monitoreo.
- **2026-12-11:** estimador de autonomia del panel por pendiente real de descarga (regresion 15 min + EMA de respaldo), validado contra el medidor en vivo (pendiente 9151 mW -> 5,0 h frente a 3,9 h de la instantanea en un pico); binario compilado a la espera de UAC para copiarlo a Program Files (cancelado dos veces, no forzado).
- **2026-12-11:** almuerzo en bateria medido: 99->86 % en 77 min con hibernacion intermedia (consumo ~1,5 W en el tramo hibernado, ~10 W despierto), daemon y panel intactos al despertar y sombra verificando OK tras la reanudacion. Informe de monitoreo actualizado.
- **2026-12-11:** panel con estimador por pendiente desplegado en Program Files (verificado en vivo con estimatedHours) y carpeta limpia de restos .NET/.bak (respaldo integro en LOCALAPPDATA); ZIP regenerado 552099 bytes SHA c6605fa3; sombra en su quinto segmento hasta el 2026-12-13 22:14:46 -03:00.
- **2026-12-11:** guia de ajustes de Windows para usuarios de Aura (`docs/GUIA-WINDOWS.md` + LEEME del paquete + aviso al terminar install): Ahorro de bateria en Nunca y modo en bateria en Equilibrado (Aura ya gobierna; dos gobernadores se pisan), tiempos de pantalla/suspension intocables (son los del plan Aura). ZIP regenerado 552623 bytes SHA 89a53852.
- **2026-12-11:** arquitectura de coexistencia decidida: sin enforcement sobre ajustes de Windows (no hay API documentada para el Ahorro de bateria; claves de registro = fragil e irreversible). El gobernador ya gana en <=60 s por reconciliacion y el instalador detecta overlay Eco forzado y avisa con la guia. Si la telemetria muestra peleas reales (<30 % con saver activo), fase 2: badge en el panel, no demonio vigilante.
- **2026-12-11:** guia de Windows ampliada con la pagina de Recomendaciones de energia: no aplicar ninguna (modo eficiencia forzaria overlay Eco contra la demanda; suspension a 3 min cortaria tareas; pantalla 3 min ya es el valor DC de Aura).
- **2026-12-11:** coexistencia con Windows cerrada sin enforcement: el daemon corrige overlays externos cada 60 s con aviso en el diario, el instalador detecta el Eco forzado y avisa, y nace config.json de usuario (Aura.exe config) leido al arrancar. Desplegado en maquina real: config cargada en el diario, snapshot intacto, sombra relanzada.
- **2026-12-11:** guia de instalacion visible para el usuario: el instalador copia GUIA-WINDOWS.md con capturas reales de las paginas de Energia y bateria y Recomendaciones a Program Files\Aura\guia y la abre al terminar; reinstalar termina el panel anterior por ruta antes de copiar. ZIP 706281 bytes SHA 2844709c con la guia incluida.
- **2026-12-11:** asistente AuraSetup.exe (bienvenida con equipo detectado, componentes, progreso y resumen; sobremesa sin bateria omite el modulo), capa de red en el plan (adaptador en maximo rendimiento CA/DC) y aviso de actualizacion en el panel (chequeo diario del manifiesto, descarga manual v1). ZIP 1013605 bytes SHA dfb1b141 con setup, imagen y guia.
- **2026-12-11:** asistente AuraSetup.exe empaquetado en un unico Aura-0.0.1-win-x64.exe autocontenido (2860544 bytes SHA b7cf2bdb): bienvenida con equipo detectado y omision de bateria en sobremesa, capa de red en el plan (adaptador en maximo rendimiento CA/DC), sin perfiles manuales (adaptacion por demanda) y aviso de actualizacion diario en el panel. Crash de arranque del asistente cazado y corregido (linea vacia en DrawTextW).
- **2026-12-11:** asistente con barra de progreso real (reporte del instalador paso a paso) y pagina final de configuracion solo con bateria (captura real + Listo, lo hice); sin bateria va directo al resumen. La guia ya no se abre sola: queda en la carpeta guia en PDF. Exe unico regenerado: 3855360 bytes SHA 518be5f1.
- **2026-12-11 (tarde):** aspecto visual del asistente corregido tras reporte con captura: marca sin recortes, detalles de la captura con proporcion intacta y HALFTONE, rotulos nativos, y CREATE_NO_WINDOW en instalador y sombra (adiós ventanas CMD parpadeantes). Exe único regenerado: 3928064 bytes SHA 56df8525.
- **2026-12-12:** guia dentro del instalador (visor propio, sin navegador; el PDF instalado pesaba 0 bytes porque el paquete no lo generaba: corregido y verificado, 138692 bytes/4 paginas). Panel con pantalla Ajustes: version visible, parametros de config.json, «Buscar actualizaciones» y «Editar config.json». Canal GitHub Releases adam-grafica/aura con latest.json y workflow por etiquetas. Exe unico: 4173824 bytes SHA 3ab4c42d.
- **2026-12-12 (tarde):** repo de GitHub puesto al día: README profesional con capturas reales del instalador (bienvenida/componentes) y del panel (Estado/Batería/Fluidez/Ajustes con datos en vivo), topics y homepage a la última release. Las capturas de Ajustes confirman además el chequeo contra GitHub («Estás al día»).
- **2026-12-13:** brillo manual respetado (el gobernador adopta una bajada manual como suelo que nunca se revierte subiendo; una subida manual se tolera 30 min y vuelve al objetivo; el suelo muere al cambiar de modo). Tests nuevos manual_lower/raise/floor/mode; corpus sigue a 0 desaciertos (120 tests). Release v0.0.2 en preparación con el canal de GitHub.
- **2026-12-17:** trabajo autónomo integrado (opt-in, apagado por defecto): toggle en Ajustes del panel sobre `config.json` (`autonomousWork`); el daemon recarga la clave cada 60 s, pone pantalla/suspensión/hibernación a «nunca» en CA y CC del plan Aura guardando antes los valores en `autonomous-state.json`, los restaura al desactivar, y el gobernador no atenúa por reposo ni pide hibernación con el modo activo. Release v0.0.3.
- **Cierre R5 (2026-12-13):** la sombra terminó con divergencias solo en campos de brillo (2616 = 1308 muestras × 2, `verify-last.txt`), atribuibles a la regla de brillo manual de v0.0.2 divergiendo a propósito del oráculo; el resto de campos, 7200/7200. Pendiente: lectura formal del resumen y decisión R8.
- **2026-12-19:** «Mantener activo siempre» (antes Trabajo autónomo) como toggle switch estilo macOS en Ajustes: riel azul/gris + perilla blanca, clic en toda la fila. Causa del «pegado» reportado: el panel en uso era 0.0.1 (anterior a la 0.0.3, sin la feature); la 0.0.4 lo trae con la UI nueva. Release v0.0.4.
- **2026-12-19 (tarde):** Ajustes como panel real (sin editor externo): switch «Mantener activo siempre» más chico (44x24) y sin texto solapado, steppers −/+ para brillo CA/DC (pasos de 5, 10-100), switch EcoQoS y «Restablecer valores» para los parámetros principales, todo escribiendo en `config.json` (el daemon lo recoge en ≤60 s). Release v0.0.5.
- **2026-12-19 (tarde 2):** política de versiones corregida por el usuario: se trabaja sobre la **0.0.1** juntando detalles (brillo manual, modo siempre activo, panel Ajustes) y solo se publica release con un paquete sólido. Publicadas y retiradas las releases 0.0.2-0.0.5 y sus etiquetas; `latest.json` vuelve a apuntar a v0.0.1. El instalador de trabajo actual en el Escritorio es `Aura-dev-win-x64.exe` (no es release).
- **2026-12-20 (noche):** diagnóstico del equipo del usuario durante una sesión de Roblox: el i5-8265U **corre a reloj base (~1683 MHz, 93,5 % de 1800) y nunca entra en turbo (3888 MHz declarado por el firmware)**. Evidencia: `% Processor Performance` 85–93 % bajo un hilo al 100 %; Evento 37 de `Kernel-Processor-Power` «velocidad limitada por el firmware del sistema» con 111.940 s acumulados; temperatura 24,9 °C y contador de throttling en 0 (no es calor); batería 48.541/50.992 mWh (95 %); plan en Best performance con boost Aggressive y EPP 15, y A/B con Alto rendimiento/Equilibrado/EPP 0 sin cambios. Cargador original Dell 65 W confirmado por el usuario. Acción pendiente del usuario: BIOS → Performance → Thermal Management → **Ultra Performance** (o Dell Power Manager). Segundo factor medido: dock `dynadock U3.0` sirviendo 3 monitores por DisplayLink (CPU de codificación USB).
- **2026-12-20 (noche 2):** modo juego en el motor Rust: con un juego conocido en primer plano (lista `GAME_PROCESSES`) pide prioridad `High` sostenida sin depender de `user_active` (el sensor parpadeaba y Aura subía y bajaba la prioridad cada 2–20 s), no atenúa por reposo, no hiberna y no pide EcoQoS. Clave `gameMode` en `config.json`, encendida por defecto. 4 tests nuevos, 129 en verde, clippy limpio.
- **2026-12-20 (noche 3):** la prioridad del juego ya no oscila. El primer plano parpadea (escritorio, barra de tareas, panel) y Aura sustituía el `High` del juego por el `AboveNormal` de otra ventana cada pocos segundos; ahora `keep_elevated_game` conserva la elevación mientras el proceso viva y el gobernador siga queriendo boost. Verificado en el equipo del usuario: una sola línea `Primer plano priorizado (PID 9776, High)` y 22 s sostenidos, incluso robando el foco con el panel. 133 tests, clippy limpio, paquete instalado (SHA `cc70a00c`).
- **2026-12-20 (noche 4):** switch «Modo juego» en la pantalla Ajustes del panel: activa/desactiva la clave `gameMode` de config.json (encendida por defecto) y el daemon la recoge en su siguiente reconciliación. Se reordenaron las filas de Ajustes (9 filas, 4 px más arriba) para que entren el switch y los controles existentes sin solapes; test `settings_rows_fit_above_the_buttons` a 96 y 144 dpi. Verificado con captura `artifacts/panel-ajustes-v6.png` (panel temporal no elevado, porque la ventana instalada está protegida por UAC). Panel: 24 tests, clippy limpio. Paquete `Aura-0.0.1-win-x64.exe` SHA `be7005cc04f14f1bc9bd254b36b26b37de4b9bad3de2525ab97b546c5c62ebc5` instalado a las 20:33:54 y copiado al Escritorio como `Aura-dev-win-x64.exe`. Log en vivo: `Primer plano priorizado (PID 9776, High)` al volver Roblox al primer plano.\n- **2026-12-20 (noche 5):** al desconectar el dock `dynadock U3.0`, el turbo volvió sin tocar BIOS ni configuración: con un hilo al 100 % en primer plano, `% Processor Performance` pasó de 85–93 % (~1,6 GHz) a 133–153 % de media (2,4–2,75 GHz; pico 186 % en otra muestra) y SHA-256 de 56 a 219 MB/s (3,9×). No hay eventos 37 nuevos desde las 17:15. Conclusión: el límite de firmware lo disparaba el dock (DisplayLink USB + energía), no el cargador ni la salud de la batería. BIOS 1.43.1 (09-12-2025) se queda como está.
- **2026-12-20 (noche 6):** modo juego abierto a todos los juegos, no solo a la lista: `Sensors.foreground_path` lleva la ruta del ejecutable (sin serializar, el contrato JSON no cambia) y el gobernador reconoce un juego por la lista explícita (añadido `r5apex_dx12`, el Apex real de Steam; Blood Strike ya estaba) o por la ruta bajo `steamapps\common`, XboxGames, GOG, Epic, EA, Ubisoft, Riot, Rockstar, HoYoPlay o Call of Duty, excluyendo lanzadores. 138+5 tests, clippy y fmt limpios, commit 720c72a. Paquete `Aura-0.0.1-win-x64.exe` SHA `0679ac937878ddee961395524aa8179448edfb5500f4d7dd343ae4c3d3d23db5` (4.135.936 bytes) instalado encima y copiado al Escritorio como `Aura-dev-win-x64.exe`; daemon y panel nuevos en marcha desde las 23:15:22.
- **2026-12-21 (madrugada):** Apex Legends medido en el equipo: `r5apex_dx12` (Steam) en primer plano, GPU UHD 620 al **95,3 %** y CPU al 69 % con `% Processor Performance` 37 % (~670 MHz): el cuello es la iGPU, no el turbo. Easy Anti-Cheat **deniega** `SetPriorityClass` incluso desde un PowerShell elevado (`Acceso denegado`), así que Aura no puede ponerlo en `High`; el modo juego lo detecta por ruta pero la prioridad queda en `Normal`. RAM confirmada **2×16 GB a 2400 MHz en doble canal** y GPU con **6,7 GB compartidos** en uso: no falta VRAM, el límite es ancho de banda/cómputo de la UHD 620. Apex bajado a **1280×720**, antialias off, sombras/SSAO off, anisotrópico 0, `mat_picmip` 1, LOD 0.4, `fadeDistScale` 0.7, `stream_memory` 2 GB y DVS a ~60 FPS; respaldo en `artifacts/apex-backup-20261221/`. Pendiente medir FPS percibidos y, si sigue lento, bajar a 1024×576.
- Próxima revisión: al cerrar la puerta formal de R4 o al terminar el panel completo de R6.