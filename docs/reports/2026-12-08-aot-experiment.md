# NativeAOT frente al JIT actual de Aura

Fecha: 2026-12-08 · Rama `experiment/aot` · Base `e4a0fd0`

## Pregunta

¿Puede NativeAOT sustituir hoy al .NET JIT de Aura, o Rust gana con argumentos?
Presupuesto de referencia: **RSS ≤ 8 MB**, **arranque ≤ 30 ms**, **decisión ≤ 50 µs**.

## Protocolo

- Equipo en uso por el usuario: Dell Latitude 5400 (i5-8265U, 4C/8T, 16 GB), Windows 11 26220 x64.
- El producto instalado y su daemon (PID 14940, pipe `Aura.Agent.v1`, mutex `Global\Aura.Agent`) **no se tocaron**: ni se detuvo, ni se reinstaló, ni se arrancó un segundo daemon.
- JIT medido: `dotnet publish src\Aura.Cli -c Release -r win-x64 --self-contained true -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true -o artifacts\publish`
- AOT medido: `dotnet publish src\Aura.Cli -c Release -r win-x64 -p:PublishAot=true -p:StripSymbols=true -p:InvariantGlobalization=true -o artifacts\publish-aot`
- Arranque: 20 procesos nuevos por binario (`version`), cronómetro de pared de `Process.Start` a `WaitForExit`. Script: `scripts\measure-aot.ps1`.
- RSS: `Process.PeakWorkingSet64` sondeado cada milisegundo mientras el proceso vive; en Windows ese valor sale de `GetProcessMemoryInfo` (`PROCESS_MEMORY_COUNTERS_EX.PeakWorkingSetSize`), que es el máximo real del SO, no una media. Para el `selftest` se lee `PeakWorkingSet64` del propio proceso.
- CPU: `Process.TotalProcessorTime`; el porcentaje se expresa sobre **un núcleo**.
- Suelo de medida: `cmd.exe /c exit 0` con el mismo script, 20 procesos: **mediana 66,3 ms**, RSS 5,09 MB. Ese es el coste de crear y observar un proceso en este equipo/entorno; ningún binario puede medir menos con este método.

### Comando de medida

```powershell
pwsh -NoProfile -File scripts\measure-aot.ps1 -Exe <exe> -Arguments "version" -Runs 20 -OutFile <salida>.json
pwsh -NoProfile -File scripts\measure-aot.ps1 -Exe <exe> -Arguments "status"  -Runs 3  -OutFile <salida>.json
& <exe> selftest --seconds 20
```

`selftest` (comando oculto añadido en `Program.cs`) construye el `Governor` real con `DryRunActuator` y `SystemSensorSource`, descarta un tick de calentamiento y ejecuta 20 ticks a 1 Hz, sin mutex ni pipe. Publica una línea JSON con p50/p95 del tick, de la lectura de sensores y de la decisión (tick − sensores), RSS pico, CPU y perfil final. Usa `new AuraConfig()` y `NullJournal` para que JIT y AOT carguen exactamente lo mismo y para no escribir en el diario del producto.

## Números medidos

| Métrica | JIT self-contained | NativeAOT | Presupuesto | Comando |
|---|---:|---:|---:|---|
| Tamaño del ejecutable | 68.313.498 B (65,2 MB) | 9.207.296 B (8,8 MB) | — | `Get-Item ... .Length` |
| Arranque `version` p50 (20 procesos) | **146,9 ms** | **96,0 ms** | ≤ 30 ms | `measure-aot.ps1 -Arguments version` |
| Arranque p95 | 3.170,3 ms (1.ª ejecución, extracción) · 214,6 ms sin la 1.ª | 105,2 ms | ≤ 30 ms | idem |
| Suelo nativo (`cmd.exe`) p50 | 66,3 ms | 66,3 ms | — | `measure-aot.ps1 -Exe C:\Windows\System32\cmd.exe -Arguments '/c exit 0'` |
| Arranque por encima del suelo | 80,6 ms | 29,7 ms | — | resta de las dos filas |
| RSS pico `version` | 23,7 MB | 12,4 MB | ≤ 8 MB (daemon) | idem |
| RSS pico `status` | **43,3 MB** | **18,6 MB** | ≤ 8 MB | `measure-aot.ps1 -Arguments status` |
| CPU de `status` (mediana) | 1.156 ms | 406 ms | — | idem |
| Pared de `status` (mediana) | 935 ms | 414 ms | — | idem |
| `selftest` tick p50 / p95 | 17,151 / 224,305 ms | 2,424 / 8,113 ms | — | `Aura.Cli.exe selftest --seconds 20` |
| Lectura de sensores p50 / p95 | 17,118 / 224,256 ms | 2,412 / 8,098 ms | — | idem |
| **Decisión** (tick − sensores) p50 / p95 | **0,042 / 1,390 ms** | **0,011 / 0,027 ms** | ≤ 50 µs | idem |
| RSS pico `selftest` | 44,7 MB | 26,0 MB | ≤ 8 MB | idem |
| CPU del `selftest` (20 s) | 2.109 ms (10,6 % de un núcleo) | 922 ms (4,6 %) | — | idem |
| Tick de calentamiento | 171,05 ms | 9,42 ms | — | campo `warmupMs` |

