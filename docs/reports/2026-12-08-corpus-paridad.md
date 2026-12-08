# Aura — Corpus de paridad v1: la decisión congelada

Fecha: 2026-12-08 (UTC; la grabación empieza el 2026-12-07 por la noche en hora local, −03:00)
Equipo: Dell Latitude 5400 · i5-8265U (4C/8T) · Windows 11 build 26220 · Aura 0.0.1
Rama: `experiment/corpus` (base `e4a0fd0`)

Objetivo: fijar en un archivo lo que Aura decide de verdad, tick a tick, para que cualquier
reescritura —Rust incluida— tenga que reproducirlo al 100 %. No es un banco de rendimiento: es un
contrato ejecutable.

## Qué se construyó

| Pieza | Archivo | Qué hace |
|---|---|---|
| Decisión por tick | `src/Aura.Core/Governor/GovernorDecision.cs` + `Governor.LastDecision` | Publica modo, perfil aplicado y deseado, fluidez, brillo, EcoQoS, boost, hibernación y motivo. Sin esto habría que deducir la decisión de sus efectos. |
| Mapeo de boost | `Governor.ResolveBoost` | Separa el cálculo puro de la clase de prioridad del actuador, para poder grabarlo sin tocar nada. |
| Formato | `src/Aura.Core/Corpus/CorpusRecords.cs` + `CorpusFormat.cs` | JSONL v1: cabecera con configuración y hardware, una línea por muestra, hash SHA-256 de la config efectiva. |
| Grabador | `src/Aura.Core/Corpus/CorpusRecorder.cs` | 1 Hz, mismos sensores que el daemon, `DryRunActuator`, sin mutex y sin pipe. |
| Verificador | `src/Aura.Core/Corpus/CorpusVerifier.cs` | Recalcula la decisión con los sensores grabados y el reloj grabado; compara 14 campos. |
| CLI | `aura corpus --seconds N --out ruta` · `aura corpus --from ruta --verify` | Graba y verifica. Resumen de coste por fases al terminar. |
| Identidad | `src/Aura.Core/ProductInfo.cs` | Una sola versión para la CLI y la cabecera del corpus. |

## El contrato: qué decide Aura en un tick

El orden importa y es el del código (`Governor.TickAsync`). Cualquier reescritura debe respetarlo,
incluidos los relojes internos:

1. **Lectura**: `ISensorSource.Read()` una vez. Un sensor que falla no aborta: llega como "sin dato".
2. **Pausa**: si el modo es `Pause`, libera boost y EcoQoS y no decide nada más. Motivo: `pausado`.
3. **Hibernación**: `batería >= 0 && batería <= BatteryCriticalPercent` (5 %) → evento de hibernación.
4. **Fluidez** (`FluidityGuard`, máquina de estados con permanencia):
   - Crítica si cola ≥ 8 **o** DPC ≥ 12 %.
   - Alta si cola ≥ 4 **o** DPC ≥ 5 %.
   - Entrada: 3 s de permanencia (`PressureEnterDwell`). Salida: 15 s (`PressureReleaseDwell`).
   - Banda muerta entre "normalizado" y el umbral de entrada: no cambia nada.
   - Sin datos (cola y DPC nulos): fail-open, se mantiene el nivel.
5. **Perfil deseado**:
   - `Performance` forzado por modo; `Eco` forzado por modo.
   - AC: `Performance`, salvo térmica → `Balanced`.
   - Batería: `Eco`, salvo térmica → `Balanced`, salvo demanda activa → `Performance`.
   - Térmica: motivo ACPI térmico/PROCHOT (`0x09`) **o** temperatura ≥ 90 °C, sostenido 5 s para
     enclavar; se suelta con temperatura ≤ 80 °C (o sin lectura) o sin motivo.
   - Demanda (solo batería, con batería > 25 % o desconocida): carga de primer plano ≥ 20 %
     **o** (usuario activo y CPU total ≥ 50 %), sostenida 2 s → `Performance` durante 20 s
     renovables en cada tick.
6. **Aplicación**: aplica si es el primer tick, si el modo cambió o si el perfil deseado difiere y
   pasaron 5 s desde el último cambio (o hay demanda activa). Si no puede cambiar, motivo
   `histéresis`.
