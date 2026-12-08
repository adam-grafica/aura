# Arnés de paridad de sensores: oráculo .NET frente a sondas Rust, en el mismo minuto.
#
# Uso:  pwsh -File scripts\parity-sensors.ps1 [-Seconds 60] [-Hz 1]
#
# Las dos series se graban a la vez (el oráculo por su grabador, Rust por `aura-probe stream`)
# y se emparejan por marca de tiempo. Comparar dos ejecuciones seguidas no mide paridad: mide
# que la máquina cambió.
#
# Cada campo tiene una tolerancia declarada y justificada. No se comparan números "a ojo":
# un campo que se pasa falla el arnés.
#
# Tres resultados posibles por campo:
#   igual      -> dentro de la tolerancia
#   distinto   -> fuera de la tolerancia (falla)
#   solo-rust  -> el oráculo devuelve null y Rust un valor (mejora, pero se lista)
#   solo-oraculo -> el oráculo tiene dato y Rust no (pérdida; falla)
#
# No modifica el sistema: el grabador .NET usa DryRun y Rust solo lee.

param(
    [int]$Seconds = 60,
    [int]$Hz = 1,
    [int]$MaxSkewMs = 600
)

$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
$cli = Join-Path $repo 'artifacts\publish\Aura.Cli.exe'
$rust = Join-Path $repo 'rust\aura-probe\target\release\aura-probe.exe'
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'

if (-not (Test-Path $cli)) { throw "falta $cli; ejecuta scripts\publish.ps1" }
# Se compila siempre: comparar contra un binario anterior mide el código de ayer, no el de hoy.
Write-Host 'compilando aura-probe en release'
Push-Location (Join-Path $repo 'rust\aura-probe')
try { & $cargo build --release } finally { Pop-Location }
if (-not (Test-Path $rust)) { throw "no se pudo compilar $rust" }