### Lectura de los números

- **La decisión del gobernador ya cabe en 50 µs en JIT**: p50 42 µs. AOT la baja a 11 µs (4×), pero sobre un total de 17 ms por tick; el 99,8 % del tick son sensores, no lógica. Optimizar la decisión no mueve la aguja.
- **El tick JIT de 17 ms no es JIT**: es WMI. `ThermalSensor` devuelve `null` en este equipo y su caché solo se activa cuando hay valor (`_cachedTemperature is not null && ...`), así que **consulta WMI en cada tick**. AOT baja a 2,4 ms porque esas consultas WMI ya no funcionan (ver abajo), no porque sea más rápido.
- **Arranque**: AOT ahorra 50,9 ms de mediana (un 35 %). Frente al suelo de 66,3 ms del propio método de medida, el coste atribuible al runtime pasa de ~80 ms a ~30 ms. El presupuesto de ≤ 30 ms **no se cumple en pared** (96 ms), y con este método ni `cmd.exe` lo cumple.
- **RSS**: AOT recorta un 57 % en `status` (43,3 → 18,6 MB) y un 42 % en `selftest` (44,7 → 26,0 MB), pero se queda en 18,6–26 MB: **2,3× a 3,3× por encima del presupuesto de 8 MB**.

## Qué se rompe bajo NativeAOT (y por qué)

La publicación terminó con código 0 y estos avisos relevantes:

```
warning IL3050 / IL2026: System.Text.Json.JsonSerializer.Serialize<TValue>/Deserialize<TValue>
  (serialización por reflexión) — Program.cs (status --json, config, LoadConfig)
ILC: Method '[System.Management]System.Management.WbemContext..ctor()' will always throw
     because: Invalid IL or CLR metadata
ILC: Method '[System.Management]System.Management.WbemObjectTextSrc..ctor()' ...
ILC: Method '[System.Management]System.Management.WbemStatusCodeText..ctor()' ...
warning IL2104/IL3053: Aura.Cli, Aura.Core y System.Management producen avisos de recorte/AOT
```

Comprobación funcional (`scripts\aot-runtime-probe.ps1`, solo lectura):

| Comando | JIT | AOT | Causa |
|---|---|---|---|
| `version` | OK (0) | OK (0) | — |
| `config` | OK | **EXIT 1**: `Reflection-based serialization has been disabled` | `JsonSerializer` por reflexión |
| `status --json` | OK | **EXIT 1**: misma excepción | ídem (objetos anónimos) |
| `restore --dry-run` | OK | **EXIT 1**: misma excepción | deserializa `snapshot.json` |
| Historial de espera en `status` | lee `standby-history.jsonl` | aviso y «sin datos» | `StandbyLedger` usa `JsonSerializer` |
| Espejo de fluidez del daemon | «normal (daemon, hace 6 s)» | «sin datos» | `FluidityStateStore` usa `JsonSerializer` |
| Brillo (WMI `WmiMonitorBrightness`) | 90 % | **—** | COM de `System.Management` (IL inválido en ILC) |
| Temperatura (WMI ACPI) | no disponible en este equipo | no disponible | no concluyente: el equipo ya no la expone |
| Cola de CPU / DPC (PDH) | «0,0 hilos» | «sin muestra» en `status`; `probe` sí lee (cola 0,00 · DPC 0,51 %) | carrera de 300 ms contra la apertura del contador, no fallo de AOT |
| `pipe-test` | **EXIT 1**: `UnauthorizedAccessException` | **EXIT 1**: idem | el pipe `Aura.Agent.v1` pertenece al daemon instalado; no es un fallo de AOT |

