#!/usr/bin/env pwsh
# Arnes de paridad R2: compara el oraculo .NET (Aura.Cli corpus --verify) contra el
# motor Rust (aura-probe replay) sobre el mismo corpus.
#
# Uso:
#   .\scripts\r2-parity.ps1
#   .\scripts\r2-parity.ps1 -Corpus artifacts\corpus\other.jsonl -RustExe path\to\aura-probe.exe

param(
    [string]$Corpus    = "artifacts\corpus\aura-corpus-2026-12-08-ac-600s.jsonl",
    [string]$RustExe   = "rust\aura-probe\target\release\aura-probe.exe",
    [string]$DotnetExe = "artifacts\publish\Aura.Cli.exe"
)

$ErrorActionPreference = "Stop"

# Resuelve rutas relativas al directorio del script
$scriptDir = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
function Resolve-ProjectPath([string]$p) {
    if ([System.IO.Path]::IsPathRooted($p)) { return $p }
    return (Join-Path $scriptDir $p)
}

$Corpus      = Resolve-ProjectPath $Corpus
$RustExe     = Resolve-ProjectPath $RustExe
$DotnetExe   = Resolve-ProjectPath $DotnetExe

Write-Host "== Arnes de paridad R2 ==" -ForegroundColor Cyan
Write-Host "Corpus:   $Corpus"
Write-Host "Rust:     $RustExe"
Write-Host ".NET:     $DotnetExe"
Write-Host ""

# --- 1. Verificar que el corpus existe ---
if (-not (Test-Path $Corpus)) {
    Write-Host "ERROR: no existe el corpus: $Corpus" -ForegroundColor Red
    exit 2
}

# --- 2. Ejecutar el oraculo .NET ---
Write-Host "Ejecutando oraculo .NET..." -ForegroundColor Yellow
$dotnetArgs = @("corpus", "--from", $Corpus, "--verify", "--json")
$dotnetOutput = & $DotnetExe @dotnetArgs 2>&1
$dotnetExit = $LASTEXITCODE

if ($dotnetExit -ne 0) {
    Write-Host "ERROR: el oraculo .NET fallo (exit $dotnetExit):" -ForegroundColor Red
    Write-Host $dotnetOutput
    exit 2
}

# Parsear la salida JSON del oraculo (PascalCase, WriteIndented)
$dotnetJson = $null
try {
    $dotnetJson = $dotnetOutput | ConvertFrom-Json -AsHashtable
} catch {
    Write-Host "ERROR: la salida del oraculo no es JSON valido:" -ForegroundColor Red
    Write-Host $dotnetOutput
    exit 2
}

# Normalizar claves a minusculas para comparar contra el lado Rust
function To-LowerKeys($obj) {
    if ($obj -is [hashtable]) {
        $new = @{}
        foreach ($k in $obj.Keys) {
            $lower = $k.ToLowerInvariant()
            $new[$lower] = To-LowerKeys $obj[$k]
        }
        return $new
    }
    if ($obj -is [array]) {
        $new = @()
        foreach ($item in $obj) { $new += To-LowerKeys $item }
        return $new
    }
    return $obj
}

$dotnetJson = To-LowerKeys $dotnetJson

Write-Host "  oraculo: $($dotnetJson.samples) muestras, totalMismatches=$($dotnetJson.totalMismatches), passed=$($dotnetJson.passed)" -ForegroundColor Green

# --- 3. Ejecutar el motor Rust ---
Write-Host "Ejecutando motor Rust..." -ForegroundColor Yellow

if (-not (Test-Path $RustExe)) {
    Write-Host "ERROR: el binario Rust no existe: $RustExe" -ForegroundColor Red
    Write-Host "  No se puede verificar paridad sin el motor Rust. El oraculo si funciona." -ForegroundColor Yellow
    exit 2
}

$rustArgs = @("replay", "--corpus", $Corpus, "--json")
$rustOutput = & $RustExe @rustArgs 2>&1
$rustExit = $LASTEXITCODE

if ($rustExit -eq 2) {
    Write-Host "ERROR: el binario Rust no soporta 'replay' (exit 2):" -ForegroundColor Red
    Write-Host $rustOutput
    exit 2
}

if ($rustExit -ne 0) {
    Write-Host "ERROR: el motor Rust fallo (exit $rustExit):" -ForegroundColor Red
    Write-Host $rustOutput
    exit 2
}

$rustJson = $null
try {
    $rustJson = $rustOutput | ConvertFrom-Json -AsHashtable
} catch {
    Write-Host "ERROR: la salida del motor Rust no es JSON valido:" -ForegroundColor Red
    Write-Host $rustOutput
    exit 2
}

