# Aura en Rust — esqueleto `aura-probe` (sensores y coste)

- **Fecha:** 2026-12-08
- **Rama:** `experiment/rust` (base `e4a0fd0`)
- **Worktree:** `C:\Users\Admin\Documents\Proyecto predeterminado\Aura-rust`
- **Crate:** `rust/aura-probe` (`aura-probe` v0.1.0, edition 2024)
- **Toolchain:** rustc 1.95.0 (59807616e 2026-04-14), host `x86_64-pc-windows-msvc`, cargo 1.95.0
- **Objetivo:** decidir con números si la reescritura del daemon se justifica. Nada de este crate actúa sobre el sistema: solo lee.

---

## 1. Qué se ha construido

Un binario con tres subcomandos:

| Subcomando | Qué hace |
|---|---|
| `probe [--no-design]` | Una línea JSON con todos los sensores. `--no-design` omite la consulta estática de capacidad de diseño. |
| `bench [--iters N]` | Coste de cada sensor y de la lectura completa (por defecto 50 iteraciones). |
| `version` | Versión y arquitectura. |

Sensores implementados (solo APIs de consulta, cero elevación, cero escrituras):

| Dato | API |
|---|---|
| % batería, AC | `GetSystemPowerStatus` |
| Carga completa / restante / tasa | `CallNtPowerInformation(SystemBatteryState)` → `SYSTEM_BATTERY_STATE` |
| Capacidad de diseño | `SetupDiGetClassDevsW` + `IOCTL_BATTERY_QUERY_TAG` + `IOCTL_BATTERY_QUERY_INFORMATION` → `BATTERY_INFORMATION.DesignedCapacity` |
| Primer plano (exe, PID, ruta) | `GetForegroundWindow` + `GetWindowThreadProcessId` + `OpenProcess` + `QueryFullProcessImageNameW` |
| Inactividad | `GetLastInputInfo` + `GetTickCount64` |
| Nº de procesos | `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS)` |
| Núcleos lógicos/físicos | `std::thread::available_parallelism` + `GetLogicalProcessorInformationEx(RelationProcessorCore)` |
| RAM total | `GlobalMemoryStatusEx` |
| PID, RSS actual/pico, CPU | `GetCurrentProcessId`, `GetProcessMemoryInfo`, `GetProcessTimes` |

**Nota de diseño:** `SYSTEM_BATTERY_STATE` **no** expone capacidad de diseño (solo `MaxCapacity` = carga completa). Por eso la de diseño se lee por IOCTL de batería, una sola vez al arrancar: es un valor estático y no tiene sentido pagarlo en cada ciclo.

### JSON de ejemplo (salida real)

```json
{"schema":1,"battery":{"percent":100,"ac_online":true,"charging":false,"design_mwh":50992,"full_charge_mwh":48051,"remaining_mwh":48051,"rate_mw":null},"foreground":{"exe":"Zed.exe","pid":9432,"path":"C:\\Users\\Admin\\AppData\\Local\\Programs\\Zed\\Zed.exe"},"idle_seconds":0.016,"process_count":197,"cpu":{"logical":8,"physical":4},"ram_total_bytes":32076812288,"self":{"pid":10296,"rss_bytes":7233536,"peak_rss_bytes":7720960,"cpu_ms":0.000},"internal_ms":7.625}
```

Notas: `rate_mw` es `null` porque `SYSTEM_BATTERY_STATE.Rate` vale 0 cuando el equipo está en AC (comportamiento documentado, no un fallo). `charging:false` con AC al 100 % es correcto.

### `Cargo.toml` final

```toml
[package]
name = "aura-probe"
version = "0.1.0"
edition = "2024"
description = "Esqueleto de sensores del daemon Aura en Rust (solo medidas)"
publish = false

[dependencies]
windows = { version = "0.101.0", features = [
    "Win32_Foundation", "Win32_Security",
    "Win32_Devices_DeviceAndDriverInstallation", "Win32_Storage_FileSystem",
    "Win32_System_Power", "Win32_System_Threading", "Win32_System_ProcessStatus",
    "Win32_System_Diagnostics_ToolHelp", "Win32_System_SystemInformation",
    "Win32_System_IO", "Win32_UI_WindowsAndMessaging",
    "Win32_UI_Input_KeyboardAndMouse",
] }

[profile.release]
opt-level = 3
lto = "fat"
codegen-units = 1
panic = "abort"
strip = "symbols"
```