Consecuencia de producto: bajo AOT **el daemon no podría arrancar en esta máquina**. En `DaemonAsync` se lee `snapshot.json` (`JsonSnapshotStore.LoadAsync`) antes del bucle y sin `try/catch`; con el archivo presente (lo está en `C:\ProgramData\Aura`) lanza la excepción de serialización y el proceso termina. Además `LoadConfig` rompería en cuanto exista `config.json`, y se perderían historial de espera, muestras de batería, espejo de fluidez y los informes de `bench`.

**El panel WPF (`Aura.App`, `UseWPF` + `UseWindowsForms`) queda fuera de cualquier caso AOT**: WPF no soporta NativeAOT en .NET 8 (ni trimming completo). El panel tendría que quedarse en JIT o reescribirse.

**PDH no es el problema, verificado**: `probe --seconds 5` da, en AOT, cola media 0,00 y DPC medio 0,51 % (en JIT, 0,20 y 0,43 %), así que los contadores P/Invoke (`PdhOpenQuery`, `PdhCollectQueryData`) funcionan bajo AOT. El «sin muestra» de `status` es la carrera de 300 ms contra la apertura en segundo plano del contador; el `selftest` y el `probe`, que esperan, sí leen. El `pipe-test` falla igual en JIT porque el pipe pertenece al daemon instalado: no es evidencia de nada sobre AOT.

Lo que **sí** funciona bajo AOT: `version`, `selftest`, lectura de batería por `CallNtPowerInformation`, CPU total, primer plano, inactividad, plan de energía (`PowerGetActiveScheme`), es decir, todo lo que es P/Invoke puro.

## ¿Y Rust?

No se midió Rust en este experimento; no hay cifras que presentar. Los argumentos, sobre la evidencia anterior:

- Los tres presupuestos son alcanzables en Rust: binario de pocos MB, arranque de milisegundos y RSS por debajo de 8 MB son el rango normal de un daemon nativo sin runtime. AOT no llega porque arrastra el runtime nativo de .NET (GC, excepciones, `System.Management`) y porque su arranque ya cuesta ~30 ms sobre el suelo.
- Rust no arregla por sí solo WMI/COM: `System.Management` habría que sustituirlo por COM directo (`windows` crate) o por APIs Win32 (`Pdh*`, `CallNtPowerInformation`, `PowerGetActiveScheme`, `WTS*`). Es trabajo real, pero acotado y documentado.
- El coste grande de Rust es el **panel**: WPF no existe en Rust. Habría que reescribirlo (Tauri, egui, WinUI vía COM) o dejarlo en .NET hablando por el pipe. Eso convierte «Rust gana» en una decisión de producto, no en un cambio de compilador.
- Para el daemon, el orden de magnitud importa: hoy el proceso pesa 43 MB y arranca en 147 ms; el presupuesto pide 8 MB y 30 ms. AOT deja 19–26 MB y 96 ms. Rust es la única vía creíble para cerrar esa distancia.

## Veredicto

**NativeAOT no sustituye hoy al JIT de Aura**: incumple RSS (18,6–26 MB) y arranque (96 ms), y rompe la persistencia JSON y los sensores WMI, que son el 90 % del valor del producto; solo sería viable tras migrar todo `System.Text.Json` a generadores de código, sustituir `System.Management` y aceptar que el panel WPF se queda fuera. **Si los presupuestos de 8 MB / 30 ms son requisito, Rust gana con argumentos** (runtime ausente, Win32 directo), a cambio de reescribir el panel y la capa WMI.

## Reproducir

```powershell
# JIT
dotnet publish src\Aura.Cli -c Release -r win-x64 --self-contained true -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true -o artifacts\publish

# AOT
dotnet publish src\Aura.Cli -c Release -r win-x64 -p:PublishAot=true -p:StripSymbols=true -p:InvariantGlobalization=true -o artifacts\publish-aot

pwsh -NoProfile -File scripts\measure-aot.ps1 -Exe artifacts\publish\Aura.Cli.exe -Arguments version -Runs 20
pwsh -NoProfile -File scripts\measure-aot.ps1 -Exe artifacts\publish-aot\Aura.Cli.exe -Arguments version -Runs 20
artifacts\publish\Aura.Cli.exe selftest --seconds 20
artifacts\publish-aot\Aura.Cli.exe selftest --seconds 20
pwsh -NoProfile -File scripts\aot-runtime-probe.ps1 -Exe artifacts\publish-aot\Aura.Cli.exe
```

Artefactos de las medidas: `artifacts/jit-version.json`, `artifacts/jit-status.json`, `artifacts/aot-version.json`, `artifacts/aot-status.json`, `artifacts/native-cmd.json`, `artifacts/aot-runtime.txt`.