7. **Brillo**: objetivo por modo (AC 90 %, batería 55 %); en batería con inactividad ≥ 2 min baja a
   30 %. Cede el control 30 min si el usuario lo mueve más de 2 puntos (y pasaron 8 s desde el
   último cambio de Aura). Si cede, no hay objetivo (`brightnessTarget: null`).
8. **EcoQoS**: activo solo en batería, con `EnableEcoQos`, perfil deseado ≠ `Performance` y modo ≠
   `Performance`. Se refuerza cuando la fluidez no es `Calm`.
9. **Boost del primer plano**: solo en AC, con usuario activo, PID > 0 y modo Auto/Performance.
   Clase `above` por defecto, `high` si se configura; `off` lo desactiva.
10. **Reconciliación**: cada 60 s comprueba el overlay real; si difiere, espera 30 s de gracia y lo
    reaplica.

## Formato JSONL v1

Una cabecera y una muestra por línea. UTF-8 sin BOM, saltos `\n`, fechas ISO-8601 con offset.
El orden de propiedades es el del ejemplo y forma parte del contrato.

### Cabecera

```json
{"v":1,"kind":"header","aura":"Aura","auraVersion":"0.0.1","startedAt":"…","hz":1,"dryRun":true,
 "sensorSource":"SystemSensorSource","configHash":"sha256:…","config":{…},"hardware":{…},"notes":"…"}
```

| Campo | Tipo | Contenido |
|---|---|---|
| `v` | int | Versión del formato. Hoy `1`; el lector rechaza cualquier otra. |
| `kind` | string | `header` |
| `aura` / `auraVersion` | string | Producto y versión (`Aura`, `0.0.1`). |
| `startedAt` | ISO-8601 | Inicio de la grabación, con offset. |
| `hz` | int | Muestras por segundo (1). |
| `dryRun` | bool | Siempre `true`: el corpus no aplica nada. |
| `sensorSource` | string | `SystemSensorSource`, la misma fuente que el daemon. |
| `configHash` | string | `sha256:` + SHA-256 de `config` serializada en camelCase. |
| `config` | object | `AuraConfig` **completa**, la política efectiva con la que se grabó. La verificación usa esta y no la de la máquina. |
| `hardware` | object | `cpu`, `physicalCores`, `logicalProcessors`, `ramGb`, `machine`, `os`, `osBuild`, `host` (WMI de solo lectura). |
| `notes` | string | Texto libre. |

### Muestra

```json
{"v":1,"kind":"sample","i":0,"at":"…+01:00","input":{"mode":"Auto"},
 "sensors":{…},"decision":{…},"cost":{"sensorMs":1.9,"tickMs":0.2},"errors":null}
```

Primera muestra real del corpus, tal cual está en la línea 2 (así se ve el contrato completo,
con `null` en lo que el sensor aún no sabía y `cost` como única telemetría):

```json
{"v":1,"kind":"sample","i":0,"at":"2026-12-07T22:22:27.7283547-03:00","input":{"mode":"Auto"},"sensors":{"source":"Ac","batteryPercent":100,"dischargeRateMw":null,"cpuTotalPercent":0,"foregroundCpuPercent":0,"foregroundPid":2640,"foregroundExe":"Traycer","userActive":true,"idleSeconds":0.062,"brightnessPercent":90,"temperatureC":null,"throttleReasons":null,"throttleKnown":false,"cpuQueueLength":null,"dpcPercent":null,"processCount":198},"decision":{"mode":"Auto","profile":"Performance","desiredProfile":"Performance","fluidity":"Calm","brightnessTarget":90,"brightnessApplied":true,"brightnessManual":false,"ecoQosEnabled":false,"ecoQosUnderPressure":false,"boostWanted":true,"boostLevel":"AboveNormal","hibernateRequested":false,"reason":"Auto · Ac → Performance","actuatorCalls":["overlay:ded574b5-45a0-4f42-8737-46345c09c238","brightness:90"]},"cost":{"sensorMs":23.514,"tickMs":13.038},"errors":null}
```

