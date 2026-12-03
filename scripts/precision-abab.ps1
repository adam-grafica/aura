param(
    [int]$BlockMinutes = 5,
    [double]$Load = 25
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'artifacts\publish\Aura.Cli.exe'
$log = Join-Path $root 'artifacts\precision-abab.log'

function Write-Log([string]$text) {
    $line = "{0}  {1}" -f (Get-Date -Format 'HH:mm:ss'), $text
    $line | Tee-Object -FilePath $log -Append
}

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class AuraPpmAbab {
    [DllImport("powrprof.dll")] public static extern uint PowerSetActiveOverlayScheme(ref Guid overlay);
}
'@

function Set-Overlay([string]$guid) {
    $g = [Guid]$guid
    [AuraPpmAbab]::PowerSetActiveOverlayScheme([ref]$g) | Out-Null
}

function Set-Brightness([int]$value) {
    $m = Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightnessMethods
    $m | ForEach-Object { Invoke-CimMethod -InputObject $_ -MethodName WmiSetBrightness -Arguments @{Timeout=[uint32]0; Brightness=[byte]$value} | Out-Null }
}

function Set-Stock {
    powercfg /setactive 381b4222-f694-41f0-9685-ff5bb260df2e | Out-Null
    Set-Overlay '00000000-0000-0000-0000-000000000000'
    powercfg /setdcvalueindex 381b4222-f694-41f0-9685-ff5bb260df2e 7516b95f-f776-4464-8c53-06167f40cc99 fbd9aa66-9553-4097-ba44-ed6e9d65eab8 1 | Out-Null
    Set-Brightness 100
}

function Set-Aura {
    powercfg /setactive 3f145968-4a13-42e6-b27d-15453dbd871f | Out-Null
    Set-Overlay '961cc777-2547-4f9d-8174-7d86181b8a7a'
    Set-Brightness 55
}

# Sin daemon durante todo el ensayo: cada bloque es un estado estatico controlado.
schtasks /end /tn "Aura Agent" 2>&1 | Out-Null
Get-Process Aura -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Seconds 2

$status = & $exe status --json | ConvertFrom-Json
if ($status.source -ne 'Battery') { Write-Log 'Se requiere bateria.'; exit 1 }
if ($status.BatteryPercent -lt 24) { Write-Log ("Bateria {0}% demasiado baja para el ensayo." -f $status.batteryPercent); exit 1 }

Write-Log ("ABAB: {0} bloques de {1} min, carga {2}%, bateria inicial {3}%" -f 4, $BlockMinutes, $Load, $status.batteryPercent)

$order = @('stock', 'aura', 'stock', 'aura')
$index = 0
foreach ($state in $order) {
    $index++
    $status = & $exe status --json | ConvertFrom-Json
    if ($status.source -ne 'Battery') { Write-Log 'Se enchufo durante el ensayo; abortando.'; exit 1 }
    if ($status.batteryPercent -lt 22) { Write-Log ("Bateria {0}%: abortando por seguridad." -f $status.batteryPercent); exit 1 }

    if ($state -eq 'stock') { Set-Stock } else { Set-Aura }
    Start-Sleep -Seconds 8

    $check = & $exe status --json | ConvertFrom-Json
    Write-Log ("Bloque {0} ({1}): plan={2} overlay={3} brillo={4}% bateria={5}%" -f $index, $state, $check.activePlan, $check.overlay, $check.brightnessPercent, $check.batteryPercent)

    & $exe bench battery --minutes $BlockMinutes --load $Load --label ("prec-{0}-{1}" -f $state, $index) 2>&1 | ForEach-Object { Write-Log $_ }
}

Write-Log 'ABAB terminado.'
