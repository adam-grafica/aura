# Paquete final Rust de Aura (R7): compila en release ambos binarios, monta el
# payload que espera el instalador y lo comprime con tope de 15 MB.
#
# Layout del ZIP (raiz = payload):
#   Aura.exe                 daemon Rust + install/uninstall/ensure
#   panel\Aura.Panel.exe     panel nativo
#   aura.ico                 icono de bandeja
#   LEEME.txt
# Uso: pwsh -File scripts\build-package.ps1 [-OutDir artifacts\dist]
param(
    [string]$OutDir = "artifacts\dist"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
# Target alternativo: el release de aura-probe puede estar en ejecucion (sombra R5)
# y Windows no deja sobrescribir un .exe en uso.
$targetDir = Join-Path $root "artifacts\cargo-target-r7"
$probeExe = Join-Path $targetDir "release\aura-probe.exe"
$panelExe = Join-Path $targetDir "release\aura-panel.exe"
$setupExe = Join-Path $targetDir "release\aura-setup.exe"

Push-Location $root
try {
    Write-Host "Compilando aura-probe (release, -j 1)..."
    cargo build --release -j 1 --manifest-path "rust\aura-probe\Cargo.toml" --target-dir $targetDir
    if ($LASTEXITCODE -ne 0) { throw "cargo build aura-probe fallo ($LASTEXITCODE)" }
    Write-Host "Compilando aura-panel (release, -j 1)..."
    cargo build --release -j 1 --manifest-path "rust\aura-panel\Cargo.toml" --target-dir $targetDir
    if ($LASTEXITCODE -ne 0) { throw "cargo build aura-panel fallo ($LASTEXITCODE)" }
    Write-Host "Compilando aura-setup (release, -j 1)..."
    cargo build --release -j 1 --manifest-path "rust\aura-setup\Cargo.toml" --target-dir $targetDir
    if ($LASTEXITCODE -ne 0) { throw "cargo build aura-setup fallo ($LASTEXITCODE)" }

    $staging = Join-Path $OutDir "rust\staging"
    if (Test-Path $staging) {
        # La carpeta puede estar abierta en el Explorador: se vacia el contenido
        # (archivos y subcarpetas) sin borrar la propia carpeta staging.
        Get-ChildItem $staging -Recurse -File | Remove-Item -Force -ErrorAction SilentlyContinue
        Get-ChildItem $staging -Recurse -Directory | Sort-Object FullName -Descending | Remove-Item -Force -ErrorAction SilentlyContinue
    }
    New-Item -ItemType Directory -Force -Path (Join-Path $staging "panel") | Out-Null

    Copy-Item $probeExe (Join-Path $staging "Aura.exe") -Force
    Copy-Item $panelExe (Join-Path $staging "panel\Aura.Panel.exe") -Force
    Copy-Item $setupExe (Join-Path $staging "AuraSetup.exe") -Force
    Copy-Item (Join-Path $root "assets\branding\aura-wizard.bmp") (Join-Path $staging "aura-wizard.bmp") -Force
    Copy-Item (Join-Path $root "assets\branding\aura.ico") (Join-Path $staging "aura.ico") -Force
    $guiaDir = Join-Path $staging "guia"
    New-Item -ItemType Directory -Force -Path $guiaDir | Out-Null
    Copy-Item (Join-Path $root "docs\GUIA-WINDOWS.md") (Join-Path $guiaDir "GUIA-WINDOWS.md") -Force
    Copy-Item (Join-Path $root "assets\guide\*.png") $guiaDir -Force

    $leeme = @"
Aura 0.0.1 (Rust) - Windows 11 x64

Producto 100 % Rust: sin .NET. El instalador es el propio Aura.exe.

INSTALAR
  1. Extrae el ZIP en una carpeta temporal.
  2. Ejecuta:  Aura.exe install
     (pide permisos de administrador una sola vez via UAC)
  Instala en C:\Program Files\Aura, crea el plan de energia
  "Aura Dynamic" si falta, guarda el snapshot del estado original en
  %ProgramData%\Aura\snapshot.json, crea las tareas Aura Agent (al iniciar
  sesion) y Aura Ensure (vigilante cada 10 min) y el acceso del panel en
  Inicio. Al terminar arranca el agente y el panel (oculto en la bandeja).

DESINSTALAR
  Aura.exe uninstall
  Restaura el snapshot (plan, overlay y brillo originales), borra las tareas,
  la clave de Inicio y la carpeta del programa. El snapshot se conserva para
  una reinstalacion segura; --purge-data lo borra tambien.

AJUSTES DE WINDOWS RECOMENDADOS (importante)
  Configuracion > Sistema > Energia y bateria:
  - Ahorro de energia: Nunca (apagar el automatico). Aura ya gobierna el
    ahorro (perfil Eco, brillo reducido y EcoQoS) solo cuando toca; el
    ahorro de Windows forzaria su modo encima y pelearian dos gobernadores.
  - Modo de energia con bateria: Equilibrado. Con corriente alterna:
    Maximo rendimiento o Equilibrado, indiferente (Aura decide el overlay).
  - Tiempos de pantalla/suspension: dejalos como queden tras instalar;
    son los valores del plan Aura Dynamic (pantalla 10 min CA / 3 min DC,
    suspension 30 min CA / 15 min DC, hibernacion a los 20 min en DC).
  Si los cambias aqui, estas editando el plan de Aura.

QUE HACE AURA
  Gobierna energia y fluidez sin LLM: observa sensores reales y aplica
  perfil, brillo, EcoQoS y prioridad del primer plano con reversibilidad
  completa (snapshot). Detalle y cifras en el repositorio (docs/ESTADO.md).
"@
    Set-Content -Path (Join-Path $staging "LEEME.txt") -Value $leeme -Encoding UTF8

    if (-not (Test-Path $OutDir)) { New-Item -ItemType Directory -Force -Path $OutDir | Out-Null }
    $zip = Join-Path $OutDir "Aura-0.0.1-win-x64-rust.zip"
    if (Test-Path $zip) { Remove-Item $zip -Force }
    Compress-Archive -Path (Join-Path $staging "*") -DestinationPath $zip

    $size = (Get-Item $zip).Length
    $hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-Host "ZIP: $zip"
    Write-Host "Tamano: $size bytes ($([math]::Round($size/1MB,2)) MB; tope 15 MB)"
    Write-Host "SHA256: $hash"
    if ($size -gt 15MB) { throw "El ZIP supera los 15 MB ($size bytes)" }
    Write-Host "PAQUETE OK"
}
finally {
    Pop-Location
}