$work = Join-Path $env:TEMP ('aura-parity-' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
New-Item -ItemType Directory -Force -Path $work | Out-Null
$oraclePath = Join-Path $work 'oracle.jsonl'
$rustPath = Join-Path $work 'rust.jsonl'

Write-Host ("grabando " + $Seconds + " s a " + $Hz + " Hz · " + $work)
$oracle = Start-Process -FilePath $cli -ArgumentList 'corpus', '--seconds', "$Seconds", '--hz', "$Hz", '--out', $oraclePath -NoNewWindow -PassThru
Start-Sleep -Seconds 2   # el oráculo tarda en arrancar; Rust no debe ir por delante
$probe = Start-Process -FilePath $rust -ArgumentList 'stream', '--hz', "$Hz", '--seconds', "$($Seconds - 2)", '--wait-ms', '8000' -NoNewWindow -PassThru -RedirectStandardOutput $rustPath
$probe.WaitForExit()
$oracle.WaitForExit()

if (-not (Test-Path $oraclePath) -or -not (Test-Path $rustPath)) { throw "alguna serie no se grabó" }

# La marca de tiempo se extrae del texto: ConvertFrom-Json convierte las cadenas ISO en DateTime
# con la cultura local y pierde el desfase -03:00, que es justo lo que hay que conservar.
$oracleSamples = @(Get-Content $oraclePath | Where-Object { $_ -match '"kind":"sample"' } | ForEach-Object {
        $stamp = [regex]::Match($_, '"at":"([^"]+)"').Groups[1].Value
        $at = [DateTimeOffset]::Parse($stamp, [cultureinfo]::InvariantCulture).ToUnixTimeMilliseconds()
        [pscustomobject]@{ At = $at; Sensors = ($_ | ConvertFrom-Json).sensors }
    })

$rustSamples = @(Get-Content $rustPath | ForEach-Object {
        $row = $_ | ConvertFrom-Json
        [pscustomobject]@{ At = [long]$row.atMs; Sensors = $row.sensors }
    })

Write-Host ("oráculo: " + $oracleSamples.Count + " muestras · Rust: " + $rustSamples.Count)

# Tolerancias. `Kind` decide el comparador: exacto, número o número opcional.
$spec = @(
    @{ Field = 'source';               Kind = 'exact' },
    @{ Field = 'batteryPercent';       Kind = 'number'; Tol = 1 },
    @{ Field = 'dischargeRateMw';      Kind = 'number'; Tol = 5000; Relative = 0.20 },
    # Cada lado promedia su propia ventana de ~1 s y las ventanas están desfasadas hasta 600 ms:
    # con carga variable se midió una diferencia de 15,8 puntos. La media de las dos series
    # (que el informe imprime) delata un sesgo sistemático; la tolerancia solo cubre el ruido.
    @{ Field = 'cpuTotalPercent';      Kind = 'number'; Tol = 20 },
    @{ Field = 'foregroundCpuPercent'; Kind = 'number'; Tol = 5; Foreground = $true },
    @{ Field = 'foregroundPid';        Kind = 'exact';  Foreground = $true },
    @{ Field = 'foregroundExe';        Kind = 'exact';  Foreground = $true },
    @{ Field = 'userActive';           Kind = 'exact' },
    @{ Field = 'idleSeconds';          Kind = 'number'; Tol = 2.5 },
    @{ Field = 'brightnessPercent';    Kind = 'number'; Tol = 1 },
    @{ Field = 'temperatureC';         Kind = 'number'; Tol = 1.0 },
    @{ Field = 'throttleReasons';      Kind = 'exact' },
    @{ Field = 'throttleKnown';        Kind = 'exact' },
    @{ Field = 'cpuQueueLength';       Kind = 'number'; Tol = 3 },
    @{ Field = 'dpcPercent';           Kind = 'number'; Tol = 3 },
    @{ Field = 'processCount';         Kind = 'number'; Tol = 5 }
)

$sums = @{}
foreach ($item in $spec) { $sums[$item.Field] = [pscustomobject]@{ Oracle = 0.0; Rust = 0.0; N = 0 } }

$stats = @{}
foreach ($item in $spec) {
    $stats[$item.Field] = [pscustomobject]@{
        Field = $item.Field; Equal = 0; Different = 0; OnlyRust = 0; OnlyOracle = 0; Max = 0.0; Skipped = 0; Worst = ''
    }
}

$pairs = 0
$foregroundChanged = 0
$idleResets = 0

foreach ($sample in $rustSamples) {
    $nearest = $oracleSamples |
        Sort-Object { [Math]::Abs($_.At - $sample.At) } |
        Select-Object -First 1
    if ($null -eq $nearest) { continue }
    if ([Math]::Abs($nearest.At - $sample.At) -gt $MaxSkewMs) { continue }
    $pairs++

    $a = $sample.Sensors
    $b = $nearest.Sensors
    $sameFocus = ($a.foregroundExe -eq $b.foregroundExe) -and ($a.foregroundPid -eq $b.foregroundPid)
    if (-not $sameFocus) { $foregroundChanged++ }

    # La inactividad se reinicia a cero cuando el usuario toca el teclado o el ratón. Si el
    # reinicio cae entre las dos lecturas (208 ms de desfase medidas), la diferencia no mide un
    # sensor distinto: mide que el reloj se puso a cero en medio. Se omite el par, y también el
    # booleano userActive, que se deriva de esa misma cifra.
    $idleOracle = [double]$b.idleSeconds
    $idleRust = [double]$a.idleSeconds
    $idleReset = ([Math]::Abs($idleOracle - $idleRust) -gt 2.5) -and (($idleOracle -lt 1.5) -or ($idleRust -lt 1.5))
    if ($idleReset) { $idleResets++ }

    foreach ($item in $spec) {
        $stat = $stats[$item.Field]
        if ($item.Foreground -and -not $sameFocus) { $stat.Skipped++; continue }
        if ($idleReset -and ($item.Field -eq 'idleSeconds' -or $item.Field -eq 'userActive')) { $stat.Skipped++; continue }

        $x = $b.($item.Field)   # oráculo
        $y = $a.($item.Field)   # Rust

        if ($item.Kind -eq 'exact') {
            if ($null -eq $x -and $null -eq $y) { $stat.Equal++; continue }
            if ($null -eq $x) { $stat.OnlyRust++; continue }
            if ($null -eq $y) { $stat.OnlyOracle++; continue }
            if ($x -eq $y) { $stat.Equal++ } else {
                $stat.Different++
                $stat.Worst = "$x -> $y"
            }
            continue
        }

        if ($null -eq $x -and $null -eq $y) { $stat.Equal++; continue }
        if ($null -eq $x) { $stat.OnlyRust++; continue }
        if ($null -eq $y) { $stat.OnlyOracle++; continue }

        $dx = [double]$x
        $dy = [double]$y
        $diff = [Math]::Abs($dx - $dy)
        $limit = [double]$item.Tol
        if ($item.Relative) {
            $relative = $diff / [Math]::Max([Math]::Abs($dx), 1.0)
            if ($relative -gt $item.Relative) { $limit = 0 } # se falla por la vía relativa
        }
        if ($diff -gt $stat.Max) {
            $stat.Max = $diff
            $stat.Worst = "$([Math]::Round($dx, 2)) -> $([Math]::Round($dy, 2))"
        }
        $sums[$item.Field].Oracle += $dx
        $sums[$item.Field].Rust += $dy
        $sums[$item.Field].N++
        if ($diff -le $limit) { $stat.Equal++ } else { $stat.Different++ }
    }
}

$failed = $false
$report = @()
foreach ($item in $spec) {
    $stat = $stats[$item.Field]
    $verdict = 'igual'
    if ($stat.Different -gt 0 -or $stat.OnlyOracle -gt 0) { $verdict = 'DISTINTO'; $failed = $true }
    elseif ($stat.OnlyRust -gt 0) { $verdict = 'solo-rust' }
    $max = if ($item.Kind -eq 'exact') { '' } else { [Math]::Round($stat.Max, 3) }
    $sum = $sums[$item.Field]
    $meanOracle = if ($sum.N -gt 0) { [Math]::Round($sum.Oracle / $sum.N, 2) } else { '' }
    $meanRust = if ($sum.N -gt 0) { [Math]::Round($sum.Rust / $sum.N, 2) } else { '' }
    $report += [pscustomobject]@{
        campo = $item.Field
        igual = $stat.Equal
        distinto = $stat.Different
        soloRust = $stat.OnlyRust
        soloOraculo = $stat.OnlyOracle
        saltado = $stat.Skipped
        maxDiff = $max
        mediaOraculo = $meanOracle
        mediaRust = $meanRust
        peor = $stat.Worst
        veredicto = $verdict
    }
}

$report | Format-Table -AutoSize | Out-String -Width 200 | Write-Host

Write-Host ("pares emparejados: " + $pairs + " · ventana máxima: " + $MaxSkewMs + " ms")
Write-Host ("pares omitidos: " + $foregroundChanged + " por cambio de foco · " + $idleResets + " por reinicio de inactividad entre lecturas")

$onlyRust = $report | Where-Object { $_.soloRust -gt 0 } | ForEach-Object { $_.campo }
if ($onlyRust) {
    Write-Host ("el oráculo no publica (Rust sí): " + ($onlyRust -join ', '))
}

if ($pairs -eq 0) {
    Write-Host 'FALLO: no hubo ningún par dentro de la ventana; revisa las marcas de tiempo'
    exit 2
}

if ($failed) {
    Write-Host 'PARIDAD: FALLO'
    exit 1
}

Write-Host 'PARIDAD: OK (ningún campo fuera de tolerancia y ningún dato perdido)'
exit 0