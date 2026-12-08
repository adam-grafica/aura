# R2 — Contrato de decisión del oráculo .NET (para el arnés de paridad)

Fecha: 2026-12-08. R2: analista/verificador independiente del proyecto Aura.
Corpus de referencia: `artifacts/corpus/aura-corpus-2026-12-08-ac-600s.jsonl` (600 muestras, AC, 1 Hz).
Toda afirmación cita archivo y línea. Lo que no se puede determinar leyendo el código se declara.

Archivo raíl: `src/Aura.Core/Governor/Governor.cs` (338 líneas). El orden de evaluación es el de
`TickAsync` (línea 92) — esa es la columna vertebral del contrato.

## 1. Campos que compara el verificador

`CorpusVerifier.VerifyAsync` (`src/Aura.Core/Corpus/CorpusVerifier.cs:46`) recalcula cada
decisión y compara, posición a posición, la lista `Describe()`
(`src/Aura.Core/Corpus/CorpusRecords.cs:136`). Lista literal, en orden, 14 campos:

| # | Campo | Tipo serializado (línea de Describe) |
|---|---|---|
| 1 | `mode` | enum string `Auto`/`Performance`/`Eco`/`Pause` (línea 138) |
| 2 | `profile` | enum string Eco/Balanced/Performance (línea 139) |
| 3 | `desiredProfile` | enum string Eco/Balanced/Performance (línea 140) |
| 4 | `fluidity` | enum string Calm/Elevated/Critical (línea 141) |
| 5 | `brightnessTarget` | int ó `null` (línea 142) |
| 6 | `brightnessApplied` | `true`/false (línea 143) |
| 7 | `brightnessManual` | `true`/false (línea 144) |
| 8 | `ecoQosEnabled` | `true`/false (línea 145) |
| 9 | `ecoQosUnderPressure` | `true`/false (línea 146) |
| 10 | `boostWanted` | `true`/false (línea 147) |
| 11 | `boostLevel` | enum string AboveNormal/High (línea 148) |
| 12 | `hibernateRequested` | `true`/false (línea 149) |
| 13 | `reason` | string libre (línea 150) |
| 14 | `actuatorCalls` | array de strings, vacío si no hay llamadas (línea 151) |

El JSONL v1 usa camelCase y `JsonStringEnumConverter`
(`src/Aura.Core/Corpus/CorpusFormat.cs:132`). El orden de propiedades en cada línea de muestra es
parte del contrato: `v, kind, i, at, input, sensors, decision, cost, errors`
(`src/Aura.Core/Corpus/CorpusRecords.cs:168`).

## 2. Semántica de cada campo y origen

| Campo | Semántica | Origen |
|---|---|---|
| `mode` | Modo vigente al entrar en el tick | `Governor.Mode` (`Governor.cs:76`); en el verificador se fija por muestra (`CorpusVerifier.cs:56`). |
| `profile` | Perfil **aplicado** al overlay (el vigente) | `Governor.CurrentProfile` (`Governor.cs:76`). |
| `desiredProfile` | Perfil **deseado** por la política | `ResolveDesired` (`Governor.cs:244`). |
| `fluidity` | Nivel del FluidityGuard tras el tick | `FluidityGuard.Level` (`FluidityGuard.cs:50`), actualizado en `Governor.cs:126`. |
| `brightnessTarget` | Objetivo de brillo impuesto; `null` si Aura cede el control | `UpdateBrightnessAsync` (`Governor.cs:329`). |
| `brightnessApplied` | `true` solo si en este tick se llamó a `SetBrightnessAsync` | `Governor.cs:370`. |
| `brightnessManual` | `true` en el tick en que se detecta brillo manual y durante los 30 min de cesión | `Governor.cs:346-349,352`. |
| `ecoQosEnabled` | Si el EcoQoS debe estar activo en este tick | `Governor.cs:156-159`. |
| `ecoQosUnderPressure` | `fluidity != Calm` | `Governor.cs:160`. |
| `boostWanted` | Si la política pide priorizar el primer plano | `ResolveBoost` (`Governor.cs:188`). |
| `boostLevel` | Clase de prioridad deseada (no la aplicada) | `BoostLevel()` (`Governor.cs:181`). |
| `hibernateRequested` | Si en este tick se disparó el evento de hibernación | `Governor.cs:123`. |
| `reason` | Motivo del último cambio de overlay o estado | `Governor.LastReason` (`Governor.cs:77,96,150,323`). |
| `actuatorCalls` | Llamadas al actuador en el tick (DryRun) | `DryRunActuator.Calls` (`DryRunActuator.cs:10`), tomadas por delta en el verificador (`CorpusVerifier.cs:59`). |

