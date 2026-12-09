# Modo remoto de Aura: mantiene el sistema y la pantalla despiertos.
#
# Uso:
#   pwsh -File scripts\remote-mode.ps1 -On
#   pwsh -File scripts\remote-mode.ps1 -Off
#   pwsh -File scripts\remote-mode.ps1 -Status
#
# Es el control provisional hasta que el daemon Rust (R4) integre el mismo
# actuador. No toca el plan de energia ni el producto instalado en Program Files.
# La solicitud vive en el proceso hijo: si se cierra, Windows la libera sola.

[CmdletBinding()]
param(
    [switch]$On,
    [switch]$Off,
    [switch]$Status,
    [switch]$NoDisplay
)

$ErrorActionPreference = 'Stop'

$here = Split-Path -Parent $PSScriptRoot
$repoExe = Join-Path $here 'rust\aura-probe\target\release\aura-probe.exe'
$stateDir = Join-Path $env:LOCALAPPDATA 'Aura\remote'
$exe = Join-Path $stateDir 'aura-probe.exe'
$pidFile = Join-Path $stateDir 'remote.pid'
$outLog = Join-Path $stateDir 'remote.out.log'
$errLog = Join-Path $stateDir 'remote.err.log'

$selected = @($On, $Off, $Status).Where({ $_ }).Count
if ($selected -gt 1) { throw 'elige solo -On, -Off o -Status' }
if ($NoDisplay -and -not $On) { throw '-NoDisplay solo tiene sentido con -On' }
if (-not $On -and -not $Off) { $Status = $true }

function Get-RemoteProcess {
    if (-not (Test-Path -LiteralPath $pidFile)) { return $null }
    $raw = (Get-Content -LiteralPath $pidFile -Raw).Trim()
    $processId = 0
    if (-not [int]::TryParse($raw, [ref]$processId)) { return $null }
    return Get-Process -Id $processId -ErrorAction SilentlyContinue
}

function Show-Status {
    $process = Get-RemoteProcess
    if ($null -eq $process) {
        Write-Output '{"remote":{"active":false}}'
        return
    }
    Write-Output ('{"remote":{"active":true,"pid":' + $process.Id + '}}')
    if (Test-Path -LiteralPath $outLog) {
        Get-Content -LiteralPath $outLog | Select-Object -Last 1
    }
}

if ($On) {
    $process = Get-RemoteProcess
    if ($null -ne $process) {
        Show-Status
        exit 0
    }

    if (-not (Test-Path -LiteralPath $repoExe)) {
        throw "falta $repoExe; compila con: cargo build --release"
    }

    New-Item -ItemType Directory -Force -Path $stateDir | Out-Null
    Copy-Item -LiteralPath $repoExe -Destination $exe -Force
    Remove-Item -LiteralPath $outLog, $errLog -Force -ErrorAction SilentlyContinue

    $arguments = @('remote')
    if ($NoDisplay) { $arguments += '--no-display' }

    $started = Start-Process -FilePath $exe -ArgumentList $arguments -WindowStyle Hidden -PassThru `
        -RedirectStandardOutput $outLog -RedirectStandardError $errLog
    Set-Content -LiteralPath $pidFile -Value $started.Id -NoNewline
    Start-Sleep -Milliseconds 800

    if ($started.HasExited) {
        $errorText = ''
        if (Test-Path -LiteralPath $errLog) {
            $errorText = (Get-Content -LiteralPath $errLog -Raw).Trim()
        }
        Remove-Item -LiteralPath $pidFile -Force -ErrorAction SilentlyContinue
        throw "el proceso termino al arrancar: $errorText"
    }

    Show-Status
    exit 0
}

if ($Off) {
    $process = Get-RemoteProcess
    if ($null -ne $process) {
        try {
            Stop-Process -Id $process.Id -Force -ErrorAction Stop
            $process.WaitForExit(5000) | Out-Null
        } catch {
            # El proceso ya no existe: el estado final es el mismo.
        }
    }
    Remove-Item -LiteralPath $pidFile -Force -ErrorAction SilentlyContinue
    Write-Output '{"remote":{"active":false}}'
    exit 0
}

Show-Status
exit 0