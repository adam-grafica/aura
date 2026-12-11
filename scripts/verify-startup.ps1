[CmdletBinding()]
param(
    [string]$SnapshotBackup
)

$ErrorActionPreference = 'Stop'
$installDir = Join-Path $env:ProgramFiles 'Aura'
$daemonExe = Join-Path $installDir 'Aura.exe'
$panelExe = Join-Path $installDir 'panel\Aura.App.exe'
$helperExe = Join-Path $installDir 'panel\aura-tray-start.exe'
$vbs = Join-Path $installDir 'Aura.hidden.vbs'
$snapshot = Join-Path $env:ProgramData 'Aura\snapshot.json'

Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public class AuraWindowProbe {
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int count);
    [DllImport("user32.dll")] public static extern int GetWindowTextLength(IntPtr hWnd);
}
"@

function Get-VisibleWindows([int]$ProcessId) {
    $found = New-Object System.Collections.ArrayList
    $target = [uint32]$ProcessId
    [AuraWindowProbe]::EnumWindows({
        param($hWnd, $lParam)
        $windowPid = [uint32]0
        [AuraWindowProbe]::GetWindowThreadProcessId($hWnd, [ref]$windowPid) | Out-Null
        if ($windowPid -eq $target -and [AuraWindowProbe]::IsWindowVisible($hWnd)) {
            $length = [AuraWindowProbe]::GetWindowTextLength($hWnd)
            $text = New-Object System.Text.StringBuilder 256
            [AuraWindowProbe]::GetWindowText($hWnd, $text, 256) | Out-Null
            [void]$found.Add(('0x{0:X} "{1}" len={2}' -f $hWnd.ToInt64(), $text.ToString(), $length))
        }
        return $true
    }, [IntPtr]::Zero) | Out-Null
    return $found
}

function Get-ProcInfo([string]$Name, [string]$ExpectedPath) {
    $list = @(Get-Process -Name $Name -ErrorAction SilentlyContinue)
    if ($list.Count -eq 0) {
        return [pscustomobject]@{ Name = $Name; Exists = $false; Pid = 0; PathOk = $false; Visible = @() }
    }
    foreach ($proc in $list) {
        $path = $null
        try { $path = $proc.Path } catch {}
        [pscustomobject]@{
            Name = $Name
            Exists = $true
            Pid = $proc.Id
            PathOk = ($path -eq $ExpectedPath)
            Visible = @(Get-VisibleWindows $proc.Id)
        }
    }
}

Write-Host '== Procesos ==' -ForegroundColor Cyan
$daemons = @(Get-ProcInfo 'Aura' $daemonExe)
$panels = @(Get-ProcInfo 'Aura.App' $panelExe)
$helpers = @(Get-ProcInfo 'aura-tray-start' $helperExe)
$all = @($daemons + $panels + $helpers)
foreach ($item in $all) {
    if (-not $item.Exists) {
        Write-Host ('  ' + $item.Name + ': ausente')
        continue
    }
    Write-Host ('  ' + $item.Name + ' PID ' + $item.Pid + ' ruta_ok=' + $item.PathOk + ' ventanas_visibles=' + $item.Visible.Count)
    foreach ($window in $item.Visible) { Write-Host ('    ' + $window) }
}

$daemonVisible = ($daemons | Where-Object { $_.Exists -and $_.Visible.Count -gt 0 } | Measure-Object).Count
$panelVisible = ($panels | Where-Object { $_.Exists -and $_.Visible.Count -gt 0 } | Measure-Object).Count
$panelExists = ($panels | Where-Object { $_.Exists } | Measure-Object).Count

Write-Host '== Arranque ==' -ForegroundColor Cyan
$task = Get-ScheduledTask -TaskName 'Aura Agent' -ErrorAction SilentlyContinue
if ($null -eq $task) {
    Write-Host '  Tarea Aura Agent: ausente' -ForegroundColor Red
} else {
    $action = $task.Actions | Select-Object -First 1
    Write-Host ('  Tarea: ' + $task.State + ' | ' + $action.Execute + ' ' + $action.Arguments)
    Write-Host ('  VBS existe: ' + (Test-Path $vbs))
}
$run = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'Aura Panel' -ErrorAction SilentlyContinue).'Aura Panel'
Write-Host ('  Run Aura Panel: ' + $run)
Write-Host ('  Lanzador existe: ' + (Test-Path $helperExe))

Write-Host '== Energia ==' -ForegroundColor Cyan
$scheme = (& powercfg /getactivescheme) -join ' '
Write-Host ('  ' + $scheme)
$brightness = Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty CurrentBrightness
Write-Host ('  Brillo: ' + $brightness)

Write-Host '== Snapshot ==' -ForegroundColor Cyan
if (Test-Path $snapshot) {
    $current = (Get-FileHash $snapshot -Algorithm SHA256).Hash
    Write-Host ('  actual ' + $current)
    if (-not $SnapshotBackup) {
        $SnapshotBackup = Get-ChildItem (Join-Path $env:ProgramData 'Aura\backups') -Recurse -Filter 'snapshot.json' -ErrorAction SilentlyContinue |
            Sort-Object LastWriteTime -Descending | Select-Object -First 1 -ExpandProperty FullName
    }
    if ($SnapshotBackup -and (Test-Path $SnapshotBackup)) {
        $saved = (Get-FileHash $SnapshotBackup -Algorithm SHA256).Hash
        Write-Host ('  respaldo ' + $SnapshotBackup + ' ' + $saved + ' igual=' + ($current -eq $saved))
    } else {
        Write-Host '  respaldo: no encontrado'
    }
} else {
    Write-Host '  snapshot: ausente' -ForegroundColor Red
}

Write-Host '== Diario del daemon ==' -ForegroundColor Cyan
$log = Get-ChildItem (Join-Path $env:ProgramData 'Aura\logs') -Filter 'aura-*.log' -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
if ($log) {
    Write-Host ('  ' + $log.FullName)
    Get-Content $log.FullName -Tail 12 | ForEach-Object { Write-Host ('  ' + $_) }
} else {
    Write-Host '  sin diario'
}

Write-Host '== Log del lanzador ==' -ForegroundColor Cyan
$helperLog = Join-Path $env:LOCALAPPDATA 'Aura\panel-start.log'
if (Test-Path $helperLog) {
    Get-Content $helperLog -Tail 6 | ForEach-Object { Write-Host ('  ' + $_) }
} else {
    Write-Host '  sin log'
}

Write-Host '== Veredicto ==' -ForegroundColor Cyan
Write-Host ('  CONSOLA_VISIBLE=' + $(if ($daemonVisible -gt 0) { 'SI' } else { 'NO' }))
Write-Host ('  PANEL_VISIBLE=' + $(if ($panelVisible -gt 0) { 'SI' } else { 'NO' }))
Write-Host ('  PANEL_EN_BANDEJA=' + $(if ($panelExists -gt 0 -and $panelVisible -eq 0) { 'SI' } else { 'NO' }))
Write-Host ('  ARRANQUE_OCULTO=' + $(if ($task -and $action.Execute -like '*wscript.exe' -and (Test-Path $vbs)) { 'OK' } else { 'PENDIENTE' }))
Write-Host ('  PANEL_ARRANQUE=' + $(if ((Test-Path $helperExe) -and $run -like '*aura-tray-start.exe*') { 'OK' } else { 'PENDIENTE' }))
