# Aura

Agente autónomo de energía y fluidez para Windows 11. Gobierna el perfil de energía, el brillo y el fondo según la fuente de alimentación, la batería, la carga de CPU, la app en primer plano y la inactividad. Todo es reversible: restaura tu plan original con un comando.

Estado actual: **v0 (núcleo medible)**. El panel WPF llega en v1; el autoarranque por tarea al logon ya está implementado.

## Qué hace

- **Enchufado:** overlay *Max Performance*, brillo de AC, sin límites artificiales.
- **Desenchufado:** *Better Battery-life* por defecto y ráfagas de rendimiento cuando la app en primer plano lo necesita.
- **Fondo domesticado:** EcoQoS solo a una lista curada (OneDrive, Spotify, Teams, actualizadores…). Chrome, Zed, VS Code y Explorer nunca se limitan.
- **Modern Standby:** hiberna a los 20 min en batería, para cortar el drenaje en mochila.
- **Brillo manual:** si cambias el brillo con Fn, Aura cede el control 30 min y lo registra.
- **Reconciliación:** si Windows u otro programa cambia el overlay, Aura lo corrige tras 30 s de gracia.
- **Rollback:** uninstall restaura plan, overlay, brillo y valores de suspensión, y elimina el plan Aura.

## Comandos

~~~powershell
aura status [--json]
aura apply [--dry-run]
aura daemon [--dry-run]
aura bench cpu|disk|battery|compare [--label X]
aura install [--dry-run]
aura uninstall [--dry-run]
aura restore [--dry-run]
aura config
~~~

apply, daemon, install, uninstall y restore real requieren consola elevada.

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
src/Aura.Core/          dominio, sensores, actuadores, gobernador, snapshot, benchmarks
src/Aura.Cli/           comandos y daemon
tests/Aura.Core.Tests/  45 pruebas unitarias (gobernador, snapshot, EcoQoS, benchmarks, tarea)
scripts/                publish / install / uninstall
docs/                   spec, plan y reportes
~~~

## Limitaciones conocidas (v0)

- Sin panel gráfico todavía (v1).
- El sensor térmico ACPI no está expuesto en este equipo; la guarda térmica queda inactiva hasta v1 (PDH).
- La medición de batería requiere desenchufar y no suspender.
- Multi-usuario y cambio rápido de sesión no soportados.
- Binario sin firmar: SmartScreen puede avisar.