Una sola dependencia directa (`windows` 0.101.0, 17 crates transitivas, todas de Microsoft/syn/proc-macro2). Sin runtime, sin async, sin allocadores alternativos.

### JSON a mano vs `serde_json` (medido, no estimado)

Se compiló una copia del crate en `%TEMP%\opencode\aura-probe-serde` añadiendo un subcomando `probe-json` que serializa el mismo contenido con `serde_json::json!`:

| Variante | exe release |
|---|---|
| Escritura manual | **175.104 B** |
| Con `serde_json` | 213.504 B |

Coste marginal: **+38.400 B (+21,9 %)**. Es menos de lo esperado. Se mantiene la escritura manual porque el esquema es fijo y ya está escrita, pero **el argumento de tamaño es secundario**: lo que decide es no arrastrar `serde` + `serde_json` (y sus dependencias de build) para formatear una tabla de 40 campos que ya está escrita. Una tabla de 40 campos no justifica una librería; el día que el IPC necesite esquemas versionados, `serde` es perfectamente asumible.

---

## 2. Medidas

Equipo: Dell Latitude 5400, i5-8265U (4C/8T), Windows 11 26220. Todas las cifras son de esta máquina, en sesión de trabajo normal (el daemon .NET y el navegador estaban corriendo).

### 2.1 Tamaño

```powershell
(Get-Item .\rust\aura-probe\target\release\aura-probe.exe).Length
# 175104
```

| | Rust | .NET actual |
|---|---|---|
| exe | **175.104 B (171 KiB)** | 65,1 MB |
| ratio | — | **372× más pequeño** |

### 2.2 Arranque en frío (proceso nuevo, 20 ejecuciones)

Harness: P/Invoke `CreateProcessW` + `WaitForSingleObject` con `CREATE_NO_WINDOW`, 20 repeticiones **intercaladas** con un control del SO (`cmd.exe /c exit`) para cancelar la deriva de carga:

```powershell
# por cada iteración: cmd /c exit ; aura-probe version ; aura-probe probe
# cronómetro alrededor de CreateProcessW..WaitForSingleObject
```

| Variante | min | mediana | p95 | max |
|---|---|---|---|---|
| `cmd.exe /c exit` (piso del SO) | 48,15 ms | **58,30 ms** | 69,65 ms | 84,71 ms |
| `aura-probe version` (piso Rust) | 44,85 ms | **57,29 ms** | 68,13 ms | 69,37 ms |
| `aura-probe probe` | 57,79 ms | **73,72 ms** | 80,41 ms | 81,58 ms |

Serie anterior del mismo día, con menos carga: `probe` mediana 54,85 ms / p95 66,11 ms. En otra tanda el piso de `cmd.exe` llegó a 112 ms. **La varianza ambiental es de hasta 2×**, así que el muro de reloj no discrimina a escala de 30 ms.

Lo que sí es estable es el trabajo **dentro** del proceso:

```powershell
.\target\release\aura-probe.exe probe | ConvertFrom-Json | %{ $_.internal_ms }   # 20 ejecuciones
```

| Medida | mediana | p95 |
|---|---|---|
| `internal_ms` (main → JSON, con IOCTL de diseño) | **10,63 ms** | 12,67 ms |
| `internal_ms` (`--no-design`) | **7,46 ms** | 8,73 ms |
| `internal_ms` por ejecución suelta | 7,6 – 8,9 ms | — |

Es decir: de los ~74 ms de arranque, **~58 ms son del sistema operativo** (creación de proceso + loader + escaneo AV), ~7–10 ms son sensores y ~3 ms la consulta de diseño.

### 2.3 Coste de una lectura completa de sensores (`bench --iters 50`)

```powershell
.\target\release\aura-probe.exe bench --iters 50
```

Con 5 iteraciones de calentamiento, 50 medidas, en microsegundos:

| Sensor | min | mediana | p95 | % del total |
|---|---|---|---|---|
| **`process_count` (Toolhelp)** | 5.152,8 | **5.577,4** | 6.570,6 | **93,9 %** |
| `process_count_enum` (EnumProcesses, alternativa) | 110,4 | 124,0 | 219,2 | 2,1 % |
| `foreground` | 80,6 | 115,1 | 168,1 | 1,9 % |
| `battery` | 50,8 | 59,5 | 96,4 | 1,0 % |
| `cpu_ram` | 40,6 | 45,1 | 76,1 | 0,8 % |
| `self_proc` | 3,0 | 3,5 | 4,2 | 0,06 % |
| `idle` | 0,3 | 0,5 | 1,0 | 0,01 % |
| **total `probe`** | 5.379,4 | **5.941,1** | 6.928,8 | 100 % |

Segunda corrida del mismo comando: total mediana 6.682,9 µs / p95 9.454,6 µs. **Una lectura completa cuesta ~5,9–6,7 ms**, y **el 94 % es `CreateToolhelp32Snapshot`**.

Hallazgo accionable: `EnumProcesses` (también documentada, psapi) hace el mismo trabajo en **124 µs, 45× menos**. El esqueleto mantiene Toolhelp porque era el requisito, pero el daemon real debería usar `EnumProcesses` y reservar Toolhelp solo para cuando necesite el nombre del exe de un PID concreto.

### 2.4 Memoria y CPU

```powershell
# 20 ejecuciones de 'probe'; RSS/pico desde el propio JSON (GetProcessMemoryInfo)
```

| Métrica | min | mediana | p95 | max |
|---|---|---|---|---|
| RSS actual | 7.241.728 B | **7.268.352 B (6,93 MiB)** | 7.290.880 B | 7.290.880 B |
| RSS pico | 7.716.864 B | **7.743.488 B (7,38 MiB)** | 7.766.016 B | 7.774.208 B |
| CPU (kernel+user) | 0 ms | **15,6 ms** | 62,5 ms | 62,5 ms |

El RSS es working set (incluye páginas compartidas del PE); el privado sería menor. El CPU de 15,6 ms es coste de arranque (carga de páginas, primera llamada a cada DLL), no coste por ciclo: en régimen, `bench` de 50 lecturas consume ~0 ms de CPU medible por lectura.

En la ejecución de prueba con `serde_json` el pico fue 8.286.208 B (+0,5 MB), otro dato —este de una sola muestra— a favor de la escritura manual.

### 2.5 Resumen Rust vs línea base vs presupuesto

| Métrica | Rust medido | .NET (dato de partida) | Presupuesto | Veredicto |
|---|---|---|---|---|
| Tamaño exe | 175.104 B | 65,1 MB | — | 372× menor |
| RSS daemon | 7,27 MB med / 7,77 MB pico | 35–51 MB | ≤ 8 MB | **cumple, al 97 % del límite** |
| Arranque en frío | 73,7 ms med (piso SO 58,3 ms) | 131 ms (peor 159) | ≤ 30 ms | **no alcanzable en este equipo** |
| CPU de arranque | 15,6 ms med | n/d | — | — |
| Lectura de sensores | 5,94 ms med | n/d | (decisión ≤ 50 µs) | lectura 100× por encima; la decisión no está implementada |

---

## 3. Verificación contra Windows

```powershell
Get-CimInstance Win32_Battery | Select Name,EstimatedChargeRemaining,BatteryStatus
Get-CimInstance Win32_ComputerSystem | Select TotalPhysicalMemory
Get-CimInstance Win32_Processor | Select NumberOfCores,NumberOfLogicalProcessors
Get-CimInstance -Namespace root/wmi -ClassName BatteryFullChargedCapacity
Get-CimInstance -Namespace root/wmi -ClassName BatteryStatus
```

| Dato | `aura-probe` | Windows | ¿Coincide? |
|---|---|---|---|
| % batería | 100 | 100 (`Win32_Battery.EstimatedChargeRemaining`) | ✅ |
| AC conectado | `true` | `BatteryStatus.PowerOnline = True`, `Win32_Battery.BatteryStatus = 2` | ✅ |
| Cargando | `false` | `BatteryStatus.Charging = False` | ✅ |
| Carga completa | 48.051 mWh | 48.051 (`BatteryFullChargedCapacity`) | ✅ exacto |
| Carga restante | 48.051 mWh | 48.051 (`BatteryStatus.RemainingCapacity`) | ✅ exacto |
| Capacidad de diseño | 50.992 mWh | `Win32_Battery.DesignCapacity` = **vacío**; `BatteryStaticData` no existe en este equipo | ⚠️ sin contraste WMI |
| RAM total | 32.076.812.288 B | 32.076.812.288 (`TotalPhysicalMemory`) | ✅ exacto |
| Núcleos | 8 lógicos / 4 físicos | 8 / 4 (`Win32_Processor`) | ✅ |
| Nº de procesos | 197–198 | 197 (`(Get-Process).Count`), +1 por el propio probe | ✅ |
| Inactividad | 0,016–0,3 s | sin fuente alternativa (misma API) | — |

