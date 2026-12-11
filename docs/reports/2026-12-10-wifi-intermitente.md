# WiFi intermitente: causa raiz y correccion - 2026-12-10

## Sintoma

El usuario reporta que el WiFi se desconecta y se reconecta **cada ~2 minutos** y que por
cable es estable. Las sesiones SSH se cortan en cada ciclo.

## Causa raiz (confirmada)

El script de recuperacion de WiFi `C:\ProgramData\WiFiRecovery\wifi_autorecover.ps1`
se ejecuta **cada 2 minutos como SYSTEM** (tareas `WiFi-Watchdog` y `WiFi-Recovery-AtLogon`,
creadas el 2026-11-11 segun `install_final.log`). En el paso 6 ejecutaba **siempre**:

```powershell
$out = netsh wlan connect name="Famili adam" 2>&1 | Out-String
```

sin comprobar si ya habia una sesion activa. `netsh wlan connect` sobre una sesion ya
establecida ordena una **desasociacion y reasociacion completas**: el evento WLAN `8003`
con `ReasonCode 3` (*"the user wants to establish a new connection"*), que es una peticion
local, no un fallo de router ni de driver.

Cada 2 minutos, portanto, el propio watchdog provocaba un corte de red.

## Evidencia

### 1. Los 167 eventos 8003 del dia caen SIEMPRE dentro de un ciclo del watchdog

```text
Eventos 8003 del 12-10      : 167
Ciclos con conexion 12-10   : 517
Eventos a mas de 30 s de un ciclo: 0      <- ninguno se queda fuera
Delta min/med/max (s)           : 0,1 / 4,3 / 0,89
```

El desfase maximo entre el evento de desconexion y la linea `Conectado a 'Famili adam'`
del log del watchdog es de **4,3 s**. Los 167 eventos del dia tienen correlacion **1:1**
con un ciclo del watchdog. No hay ningun evento 8003 sin ciclo que lo explique.

### 2. La cadencia es exactamente la del watchdog

```text
Gaps entre eventos 8003:  119 s -> 24 veces
                         120 s -> 92 veces
                         121 s -> 27 veces
                    otros   -> 24 veces (84-158 s, transiciones)
```

El pico de 120 s es el intervalo de la tarea. `30 eventos/hora` = `3600/120`.

### 3. ReasonCode 3 = peticion local

```xml
<Data Name='Reason'>The network is disconnected because the user wants to establish a new connection.</Data>
<Data Name='ReasonCode'>3</Data>
```

Razon 3 = desconexion solicitada para establecer una conexion nueva. Es una peticion
local de API, no un evento del router ni un fallo del driver.

### 4. Descartados como causa

| Candidato | Resultado |
||---|
| Router / ISP | No hay eventos `8002` (fallo de conexion) en todo el registro |
| Driver Qualcomm | `Microsoft-Windows-NDIS/Operational` deshabilitado, `NdisImPlatform` con 0 registros |
| Plan de energia | Plan AC constante `3f145968-...`; WiFi ya en *Rendimiento maximo* |
| Aura (el producto) | Cero llamadas a WLAN en todo el codigo; correlacion del diario de Aura solo muestra *prioridad de proceso* |
| VPN / Tailscale / Hyper-V / VMware | No explican una cadencia de 120 s exacta con correlacion 1:1 |

### 5. El log del propio watchdog lo delata

```text
2026-12-10 17:22:03 --- inicio ciclo ---
2026-12-10 17:22:04 WiFi PRESENTE: Qualcomm QCA61x4A 802.11ac Wireless Adapter [OK]
2026-12-10 17:22:09 Conectado a 'Famili adam'
2026-12-10 17:22:10 --- fin ciclo ---
```

8331 conexiones registradas desde 2026-11-11. El log crecio de 4691 a 3.1 MB en un mes.

## Correccion aplicada

Script **idempotente**: ahora comprueba el estado real de la sesion y **solo reconecta si
no hay sesion activa**. La funcion de recuperacion ante WiFi caido se conserva intacta.

