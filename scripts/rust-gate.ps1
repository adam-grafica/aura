# Puerta de calidad local de Aura (Rust).
#
# Uso:  pwsh -File scripts\rust-gate.ps1
# Se puede ejecutar desde la raíz del repositorio o desde rust\aura-probe.
#
# Falla en el primer paso que falla, con el paso y el código de salida. No declara "CI verde":
# el repositorio todavía no tiene remoto; esto es la misma puerta ejecutada en local, con la
# lista exacta de lo que se comprobó.
#
# cargo-machete no está en la lista: la versión 0.10.1 usa `Path::is_empty`, que sigue siendo
# inestable en 1.95.0, así que no compila con el toolchain del proyecto. En su lugar se comprueba
# el número de dependencias de ejecución, que es la regla que de verdad queremos proteger.

# El último paso compila release y mide el presupuesto del daemon (30 s);
# -SkipBudget lo omite para iteraciones rápidas.
param(
    # Omite la medición de memoria para iteraciones rápidas; la puerta completa la incluye.
    [switch]$SkipBudget
)

$ErrorActionPreference = 'Stop'

$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }
$audit = Join-Path $env:USERPROFILE '.cargo\bin\cargo-audit.exe'
$deny  = Join-Path $env:USERPROFILE '.cargo\bin\cargo-deny.exe'

$here = Split-Path -Parent $PSScriptRoot
$crate = Join-Path $here 'rust\aura-probe'
if (-not (Test-Path (Join-Path $crate 'Cargo.toml'))) { $crate = $here }

Push-Location $crate
try {
    $steps = @(
        @{ Name = 'formato';        Cmd = { & $cargo fmt --check } },
        @{ Name = 'lint';           Cmd = { & $cargo clippy --all-targets --all-features -- -D warnings } },
        @{ Name = 'pruebas';        Cmd = { & $cargo nextest run --all-features } },
        @{ Name = 'doctests';       Cmd = { & $cargo test --doc --all-features } },
        # La version minima declarada en Cargo.toml se comprueba de verdad, no se confia en ella.
        # Compila con otra toolchain, asi que recompila: son ~25 s y solo corre en la puerta local.
        @{ Name = 'version minima'; Cmd = {
                $rustup = Join-Path $env:USERPROFILE '.cargo\bin\rustup.exe'
                $list = if (Test-Path $rustup) { & $rustup toolchain list } else { '' }
                if ($list -match '1\.85\.0') {
                    & $cargo '+1.85.0' check --release
                } else {
                    Write-Host 'OMITIDO: falta la toolchain 1.85.0 (rustup toolchain install 1.85.0)'
                    $global:LASTEXITCODE = 0
                }
            } },
        @{ Name = 'presupuesto de dependencias'; Cmd = {
                $lines = Get-Content 'Cargo.toml'
                $inside = $false
                $deps = @()
                foreach ($line in $lines) {
                    $trim = $line.Trim()
                    if ($trim -match '^\[(.+)\]$') { $inside = ($Matches[1] -eq 'dependencies'); continue }
                    # Solo claves de primer nivel (columna 0): las líneas de una tabla o lista
                    # multilínea van indentadas y no son dependencias nuevas.
                    if ($inside -and $line -match '^([A-Za-z0-9_-]+)\s*=') { $deps += $Matches[1] }
                }
                Write-Host ("dependencias de ejecucion: " + ($deps -join ', '))
                if ($deps.Count -gt 1) {
                    Write-Host "FALLO: solo se admite una dependencia de ejecucion (windows); justifica cualquier otra"
                    $global:LASTEXITCODE = 1
                } else {
                    $global:LASTEXITCODE = 0
                }
            } },
        @{ Name = 'vulnerables';    Cmd = { & $audit audit --quiet } },
        @{ Name = 'politica';       Cmd = { & $deny check } }
    )

    if (-not $SkipBudget) {
        $steps += @{ Name = 'presupuesto del daemon'; Cmd = {
                $repo = Split-Path -Parent $PSScriptRoot
                $budget = Join-Path $repo 'scripts\daemon-budget.ps1'
                $exe = Join-Path $crate 'target\release\aura-probe.exe'
                $json = Join-Path $env:TEMP ('aura-gate-budget-' + [guid]::NewGuid().ToString('N') + '.json')

                & $cargo build --release
                if ($LASTEXITCODE -ne 0) { return }

                & pwsh -NoProfile -ExecutionPolicy Bypass -File $budget -Seconds 30 -Runs 1 -Exe $exe -OutFile $json -Quiet
                if ($LASTEXITCODE -ne 0) { return }

                $data = Get-Content $json -Raw | ConvertFrom-Json
                $run = if ($data -is [array]) { $data[0] } else { $data }
                Remove-Item -Force $json -ErrorAction SilentlyContinue

                Write-Host ("WS={0} MB  privado={1} MB  handles={2}  hilos={3}  modulos={4}" -f $run.wsMb, $run.privateMb, $run.handles, $run.threads, $run.modules)

                $fail = $false
                if ($run.wsMb -gt 20) { Write-Host 'FALLO: working set > 20 MB'; $fail = $true }
                if ($run.privateMb -gt 9) { Write-Host 'FALLO: memoria privada > 9 MB'; $fail = $true }
                if ($run.handles -gt 280) { Write-Host 'FALLO: handles > 280'; $fail = $true }
                if ($run.threads -gt 14) { Write-Host 'FALLO: hilos > 14'; $fail = $true }
                if ($run.modules -gt 45) { Write-Host 'FALLO: modulos > 45'; $fail = $true }
                $global:LASTEXITCODE = if ($fail) { 1 } else { 0 }
            } }
    }

    foreach ($step in $steps) {
        Write-Host ('== ' + $step.Name)
        & $step.Cmd
        if ($LASTEXITCODE -ne 0) {
            Write-Host ('FALLO: ' + $step.Name + ' (exit ' + $LASTEXITCODE + ')')
            exit $LASTEXITCODE
        }
    }

    Write-Host 'PUERTA OK'
    exit 0
}
finally {
    Pop-Location
}