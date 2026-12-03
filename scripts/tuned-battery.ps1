$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'artifacts\publish\Aura.Cli.exe'
$log = Join-Path $root 'artifacts\tuned-battery.log'

function Write-Log([string]$text) {
    $line = "{0}  {1}" -f (Get-Date -Format 'HH:mm:ss'), $text
    $line | Tee-Object -FilePath $log -Append
}

$status = & $exe status --json | ConvertFrom-Json
if ($status.source -ne 'Battery') {
    Write-Log 'El equipo está enchufado; la medición tuned requiere batería. Cancelada.'
    exit 1
}

Write-Log 'Equipo en batería con Aura activo. Midiendo 15 minutos.'
& $exe bench battery --minutes 15 --label tuned 2>&1 | ForEach-Object { Write-Log $_ }
Write-Log 'Medición tuned terminada.'