**Discrepancias que hay que decir:**

1. **Capacidad de diseño:** en este equipo WMI no la publica (`DesignCapacity` vacío, `BatteryStaticData` inexistente), así que no se puede contrastar con una segunda fuente. El valor del IOCTL (50.992 mWh) coincide con el dato conocido del proyecto (50,99 Wh) dentro de 2 mWh, que es redondeo. La fuente es la misma que usa `powercfg`.
2. **RAM:** el contexto del proyecto decía 16 GB. La máquina tiene **32 GB** (32.076.812.288 B). El sensor coincide con Windows al byte; el dato de partida estaba mal.
3. **`rate_mw`:** no hay tasa de descarga estando en AC (la API devuelve 0). Solo será útil con el portátil desenchufado.

---

## 4. Qué falta para igualar al daemon actual

Esto es un esqueleto de sensores, no un daemon. Por orden de coste/riesgo:

1. **PDH / contadores por proceso** (`PdhOpenQuery` + `PdhAddEnglishCounterW`): CPU, I/O y memoria por proceso. Toolhelp solo da existencia; para "quién consume" hace falta PDH o ETW. Es la pieza que más puede costar (~1–5 ms por actualización de query), así que va en un hilo de muestreo a 1–2 s, nunca en la ruta de decisión.
2. **Decisión** (≤ 50 µs): no implementada. La lectura de sensores cuesta 5,9 ms, así que el presupuesto de 50 µs **solo se cumple si la decisión trabaja sobre estado cacheado**, sin llamar a ninguna API. La arquitectura tendrá que separar explícitamente "recolector" (ms) y "evaluador" (µs).
3. **Actuadores**: terminar procesos, prioridades, notificaciones al usuario. Requieren permisos y manejo de errores por proceso; nada de esto está aquí.
4. **IPC**: named pipe `\\.\pipe\aura` con tramas JSON, single-instance y reconexión del panel WPF. El panel ya existe en .NET; el contrato está en el repo.
5. **Ciclo de vida**: tarea programada "Aura Agent", watchdog, reinicio tras fallo, configuración persistente, logs rotados. El arranque medido (73,7 ms) no incluye nada de esto.
6. **Energía**: hoy solo se lee. Reaccionar a cambios (suspensión, cambio de AC) pide `RegisterPowerSettingNotification`, no polling.

---

## 5. Veredicto

**El presupuesto de memoria se cumple (7,3 MB de 8 MB) y el de arranque no es medible en este equipo: con un piso de `CreateProcessW` de ~58 ms, los 30 ms son inalcanzables para cualquier proceso, Rust incluido; lo relevante es que Rust añade ~15 ms sobre ese piso frente a los ~73–81 ms del .NET actual, y que la decisión de 50 µs exige separar la lectura de sensores (5,9 ms) del cálculo.**

---

## 6. Reproducir

```powershell
cd 'C:\Users\Admin\Documents\Proyecto predeterminado\Aura-rust\rust\aura-probe'
& 'C:\Users\Admin\.cargo\bin\cargo.exe' build --release
.\target\release\aura-probe.exe probe
.\target\release\aura-probe.exe probe --no-design
.\target\release\aura-probe.exe bench --iters 50
(Get-Item .\target\release\aura-probe.exe).Length
```

El harness de arranque (P/Invoke `CreateProcessW` + `Stopwatch`) se ejecutó desde PowerShell con `Add-Type`; no se ha dejado en el repo porque no forma parte del crate.

## 7. Toolchain

```
rustc 1.95.0 (59807616e 2026-04-14)
host: x86_64-pc-windows-msvc
cargo 1.95.0 (f2d3ce0bd 2026-03-21)
```

El linker MSVC (`link.exe` de VS Build Tools 2026) se encontró sin configuración extra; no hubo ningún fallo de enlace. No se usó otro toolchain.
