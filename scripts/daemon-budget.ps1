<#
.SYNOPSIS
    Mide el presupuesto de memoria del daemon Rust en dry-run.

.DESCRIPTION
    Arranca N daemons aislados (pipe, mutex y data-dir únicos), espera a que
    terminen y resume la última línea `stats` de cada uno. No toca el producto
    instalado: siempre usa --dry-run y nombres de prueba.

.PARAMETER Seconds
    Duración de cada corrida. Por defecto 60.

.PARAMETER Runs
    Número de corridas. Por defecto 3.

.PARAMETER OutFile
    Ruta opcional para guardar el JSON con todas las corridas.

.PARAMETER Exe
    Ruta al ejecutable. Por defecto target\release\aura-probe.exe.

.EXAMPLE
    pwsh -File scripts\daemon-budget.ps1 -Seconds 60 -Runs 3
#>
param(
    [int]$Seconds = 60,
    [int]$Runs = 3,
    [string]$OutFile,
    [string]$Exe,
    [switch]$Quiet
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
if (-not $Exe) {
    $Exe = Join-Path $root 'rust\aura-probe\target\release\aura-probe.exe'
}
if (-not (Test-Path $Exe)) {
    throw "No existe $Exe. Compila con: cargo build --release"
}

$probe = & $Exe probe --no-design | ConvertFrom-Json
$source = $probe.sensors.source

$results = @()
for ($i = 1; $i -le $Runs; $i++) {
    $tag = [guid]::NewGuid().ToString('N')
    $dataDir = Join-Path $env:TEMP "aura-budget-$tag"
    $stdout = Join-Path $env:TEMP "aura-budget-$tag.out"
    $stderr = Join-Path $env:TEMP "aura-budget-$tag.err"

    $arguments = @(
        'daemon', '--dry-run',
        '--pipe', "Aura.Budget.$tag",
        '--mutex', "Local\Aura.Budget.$tag",
        '--data-dir', $dataDir,
        '--seconds', "$Seconds",
        '--stats'
    )

    $process = Start-Process -FilePath $Exe -ArgumentList $arguments -PassThru `
        -RedirectStandardOutput $stdout -RedirectStandardError $stderr -WindowStyle Hidden
    if (-not $process.WaitForExit(($Seconds + 60) * 1000)) {
        $process.Kill()
        throw "La corrida $i no terminó a tiempo"
    }

    $last = Get-Content $stdout | Where-Object { $_ -match '"stats"' } | Select-Object -Last 1
    if (-not $last) {
        $errorText = Get-Content $stderr -ErrorAction SilentlyContinue | Out-String
        throw "La corrida $i no produjo stats. stderr: $errorText"
    }

    $payload = $last | ConvertFrom-Json
    $proc = $payload.stats.proc
    $results += [pscustomobject]@{
        run         = $i
        source      = $source
        seconds     = $Seconds
        wsMb        = [math]::Round($proc.wsBytes / 1MB, 2)
        peakWsMb    = [math]::Round($proc.peakWsBytes / 1MB, 2)
        privateMb   = [math]::Round($proc.privateBytes / 1MB, 2)
        peakCommit  = [math]::Round($proc.peakCommitBytes / 1MB, 2)
        handles     = $proc.handles
        threads     = $proc.threads
        modules     = $proc.modules
        cpuMs       = [math]::Round($proc.cpuMs, 0)
        exit        = $process.ExitCode
    }

    Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue
    Remove-Item -Force $stdout, $stderr -ErrorAction SilentlyContinue
}

if (-not $Quiet) {
    $results | Format-Table -AutoSize | Out-String | Write-Host
}

if ($OutFile) {
    $results | ConvertTo-Json | Set-Content -Path $OutFile -Encoding UTF8
    if (-not $Quiet) { Write-Host "Guardado en $OutFile" }
}