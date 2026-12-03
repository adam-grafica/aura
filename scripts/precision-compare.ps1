param([string]$BenchDir = "$env:ProgramData\Aura\bench")

$ErrorActionPreference = 'Stop'

function Load-Blocks([string]$state) {
    Get-ChildItem $BenchDir -Filter "prec-$state-*.json" | Sort-Object LastWriteTime | Select-Object -Last 2 | ForEach-Object {
        $json = Get-Content $_.FullName -Raw | ConvertFrom-Json
        [pscustomobject]@{
            Estado = $state
            Bloque = $_.Name
            Regresion = if ($null -ne $json.BatterySlopeWatts) { [double]$json.BatterySlopeWatts } else { [double]$json.BatteryWatts }
            ErrorEstandar = if ($null -ne $json.BatteryWattsStdError) { [double]$json.BatteryWattsStdError } else { 0 }
            R2 = if ($null -ne $json.BatteryRSquared) { [double]$json.BatteryRSquared } else { 0 }
            Extremos = [double]$json.BatteryWatts
            Energia = if ($null -ne $json.BatteryEnergyWh) { [double]$json.BatteryEnergyWh } else { 0 }
        }
    }
}

$stock = @(Load-Blocks 'stock')
$aura = @(Load-Blocks 'aura')

if ($stock.Count -lt 2 -or $aura.Count -lt 2) { "Faltan bloques: stock=$($stock.Count) aura=$($aura.Count)"; exit 1 }

@($stock + $aura) | Select-Object Estado, Regresion, ErrorEstandar, R2, Energia | Format-Table -AutoSize

$stockMean = ($stock | Measure-Object Regresion -Average).Average
$auraMean = ($aura | Measure-Object Regresion -Average).Average
$stockSd = [math]::Sqrt((($stock | ForEach-Object { [math]::Pow($_.Regresion - $stockMean, 2) } | Measure-Object -Sum).Sum) / ($stock.Count - 1))
$auraSd = [math]::Sqrt((($aura | ForEach-Object { [math]::Pow($_.Regresion - $auraMean, 2) } | Measure-Object -Sum).Sum) / ($aura.Count - 1))

$delta = $stockMean - $auraMean
$combined = [math]::Sqrt(($stockSd * $stockSd / $stock.Count) + ($auraSd * $auraSd / $aura.Count))
$pct = 100.0 * $delta / $stockMean

"Stock: {0:N2} W (sd {1:N2}) · Aura: {2:N2} W (sd {3:N2})" -f $stockMean, $stockSd, $auraMean, $auraSd
"Diferencia: {0:N2} ± {1:N2} W ({2:N1}% ± {3:N1}%)" -f $delta, $combined, $pct, (100.0 * $combined / $stockMean)
$verdict = if ($delta - $combined -le 0) { 'NO CONCLUYENTE (la diferencia no supera el ruido)' }
           elseif ($pct -ge 15) { 'MEJORA CLARA' }
           elseif ($pct -ge 5) { 'MEJORA MODERADA' }
           else { 'MEJORA PEQUENA' }
"Veredicto: $verdict"
