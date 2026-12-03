$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'artifacts\publish\Aura.Cli.exe'
$log = Join-Path $root 'artifacts\confirm-ab.log'

function Write-Log([string]$text) {
    $line = "{0}  {1}" -f (Get-Date -Format 'HH:mm:ss'), $text
    $line | Tee-Object -FilePath $log -Append
}

schtasks /run /tn "Aura Agent" 2>&1 | Out-Null
Start-Sleep -Seconds 6

$status = & $exe status --json | ConvertFrom-Json
Write-Log ("TUNED CONFIRM · plan={0} overlay={1} brillo={2}% fuente={3}" -f $status.activePlan, $status.overlay, $status.brightnessPercent, $status.source)
if ($status.source -ne 'Battery') { Write-Log 'Se requiere bateria.'; exit 1 }

Write-Log 'Midiendo 15 min (carga 25%, Aura activo sin brillo adaptable).'
& $exe bench battery --minutes 15 --load 25 --label confirm-tuned 2>&1 | ForEach-Object { Write-Log $_ }
Write-Log 'TUNED CONFIRM terminado.'