| Campo | Tipo | Origen | ¿Alimenta al Governor? |
|---|---|---|---|
| `i` | int | Índice desde 0. | — |
| `at` | ISO-8601 con offset | Reloj congelado del tick. | Sí (reloj) |
| `input.mode` | enum | Modo antes del tick. | Sí |
| `sensors.source` | `Ac` \| `Battery` \| null | `GetSystemPowerStatus` + `CallNtPowerInformation`. | Sí |
| `sensors.batteryPercent` | int \| null | Ídem; `null` cuando el sensor no da porcentaje. | Sí |
| `sensors.dischargeRateMw` | int \| null | Driver de batería (solo en batería). | No (contexto) |
| `sensors.cpuTotalPercent` | double \| null | `GetSystemTimes` (delta). | Sí |
| `sensors.foregroundCpuPercent` | double \| null | `TotalProcessorTime` del PID en foco. | Sí |
| `sensors.foregroundPid` | int \| null | `GetForegroundWindow` + `GetWindowThreadProcessId`. | Sí |
| `sensors.foregroundExe` | string \| null | Nombre del proceso en foco. | No (contexto) |
| `sensors.userActive` | bool \| null | `GetLastInputInfo` < 2 s. | Sí |
| `sensors.idleSeconds` | double \| null | `GetLastInputInfo`. | Sí |
| `sensors.brightnessPercent` | int \| null | `WmiMonitorBrightness` (caché 5 s). | Sí |
| `sensors.temperatureC` | double \| null | `MSAcpi_ThermalZoneTemperature` (caché 10 s). | Sí |
| `sensors.throttleReasons` | uint \| null | `\Thermal Zone Information(*)\Throttle Reasons` (PDH, refresco 5 min). | Sí |
| `sensors.throttleKnown` | bool | Si hay muestra de throttle. | Sí |
| `sensors.cpuQueueLength` | double \| null | `\System\Processor Queue Length` (PDH). | Sí |
| `sensors.dpcPercent` | double \| null | `\Processor Information(_Total)\% DPC Time` (PDH). | Sí |
| `sensors.processCount` | int \| null | `Process.GetProcesses()`. | No (contexto) |
| `decision.mode` | enum | Modo después del tick. | Salida |
| `decision.profile` | enum | Perfil vigente tras el tick. | Salida |
| `decision.desiredProfile` | enum | Lo que el resolvedor pidió (puede no aplicarse por histéresis). | Salida |
| `decision.fluidity` | `Calm` \| `Elevated` \| `Critical` | FluidityGuard. | Salida |
| `decision.brightnessTarget` | int \| null | Objetivo de brillo; `null` si Aura cedió el control. | Salida |
| `decision.brightnessApplied` | bool | Si se llamó a `SetBrightnessAsync` en este tick. | Salida |
| `decision.brightnessManual` | bool | Control manual vigente. | Salida |
| `decision.ecoQosEnabled` | bool | Argumento `enable` de `SyncAsync`. | Salida |
| `decision.ecoQosUnderPressure` | bool | Argumento `underPressure`. | Salida |
| `decision.boostWanted` | bool | Si corresponde elevar el primer plano. | Salida |
| `decision.boostLevel` | `AboveNormal` \| `High` | Clase que se usaría. | Salida |
| `decision.hibernateRequested` | bool | Batería crítica en este tick. | Salida |
| `decision.reason` | string | `LastReason` textual (incluye `histéresis` y `pausado`). | Salida |
| `decision.actuatorCalls` | string[] | Llamadas al actuador en orden (`overlay:<guid>`, `brightness:<n>`), siempre sobre DryRun. | Salida |
| `cost.sensorMs` / `cost.tickMs` | double | Milisegundos de pared de la lectura y del tick. | — |
| `errors` | string[] \| null | Fallos de sensor del tick; `sensors` pasa a `null`. | — |

### Mapeo `null` → `SensorSnapshot`

Un único traductor (`CorpusSensors.ToSnapshot`) usado por el grabador y por el verificador, para
que no puedan divergir:

| Campo | Valor por defecto |
|---|---|
| `source` | `Battery` (nunca se sube a rendimiento por suposición) |
| `batteryPercent` / `brightnessPercent` | `-1` (sin dato) |
| `foregroundPid` | `0` |
| `cpuTotalPercent` / `foregroundCpuPercent` / `idleSeconds` | `0` |
| `userActive` | `false` |
| `temperatureC` / `cpuQueueLength` / `dpcPercent` / `dischargeRateMw` | `null` |
| `throttleReasons` / `throttleKnown` | `0` / `false` |