## 3. Máquina de estados del guard

`FluidityGuard` (`FluidityGuard.cs:42`) es pura: recibe muestra y reloj, no tiene reloj propio.

Umbrales por defecto (`FluidityGuard.cs:14-24`), sobrescritos por la config
(`AuraConfig.ToFluidityThresholds`, `AuraConfig.cs:47-57`):

- Crítico: cola ≥ 8 ó DPC ≥ 12 (`FluidityGuard.cs:86`).
- Elevado: cola ≥ 4 ó DPC ≥ 5 (`FluidityGuard.cs:89`).
- Calma (liberación): cola < 2 **y** DPC < 2 (`FluidityGuard.cs:102-103`).
- Histéresis: entre la calma y el umbral de entrada no sube ni baja
  (`FluidityGuard.cs:60-66`), el `target` queda `null`.

Dwells (`FluidityGuard.cs:72-74`):

- Subida (nuevo nivel > actual): permanencia `EnterDwell` = 3 s
  (`PressureEnterDwell`, `AuraConfig.cs:36`).
- Bajada (nuevo nivel < actual): permanencia `ReleaseDwell` = 15 s
  (`PressureReleaseDwell`, `AuraConfig.cs:37`).
- La permanencia se reinicia al volver a `Calm` instantáneo y no estar en la banda
  (`FluidityGuard.cs:70`).

Fail-open (`FluidityGuard.cs:55-56`): si cola **y** DPC son `null`
(`PressureSample.Known`, `src/Aura.Core/Sensors/PressureSensor.cs:15`), el guard no actúa y
mantiene el nivel. Un solo dato conocido ya es suficiente para clasificar: DPC `null` se trata como
0 (`FluidityGuard.cs:83`), cola `null` no dispara ni cola ni DPC (`FluidityGuard.cs:86,89,102`).

## 4. Reglas de perfil y `desiredProfile`

`ResolveDesired` (`Governor.cs:244-258`), evaluación en este orden:

1. Modo `Performance` → `Performance` (`Governor.cs:246`).
2. Modo `Eco` → `Eco` (`Governor.cs:247`).
3. Modo `Auto`:
   - AC → `Balanced` si térmica, `Performance` en caso contrario (`Governor.cs:250-252`).
   - Batería → `Balanced` si térmica; `Performance` si hay demanda activa; `Eco` si no
     (`Governor.cs:254-258`).

Diferencia `profile` vs `desiredProfile`: el deseado es la salida de la política en este tick;
el aplicado es el perfil vigente en el overlay. Se separan cuando la histéresis bloquea el cambio:
si `desired != profile` y no se aplica, el motivo queda `histéresis` (`Governor.cs:148-150`) y los
dos campos divergen. También divergen durante los 5 s de intervalo mínimo entre cambios
(`MinProfileInterval`, `Governor.cs:8,142`).

## 5. Brillo

Objetivo por fuente/modo (`Governor.cs:354-359`):

- Modo `Performance` → `AcBrightness` (90).
- Modo `Eco` → `DcBrightness` (55).
- Modo `Auto` → `AcBrightness` en AC, `DcBrightness` en batería.

Atenuación por inactividad (`Governor.cs:361-365`): en batería, inactividad ≥ `IdleDimAfter`
(2 min) y modo ≠ `Performance`, el objetivo se limita a `IdleDimBrightness` (30) con `Math.Min`.

`brightnessApplied`: solo `true` en el tick donde se llamó a `SetBrightnessAsync`
(`Governor.cs:368,370`). Si el objetivo ya estaba aplicado en el tick anterior, `false`.

`brightnessManual` (`Governor.cs:334-352`):

- Detección: brillo actual ≥ 0, hay último valor aplicado, diferencia > 2 puntos, pasaron > 8 s
  desde el último cambio de Aura y no ya en cesión (`Governor.cs:341-345`).
- Cede el control 30 min (`Governor.cs:347`); durante esos ticks, `brightnessTarget` es `null` y
  `brightnessManual` es `true` (`Governor.cs:352`).
