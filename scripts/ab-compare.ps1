param([string]$BenchDir = "$env:ProgramData\Aura\bench")

$ErrorActionPreference = 'Stop'

function Get-Report([string]$label) {
    $file = Get-ChildItem $BenchDir -Filter "*$label.json" | Sort-Object LastWriteTime | Select-Object -Last 1
    if (-not $file) { throw "No hay informe '$label' en $BenchDir" }
    $json = Get-Content $file.FullName -Raw | ConvertFrom-Json
    [pscustomobject]@{
        Label      = $json.Label
        When       = [datetime]$json.CreatedAt
        Watts      = if ($null -ne $json.BatteryWatts) { [double]$json.BatteryWatts } else { $null }
        EnergyWh   = if ($null -ne $json.BatteryEnergyWh) { [double]$json.BatteryEnergyWh } else { $null }
        Hours      = if ($null -ne $json.ProjectedHours) { [double]$json.ProjectedHours } else { $null }
        Brightness = $json.BrightnessPercent
        File       = $file.Name
    }
}

$base = Get-Report 'ab-baseline'
$tuned = Get-Report 'ab-tuned'

@($base, $tuned) | Select-Object Label, When, Watts, EnergyWh, Hours, Brightness | Format-Table -AutoSize

$deltaW = $base.Watts - $tuned.Watts
$pct = if ($base.Watts -gt 0) { 100.0 * $deltaW / $base.Watts } else { 0 }
$gainH = $tuned.Hours - $base.Hours

"Ahorro: {0:N2} W ({1:N1}%) · autonomia +{2:N1} h" -f $deltaW, $pct, $gainH

$verdict = if ($pct -ge 15) { 'MEJORA CLARA' } elseif ($pct -ge 5) { 'MEJORA MODERADA' } elseif ($pct -gt -5) { 'SIN CAMBIO MEDIBLE' } else { 'REGRESION' }
"Veredicto: $verdict"
