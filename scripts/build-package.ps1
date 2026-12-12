# Paquete final Rust de Aura (R7): ejecutable unico autocontenido.
#
# Orden de construccion:
#   1. aura-probe (daemon) y aura-panel en release.
#   2. Se monta el payload en artifacts\dist\rust\staging\.
#   3. aura-setup se compila con AURA_PAYLOAD_DIR=staging: el payload
#      (daemon, panel, icono, guia con capturas e imagen del asistente)
#      queda incrustado en el binario via build.rs.
#   4. Entregables:
#      - artifacts\dist\Aura-0.0.1-win-x64.exe   (el instalador unico)
#      - artifacts\dist\Aura-0.0.1-win-x64-rust.zip (ese mismo exe comprimido)
#
# Uso: pwsh -File scripts\build-package.ps1 [-OutDir artifacts\dist]
param(
    [string]$OutDir = "artifacts\dist"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
# Target alternativo: el release en uso (sombra R5) no se puede sobrescribir.
$targetDir = Join-Path $root "artifacts\cargo-target-r7"
$probeExe = Join-Path $targetDir "release\aura-probe.exe"
$panelExe = Join-Path $targetDir "release\aura-panel.exe"
$setupExe = Join-Path $targetDir "release\aura-setup.exe"
$singleExeName = "Aura-0.0.1-win-x64.exe"

Push-Location $root
try {
    Write-Host "Compilando aura-probe (release, -j 1)..."
    cargo build --release -j 1 --manifest-path "rust\aura-probe\Cargo.toml" --target-dir $targetDir
    if ($LASTEXITCODE -ne 0) { throw "cargo build aura-probe fallo ($LASTEXITCODE)" }
    Write-Host "Compilando aura-panel (release, -j 1)..."
    cargo build --release -j 1 --manifest-path "rust\aura-panel\Cargo.toml" --target-dir $targetDir
    if ($LASTEXITCODE -ne 0) { throw "cargo build aura-panel fallo ($LASTEXITCODE)" }

    $staging = Join-Path $OutDir "rust\staging"
    if (Test-Path $staging) {
        # La carpeta puede estar abierta en el Explorador: se vacia el contenido
        # (archivos y subcarpetas) sin borrar la propia carpeta staging.
        Get-ChildItem $staging -Recurse -File | Remove-Item -Force -ErrorAction SilentlyContinue
        Get-ChildItem $staging -Recurse -Directory | Sort-Object FullName -Descending | Remove-Item -Force -ErrorAction SilentlyContinue
    }
    New-Item -ItemType Directory -Force -Path (Join-Path $staging "panel") | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $staging "guia") | Out-Null

    Copy-Item $probeExe (Join-Path $staging "Aura.exe") -Force
    Copy-Item $panelExe (Join-Path $staging "panel\Aura.Panel.exe") -Force
    Copy-Item (Join-Path $root "assets\branding\aura.ico") (Join-Path $staging "aura.ico") -Force
    Copy-Item (Join-Path $root "assets\branding\aura-wizard.bmp") (Join-Path $staging "aura-wizard.bmp") -Force
    Copy-Item (Join-Path $root "docs\GUIA-WINDOWS.md") (Join-Path $staging "guia\GUIA-WINDOWS.md") -Force
    Copy-Item (Join-Path $root "assets\guide\*.png") (Join-Path $staging "guia") -Force
    Copy-Item (Join-Path $root "assets\guide\*.bmp") (Join-Path $staging "guia") -Force
    Write-Host "Generando la guia en PDF..."
    & python (Join-Path $root "scripts\make-guia-pdf.py") --out (Join-Path $staging "guia\GUIA-WINDOWS.pdf")
    if ($LASTEXITCODE -ne 0) { throw "make-guia-pdf fallo ($LASTEXITCODE)" }
    $pdfGuia = Get-Item (Join-Path $staging "guia\GUIA-WINDOWS.pdf")
    if ($pdfGuia.Length -lt 1024) { throw "PDF de la guia vacio o invalido ($($pdfGuia.Length) bytes)" }
    Write-Host "Guia PDF generada: $($pdfGuia.Length) bytes"

    $leeme = @"
Aura 0.0.1 (Rust) - Windows 11 x64 - Instalador en 1 solo archivo

INSTALAR (1 solo archivo, sin descomprimir nada)
  1. Doble clic en Aura-0.0.1-win-x64.exe
  2. Sigue el asistente: tu equipo ya viene detectado (CPU, grafica, RAM,
     red y bateria si es notebook; en una sobremesa el apartado de bateria
     se omite solo). Deja marcados los componentes y pulsa Instalar.
  3. Windows pedira permiso de administrador (UAC): aceptalo.
  4. Si tu equipo tiene bateria, el asistente termina con la pantalla de
     los 2 ajustes: toca una captura y la guia completa se lee dentro del
     propio asistente (sin navegador). La guia tambien queda guardada en
     C:\Program Files\Aura\guia (PDF y capturas) para cuando la necesites.
     Ahorro de bateria en Nunca; modo con bateria en Equilibrado.
     Aura queda en tu bandeja (icono junto al reloj): abre el panel y mira
     la pestana Ajustes para ver la version instalada, tus parametros y
     buscar actualizaciones (canal GitHub Releases).

DESINSTALAR
  "C:\Program Files\Aura\Aura.exe" uninstall
  Restaura tu configuracion original desde el snapshot (plan, overlay,
  brillo y suspension), quita tareas e Inicio y borra la carpeta.
  --purge-data borra tambien los datos guardados.

QUE HACE AURA
  Gobierna energia y fluidez sin LLM: observa sensores reales y aplica
  perfil, brillo, EcoQoS y prioridad del primer plano con reversibilidad
  completa (snapshot). Detalle y cifras en el repositorio (docs/ESTADO.md).
"@
    Set-Content -Path (Join-Path $staging "LEEME.txt") -Value $leeme -Encoding UTF8
    # Sincronizar con PRODUCT_VERSION en rust/aura-probe/src/install.rs
    Set-Content -Path (Join-Path $staging "VERSION.txt") -Value "0.0.1" -Encoding UTF8

    Write-Host "Compilando aura-setup con el payload incrustado..."
    $env:AURA_PAYLOAD_DIR = (Resolve-Path $staging).Path
    try {
        cargo build --release -j 1 --manifest-path "rust\aura-setup\Cargo.toml" --target-dir $targetDir
        if ($LASTEXITCODE -ne 0) { throw "cargo build aura-setup fallo ($LASTEXITCODE)" }
    }
    finally {
        Remove-Item Env:AURA_PAYLOAD_DIR -ErrorAction SilentlyContinue
    }

    if (-not (Test-Path $OutDir)) { New-Item -ItemType Directory -Force -Path $OutDir | Out-Null }
    $singleExe = Join-Path $staging $singleExeName
    Copy-Item $setupExe $singleExe -Force
    Copy-Item $setupExe (Join-Path $OutDir $singleExeName) -Force

    $zip = Join-Path $OutDir "Aura-0.0.1-win-x64-rust.zip"
    if (Test-Path $zip) { Remove-Item $zip -Force }
    Compress-Archive -Path $singleExe -DestinationPath $zip

    $exeSize = (Get-Item $singleExe).Length
    $exeHash = (Get-FileHash $singleExe -Algorithm SHA256).Hash.ToLowerInvariant()
    $zipSize = (Get-Item $zip).Length
    Write-Host "EXE unico: $(Join-Path $OutDir $singleExeName)"
    Write-Host "Tamano exe: $exeSize bytes ($([math]::Round($exeSize/1MB,2)) MB; tope 15 MB)"
    Write-Host "SHA256 exe: $exeHash"
    Write-Host "ZIP (mismo exe comprimido): $zip ($zipSize bytes)"
    if ($exeSize -gt 15MB) { throw "El ejecutable supera los 15 MB ($exeSize bytes)" }
    Write-Host "PAQUETE OK"
}
finally {
    Pop-Location
}