# Arranque oculto, bandeja e icono — 2026-12-10

## Objetivo

Eliminar los dos síntomas del arranque real: la consola del agente visible y el panel
abierto en primer plano. El panel debe quedar solo en la bandeja, y Aura debe tener un
icono y un lockup propios basados en «farmear aura».

## Estado de partida (medido)

| Elemento | Valor observado |
|---|---|
| Tarea `Aura Agent` | `C:\Program Files\Aura\Aura.exe --daemon` |
| Consola del daemon | `Aura` PID 7816, `MainWindowHandle=131492`, título `C:\Program Files\Aura\Aura.exe` |
| Arranque del panel | `HKCU\...\Run\Aura Panel` = `"C:\Program Files\Aura\panel\Aura.App.exe"` |
| Panel | PID 2768/15240 visible al iniciar; al cerrarlo se oculta a bandeja |
| Plan activo | `3f145968-4a13-42e6-b27d-15453dbd871f` (Aura Dynamic) |
| Brillo | 90 |
| Snapshot | SHA256 `F09433AA…60CD4`, idéntico al respaldo `r4-20261210-142952` |

El verificador `scripts\verify-startup.ps1` confirmó `CONSOLA_VISIBLE=SI` y
`ARRANQUE_OCULTO=PENDIENTE` antes de tocar nada.

## Lo que quedó probado

### 1. Lanzador del panel

`rust/aura-tray-start` es un binario Windows sin consola. Arranca `Aura.App.exe`, espera su
ventana, la oculta con `ShowWindow(SW_HIDE)` y le envía `WM_CLOSE`; el panel interpreta ese
cierre como «minimizar a la bandeja».

| Prueba | Resultado |
|---|---|
| `cargo fmt --check` | limpio |
| `cargo clippy --all-targets -- -D warnings` | limpio |
| `cargo build --release` | OK en 5,77 s |
| Flujo completo en copia temporal | panel oculto en **1,15 s**, proceso vivo, `MainWindowHandle=0` |

El bug que impedía encontrarlo era propio: al encontrar la ventana, el callback devolvía
`FALSE` para detener `EnumWindows`; la crate interpretaba ese `FALSE` como error y el `?`
descartaba el hallazgo. Se corrigió ignorando el retorno y leyendo el HWND guardado.

### 2. VBS para el daemon

Se probó el mismo mecanismo con un proceso de consola inocuo (`cmd.exe /c timeout`):

```text
cmdPid=1040
windows=1
hwnd=460202 visible=False title='C:\Windows\System32\cmd.exe'
mainWindowHandle=0
```

La ventana existe, pero nace oculta. Es lo que se necesita para `Aura.exe --daemon`: el
script crea el proceso con estilo 0 y el usuario nunca ve la consola.

### 3. Icono y lockup

| Archivo | Bytes | Contenido |
|---|---:|---|
| `assets/branding/aura.ico` | 82 850 | 16, 24, 32, 48, 64, 128 y 256 px |
| `assets/branding/aura-icon-1024.png` | 364 462 | Original |
| `assets/branding/aura-lockup.png` | 105 072 | Escudo + «AURA» + «Windows con superpoderes» |
| `assets/branding/make_icon.py` | — | Generador reproducible con Pillow |
| `assets/branding/make_lockup.py` | — | Generador reproducible del lockup |

El icono es una baldosa grafito con escudo plateado, aura esmeralda y núcleo en estrella.
A 16 px se lee como silueta blanca con el núcleo verde; a 32 px ya se distinguen el escudo y
el aura. La paleta coincide con la del panel WPF.

### 4. Por qué no se parchean los `.exe` .NET

Los dos ejecutables son *single-file bundles*: el bundle vive como overlay después de la
última sección PE.

| Herramienta | Antes | Después | Overlay |
|---|---:|---:|---:|
| `rcedit` sobre copia de `Aura.exe` | 68 394 906 | 9 728 000 | **perdido** |
| `UpdateResource` sobre copia | 68 394 906 | 9 727 488 | **perdido** |

Ambas vías truncan el archivo y dejarían el producto inservible. `scripts\set-exe-icon.py`
ahora **se niega** a tocar cualquier PE con overlay; la copia de `Aura.exe` quedó con el
mismo SHA256. Sí parcheó el lanzador normal (218 112 → 301 568 bytes) y el binario siguió
ejecutándose. El icono de los `.exe` .NET queda pendiente hasta el panel Rust de R6/R7.

## Cambio preparado, no aplicado

`scripts\install-hidden-start.ps1` es idempotente, hace respaldo en
`C:\ProgramData\Aura\backups\startup-<fecha>` y tiene `-Rollback`.

Con `-Apply`:

1. Copia `aura-tray-start.exe` a `C:\Program Files\Aura\panel\`.
2. Aplica el icono al lanzador (PE normal).
3. Escribe `C:\Program Files\Aura\Aura.hidden.vbs`.
4. Cambia la acción de `Aura Agent` a
   `wscript.exe //B //Nologo "C:\Program Files\Aura\Aura.hidden.vbs"`.
5. Apunta `HKCU\...\Run\Aura Panel` al lanzador.
6. Con `-StartNow`, detiene los procesos instalados y los reinicia con el arranque nuevo.

La simulación (`sin -Apply`) muestra el estado actual y no escribe nada. La ejecución real
requiere UAC porque la tarea y `C:\Program Files\Aura` son de Administradores.

## Bloqueo actual

**No se aplicó el cambio.** El aviso de UAC no se aprobó en las ventanas de espera y la
tarea sigue intacta:

```text
task=C:\Program Files\Aura\Aura.exe --daemon
vbs=False
helper=False
```

No hay log de instalación, no se escribió el VBS y no se copió el lanzador. El producto
instalado sigue exactamente como estaba: consola visible al iniciar, panel visible y
snapshot intacto. Esto es un **BLOCKED por UAC**, no un fallo silencioso.

## Veredicto sobre Rust

- **Rust no está al 100 %.** R1–R4 están implementados y medidos; R5 (sombra 72 h), R6
  (panel completo), R7 (instalador Rust) y R8 (retirar .NET) siguen pendientes.
- **El producto instalado sigue siendo .NET.** El motor Rust existe, pero no gobierna el
  arranque real ni sustituye al panel WPF.
- **La optimización es real y está medida**, no es marketing: 17,68 MB de working set,
  8,43 MB privados, tick de 0,51 µs, muestreo de 736 µs y 99 pruebas. Pero no está validada
  a 72 h ni en una máquina sin .NET.
- **Todavía no es la herramienta final.** Es una migración avanzada con un oráculo .NET
  todavía activo.

## Siguiente paso

Aprobar el UAC y ejecutar:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\install-hidden-start.ps1 -Apply -StartNow
```

Después:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify-startup.ps1
```

Criterio de cierre: `CONSOLA_VISIBLE=NO`, `PANEL_EN_BANDEJA=SI`, tarea apuntando a
`wscript.exe`, Run apuntando al lanzador, plan Aura, brillo 90 y snapshot idéntico. Luego,
reinicio real y repetición de la verificación.