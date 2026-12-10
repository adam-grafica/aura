# Aura

Agente autónomo de energía y fluidez para Windows 11. Gobierna el perfil de energía, el brillo y el fondo según la fuente de alimentación, la batería, la carga de CPU, la app en primer plano y la inactividad. Todo es reversible: restaura tu plan original con un comando.

Estado actual: **Aura 0.0.1 (.NET 8 + WPF) instalable y medido**. En paralelo, el motor Rust (R1–R4) ya cubre sensores, decisión, actuadores y daemon, pero todavía no reemplaza al producto instalado. Estado detallado y hoja de ruta: [`docs/ESTADO.md`](docs/ESTADO.md).

## Qué hace

- **Enchufado:** overlay *Max Performance*, brillo de AC, sin límites artificiales.
- **Desenchufado:** *Better Battery-life* por defecto y ráfagas de rendimiento cuando la app en primer plano lo necesita.
- **Fondo domesticado:** EcoQoS solo a una lista curada (OneDrive, Spotify, Teams, actualizadores…). Chrome, Zed, VS Code, terminales y Traycer nunca se limitan.
- **Domesticador v2 (fluidez):** si la cola de CPU o el tiempo en DPC suben, Aura amplía EcoQoS a todo el fondo y aplica el modo de fondo de Windows a la lista curada. Al volver la calma se suelta solo. Si no tiene datos, no limita.
- **Primer plano priorizado (AC):** con el usuario delante, el proceso con el foco sube a `AboveNormal`; al cambiar de ventana vuelve a su clase original. Medido: p95 de latencia bajo carga 20 → 2,1 ms. Se apaga en batería, en pausa y con el equipo inactivo.
- **Reglas por app:** `ProcessRules` en `config.json` permite fijar `eco`, `normal` o `nunca` por patrón (glob), con prioridad por orden.
- **Modern Standby:** hiberna a los 20 min en batería, para cortar el drenaje en mochila.
- **Brillo manual:** si cambias el brillo con Fn, Aura cede el control 30 min y lo registra.
- **Reconciliación:** si Windows u otro programa cambia el overlay, Aura lo corrige tras 30 s de gracia.
- **Panel y bandeja:** `Aura.App` muestra batería, consumo, autonomía, fluidez y primer plano; cambia el modo (Auto / Rendimiento / Eco / Pausa) y se esconde en la bandeja. Solo habla con el daemon por un pipe local; no toca la energía por su cuenta.
- **Rollback:** uninstall restaura plan, overlay, brillo y valores de suspensión, y elimina el plan Aura.

## Instalación

El paquete portable es un ZIP (se genera con `scripts\publish-portable.ps1`): `Aura-0.0.1-win-x64.zip`.

1. Descomprime el ZIP en una carpeta local (no en una unidad de red).
2. Abre PowerShell **como administrador** dentro de esa carpeta.
3. Ejecuta `.\Aura.exe install`: eleva una vez, crea el plan **Aura Dynamic** y la tarea al logon.
4. Para desinstalar: `.\Aura.exe uninstall` restaura plan, overlay, brillo y valores de suspensión, detiene y elimina la tarea.
5. Opcional: `panel\Aura.App.exe` abre el panel de bandeja (solo lee el pipe del daemon).

Si el ZIP incluye `aura-probe.exe`, es el motor Rust en desarrollo (sensores, decisión, actuadores y daemon). Por defecto lee y decide en dry-run; no modifica el sistema.

Sin telemetría: logs y contabilidad viven solo en `%ProgramData%\Aura`. El binario va sin firmar; SmartScreen puede pedir confirmación.

## Comandos

~~~powershell
aura status [--json]   # incluye cola de CPU, DPC y nivel de fluidez
aura apply [--dry-run]
aura daemon [--dry-run]
aura bench cpu|disk|battery|compare [--label X]
aura bench fluidity [--workers N] [--seconds S] [--json]   # latencia y vatios con carga alterna
aura bench latency [--workers N] [--seconds S] [--priority above|high] [--starts N] [--json]
aura install [--dry-run]
aura uninstall [--dry-run]
aura restore [--dry-run]
aura config
~~~

Panel:

~~~powershell
powershell -ExecutionPolicy Bypass -File scripts\publish.ps1
artifacts\publish\panel\Aura.App.exe
~~~

apply, daemon, install, uninstall y restore real requieren consola elevada.

## Motor Rust (siguiente generación)

El motor nativo vive en `rust/aura-probe`: sensores, decisión, actuadores y daemon ya
implementados (R1–R4), con 99 pruebas y la puerta local `pwsh -File scripts\rust-gate.ps1`.
El daemon en dry-run mide **17,68 MB de working set / 8,43 MB privados** (3×60 s, AC) y la
puerta incluye un presupuesto de 30 s (`scripts\daemon-budget.ps1`) para detectar regresiones.
El prototipo del panel nativo ya está medido: **78–119 ms** de arranque y **15,7–16,5 MiB**
de working set, con bandeja y DPI; Win32 nativo es la tecnología elegida para R6.
Todavía no sustituye al producto instalado: faltan la validación con el panel WPF, la sombra
de 72 h (R5), el panel Rust completo (R6), el instalador (R7) y la retirada de .NET (R8).
Estado detallado: [`docs/ESTADO.md`](docs/ESTADO.md).

## Instalar

~~~powershell
powershell -ExecutionPolicy Bypass -File scripts\install.ps1
~~~

El script publica, pide elevación, captura el snapshot, crea el plan **Aura Dynamic** (duplicado de Equilibrado), crea la tarea **Aura Agent** al logon con 10 s de retraso y reinicio 3×1 min, y arranca el daemon.

## Desinstalar

~~~powershell
powershell -ExecutionPolicy Bypass -File scripts\uninstall.ps1
~~~

Detiene la tarea, restaura el snapshot, elimina la tarea y la carpeta. Si el plan original ya no existe, activa Equilibrado y lo registra.

## Seguridad

- Sin red, sin telemetría, sin cuentas. Logs locales en %ProgramData%\Aura\logs.
- No toca Defender, VBS, Credential Guard, servicios, bcdedit, firewall ni red.
- Nunca modifica tu plan de energía original; solo el plan **Aura Dynamic**.
- Toda escritura de energía usa APIs documentadas (powrprof.dll, powercfg).
- Config validada; valores fuera de rango se rechazan.

## Estructura

~~~
src/Aura.Core/          dominio, sensores, actuadores, gobernador, snapshot, benchmarks, IPC
src/Aura.Cli/           comandos y daemon
src/Aura.App/           panel WPF y bandeja
tests/Aura.Core.Tests/  182 pruebas del oráculo .NET (última medición registrada)
rust/aura-probe/        motor nativo Rust (R1–R4): sensores, decisión, actuadores, daemon, CLI
scripts/                publish / install / uninstall / rust-gate
docs/                   estado, spec, plan y reportes
~~~

## Limitaciones conocidas (0.0.1)

- El motor Rust (R1–R4) aún no reemplaza al producto instalado; falta la validación real y la sombra de 72 h.
- La térmica de W3 (10 min de carga) está pendiente de una ventana sin nadie delante.
- El panel aún no lista apps de fondo ni se instala con el sistema: se ejecuta desde artifacts.
- El sensor térmico ACPI no está expuesto en este equipo; se usa PDH `Throttle Reasons` en segundo plano (muestra cada 5 min).
- La medición de batería requiere desenchufar y no suspender.
- Multi-usuario y cambio rápido de sesión no soportados.
- Binario sin firmar: SmartScreen puede avisar.
