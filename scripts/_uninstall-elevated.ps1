$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'artifacts\publish\Aura.Cli.exe'
$log = Join-Path $root 'artifacts\uninstall.log'

try {
    & $exe uninstall *>&1 | Tee-Object -FilePath $log
    "EXIT=$LASTEXITCODE" | Tee-Object -FilePath $log -Append
} catch {
    ($_ | Out-String) | Tee-Object -FilePath $log -Append
    "EXIT=1" | Tee-Object -FilePath $log -Append
}