Write-Host "  Rust: $($rustJson.samples) muestras, totalMismatches=$($rustJson.totalMismatches), passed=$($rustJson.passed)" -ForegroundColor Green

# --- 4. Comparar ---
Write-Host "" -ForegroundColor Cyan
Write-Host "== Comparacion campo a campo ==" -ForegroundColor Cyan

$allOk = $true

# Comparar muestras
if ($dotnetJson.samples -ne $rustJson.samples) {
    Write-Host "  MUESTRAS: oraculo=$($dotnetJson.samples) rust=$($rustJson.samples) -- DESACUERDO" -ForegroundColor Red
    $allOk = $false
} else {
    Write-Host "  MUESTRAS: $($dotnetJson.samples) (ok)" -ForegroundColor Green
}

# Comparar totalMismatches
if ($dotnetJson.totalMismatches -ne $rustJson.totalMismatches) {
    Write-Host "  TOTALMISMATCHES: oraculo=$($dotnetJson.totalMismatches) rust=$($rustJson.totalMismatches) -- DESACUERDO" -ForegroundColor Red
    $allOk = $false
} else {
    Write-Host "  TOTALMISMATCHES: $($dotnetJson.totalMismatches) (ok)" -ForegroundColor Green
}

# Comparar passed
if ($dotnetJson.passed -ne $rustJson.passed) {
    Write-Host "  PASSED: oraculo=$($dotnetJson.passed) rust=$($rustJson.passed) -- DESACUERDO" -ForegroundColor Red
    $allOk = $false
} else {
    Write-Host "  PASSED: $($dotnetJson.passed) (ok)" -ForegroundColor Green
}

# Comparar por campo
$dotnetFields = @{}
if ($dotnetJson.fields) {
    foreach ($f in $dotnetJson.fields) {
        $name = [string]$f.field
        $dotnetFields[$name] = @{ compared = [long]$f.compared; mismatches = [long]$f.mismatches }
    }
}

$rustFields = @{}
if ($rustJson.fields) {
    foreach ($f in $rustJson.fields) {
        $name = [string]$f.field
        $rustFields[$name] = @{ compared = [long]$f.compared; mismatches = [long]$f.mismatches }
    }
}

Write-Host "" -ForegroundColor Cyan
Write-Host ("  {0,-24} {1,10} {2,10} {3,10} {4,10}  {5}" -f "CAMPO", "COMPARADO_ORC", "COMPARADO_RUST", "MISM_ORC", "MISM_RUST", "ESTADO")

foreach ($name in $dotnetFields.Keys) {
    $orc = $dotnetFields[$name]
    $r = $rustFields[$name]

    if (-not $r) {
        Write-Host ("  {0,-24} {1,10} {2,10} {3,10} {4,10}  {5}" -f $name, $orc.compared, "-", $orc.mismatches, "-", "FALTA EN RUST") -ForegroundColor Red
        $allOk = $false
        continue
    }

    $status = "OK"
    $color = "Green"
    if ($orc.compared -ne $r.compared -or $orc.mismatches -ne $r.mismatches) {
        $status = "DESACUERDO"
        $color = "Red"
        $allOk = $false
    }

    Write-Host ("  {0,-24} {1,10} {2,10} {3,10} {4,10}  {5}" -f $name, $orc.compared, $r.compared, $orc.mismatches, $r.mismatches, $status) -ForegroundColor $color
}

# Campos que estan en Rust pero no en oraculo
foreach ($name in $rustFields.Keys) {
    if (-not $dotnetFields.ContainsKey($name)) {
        Write-Host ("  {0,-24} {1,10} {2,10} {3,10} {4,10}  {5}" -f $name, "-", $rustFields[$name].compared, "-", $rustFields[$name].mismatches, "SOLO EN RUST") -ForegroundColor Yellow
    }
}

# --- 5. Veredicto final ---
Write-Host "" -ForegroundColor Cyan

if ($allOk -and $dotnetJson.passed -eq $true) {
    Write-Host "PARIDAD R2: OK" -ForegroundColor Green
    Write-Host "  El oraculo y el motor Rust coinciden campo a campo y el corpus es integro." -ForegroundColor Green
    exit 0
} else {
    if ($allOk -and $dotnetJson.passed -ne $true) {
        Write-Host "PARIDAD R2: FALLO" -ForegroundColor Red
        Write-Host "  El oraculo y el motor Rust coinciden, pero el oraculo tiene desaciertos internos." -ForegroundColor Red
    } else {
        Write-Host "PARIDAD R2: FALLO" -ForegroundColor Red
        Write-Host "  El oraculo y el motor Rust no coinciden." -ForegroundColor Red
    }
    exit 1
}
