$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'artifacts\publish\Aura.Cli.exe'
$log = Join-Path $root 'artifacts\brightness-sweep.log'

function Write-Log([string]$text) {
    $line = "{0}  {1}" -f (Get-Date -Format 'HH:mm:ss'), $text
    $line | Tee-Object -FilePath $log -Append
}

function Set-Brightness([int]$value) {
    $m = Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightnessMethods
    $m | ForEach-Object { Invoke-CimMethod -InputObject $_ -MethodName WmiSetBrightness -Arguments @{Timeout=[uint32]0; Brightness=[byte]$value} | Out-Null }
}

function Read-Capacity {
    $b = Get-CimInstance -Namespace root/WMI -ClassName BatteryStatus -ErrorAction SilentlyContinue
    if ($b) { return [double]$b.RemainingCapacity }
    return $null
}

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class AuraPpmSweep {
    [DllImport("powrprof.dll")] public static extern uint PowerSetActiveOverlayScheme(ref Guid overlay);
}
'@

# Esperar bateria
Write-Log 'Esperando bateria (desenchufa), maximo 6 min...'
$deadline = (Get-Date).AddMinutes(6)
$source = 'Ac'
while ((Get-Date) -lt $deadline) {
    $status = & $exe status --json | ConvertFrom-Json
    $source = $status.source
    if ($source -eq 'Battery') { break }
    Start-Sleep -Seconds 5
}
if ($source -ne 'Battery') { Write-Log 'Sigue enchufado; barrido cancelado.'; exit 1 }

# Estado controlado: plan Equilibrado, overlay neutro, sin brillo adaptable
powercfg /setactive 381b4222-f694-41f0-9685-ff5bb260df2e | Out-Null
$balanced = [Guid]'00000000-0000-0000-0000-000000000000'
[AuraPpmSweep]::PowerSetActiveOverlayScheme([ref]$balanced) | Out-Null
powercfg /setdcvalueindex SCHEME_CURRENT SUB_VIDEO ADAPTBRIGHT 0 | Out-Null
Write-Log 'Brillo adaptable DC desactivado para el barrido.'

function Measure-Block([int]$brightness, [int]$seconds) {
    Set-Brightness $brightness
    Start-Sleep -Seconds 12   # asentar el cambio de panel

    $start = Read-Capacity
    $startedAt = Get-Date
    $rates = New-Object System.Collections.Generic.List[double]
    $endAt = (Get-Date).AddSeconds($seconds)

    while ((Get-Date) -lt $endAt) {
        $b = Get-CimInstance -Namespace root/WMI -ClassName BatteryStatus -ErrorAction SilentlyContinue
        if ($b -and $b.Discharging -and $b.DischargeRate -gt 0) { $rates.Add([double]$b.DischargeRate) }
        Start-Sleep -Seconds 2
    }

    $end = Read-Capacity
    $elapsed = ((Get-Date) - $startedAt).TotalHours
    $wh = if ($null -ne $start -and $null -ne $end) { ($start - $end) / 1000.0 } else { $null }
    $watts = if ($wh -and $elapsed -gt 0) { $wh / $elapsed } else { $null }
    $avgRate = if ($rates.Count -gt 0) { ($rates | Measure-Object -Average).Average / 1000.0 } else { $null }

    [pscustomobject]@{
        Brillo = $brightness
        EnergiaWh = if ($null -ne $wh) { [math]::Round($wh, 3) } else { $null }
        Vatios = if ($null -ne $watts) { [math]::Round($watts, 2) } else { $null }
        TasaMedia = if ($null -ne $avgRate) { [math]::Round($avgRate, 2) } else { $null }
        Muestras = $rates.Count
    }
}

Write-Log 'Iniciando barrido 100% -> 20% -> 100% (3 min por bloque, sin carga sintetica).'
$r1 = Measure-Block 100 180
$r2 = Measure-Block 20 180
$r3 = Measure-Block 100 180

$result = @($r1, $r2, $r3)
$result | Format-Table -AutoSize | Out-String | ForEach-Object { Write-Log $_ }
if ($null -ne $r1.Vatios -and $null -ne $r2.Vatios) {
    Write-Log ("Delta 100->20: {0:N2} W ({1:N1}%)" -f ($r1.Vatios - $r2.Vatios), (100.0 * ($r1.Vatios - $r2.Vatios) / $r1.Vatios))
}
if ($null -ne $r1.Vatios -and $null -ne $r3.Vatios) {
    Write-Log ("Deriva 100 vs 100 repetido: {0:N2} W" -f ($r1.Vatios - $r3.Vatios))
}
Write-Log 'Barrido terminado.'
