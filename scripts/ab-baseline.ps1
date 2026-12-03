$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'artifacts\publish\Aura.Cli.exe'
$log = Join-Path $root 'artifacts\ab.log'

function Write-Log([string]$text) {
    $line = "{0}  {1}" -f (Get-Date -Format 'HH:mm:ss'), $text
    $line | Tee-Object -FilePath $log -Append
}

$status = & $exe status --json | ConvertFrom-Json
if ($status.source -ne 'Battery') { Write-Log 'Se requiere batería. Cancelado.'; exit 1 }

Write-Log ("BASELINE A/B · plan={0} brillo={1}% · 8 min con carga 25%" -f $status.activePlan, $status.brightnessPercent)
& $exe bench battery --minutes 8 --load 25 --label ab-baseline 2>&1 | ForEach-Object { Write-Log $_ }
Write-Log 'BASELINE A/B terminado.'
