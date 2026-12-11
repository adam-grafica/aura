[CmdletBinding()]
param(
    [switch]$Apply,
    [switch]$Rollback,
    [switch]$StartNow,
    [string]$BackupDir
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$installDir = Join-Path $env:ProgramFiles 'Aura'
$panelDir = Join-Path $installDir 'panel'
$daemonExe = Join-Path $installDir 'Aura.exe'
$panelExe = Join-Path $panelDir 'Aura.App.exe'
$vbs = Join-Path $installDir 'Aura.hidden.vbs'
$helperName = 'aura-tray-start.exe'
$helperSource = Join-Path $repo ('rust\aura-tray-start\target\release\' + $helperName)
$helperTarget = Join-Path $panelDir $helperName
$iconPath = Join-Path $repo 'assets\branding\aura.ico'
$iconScript = Join-Path $repo 'scripts\set-exe-icon.py'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$runName = 'Aura Panel'
$taskName = 'Aura Agent'
$wscript = Join-Path $env:SystemRoot 'System32\wscript.exe'
$logPath = Join-Path $repo 'artifacts\install-hidden-start.log'

function Test-Admin {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = New-Object Security.Principal.WindowsPrincipal($identity)
    return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Write-Step([string]$Text) {
    Write-Host ('==> ' + $Text) -ForegroundColor Cyan
}

function Get-RunValue {
    $props = Get-ItemProperty -Path $runKey -ErrorAction SilentlyContinue
    if ($null -eq $props) { return $null }
    $item = $props.PSObject.Properties[$runName]
    if ($null -eq $item) { return $null }
    return [string]$item.Value
}

function Show-Current {
    $task = Get-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue
    if ($null -eq $task) {
        Write-Host 'Tarea Aura Agent: no existe.' -ForegroundColor Red
    } else {
        $action = $task.Actions | Select-Object -First 1
        Write-Host ('Tarea Aura Agent: ' + $task.State)
        Write-Host ('  Ejecuta: ' + $action.Execute)
        Write-Host ('  Argumentos: ' + $action.Arguments)
    }
    $run = Get-RunValue
    if ($null -eq $run) {
        Write-Host 'Run Aura Panel: no existe.'
    } else {
        Write-Host ('Run Aura Panel: ' + $run)
    }
}

function Stop-InstalledProcesses {
    $targets = @($daemonExe, $panelExe, $helperTarget)
    Get-CimInstance Win32_Process -ErrorAction SilentlyContinue |
        Where-Object {
            $path = $_.ExecutablePath
            $null -ne $path -and ($targets -contains $path)
        } |
        ForEach-Object {
            Write-Host ('  deteniendo PID ' + $_.ProcessId + ' (' + $_.Name + ')')
            Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue
        }
}

function Invoke-Apply {
    if (-not (Test-Path $daemonExe)) { throw ('No existe ' + $daemonExe) }
    if (-not (Test-Path $panelExe)) { throw ('No existe ' + $panelExe) }
    if (-not (Test-Path $helperSource)) {
        throw ('No existe el lanzador compilado: ' + $helperSource + '. Ejecuta cargo build --release en rust\aura-tray-start.')
    }
    if (-not (Test-Path $wscript)) { throw ('No existe ' + $wscript) }

    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $targetBackup = Join-Path $env:ProgramData ('Aura\backups\startup-' + $stamp)
    New-Item -ItemType Directory -Path $targetBackup -Force | Out-Null

    Write-Step ('Respaldo en ' + $targetBackup)
    $taskXml = Export-ScheduledTask -TaskName $taskName
    Set-Content -Path (Join-Path $targetBackup 'Aura Agent.xml') -Value $taskXml -Encoding Unicode

    $runValue = Get-RunValue
    $manifest = [ordered]@{
        created = $stamp
        run_existed = ($null -ne $runValue)
        run_value = $runValue
        vbs_existed = (Test-Path $vbs)
        helper_existed = (Test-Path $helperTarget)
    }
    $manifest | ConvertTo-Json | Set-Content -Path (Join-Path $targetBackup 'manifest.json') -Encoding UTF8
    foreach ($pair in @(
        @($vbs, 'Aura.hidden.vbs'),
        @($helperTarget, $helperName)
    )) {
        if (Test-Path $pair[0]) {
            Copy-Item $pair[0] (Join-Path $targetBackup $pair[1]) -Force
        }
    }

    Write-Step 'Instalando lanzador del panel'
    Copy-Item $helperSource $helperTarget -Force
    $python = Get-Command python -ErrorAction SilentlyContinue
    if ($python) {
        & $python.Source $iconScript $helperTarget $iconPath
        if ($LASTEXITCODE -ne 0) {
            Write-Warning 'El lanzador se copio sin icono incrustado.'
        }
    } else {
        Write-Warning 'Python no esta disponible: el lanzador se copia sin icono incrustado.'
    }

    Write-Step 'Creando arranque oculto del daemon'
    $vbsText = @'
Option Explicit
Dim shell, fso, base, exe
Set fso = CreateObject("Scripting.FileSystemObject")
base = fso.GetParentFolderName(WScript.ScriptFullName)
exe = fso.BuildPath(base, "Aura.exe")
If Not fso.FileExists(exe) Then WScript.Quit 2
Set shell = CreateObject("WScript.Shell")
shell.CurrentDirectory = base
shell.Run """" & exe & """ --daemon", 0, False
'@
    Set-Content -Path $vbs -Value $vbsText -Encoding ASCII

    Write-Step 'Actualizando la tarea al lanzador oculto'
    $action = New-ScheduledTaskAction -Execute $wscript -Argument ('//B //Nologo "' + $vbs + '"') -WorkingDirectory $installDir
    Set-ScheduledTask -TaskName $taskName -Action $action | Out-Null

    Write-Step 'Apuntando el arranque del panel al lanzador'
    if (-not (Test-Path $runKey)) { New-Item -Path $runKey -Force | Out-Null }
    Set-ItemProperty -Path $runKey -Name $runName -Value ('"' + $helperTarget + '"')

    if ($StartNow) {
        Write-Step 'Deteniendo procesos instalados y aplicando el arranque nuevo'
        Stop-InstalledProcesses
        Start-Sleep -Seconds 2
        Start-ScheduledTask -TaskName $taskName
        Start-Sleep -Seconds 3
        Start-Process -FilePath $helperTarget
        Start-Sleep -Seconds 2
    }

    Write-Step 'Listo'
    Show-Current
    Write-Host ('Respaldo: ' + $targetBackup)
    Write-Host 'Si no usaste -StartNow, reinicia o ejecuta: Start-ScheduledTask -TaskName "Aura Agent"; Start-Process "' + $helperTarget + '"'
}

function Invoke-Rollback {
    $sourceBackup = $BackupDir
    if (-not $sourceBackup) {
        $sourceBackup = Get-ChildItem (Join-Path $env:ProgramData 'Aura\backups') -Directory -Filter 'startup-*' -ErrorAction SilentlyContinue |
            Sort-Object LastWriteTime -Descending | Select-Object -First 1 -ExpandProperty FullName
    }
    if (-not $sourceBackup -or -not (Test-Path $sourceBackup)) {
        throw 'No hay respaldo de arranque para restaurar.'
    }

    Write-Step ('Restaurando desde ' + $sourceBackup)
    if ($StartNow) {
        Stop-InstalledProcesses
        Start-Sleep -Seconds 2
    } else {
        $task = Get-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue
        if ($null -ne $task -and $task.State -eq 'Running') {
            Stop-ScheduledTask -TaskName $taskName
            Start-Sleep -Seconds 2
        }
    }

    $taskFile = Join-Path $sourceBackup 'Aura Agent.xml'
    if (Test-Path $taskFile) {
        Register-ScheduledTask -TaskName $taskName -Xml (Get-Content -Raw $taskFile) -Force | Out-Null
    } else {
        $action = New-ScheduledTaskAction -Execute $daemonExe -Argument '--daemon' -WorkingDirectory $installDir
        Set-ScheduledTask -TaskName $taskName -Action $action | Out-Null
    }

    $manifestFile = Join-Path $sourceBackup 'manifest.json'
    if (Test-Path $manifestFile) {
        $manifest = Get-Content -Raw $manifestFile | ConvertFrom-Json
        if ($manifest.run_existed) {
            Set-ItemProperty -Path $runKey -Name $runName -Value ([string]$manifest.run_value)
        } else {
            Remove-ItemProperty -Path $runKey -Name $runName -ErrorAction SilentlyContinue
        }
        if ($manifest.vbs_existed) {
            Copy-Item (Join-Path $sourceBackup 'Aura.hidden.vbs') $vbs -Force
        } elseif (Test-Path $vbs) {
            Remove-Item $vbs -Force
        }
        if ($manifest.helper_existed) {
            Copy-Item (Join-Path $sourceBackup $helperName) $helperTarget -Force
        } elseif (Test-Path $helperTarget) {
            Remove-Item $helperTarget -Force
        }
    }

    if ($StartNow) {
        Start-ScheduledTask -TaskName $taskName
        Start-Sleep -Seconds 2
        Start-Process -FilePath $panelExe
    }

    Write-Step 'Rollback terminado'
    Show-Current
}

if ($Apply -and $Rollback) { throw 'Elige -Apply o -Rollback, no ambos.' }

if (-not $Apply -and -not $Rollback) {
    Write-Host 'MODO SIMULACION: no se modifica nada. Usa -Apply para instalar o -Rollback para revertir.' -ForegroundColor Yellow
    Show-Current
    Write-Host ('Lanzador compilado: ' + $helperSource + ' existe=' + (Test-Path $helperSource))
    exit 0
}

if (-not (Test-Admin)) {
    Write-Host 'Se necesita elevacion. Abriendo UAC...' -ForegroundColor Yellow
    $arguments = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $PSCommandPath)
    if ($Apply) { $arguments += '-Apply' }
    if ($Rollback) { $arguments += '-Rollback' }
    if ($StartNow) { $arguments += '-StartNow' }
    if ($BackupDir) { $arguments += @('-BackupDir', $BackupDir) }
    Start-Process powershell.exe -Verb RunAs -ArgumentList $arguments
    exit 0
}

New-Item -ItemType Directory -Path (Split-Path -Parent $logPath) -Force | Out-Null
Start-Transcript -Path $logPath -Append | Out-Null
try {
    if ($Apply) { Invoke-Apply } else { Invoke-Rollback }
} finally {
    Stop-Transcript | Out-Null
}
