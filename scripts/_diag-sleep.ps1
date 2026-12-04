$ErrorActionPreference = 'Continue'

"=== INFORME DE BATERIA (sin admin) ==="
$out = Join-Path $env:TEMP 'aura-battery.html'
if (Test-Path $out) { Remove-Item $out -Force }
powercfg /batteryreport /output $out 2>&1 | Select-Object -First 4
if (Test-Path $out) {
    "ARCHIVO OK: {0:N0} KB" -f ((Get-Item $out).Length / 1KB)
} else {
    "NO SE GENERO"
}

"`n=== EVENTOS KERNEL-POWER (24 h) ==="
$since = (Get-Date).AddDays(-1)
try {
    Get-WinEvent -FilterHashtable @{LogName='System'; ProviderName='Microsoft-Windows-Kernel-Power'; StartTime=$since} -ErrorAction Stop |
        Where-Object { @(42,107,506,507,131,187) -contains $_.Id } |
        ForEach-Object {
            [pscustomobject]@{
                Hora = $_.TimeCreated.ToString('dd/MM HH:mm:ss')
                Id   = $_.Id
                Texto = (($_.Message -split "`r?`n")[0]).Trim()
            }
        } | Format-Table -AutoSize -Wrap
} catch { "sin eventos: $($_.Exception.Message)" }

"`n=== POWER-TROUBLESHOOTER ==="
try {
    Get-WinEvent -FilterHashtable @{LogName='System'; ProviderName='Microsoft-Windows-Power-Troubleshooter'; StartTime=$since} -ErrorAction Stop |
        ForEach-Object {
            [pscustomobject]@{
                Hora  = $_.TimeCreated.ToString('dd/MM HH:mm:ss')
                Texto = (($_.Message -split "`r?`n")[0..2] -join ' | ')
            }
        } | Format-Table -AutoSize -Wrap
} catch { "sin eventos: $($_.Exception.Message)" }