Si la lectura completa falla, la muestra lleva `sensors: null` y `errors: ["…"]`; la decisión se
calcula con ese mismo marcador y sigue siendo verificable.

### Invariantes de reproducibilidad

- **Reloj congelado por tick**: el gobernador lee la hora varias veces por tick (histéresis,
  gracia de brillo, reconciliación). El grabador le da un reloj que devuelve el mismo instante en
  todas las lecturas; `at` es ese instante y la verificación lo inyecta tal cual.
- **Mismo estado inicial**: `Auto`, perfil `Eco`, sin aplicar, `_forceApply = true`, sin demanda,
  sin térmica enclavada, brillo aplicado desconocido.
- **Mismo actuador**: `DryRunActuator` arranca con overlay `Eco` y brillo 50; la verificación crea
  uno nuevo, así que las llamadas se reproducen idénticas.
- **Configuración incrustada**: la verificación usa `header.config`, no la de la máquina. Un
  corpus de otra versión de la política sigue siendo verificable, y el hash detecta ediciones.

## Resultados

### Corpus canónico (600 s en AC)

```
Aura corpus verify · artifacts\corpus\aura-corpus-2026-12-08-ac-600s.jsonl
  versión 1 · 600 muestras · config sha256:3f09c4ae…31bd (íntegra)
  campos comparados: 14 · desaciertos: 0
```

| Campo | Aciertos |
|---|---|
| `mode` · `profile` · `desiredProfile` | 600/600 |
| `fluidity` · `brightnessTarget` | 600/600 |
| `brightnessApplied` · `brightnessManual` | 600/600 |
| `ecoQosEnabled` · `ecoQosUnderPressure` | 600/600 |
| `boostWanted` · `boostLevel` | 600/600 |
| `hibernateRequested` · `reason` · `actuatorCalls` | 600/600 |

**8 400 comparaciones, 0 desaciertos.** El recálculo se hizo con la configuración incrustada en la
cabecera, un `Governor` nuevo y un `DryRunActuator` nuevo: ni el estado de la máquina ni el del
proceso anterior influyen.

Qué contiene el corpus (contado con el propio JSONL):

| Hecho | Valor |
|---|---|
| Ventana | `2026-12-07T22:22:27.728-03:00` → `2026-12-07T22:32:26.727-03:00` (599,0 s) |
| Modo / fuente | 600 `Auto` · 600 `Ac` (batería 100 %, cargando) |
| Perfil | 600 `Performance` (AC sin térmica), 0 transiciones |
| Fluidez | 581 `Calm` · 19 `Critical` |
| Episodio de presión | muestras 110–128: cola 38 y CPU 100 %; entra en `Critical` y **se queda 15 s más** tras normalizarse (dwell de salida) |
| Boost del primer plano | 497 `true/AboveNormal` · 103 `false` (usuario inactivo, `idleSeconds` > 2 s) |
| EcoQoS | 581 `false/false` · 19 `false/true` (refuerzo por presión; desactivado por estar en AC) |
| Brillo | objetivo 90 % en las 600 muestras; aplicado solo en la primera |
| Llamadas al actuador | 2 en total (`overlay:<guid>`, `brightness:90`), ambas del primer tick |
| Sensor caído | 0 muestras con `sensors: null` |
| Sondas sin calentar | muestra 0 con `cpuQueueLength`, `dpcPercent` y `throttleReasons` nulos (PDH) |
| Primer plano | `Traycer`, `opencode-desktop`, `chrome`, `Zed` |
| Temperatura | `null` en las 600 (este Dell no expone `MSAcpi_ThermalZoneTemperature`) |
| Throttle | `0` conocido en 599 muestras |

El corpus no es un paseo: contiene un episodio de presión real con entrada y salida por permanencia,
y el encendido/apagado del boost por inactividad. Es justo el tipo de estado temporal que una
reescritura rompe si no copia los relojes internos.

### Verificación secundaria (120 s)

```
campos comparados: 14 · desaciertos: 0   (120 muestras, 1 680 comparaciones)
```

Sirve para dos cosas: confirma que la reproducibilidad no depende de una grabación concreta y
aporta el segundo punto de la medida de coste de abajo.

## Coste del muestreo

