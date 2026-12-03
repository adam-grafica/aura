$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'artifacts\publish\Aura.Cli.exe'
$log = Join-Path $root 'artifacts\confirm-ab.log'

function Write-Log([string]$text) {
    $line = "{0}  {1}" -f (Get-Date -Format 'HH:mm:ss'), $text
    $line | Tee-Object -FilePath $log -Append
}

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class AuraPpmConfirm {
    [DllImport("powrprof.dll")] public static extern uint PowerSetActiveOverlayScheme(ref Guid overlay);
}
'@

# Detener Aura para medir el estado de fabrica
schtasks /end /tn "Aura Agent" 2>&1 | Out-Null
Get-Process Aura -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Seconds 2

powercfg /setactive 381b4222-f694-41f0-9685-ff5bb260df2e | Out-Null
$balanced = [Guid]'00000000-0000-0000-0000-000000000000'
[AuraPpmConfirm]::PowerSetActiveOverlayScheme([ref]$balanced) | Out-Null
powercfg /setdcvalueindex 381b4222-f694-41f0-9685-ff5bb260df2e 7516b95f-f776-4464-8c53-06167f40cc99 fbd9aa66-9553-4097-ba44-ed6e9d65eab8 1 | Out-Null

$m = Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightnessMethods
$m | ForEach-Object { Invoke-CimMethod -InputObject $_ -MethodName WmiSetBrightness -Arguments @{Timeout=[uint32]0; Brightness=[byte]100} | Out-Null }
Start-Sleep -Seconds 3

$status = & $exe status --json | ConvertFrom-Json
Write-Log ("BASELINE CONFIRM · plan={0} overlay={1} brillo={2}% fuente={3}" -f $status.activePlan, $status.overlay, $status.brightnessPercent, $status.source)
if ($status.source -ne 'Battery') { Write-Log 'Se requiere bateria.'; exit 1 }

Write-Log 'Midiendo 15 min (carga 25%, estado de fabrica).'
& $exe bench battery --minutes 15 --load 25 --label confirm-baseline 2>&1 | ForEach-Object { Write-Log $_ }
Write-Log 'BASELINE CONFIRM terminado.'
