$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'artifacts\publish\Aura.Cli.exe'
$log = Join-Path $root 'artifacts\baseline-battery.log'

function Write-Log([string]$text) {
    $line = "{0}  {1}" -f (Get-Date -Format 'HH:mm:ss'), $text
    $line | Tee-Object -FilePath $log -Append
}

if (-not (Test-Path $exe)) { throw 'Falta el ejecutable publicado. Ejecuta scripts\publish.ps1.' }

Write-Log 'Esperando a que desenchufes el portátil (máximo 15 min)...'
$source = 'Ac'
for ($i = 0; $i -lt 180; $i++) {
    $status = & $exe status --json | ConvertFrom-Json
    $source = $status.source
    if ($source -eq 'Battery') { break }
    Start-Sleep -Seconds 5
}

if ($source -ne 'Battery') {
    Write-Log 'No se detectó el desenchufe. Medición cancelada.'
    exit 1
}

Write-Log 'Desenchufado. Midiendo 15 minutos (la pantalla se mantendrá encendida).'
& $exe bench battery --minutes 15 --label baseline 2>&1 | ForEach-Object { Write-Log $_ }
Write-Log 'Medición terminada.'