Dos grabaciones independientes, medidas con `Process.TotalProcessorTime` del propio proceso (lo que
enseña el Administrador de tareas) frente al reloj de pared:

| Duración | Muestras | CPU | Reloj | % de un núcleo | % del equipo (8 hilos) | CPU por muestra |
|---|---|---|---|---|---|---|
| 600 s | 600 | 7,016 s | 599,042 s | **1,171 %** | **0,146 %** | 11,693 ms |
| 120 s | 120 | 3,156 s | 119,042 s | 2,651 % | 0,331 % | 26,302 ms |
| 60 s | 60 | 2,859 s | 59,051 s | 4,842 % | 0,605 % | 47,656 ms |

Las tres crecen al acortar la grabación: hay un coste fijo por proceso que no escala con las
muestras. Ajustando una recta con los dos extremos:

```
marginal = (7,016 − 3,156) / (600 − 120) = 8,04 ms de CPU por muestra
fijo     = 3,156 − 120 × 0,00804       ≈ 2,19 s por proceso
```

Es decir: **en régimen, 8,0 ms de CPU por muestra, un 0,80 % de un núcleo y un 0,10 % del equipo a
1 Hz**; el resto de las grabaciones cortas es el arranque (PDH/WMI/GC) que se paga una vez.

Desglose medido por fase (suma de CPU entre marcas, no de reloj):

| Fase | 600 s | Por muestra | 120 s | Por muestra |
|---|---|---|---|---|
| Sensores (`ISensorSource.Read`) | 4,047 s | 6,745 ms | 0,734 s | 6,117 ms |
| Contexto (`GetProcessById`, `GetProcesses`) | 0,406 s | 0,677 ms | 0,172 s | 1,433 ms |
| Decisión (`Governor.TickAsync`) | 0,031 s | **0,052 ms** | 0,047 s | 0,392 ms |
| Bucle, escritura y trabajo en segundo plano | 2,531 s | 4,218 ms | 2,203 s | 18,358 ms |

La conclusión práctica: **decidir cuesta 0,05 ms; leer el sistema cuesta 6,7 ms**. Optimizar el
gobernador es irrelevante para el consumo; el presupuesto está en los sensores (WMI de brillo y
PDH). El tick es más caro en la grabación de 120 s solo por JIT del primer tick.

Reloj por muestra (no CPU): lectura de sensores 16,3 ms de media y 253,6 ms el peor caso (consulta
WMI de brillo); tick 0,031 ms de media y 13,0 ms el primero. Con presupuesto de 1 000 ms por
muestra, el peor caso usa el 25 % y no se pierde ninguna muestra (600 de 600 a 1 Hz durante 599 s).

## Corpus congelado

| | |
|---|---|
| Ruta | `artifacts\corpus\aura-corpus-2026-12-08-ac-600s.jsonl` |
| Tamaño | 529 458 bytes (517,049 KB) |
| SHA-256 | `a5dee73b50123e7b3aefd595d3fd844fb984f7d8d32f28ad641ef2e178d842ae` |
| Líneas | 601 (1 cabecera + 600 muestras) |
| UTF-8 | sin BOM, saltos `\n`, 879 bytes por muestra |

El hash sale igual por dos vías: lo imprime el grabador al cerrar el archivo y lo recalcula
`Get-FileHash -Algorithm SHA256` sobre el archivo en disco.

`artifacts/` está en `.gitignore`, así que el corpus **no** se versiona (529 KB de datos de
máquina). Lo que se versiona es el formato, el grabador, el verificador, las pruebas y este hash.

Reproducirlo:

```powershell
dotnet publish src/Aura.Cli/Aura.Cli.csproj -c Release -o .\publish
.\publish\Aura.Cli.exe corpus --seconds 600 --out artifacts\corpus\aura-corpus-2026-12-08-ac-600s.jsonl
.\publish\Aura.Cli.exe corpus --from artifacts\corpus\aura-corpus-2026-12-08-ac-600s.jsonl --verify
```

El hash no será el mismo: los sensores de otra máquina y otro momento son otros datos. Lo que sí
será idéntico es la verificación: **0 desaciertos sobre el corpus grabado**.

## Pruebas

```
dotnet test -c Release --nologo
Correctas! - Con error: 0, Superado: 157, Omitido: 0, Total: 157, Duración: 890 ms
```

