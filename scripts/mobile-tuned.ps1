$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'artifacts\publish\Aura.Cli.exe'
$log = Join-Path $root 'artifacts\mobile-ab.log'

function Write-Log([string]$text) {
    $line = "{0}  {1}" -f (Get-Date -Format 'HH:mm:ss'), $text
    $line | Tee-Object -FilePath $log -Append
}

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class AuraPpmTuned {
    [DllImport("powrprof.dll")] public static extern uint PowerSetActiveOverlayScheme(ref Guid overlay);
}
'@

powercfg /setactive 3f145968-4a13-42e6-b27d-15453dbd871f | Out-Null
$eco = [Guid]'961cc777-2547-4f9d-8174-7d86181b8a7a'
$rc = [AuraPpmTuned]::PowerSetActiveOverlayScheme([ref]$eco)
$methods = Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightnessMethods
$methods | ForEach-Object { Invoke-CimMethod -InputObject $_ -MethodName WmiSetBrightness -Arguments @{Timeout=[uint32]0; Brightness=[byte]55} | Out-Null }
Start-Sleep -Seconds 3

$status = & $exe status --json | ConvertFrom-Json
Write-Log ("ESTADO TUNED · plan={0} overlay={1} brillo={2}% fuente={3} rc_overlay={4}" -f $status.activePlan, $status.overlay, $status.brightnessPercent, $status.source, $rc)

if ($status.source -ne 'Battery') { Write-Log 'Se requiere batería; medición cancelada.'; exit 1 }

Write-Log ("TUNED MOVIL · pantallas=1 · 15 min carga 25%")
& $exe bench battery --minutes 15 --load 25 --label mobile-tuned 2>&1 | ForEach-Object { Write-Log $_ }
Write-Log 'TUNED MOVIL terminado.'