- Al expirar la cesión, si el brillo actual ≥ 0 se absorbe como nuevo último valor aplicado
  (`Governor.cs:337`).

En el corpus AC de 600 s el brillo nunca se mueve: `brightnessApplied` es `true` solo en la
muestra 0 (90, primer tick), el resto `false`. `brightnessManual` es `false` en todas.

## 6. EcoQoS

`ecoQosEnabled` (`Governor.cs:156-159`) es `true` solo si:

- `EnableEcoQos` (config, default `true`),
- fuente = batería,
- `desiredProfile != Performance`,
- modo ≠ `Performance`.

`ecoQosUnderPressure` (`Governor.cs:160`): `true` si `fluidity != Calm`.

En el corpus AC los dos son `false` en las 600 muestras. En DryRun el coordinador es
`NullEcoQosCoordinator` (`CorpusSupport.cs:23-28`): `SyncAsync` y `ReleaseAllAsync` son
`Task.CompletedTask`, no se graba ninguna llamada `ecoqos:…` en `actuatorCalls`.

## 7. Boost

`boostWanted` (`Governor.cs:188-194`) es `true` solo si:

- `ForegroundBoost != "off"`,
- fuente = AC,
- usuario activo,
- `ForegroundPid > 0`,
- modo `Auto` o `Performance`.

`boostLevel` (`Governor.cs:181`): `High` si `ForegroundBoost == "high"`, `AboveNormal` si no.
El nivel se calcula siempre, no solo cuando `wanted`.

Relación con el primer plano: la decisión es pura y se graba sin tocar la prioridad; la aplicación
va por `IForegroundBoost.Hold/Release` (`Abstractions.cs:76-79`), solo en el daemon real. En el
verificador `_boost` es `null` (`CorpusVerifier.cs:53`), así que `UpdateForegroundBoost`
(`Governor.cs:199`) sale por la puerta de `null` y no genera llamadas. En el corpus AC,
`boostWanted` es `true` cuando hay PID > 0 y usuario activo (ej. muestra 0), `false` cuando
`userActive` es `false` (ej. muestra 599); `boostLevel` es `AboveNormal` en todas.

## 8. `hibernateRequested`

Condiciones exactas (`Governor.cs:123`):

```
hibernate = snapshot.BatteryPercent >= 0
          && snapshot.BatteryPercent <= BatteryCriticalPercent (default 5)
```

Si es `true`, se dispara el evento `HibernateRequested` (`Governor.cs:124`); el campo de la
decisión se graba igual. En el corpus AC (batería 100 %) es `false` en las 600 muestras.

## 9. Formato de `reason` y `actuatorCalls`

`reason` es una de estas cadenas exactas:

- `inicio` (estado inicial, `Governor.cs:77`).
- `pausado` (modo `Pause`, `Governor.cs:96`).
- `histéresis` (no se pudo cambiar por intervalo, `Governor.cs:150`).
- `{mode} · {fuente} → {perfil}` al aplicar (`Governor.cs:323`).
  - Separador: espacio + medio punto U+00B7 + espacio (` · `).
  - Flecha: U+2192 (`→`).
  - `{fuente}` es `Ac` o `Battery` (enum `PowerSource`, `Domain.cs:6`).
  - `{perfil}` es `Eco`, `Balanced` o `Performance` (enum `PowerProfile`, `Domain.cs:7`).

`actuatorCalls` (`CorpusRecords.cs:151`): array de strings; el verificador lo une con `|`
para comparar. Formatos de llamada del `DryRunActuator`:

- `overlay:{guid}` (`DryRunActuator.cs:16`). GUIDs del overlay (`OverlayGuids.cs:5-7`):
  - `Balanced` = `00000000-0000-0000-0000-000000000000` (vacio).
  - `Performance` = `ded574b5-45a0-4f42-8737-46345c09c238`.
  - `Eco` = `961cc777-2547-4f9d-8174-7d86181b8a7a`.
  - El GUID se escribe en minúsculas y con guiones, el formato estándar de
    `Guid.ToString()`.
- `brightness:{percent}` (`DryRunActuator.cs:23`).
- `ecoqos:{pid}:{on|off}` (`DryRunActuator.cs:32`) — no aparece en el corpus (ver §6).

El overlay inicial del `DryRunActuator` es `Eco` (`DryRunActuator.cs:7`) y el brillo, 50
(`DryRunActuator.cs:8`), pero como el verificador usa un solo actuador para todo el corpus,
solo el primer tick lo ve; después el estado del actuador lo lleva el último tick.

