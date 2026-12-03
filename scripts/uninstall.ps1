$ErrorActionPreference = 'Stop'

$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
    Write-Host 'Solicitando elevación...' -ForegroundColor Yellow
    $quoted = '"' + $PSCommandPath + '"'
    Start-Process powershell.exe -Verb RunAs -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $quoted)
    return
}

$exe = Join-Path $env:ProgramFiles 'Aura\Aura.exe'
if (-not (Test-Path $exe)) {
    Write-Host 'Aura no está instalado en Program Files.' -ForegroundColor Yellow
    return
}

Write-Host 'Desinstalando y restaurando el estado original...' -ForegroundColor Cyan
& $exe uninstall
if ($LASTEXITCODE -ne 0) { throw "La desinstalación falló con código $LASTEXITCODE." }

Write-Host 'Desinstalado. Plan activo:' -ForegroundColor Green
powercfg /getactivescheme
powercfg /list