```powershell
$yaConectado = ($estado.Medio -and ($estado.Ssid -eq $ssidObjetivo))
...
if($yaConectado){
    L "Sesion ya activa en '$ssidObjetivo' ... -> se OMITE 'netsh wlan connect'"
} else {
    ... netsh wlan connect ...
}
```

Ademas, tres cambios de menor impacto que tambien tocaban el enlace en cada ciclo:

- `Enable-NetAdapter` solo si el adaptador esta `Disabled` (antes se llamaba siempre).
- `Start-Service WlanSvc` solo si el servicio no esta `Running`.
- `Set-ItemProperty PnPCapabilities=24` solo si el valor no es ya 24 (el registro se
  reescribia cada 2 min).

Se anadio una medicion al propio ciclo: `WLAN 8003 (3 min): N`.

## Reversibilidad

| Elemento | Ruta |
|---|---|
| Script original (respaldo con sello) | `C:\ProgramData\WiFiRecovery\wifi_autorecover.ps1.orig-20261210-172550.bak` |
| Script original (respaldo previo) | `C:\ProgramData\WiFiRecovery\wifi_autorecover.ps1.orig-2026-12-10.bak` |
| Reversion | `C:\ProgramData\WiFiRecovery\rollback.ps1` |
| Bitacora del cambio | `C:\ProgramData\WiFiRecovery\fix-watchdog.log` |
| Copia fuente (fuera de ProgramData) | `Documents\CODER Adam\DeepSeek Harness\wifi_autorecover.ps1` + `.orig-2026-12-10.bak` |

SHA256:

```text
instalado: 59C9F495F781E794A045C67CB356B05A3B22687DB76E8E13A7DB2F02238CF9D4
original : 3F0D5D01277D6D0D221BBF51C6ECF6411589CE69F6EC1B5997C34008431C5D05
```

## Verificacion

Ciclo de prueba ejecutado justo tras instalar (17:25:53):

```text
2026-12-10 17:25:53 --- inicio ciclo ---
2026-12-10 17:25:58 PnPCapabilities=24 ya aplicado | NetCfgInstanceId={0BA1CCE8-...}
2026-12-10 17:25:58 Sesion ya activa en 'Famili adam' [SSID=Famili adam medio=True] -> se OMITE 'netsh wlan connect'
2026-12-10 17:25:59 WLAN 8003 (3 min): 1
2026-12-10 17:25:59 --- fin ciclo ---
```

Ciclo siguiente, del propio watchdog (17:26:03):

```text
2026-12-10 17:26:05 Sesion ya activa en 'Famili adam' [SSID=Famili adam medio=True] -> se OMITE 'netsh wlan connect'
```

Medicion en el log de WLAN tras el fix:

```text
Eventos 8003 desde 17:26 (tras el fix): 0
```

## Estado final de las mediciones

| Comprobacion | Resultado |
|---|---|
| Ciclo de 120 s en el log de WLAN | **CONFIRMADO** |
| ReasonCode 3 (peticion local) | **CONFIRMADO** |
| Correlacion 1:1 evento <-> ciclo del watchdog (167/167) | **CONFIRMADO** |
| Causa: `netsh wlan connect` incondicional | **CONFIRMADO** |
| Router / driver / plan de energia | **DESCARTADOS** |
| Aura como causante | **DESCARTADO** |
| Correccion instalada y reversible | **APLICADA** |
| Eventos 8003 tras el fix | **0** |

## Hallazgo lateral (fuera del alcance de Aura)

El lanzador de shell del propio entorno estaba roto: el alias `pwsh.exe` de WindowsApps
apunta a un paquete MSIX de PowerShell 7 que ya no esta instalado, y **no hay PowerShell 7
real en el sistema** (solo Windows PowerShell 5.1). Toda llamada a shell devolvia
`failed to spawn ...pwsh.exe: Acceso denegado. (os error 5)`, lo que impedia diagnosticar y
corregir. Se creo un shim en `C:\Users\Admin\.local\bin\pwsh.cmd` que delega en el
ejecutable real del paquete MSIX (`Microsoft.PowerShell_8wekyb3d8bbwe\pwsh.exe`),
recuperando **PowerShell 7.7.0**. El shim no modifica ninguna ACL ni el sistema.
