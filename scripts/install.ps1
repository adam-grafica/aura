$ErrorActionPreference = 'Stop'

$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
    Write-Host 'Solicitando elevación...' -ForegroundColor Yellow
    $quoted = '"' + $PSCommandPath + '"'
    Start-Process powershell.exe -Verb RunAs -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $quoted)
    return
}

$root = Split-Path -Parent $PSScriptRoot
$publish = Join-Path $root 'artifacts\publish'
$exe = Join-Path $publish 'Aura.Cli.exe'

if (-not (Test-Path $exe)) {
    Write-Host 'Publicando primero...' -ForegroundColor Cyan
    & (Join-Path $PSScriptRoot 'publish.ps1')
}

Write-Host 'Instalando Aura (snapshot + plan + tarea al logon)...' -ForegroundColor Cyan
& $exe install
if ($LASTEXITCODE -ne 0) { throw "La instalación falló con código $LASTEXITCODE." }

Write-Host 'Instalado. Comprobando tarea y estado...' -ForegroundColor Green
schtasks /query /tn 'Aura Agent' /fo LIST
& (Join-Path $env:ProgramFiles 'Aura\Aura.exe') status