## 10. Mapeo de claves de `config` a umbrales del gobernador

La cabecera incrusta la `AuraConfig` completa (`CorpusHeader.Config`,
`CorpusFormat.cs:94`). Claves camelCase → umbral:

| Clave de config | Default (`AuraConfig.cs`) | Usado en |
|---|---|---|
| `acBrightness` | 90 | objetivo de brillo AC/`Performance` (`Governor.cs:356`) |
| `dcBrightness` | 55 | objetivo de brillo batería/`Eco` (`Governor.cs:357`) |
| `idleDimBrightness` | 30 | límite de brillo en inactividad (`Governor.cs:365`) |
| `idleDimAfter` | `00:02:00` | inactividad para atenuar (`Governor.cs:362`) |
| `demandEnterForegroundCpuPercent` | 20 | entrada de demanda por primer plano (`Governor.cs:276`) |
| `demandEnterTotalCpuPercent` | 50 | entrada de demanda por CPU total (`Governor.cs:277`) |
| `demandEnterAfter` | `00:00:02` | permanencia para entrar en demanda (`Governor.cs:291`) |
| `demandReleaseAfter` | `00:00:20` | ventana de permanencia de demanda (`Governor.cs:292`) |
| `batteryEcoPercent` | 25 | umbral bajo de batería para demanda (`Governor.cs:254`) |
| `batteryCriticalPercent` | 5 | hibernación (`Governor.cs:123`) |
| `thermalThrottleC` | 90 | temperatura para térmica (`Governor.cs:299`) |
| `thermalRecoverC` | 80 | recuperación de térmica (`Governor.cs:306-307`) |
| `reconcileEvery` | `00:01:00` | ciclo de reconciliación (`Governor.cs:388`) |
| `driftGrace` | `00:00:30` | gracia de desvío (`Governor.cs:379`) |
| `enableEcoQos` | `true` | puerta de EcoQoS (`Governor.cs:156`) |
| `foregroundBoost` | `above` | boost: `off`/`above`/`high` (`Governor.cs:181,190`) |
| `pressureElevatedQueueLength` | 4 | umbral elevado de cola (`AuraConfig.cs:49`) |
| `pressureCriticalQueueLength` | 8 | umbral crítico de cola (`AuraConfig.cs:50`) |
| `pressureElevatedDpcPercent` | 5 | umbral elevado de DPC (`AuraConfig.cs:51`) |
| `pressureCriticalDpcPercent` | 12 | umbral crítico de DPC (`AuraConfig.cs:52`) |
| `pressureEnterDwell` | `00:00:03` | permanencia de subida del guard (`AuraConfig.cs:55`) |
| `pressureReleaseDwell` | `00:00:15` | permanencia de bajada del guard (`AuraConfig.cs:56`) |
| `processRules` | `null` | reglas de EcoQoS (no alimentan al verificador; `AuraConfig.cs:43`) |
| `hibernateInStandby` | `true` | política de espera (no usada por el Governor; `AuraConfig.cs:44`) |
| `hibernateAfter` | `00:20:00` | política de espera (no usada por el Governor; `AuraConfig.cs:45`) |

No configurable por config: `ReleaseQueueLength` y `ReleaseDpcPercent` quedan fijos en 2
(`AuraConfig.cs:53-54`). El `MinProfileInterval` (5 s) y el `ThermalRamp` (5 s) son
constantes del código (`Governor.cs:8,10`). `BurstRamp` (2 s, `Governor.cs:9`) se declara
pero **no se usa** en ninguna rama del código; no es parte del contrato.

## 11. Trampas para una reimplementación

Puntos donde una reimplementación se desvía sin dar error:

1. **Redondeo de números.** `brightnessTarget` es `int`; `cpuQueueLength` y `dpcPercent`
   son `double` y se graban a precisión completa (el corpus tiene decimales largos como
   `0.9826260682932915`). Si la reimplementación redondea a 1-2 decimales, los umbrales 4/8/5/12
   pueden no disparar igual. (`CorpusRecords.cs:142`).

2. **Orden de evaluación del guard.** `Classify` primero mira crítico y luego elevado
   (`FluidityGuard.cs:86-89`); si se mira elevado primero, una muestra con cola 8 y DPC 0 da
   `Elevated` en vez de `Critical`.

