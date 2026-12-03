$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$log = Join-Path $root 'artifacts\install.log'
$exe = Join-Path $root 'artifacts\publish\Aura.Cli.exe'

try {
    & $exe install *>&1 | Tee-Object -FilePath $log
    "EXIT=$LASTEXITCODE" | Tee-Object -FilePath $log -Append
} catch {
    ($_ | Out-String) | Tee-Object -FilePath $log -Append
    "EXIT=1" | Tee-Object -FilePath $log -Append
}
