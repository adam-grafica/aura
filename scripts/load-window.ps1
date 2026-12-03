$ErrorActionPreference = 'Stop'

$cpu0 = @{}
Get-Process | ForEach-Object { $cpu0[$_.Id] = @{ Name = $_.ProcessName; Cpu = $_.CPU } }

$samples = New-Object System.Collections.ArrayList

for ($i = 0; $i -lt 48; $i++) {
  $os   = Get-CimInstance Win32_PerfFormattedData_PerfOS_System
  $mem  = Get-CimInstance Win32_PerfFormattedData_PerfOS_Memory
  $disk = Get-CimInstance Win32_PerfFormattedData_PerfDisk_PhysicalDisk | Where-Object { $_.Name -eq '_Total' } | Select-Object -First 1
  $cpu  = Get-CimInstance Win32_PerfFormattedData_PerfOS_Processor | Where-Object { $_.Name -eq '_Total' } | Select-Object -First 1

  [void]$samples.Add([pscustomobject]@{
    Cpu      = [double]$cpu.PercentProcessorTime
    Utility  = [double]$cpu.PercentUserTime + [double]$cpu.PercentPrivilegedTime
    Queue    = [double]$os.ProcessorQueueLength
    AvailMb  = [double]$mem.AvailableMBytes
    PagesSec = [double]$mem.PagesPersec
    DiskQ    = [double]$disk.CurrentDiskQueueLength
    DiskBusy = [double]$disk.PercentDiskTime
  })

  Start-Sleep -Seconds 5
}

$cpu1 = Get-Process

function Stats($name, $values, $unit) {
  $sorted = @($values | Sort-Object)
  $mean = ($values | Measure-Object -Average).Average
  $p95 = $sorted[[math]::Min($sorted.Count - 1, [int][math]::Floor($sorted.Count * 0.95))]
  [pscustomobject]@{
    Metrica = $name; Media = [math]::Round($mean,1); P95 = [math]::Round($p95,1)
    Maximo = [math]::Round($sorted[-1],1); Unidad = $unit
  }
}

"=== VENTANA DE 4 MINUTOS (48 muestras cada 5 s) ==="
@(
  (Stats 'CPU total'        ($samples.Cpu)      '%'),
  (Stats 'Cola de CPU'      ($samples.Queue)    'hilos'),
  (Stats 'RAM disponible'   ($samples.AvailMb)  'MB'),
  (Stats 'Paginas/s'        ($samples.PagesSec) ''),
  (Stats 'Cola de disco'    ($samples.DiskQ)    'IO'),
  (Stats 'Disco ocupado'    ($samples.DiskBusy) '%')
) | Format-Table -AutoSize

$hot = @($samples | Where-Object { $_.Cpu -gt 50 })
"Rafagas > 50% de CPU: $($hot.Count)/$($samples.Count) muestras"
"Minimo de RAM disponible: {0:N0} MB" -f (($samples.AvailMb | Measure-Object -Minimum).Minimum)

"=== PROCESOS QUE MAS CPU GASTARON ==="
$rows = foreach ($p in $cpu1) {
  if (-not $cpu0.ContainsKey($p.Id)) { continue }
  $d = $p.CPU - $cpu0[$p.Id].Cpu
  if ($d -le 0) { continue }
  [pscustomobject]@{ Proceso = $p.ProcessName; CpuSeg = [math]::Round($d,1) }
}
$rows | Group-Object Proceso | ForEach-Object {
  [pscustomobject]@{ Proceso = $_.Name; CpuSeg = [math]::Round((($_.Group | Measure-Object CpuSeg -Sum).Sum),1) }
} | Sort-Object CpuSeg -Descending | Select-Object -First 10 | Format-Table -AutoSize
