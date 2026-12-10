# R4 — Daemon nativo en Rust: informe

Fecha: 2026-12-09 · R4 **implementada** y verificada en todo lo que se puede probar **sin
tocar el producto instalado**. La puerta formal (panel WPF real, reinicio y reversión
destructiva) queda para una ventana coordinada. El .NET sigue siendo el oráculo.

## Qué se construyó

`rust/aura-probe/src/daemon/`:

| Módulo | Oráculo .NET | Qué hace |
|---|---|---|
| `protocol.rs` | `AuraStatus` + `AuraIpc` | Contrato v1: 22 campos, parser cerrado de peticiones y respuestas |
| `pipe.rs` | `AuraIpcServer` | Pipe `\\.\pipe\Aura.Agent.v1`, un cliente, modo byte, DACL SDDL |
| `lock.rs` | `Mutex Global\Aura.Agent` | Instancia única; `Ok(None)` si ya hay otro daemon |
| `heartbeat.rs` | `Heartbeat` | `state.json` atómico con `At`, `Phase`, `Iteration`, `UptimeMs` |
| `journal.rs` | `FileJournal` | Diario por día, hora local, escritura serializada |
| `snapshot_store.rs` | `JsonSnapshotStore` | Lectura/escritura exacta y cuarentena `.bad-yyyyMMdd-HHmmss` |
| `remote_store.rs` | — | Intención persistente del modo remoto (`remote.json`) |
| `mod.rs` | `AgentDaemon` | Bucle de 1 s, sampler de 2 s, boost, Ctrl+C y elevación |
| `time.rs` | `DateTimeOffset` | ISO-8601 UTC con siete decimales |

Adaptaciones del motor:

- `PowerActuator` como trait; `Governor<A: PowerActuator = DryRunActuator>` y `with_actuator`.
- `LiveActuator`: overlay y brillo reales con registro de llamadas.
- `Sampler::start_with_governor` y modo compartido para que el pipe lo cambie en caliente.
- `Mode::parse` acepta los nombres del panel sin distinguir mayúsculas y los valores
  numéricos del enum del oráculo.

CLI:

```text
aura-probe daemon [--dry-run|--apply] [--pipe NAME] [--mutex NAME] [--data-dir PATH] [--seconds N]
aura-probe remote [--seconds N] [--no-display] [--persist] [--off] [--data-dir PATH]
```

Sin `--apply`, el daemon usa nombres de desarrollo y un directorio aparte
(`%LOCALAPPDATA%\Aura\dev`): una prueba nunca pisa el pipe, el mutex ni el estado del
producto. `--apply` usa los nombres de producción y exige token elevado.

## Contrato v1

Petición, una línea JSON:

```json
{"Command":"status"}
{"Command":"mode","Argument":"Auto|Performance|Eco|Pause"}
```

Respuesta, una línea JSON en PascalCase:

```json
{"Ok":true,"Error":null,"Status":{"Source":"Battery","BatteryPercent":93,...}}
```

Los 22 campos y su orden son los de `AuraStatus`: `Source`, `BatteryPercent`,
`RemainingMwh`, `FullChargeMwh`, `DischargeRateMw`, `Mode`, `Profile`, `Fluidity`,
`QueueLength`, `DpcPercent`, `BrightnessPercent`, `TemperatureC`, `ThermalThrottling`,
`ThermalKnown`, `IdleSeconds`, `ForegroundPid`, `ForegroundName`, `DaemonUptimeSeconds`,
`CpuTotalPercent`, `ForegroundCpuPercent`, `ProjectedHours`, `Watts`.

Los textos de error son los del oráculo: `"Modo inválido (Auto, Performance, Eco o Pause)."`
y `"Comando no permitido: {x}."`. Los códigos de salida también: **2** instancia duplicada,
**3** elevación requerida.

## Evidencia real

### Puerta de calidad

`scripts\rust-gate.ps1` → **`PUERTA OK`**:

- formato, clippy `-D warnings` y **99 pruebas**, todas en verde;
- doctests (0) y comprobación de la versión mínima 1.85;
- presupuesto de dependencias de ejecución: solo `windows`;
- `cargo audit`: sin vulnerabilidades; tres avisos de *yanked* en `serde`/`serde_core`/
  `serde_derive` que solo entran por `criterion` (dev), ya presentes antes de R4;
