$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$log = Join-Path $root 'artifacts\restore-baseline.log'
$exe = 'C:\Program Files\Aura\Aura.exe'

try {
    schtasks /end /tn "Aura Agent" *>&1 | Out-Null
    Start-Sleep -Seconds 2
    & $exe restore *>&1 | Tee-Object -FilePath $log
    "EXIT=$LASTEXITCODE" | Tee-Object -FilePath $log -Append
} catch {
    ($_ | Out-String) | Tee-Object -FilePath $log -Append
    "EXIT=1" | Tee-Object -FilePath $log -Append
}
