# R3 — Actuadores nativos en Rust: informe de paridad

Fecha: 2026-12-09 · R3 cerrada salvo la **prueba destructiva de reversión**, que exige
detener el producto instalado y respaldar su snapshot. El .NET sigue siendo el oráculo.

## Qué se construyó

`rust/aura-probe/src/actuators/`:

| Módulo | Oráculo .NET | Qué hace |
|---|---|---|
| `overlay.rs` | `PowerOverlayActuator` | Overlay de energía por perfil y por GUID exacto |
| `brightness.rs` | `BrightnessActuator` | Lectura y escritura de brillo del panel por WMI |
| `eco_qos.rs` | `EcoQosActuator` | `EcoQoS` sobre un PID |
| `boost.rs` | `ForegroundBoostActuator` | Sube y **restaura** la prioridad del primer plano |
| `remote.rs` | — | Mantiene sistema y pantalla despiertos con una solicitud de energía |
| `snapshot.rs` | `SnapshotService` + `AuraSnapshot` | Captura y restaura plan, overlay, brillo y valores DC |

El modo remoto salió de la auditoría como necesidad operativa: permite SSH, AnyDesk,
TeamViewer y agentes remotos sin que Windows suspenda el equipo ni apague la pantalla.
Usa `PowerCreateRequest` + `PowerSetRequest` (`systemRequired`, `displayRequired`), se
libera al morir el proceso y no toca el plan de energía.

## Paridad verificada

| Actuador | Verificación | Resultado |
|---|---|---|
| Overlay | Lectura real en este equipo | `actual = DED574B5…` (Performance), `effective = Eco`; el GUID crudo se conserva |
| Brillo | Escritura real del mismo valor | lectura **90** → `set(90) = true` → relectura **90** |
| EcoQoS | Auditoría de código + pruebas | versión 1, máscara 1, PID ≤ 4, cierre de handle en todos los caminos |
| Boost | Ciclo real sobre un hijo propio | `0x0020 Normal` → `hold = true` → `0x8000 AboveNormal` → `release = true` → `0x0020`; repetir `hold` devuelve `false` |
| Snapshot (existencia) | `PowerEnumerate` real | plan Equilibrado existe; GUID imposible no existe |
| Snapshot (restauración) | Decisión unitaria + llamadas enlazadas | orden, brillo manual, caída a Equilibrado y borrado del plan Aura implementados; **no ejecutado en vivo** |
| Modo remoto | `remote-mode.ps1 -Status` | PID **11872** activo, `systemRequired=true`, `displayRequired=true`, razón `Aura: modo remoto` |

## Defectos encontrados y corregidos

1. **WMI por un índice equivocado de la vtable.** `brightness.rs` llamaba al índice 9 de
   `IWbemClassObject`, que es `Next`, no `InvokeMethod` (`IWbemClassObject` no tiene ese
   método; es de `IDispatch`). Reescrito con `IWbemServices::ExecMethod` y parámetros
   construidos con `GetMethod` + `SpawnInstance` + `Put`.
2. **`Timeout` rechazado por el proveedor.** El metadato de `WmiSetBrightness` declara
   `UInt32`, pero el proveedor devuelve `WBEM_E_TYPE_MISMATCH` (`0x80041005`) con `VT_UI4`.
   Se envía `VT_I4`; `Brightness` se envía `VT_UI1`. Verificado en el panel real.
3. **`boost.rs` incompleto.** Solo rechazaba PID ≤ 4. Faltaban la lista protegida (sistema,
   audio, seguridad), la guardia del PID propio, el estado `Hold`/`Release`, la restauración
   de la clase original y la comparación por rango real (`AboveNormal` 0x8000 es mayor que
   `High` 0x0080). Reescrito con paridad completa.
4. **`snapshot.rs` no restauraba lo que capturaba.** Ahora escribe los valores DC en el plan
   original, respeta el brillo cambiado a mano (`last_aura_brightness`), activa Equilibrado
   si el plan original desapareció y borra el plan Aura. La existencia de planes se comprueba
   con `PowerEnumerate`, no con `powercfg /list`.
5. **El snapshot perdía overlays desconocidos.** Guardaba un `PowerProfile` (tres valores) en
   vez del GUID crudo del oráculo. Añadidos `actual_guid`/`set_guid`; el snapshot guarda el
   GUID exacto.
6. **Enlace de `powrprof` para overlay.** `powrprof.lib` no exporta los símbolos de overlay;
   se resolvió con `#[link(name = "powrprof", kind = "raw-dylib")]`, no con `LoadLibrary`.

## Divergencia deliberada

El oráculo usa `uint.MaxValue` como centinela de error al leer valores DC y, por eso, **no
restaura** el valor legítimo `0xFFFFFFFF` («nunca»). En Rust la ausencia en el mapa ya
distingue el fallo de lectura, así que un `0xFFFFFFFF` grabado se restaura tal cual. Evita
dejar puesto un valor de Aura (por ejemplo, apagar la pantalla a los 300 s) cuando el usuario
la tenía configurada como «nunca». Es la única diferencia funcional conocida en la
restauración.

## Puertas

- `scripts\rust-gate.ps1`: **`PUERTA OK`** — fmt, clippy `-D warnings`, **65 pruebas**,
  doctests, MSRV 1.85, presupuesto de dependencias (solo `windows`), `cargo audit`,
  `cargo deny`.
- Pruebas .NET del oráculo: **182**, sin cambios.
- `remote-mode.ps1 -Status`: solicitud activa y verificada por la respuesta de la API.
- `powercfg /requests` no se pudo usar como evidencia: exige administrador.

## Lo que no se demuestra

- **Reversión real completa.** No se ejecutó `capture() → cambiar → restore()` sobre el
  equipo: el producto instalado está activo (`C:\Program Files\Aura`, tarea `Aura Agent`,
  `%ProgramData%\Aura\snapshot.json`) y una prueba en vivo chocaría con su daemon y su
  snapshot. Hacerla exige respaldar el snapshot, detener la tarea y restaurar después; queda
  como paso explícito antes de R4 o al principio de R4.
- Abrir ciertos procesos con `PROCESS_SET_INFORMATION` sin elevación: el actuador devuelve
  `false`, no es un fallo de lógica.
- Vatios de W2, soak térmico de W3, cuelgue del daemon de 47 h y validación en un segundo
  equipo: fuera del alcance de R3.
- Firma de código y CI: no hay remoto ni certificado.

## Commits

```
f5deb1b  R3: actuadores nativos Rust (overlay, brillo, EcoQoS, boost, snapshot)
3d0411d  feat(remote): modo remoto con solicitud de energia nativa
f17c55a  fix(brightness): escritura WMI por ExecMethod con parametros tipados
99b7f99  fix(boost): Hold y Release con paridad completa del oraculo
9c49a19  feat(snapshot): restauracion completa con semantica del oraculo
27f4747  fix(snapshot): guardar y restaurar el GUID exacto del overlay
```

## Siguiente: R4

Daemon nativo Rust: un solo proceso con muestreo, decisión y actuadores; mutex
`Global\Aura.Agent`; persistencia del snapshot con el esquema exacto del oráculo; hospedar
`RemoteHold` y persistir el modo remoto. El .NET no se retira hasta que R4–R5 demuestren
paridad y reversión.