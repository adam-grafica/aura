#requires -Version 7
<#
  Comprobacion funcional del binario AOT. Solo lectura: no eleva privilegios,
  no arranca el daemon (el mutex pertenece al producto instalado) y no toca
  el registro ni la energia. Cada comando se ejecuta y se registra con su codigo.
#>
param([Parameter(Mandatory = $true)][string]$Exe, [string]$OutFile)

$ErrorActionPreference = 'Continue'
$lines = [System.Collections.Generic.List[string]]::new()

function Invoke-Probe {
    param([string]$Label, [string[]]$Arguments)
    $lines.Add("### $Label")
    $output = & $Exe @Arguments 2>&1 | Out-String
    $code = $LASTEXITCODE
    $lines.Add(($output.TrimEnd()))
    $lines.Add("EXIT=$code")
    $lines.Add('')
}

Invoke-Probe 'version' @('version')
Invoke-Probe 'config (serializa AuraConfig)' @('config')
Invoke-Probe 'status --json (serializa anonimo)' @('status', '--json')
Invoke-Probe 'restore --dry-run (deserializa snapshot.json)' @('restore', '--dry-run')
Invoke-Probe 'pipe-test (NamedPipeServerStream)' @('pipe-test')

$payload = $lines -join [Environment]::NewLine
$payload
if ($OutFile) { Set-Content -Path $OutFile -Value $payload -Encoding utf8 }