150 pruebas previas + 7 nuevas en `tests/Aura.Core.Tests/CorpusTests.cs`:

| Prueba | Qué fija |
|---|---|
| `Jsonl_RoundTripsHeaderAndSamplesWithoutLosingPrecision` | Cabecera y muestras sobreviven ida y vuelta sin perder un decimal; 3 líneas, `\n`, sin `\r`. |
| `BatteryAndNoBatterySamples_MapToSnapshotsAndRoundTrip` | Con batería y sin batería (`-1` → `null` → `-1`); el gobernador decide igual y la verificación pasa. |
| `BrokenSensor_RecordsNullAndKeepsSampling` | Un sensor que lanza excepción no corta la grabación: `sensors: null` + `errors`, y la muestra sigue siendo verificable. |
| `Verify_SyntheticThreeLineCorpus_ReportsZeroMismatches` | Corpus sintético de 3 líneas: 14 campos, 0 desaciertos, config íntegra. |
| `Verify_DetectsASingleTamperedDecisionField` | Un campo alterado en una muestra produce exactamente 1 desacierto, con índice, campo y valores. |
| `ConfigWithProcessRules_RoundTripsAndKeepsHashIntact` | `processRules` (lista polimórfica) sobrevive al JSON y el hash de configuración no cambia. |
| `UnsupportedVersion_IsRejected` | Un `v` distinto de 1 se rechaza con `InvalidDataException`. |

Las 150 previas siguen verdes: el único cambio de comportamiento es que `Governor` ahora expone
`LastDecision`, calculado con el mismo código que ya decidía.

## Límites y notas

- **El corpus es de AC.** No contiene batería, térmica, pausa, atenuación por inactividad ni
  cesión de brillo: en esta máquina no se puede cambiar la alimentación por software. Esos caminos
  están cubiertos por pruebas unitarias, no por el corpus. Para paridad completa hacen falta dos
  corpus más: uno en batería (hasta 5 % para hibernación) y uno con carga térmica real.
- **`temperatureC` es `null` en todo el corpus**: este Dell no publica `MSAcpi_ThermalZoneTemperature`.
  La rama térmica no se puede ejercer aquí ni con otro software.
- **Un solo perfil (`Performance`)**: en AC el perfil no cambia. Lo que varía de verdad es la
  fluidez (entrada y salida por permanencia) y el boost (actividad del usuario), que es donde una
  reescritura suele fallar.
- **El primer tick es especial**: `_forceApply` aplica overlay y brillo; por eso hay exactamente 2
  llamadas al actuador en 600 muestras. La reconciliación de 60 s no reaplica porque el DryRun
  mantiene el estado.
- **`DryRunActuator`, sin mutex y sin pipe**: el corpus no escribe registro, energía, brillo ni
  prioridades, y no habla con el daemon instalado. El Aura instalado (PID 14940) siguió vivo
  durante y después de las grabaciones; sus archivos en `C:\ProgramData\Aura` los escribe él.
- **La verificación compara decisiones, no bytes.** Una reescritura tiene que producir los 14
  valores de cada tick; el orden de claves o los espacios del JSON pueden diferir sin romper nada.
- **Muestras con huecos son válidas.** La muestra 0 llega con PDH sin calentar; el `PressureSensor`
  necesita ~6 s y el throttle ~12 s. Se graban como `null`, no se inventan.
- **Un corpus viejo se verifica con su política**, no con la del equipo: por eso el hash de la
  configuración incrustada detecta ediciones sin invalidar corpus de versiones anteriores.

## Cómo se reproduce

```powershell
# 1. Publicar (los procesos hijos necesitan el exe, no "dotnet run")
dotnet publish src/Aura.Cli/Aura.Cli.csproj -c Release -o .\publish

# 2. Grabar 10 minutos en AC a 1 Hz (DryRun: no aplica nada)
.\publish\Aura.Cli.exe corpus --seconds 600 --out artifacts\corpus\<nombre>.jsonl

# 3. Verificar: recalcula cada decisión con los sensores y el reloj grabados
.\publish\Aura.Cli.exe corpus --from artifacts\corpus\<nombre>.jsonl --verify
```

`artifacts/` está en `.gitignore`: el corpus no se versiona, su hash y el comando sí.