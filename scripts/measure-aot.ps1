#requires -Version 7
<#
  Protocolo de medida del experimento AOT. Lanza un proceso nuevo por muestra
  (nunca reutiliza el proceso) y registra:
    - arranque: reloj de pared desde Process.Start hasta WaitForExit
    - RSS pico: sondeo de PeakWorkingSet64 (GetProcessMemoryInfo bajo el capó)
    - CPU: TotalProcessorTime del proceso, leido antes de que termine
  No modifica el sistema: solo abre procesos hijos y los observa.
#>
param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [string]$Arguments = 'version',
    [int]$Runs = 20,
    [string]$OutFile
)

$ErrorActionPreference = 'Stop'

function Get-Percentile {
    param([double[]]$Values, [double]$P)
    if ($Values.Count -eq 0) { return 0 }
    $sorted = $Values | Sort-Object
    $index = [Math]::Min($sorted.Count - 1, [Math]::Floor($sorted.Count * $P))
    return [double]$sorted[$index]
}

$rows = [System.Collections.Generic.List[object]]::new()

for ($i = 1; $i -le $Runs; $i++) {
    $psi = [System.Diagnostics.ProcessStartInfo]::new()
    $psi.FileName = $Exe
    $psi.Arguments = $Arguments
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true
    $psi.WorkingDirectory = Split-Path -Parent $Exe

    $watch = [System.Diagnostics.Stopwatch]::StartNew()
    $process = [System.Diagnostics.Process]::Start($psi)
    $stdoutTask = $process.StandardOutput.ReadToEndAsync()
    $stderrTask = $process.StandardError.ReadToEndAsync()

    $peak = 0L
    $cpuMs = 0.0
    while (-not $process.HasExited) {
        try {
            $process.Refresh()
            $current = $process.PeakWorkingSet64
            if ($current -gt $peak) { $peak = $current }
            $cpuMs = $process.TotalProcessorTime.TotalMilliseconds
        } catch { }
    }

    $process.WaitForExit()
    $watch.Stop()
    $out = $stdoutTask.GetAwaiter().GetResult()
    $err = $stderrTask.GetAwaiter().GetResult()

    $rows.Add([pscustomobject]@{
        Run        = $i
        WallMs     = [Math]::Round($watch.Elapsed.TotalMilliseconds, 1)
        PeakRssMb  = [Math]::Round($peak / 1MB, 2)
        CpuMs      = [Math]::Round($cpuMs, 1)
        ExitCode   = $process.ExitCode
        Output     = ($out + $err).Trim()
    })
}

$wall = [double[]]$rows.WallMs
$rss = [double[]]$rows.PeakRssMb
$cpu = [double[]]$rows.CpuMs

$summary = [pscustomobject]@{
    Exe         = $Exe
    Arguments   = $Arguments
    Runs        = $Runs
    WallMedianMs = [Math]::Round(($wall | Sort-Object)[[int][Math]::Floor($wall.Count / 2)], 1)
    WallP95Ms    = [Math]::Round((Get-Percentile $wall 0.95), 1)
    WallMinMs    = [Math]::Round(($wall | Measure-Object -Minimum).Minimum, 1)
    WallMaxMs    = [Math]::Round(($wall | Measure-Object -Maximum).Maximum, 1)
    RssPeakMedianMb = [Math]::Round(($rss | Sort-Object)[[int][Math]::Floor($rss.Count / 2)], 2)
    RssPeakMaxMb    = [Math]::Round(($rss | Measure-Object -Maximum).Maximum, 2)
    CpuMedianMs  = [Math]::Round(($cpu | Sort-Object)[[int][Math]::Floor($cpu.Count / 2)], 1)
    ExitCodes    = ($rows.ExitCode | Sort-Object -Unique) -join ','
    SampleOutput = $rows[0].Output
}

$summary | ConvertTo-Json -Depth 4

if ($OutFile) {
    $payload = [pscustomobject]@{ Summary = $summary; Rows = $rows }
    $payload | ConvertTo-Json -Depth 6 | Set-Content -Path $OutFile -Encoding utf8
}