- `cargo deny`: avisos de licencias no encontradas en `deny.toml`, sin violaciones.

### Extremo a extremo del pipe (dry-run, directorio temporal)

Daemon arrancado con pipe, mutex y `--data-dir` únicos. Un cliente PowerShell pidió
`status`, luego `mode Performance`:

```text
STATUS={"Ok":true,"Error":null,"Status":{"Source":"Battery","BatteryPercent":93,
"RemainingMwh":44859,"FullChargeMwh":48051,"DischargeRateMw":20773,"Mode":"Auto",
"Profile":"Eco","Fluidity":"Calm","QueueLength":null,"DpcPercent":null,
"BrightnessPercent":-1,"TemperatureC":null,"ThermalThrottling":false,"ThermalKnown":false,
"IdleSeconds":1587.3,"ForegroundPid":3668,"ForegroundName":"WindowsTerminal",
"DaemonUptimeSeconds":1,"CpuTotalPercent":0,"ForegroundCpuPercent":100,
"ProjectedHours":2.16,"Watts":20.77}}
MODE=... "Mode":"Performance" ... "Profile":"Eco" ...
STATE={"At":"2026-12-09T21:00:02.3479592Z","Phase":"reconcile","Iteration":N,"UptimeMs":M}
EXIT=0
```

El cambio de modo se refleja en la respuesta y el latido se escribe cada segundo. Los
valores de batería, inactividad y primer plano son de este equipo en ese instante; lo que
se verifica es la forma, el origen y la coherencia, no el número.

### Snapshot real, copiado

Se copió `C:\ProgramData\Aura\snapshot.json` a un directorio temporal (el original no se
tocó) y se arrancó el daemon en dry-run:

```text
Aura daemon iniciado (dry-run).
Snapshot cargado: plan Aura 3f145968-4a13-42e6-b27d-15453dbd871f.
Modo remoto activo (pantalla sin bloquear).
Pipe escuchando en Aura.Real.Smoke.<guid>.
Overlay Eco (Auto · Battery → Eco).
Aura daemon detenido.
STATE={"At":"2026-12-09T21:02:35.1235564Z","Phase":"reconcile","Iteration":4,"UptimeMs":3025}
EXIT=0
```

### Persistencia del modo remoto

```text
> aura-probe remote --persist --seconds 1 --no-display --data-dir <tmp>
{"remote":{"persisted":true}}
{"remote":{"systemRequired":true,"displayRequired":false,"reason":"Aura: modo remoto"}}
{"remote":{"active":false}}
> aura-probe remote --off --data-dir <tmp>
{"remote":{"persisted":false}}
EXISTS=False
```

`remote.json` queda como `{"Enabled":true,"KeepDisplayOn":false}` y `--off` lo borra. El
daemon lo lee al arrancar y mantiene la solicitud de energía mientras vive.

### Guardas de arranque

```text
> aura-probe daemon --apply ...            (sin elevación)
Esta acción requiere una consola elevada (Administrador).
EXIT_APPLY=3

> aura-probe daemon ...                    (mientras otro tiene el mutex)
Aura ya se está ejecutando en esta máquina.
EXIT_DUP=2
EXIT_FIRST=0
```

## Decisiones y divergencias deliberadas

1. **Estado con la última muestra.** El pipe responde con la última muestra publicada por
   el sampler (≤2 s) más una lectura fresca de capacidad de batería. El oráculo relee todos
   los sensores por petición; aquí se evita bloquear el manejador del pipe. `ProjectedHours`
   y `Watts` se calculan con la capacidad fresca y la tasa de descarga de la muestra.
2. **Latido también en dry-run.** El oráculo solo lo escribe en modo real. R4 lo escribe en
   ambos para poder probar el vigilante y el cierre sin privilegios.
3. **Sin captura ni restauración en vivo.** El daemon solo lee `snapshot.json`, registra
   `AuraScheme` y sigue. No captura, no restaura y no reactiva el plan Aura todavía: eso
   pertenece a R5 y a la ventana coordinada.
4. **Hibernación decidida, no ejecutada.** La decisión se publica y se registra; ejecutarla
   exige una fase con opt-in explícito.