3. **Orden de evaluación del deseado.** Térmica antes que demanda (`Governor.cs:256-257`): si
   se mira demanda primero, un tick con térmica y demanda activa da `Performance` en vez de
   `Balanced`.

4. **Estado entre ticks.** `_demandUntil` renueva su ventana en cada tick de demanda
   (`Governor.cs:291`); si se reinicia solo al entrar, la demanda dura 20 s fijos y no
   `20 s + ticks de renovación`. `_lastChange` es el `now` de la última aplicación
   (`Governor.cs:320`); si se usa `_lastChange` en vez de `now` para el intervalo, la
   histéresis se desfasa.

5. **Cambio de modo.** El setter de `Mode` pone `_forceApply = true` (`Governor.cs:68-73`);
   el verificador lo fija por muestra (`CorpusVerifier.cs:56`). Si la reimplementación no
   fuerza la aplicación al cambiar de modo, el primer tick en el nuevo modo no aplica el perfil
   y `reason` no se actualiza.

6. **Reloj con desfase.** El guard compara `now - _pendingSince >= dwell`
   (`FluidityGuard.cs:74`) y el thermal, `now - _thermalHighSince >= ThermalRamp`
   (`Governor.cs:304`). Si el reloj retrocede (NTP) o avanza, `_pendingSince` puede quedar en
   el futuro y la comparación dar negativo; la comparación debe ser con `TimeSpan` y no
   `int` de segundos.

7. **Valores nulos.** `ToSnapshot` convierte `null` en sentinela: batería `-1`, brillo
   `-1`, PID `0`, CPU `0`, usuario `false` (`CorpusRecords.cs:43-53`). Si la
   reimplementación deja nulo en vez de sentinela, `BatteryPercent >= 0` (`Governor.cs:123`)
   y `BrightnessPercent >= 0` (`Governor.cs:341`) fallan distinto.

8. **Cero frente a null.** DPC `null` se trata como 0 en `Classify` (`FluidityGuard.cs:83`)
   pero cola `null` no dispara; si la reimplementación trata cola `null` como 0, una muestra
   con cola desconocida y DPC 5 da `Elevated` en vez de no clasificar.

9. **Perfiles con histéresis.** Si `desired != profile` y el intervalo no lo permite, el
   perfil **no** se aplica y `reason` es `histéresis` (`Governor.cs:148-150`); si la
   reimplementación aplica igual, `actuatorCalls` trae una llamada `overlay:…` de más y
   `profile` no coincide.

10. **`_hasApplied` inicial.** El primer tick siempre aplica (`Governor.cs:144`), aunque el
    perfil ya sea el correcto; si la reimplementación omite la aplicación inicial, la muestra 0
    del corpus da `actuatorCalls` vacía en vez de
    `overlay:ded574b5-45a0-4f42-8737-46345c09c238|brightness:90`.

11. **Brillo: `_lastBrightnessChange` inicial.** `MinValue` hace que el primer tick pase la
    comprobación de 8 s (`Governor.cs:344`); si la reimplementación pone `_lastBrightnessChange`
    en `now` en el constructor, el primer tick no detecta brillo manual aunque haya diferencia.

12. **`ThermalThrottling` por máscara.** `ThermalMask = 0x09` (`Domain.cs:25`) mira solo los
    bits 0x1 y 0x8; si la reimplementación usa `ThrottleReasons != 0`, un motivo 0x2 (límite de
    potencia) lo trata como térmica y finge `Balanced` en AC.

13. **Reconciliación solo si no está en gracia.** `ReconcileAsync` (`Governor.cs:377-398`):
    si `_driftSince` está activo y la gracia expiró, reaplica el overlay; si no, solo marca
    `_driftSince` y no toca el actuador. En DryRun el overlay real siempre es el último aplicado
    (mismo actuador), así que `_driftSince` nunca se activa en el corpus; si la reimplementación
    usa un actuador con estado separado, puede grabar llamadas `overlay:…` que el oráculo no graba.

## Nota sobre el hash de config

`AuraVersion` en la cabecera es `0.0.1` (`ProductInfo.Version`, `src/Aura.Core/ProductInfo.cs:9`).
El hash `configHash` incluye la serialización completa de `AuraConfig` con camelCase y enums en string
(`CorpusFormat.cs:144`); si la reimplementación cambia el orden de propiedades de la config, el
hash cambia aunque la política sea idéntica.
