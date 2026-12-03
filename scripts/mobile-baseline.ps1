$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'artifacts\publish\Aura.Cli.exe'
$log = Join-Path $root 'artifacts\mobile-ab.log'

function Write-Log([string]$text) {
    $line = "{0}  {1}" -f (Get-Date -Format 'HH:mm:ss'), $text
    $line | Tee-Object -FilePath $log -Append
}

function Get-ActiveDisplays {
    @(Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBasicDisplayParams -ErrorAction SilentlyContinue |
        Where-Object { $_.Active }).Count
}

Write-Log 'Esperando a que quede una sola pantalla (dock desconectado), máximo 12 min...'
$deadline = (Get-Date).AddMinutes(12)
$count = Get-ActiveDisplays
while ((Get-Date) -lt $deadline) {
    $count = Get-ActiveDisplays
    if ($count -le 1) { break }
    Start-Sleep -Seconds 5
}

if ($count -gt 1) {
    Write-Log ("Siguen {0} pantallas activas; medición cancelada." -f $count)
    exit 1
}

$status = & $exe status --json | ConvertFrom-Json
if ($status.source -ne 'Battery') {
    Write-Log 'Se requiere batería; medición cancelada.'
    exit 1
}

Write-Log ("BASELINE MOVIL · pantallas={0} plan={1} brillo={2}% · 15 min carga 25%" -f $count, $status.activePlan, $status.brightnessPercent)
& $exe bench battery --minutes 15 --load 25 --label mobile-baseline 2>&1 | ForEach-Object { Write-Log $_ }
Write-Log 'BASELINE MOVIL terminado.'