5. **EcoQoS coordinado diferido.** El daemon aplica boost y modo remoto, no el catálogo de
   procesos de `EcoQosCoordinator`.
6. **Modo remoto ortogonal.** `PowerCreateRequest` + `PowerSetRequest` no tocan el plan de
   energía ni el registro; la solicitud se libera al morir el proceso.

## Defectos encontrados y corregidos

1. **Cierre del pipe bloqueado.** `DisconnectNamedPipe` se llamaba con el candado del slot
   tomado y el hilo podía esperar ese mismo candado. Ahora se copia el handle, se suelta el
   candado, se desconecta fuera y se reintenta el cliente efímero con límite de 3 s. Si el
   hilo no termina, se suelta con aviso en vez de bloquear la salida del daemon.
2. **Etiqueta de integridad rechazada.** Si `CreateNamedPipeW` devuelve 1314, se reintenta
   solo con la DACL, como el oráculo; el pipe sigue funcionando.
3. **Alineación de `TOKEN_USER`.** El búfer de `GetTokenInformation` es de bytes; se copia
   con `read_unaligned` antes de leer el SID.
4. **Diario sin serialización.** El hilo del pipe y el bucle escriben el mismo archivo; se
   añadió un candado interno. Escribir sigue sin propagar errores.
5. **Cuarentena con extensión equivocada.** `with_extension` sustituía `.json`; ahora el
   destino es `snapshot.json.bad-yyyyMMdd-HHmmss`, igual que `JsonSnapshotStore`.
6. **Valores `must_use` ignorados.** Las liberaciones de boost en el cierre se descartaban
   sin declararlo; clippy `-D warnings` lo detectó y se corrigió.

## Lo que no se demuestra

- **Panel WPF real contra el daemon Rust.** El protocolo se probó con un cliente PowerShell;
  falta conectar el panel .NET y comprobar reconexión, latencia y cierre.
- **Ruta `--apply` completa.** No hay consola elevada en esta sesión. La guarda de elevación
  está probada (salida 3) y `LiveActuator` se verificó por separado en R3, pero el daemon
  real con boost sobre el primer plano no se ejecutó.
- **Reversión destructiva.** `capture() → cambiar → restore()` sobre el equipo real sigue
  pendiente: el producto instalado está activo y su snapshot no se puede pisar sin respaldo.
- **Hibernación automática**, soak térmico, vatios de W2, cuelgue de 47 h y validación en un
  segundo equipo.
- **`powercfg /requests`** como evidencia: exige administrador.
- Firma de código y CI: no hay remoto ni certificado.

## Commits

```
9c66ead  feat(daemon): daemon nativo Rust con pipe v1, latido y modo remoto
36a7270  feat(engine): actuador generico y muestreo compartido para el daemon
```

## Medición de referencia del daemon

Release, dry-run, 3×60 s en AC, este equipo (2026-12-10): **17,68 MB de working set**,
**8,43 MB privados**, 258 handles, 9 hilos y 38 módulos, estable; CPU por debajo de la
resolución de 10 s (<0,1 % de un núcleo). La consulta de capacidad de diseño por SetupAPI
se eliminó porque nadie la leía: el working set bajó de 18,48 a 17,68 MB (−4,3 %).

El presupuesto P3 original (**RSS ≤ 8 MB**) era inalcanzable con PDH/WMI documentados; se
redefinió con la medición del suelo delante a **≤ 18 MB WS / ≤ 8,6 MB privados**, con una
puerta de regresión de 20 MB / 9 MB. Detalle y composición por subsistema:
`docs/reports/2026-12-10-presupuesto-memoria-daemon.md` y `docs/ESTADO.md` §10.

## Siguiente: R5

1. **Puerta formal de R4** en ventana coordinada: panel WPF contra el daemon Rust, reinicio
   real, `--apply` con boost y `capture → cambiar → restore` con respaldo previo.
2. **Sombra de 72 h** con ambos motores (el .NET gobierna, el Rust decide en dry-run) y cero
   divergencias; reversión automática si hay 3 fallos en 24 h.
3. Reactivación del plan Aura al arrancar y reconciliación del snapshot en modo real.
4. EcoQoS coordinado y ejecución de la hibernación con opt-in.
5. Después: R6 panel Rust, R7 instalador/firma y R8 retirada del .NET a `legacy/`.
