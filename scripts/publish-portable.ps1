#!/usr/bin/env pwsh
<#
  Empaquetado portable reproducible de Aura (especificación 7.5).

  Publica el daemon .NET y el panel WPF (self-contained, win-x64), recoge el
  binario Rust del oráculo si ya existe y arma un ZIP listo para descargar:

      artifacts\dist\Aura-0.0.1-win-x64.zip

  Requisitos: .NET SDK 8 (sin módulos externos, sin administrador, sin red).
  Idempotente: borra el staging y el ZIP antes de cada ejecución.
#>
$ErrorActionPreference = 'Stop'

$root    = Split-Path -Parent $PSScriptRoot
$staging = Join-Path $root 'artifacts\dist\staging'
$zipPath = Join-Path $root 'artifacts\dist\Aura-0.0.1-win-x64.zip'

function Write-Note2([string]$msg) { Write-Host $msg -ForegroundColor Yellow }

# --- 1. Localizar el SDK sin depender del PATH ni de la red ---
$dotnet = if (Test-Path (Join-Path $env:USERPROFILE '.dotnet\dotnet.exe')) {
    Join-Path $env:USERPROFILE '.dotnet\dotnet.exe'
} elseif (Get-Command dotnet -ErrorAction SilentlyContinue) {
    (Get-Command dotnet).Source
} else {
    Write-Error 'No se encuentra el SDK de .NET 8 (ni ~/.dotnet ni dotnet en el PATH). Instálalo y reintenta. Mensaje: FALTA_SDK.'
    exit 1
}

# --- 2. Staging limpio: idempotencia ---
if (Test-Path $staging) { Remove-Item $staging -Recurse -Force }
if (Test-Path $zipPath) { Remove-Item $zipPath -Force }
New-Item -Path (Split-Path $staging) -ItemType Directory -Force | Out-Null
New-Item -Path $staging -ItemType Directory | Out-Null

# --- 3. Publicar el daemon .NET (self-contained, sin recorte bruto) ---
# No se usa -p:PublishTrimmed: recortar el daemon rompería los reflectores de WMI,
# PDH y los ensamblados de system.private que el panel usa por IPC. El tamaño se
# paga a cambio de una publicación que no necesita el runtime instalado en destino.
Write-Host 'Publicando el daemon (Aura.Cli, self-contained win-x64)...' -ForegroundColor Cyan
$daemonArgs = @(
    'publish',
    (Join-Path $root 'src\Aura.Cli\Aura.Cli.csproj'),
    '-c', 'Release',
    '-r', 'win-x64',
    '--self-contained', 'true',
    '-p:PublishSingleFile=true',
    '-p:IncludeNativeLibrariesForSelfExtract=true',
    '-o', (Join-Path $root 'artifacts\publish')
)
& $dotnet @daemonArgs
if ($LASTEXITCODE -ne 0) { throw "dotnet publish del daemon falló con código $LASTEXITCODE." }

# --- 4. Publicar el panel WPF. Opcional: si no compila, el paquete sigue sin él. ---
# La especificación dice 'si el panel compila'; un fallo del panel no debe romper
# el paquete del daemon.
Write-Host 'Publicando el panel (Aura.App, WPF self-contained)...' -ForegroundColor Cyan
$panelArgs = @(
    'publish',
    (Join-Path $root 'src\Aura.App\Aura.App.csproj'),
    '-c', 'Release',
    '-r', 'win-x64',
    '--self-contained', 'true',
    '-p:PublishSingleFile=true',
    '-p:IncludeNativeLibrariesForSelfExtract=true',
    '-o', (Join-Path $root 'artifacts\publish\panel')
)
& $dotnet @panelArgs
$panelOk = ($LASTEXITCODE -eq 0)
if (-not $panelOk) {
    Write-Note2 'El panel no compiló; el paquete se genera sin él (ver salida de dotnet arriba).'
}

# --- 5. Copiar a staging. PDB excluidos: son símbolos de depuración, no runtime. ---
New-Item -Path (Join-Path $staging 'panel') -ItemType Directory -Force | Out-Null
Copy-Item (Join-Path $root 'artifacts\publish\Aura.Cli.exe') (Join-Path $staging 'Aura.exe')

$panelExe = Join-Path $root 'artifacts\publish\panel\Aura.App.exe'
if ($panelOk -and (Test-Path $panelExe)) {
    Copy-Item $panelExe (Join-Path $staging 'panel\Aura.App.exe')
    Write-Host 'Panel incluido.' -ForegroundColor Green
} else {
    $panelOk = $false
}

# --- 6. Oráculo Rust: solo si ya existe compilado; nunca se inventa ni se compila aquí. ---
# Compilar el oráculo es trabajo del agente Rust y de su puerta de paridad; el
# paquete no lo fabrica. Si falta, se omite y se avisa.
$probeSrc = Join-Path $root 'rust\aura-probe\target\release\aura-probe.exe'
if (Test-Path $probeSrc) {
    Copy-Item $probeSrc (Join-Path $staging 'aura-probe.exe')
    Write-Host 'Oráculo Rust incluido.' -ForegroundColor Green
} else {
    Write-Note2 'aura-probe.exe no existe en target\release; omitido del paquete (no inventado).'
}

# --- 7. Documentación mínima del paquete ---
Copy-Item (Join-Path $root 'README.md')  (Join-Path $staging 'README.md')
Copy-Item (Join-Path $root 'LICENSE')    (Join-Path $staging 'LICENSE')

$leemeLines = @(
    'LEEME - Aura 0.0.1 portable (Windows 11 x64)',
    '',
    '1. Descomprime el ZIP en una carpeta local (no en una unidad de red).',
    '2. Abre PowerShell como administrador dentro de esa carpeta.',
    '3. Ejecuta: .\Aura.exe install   (eleva una vez; crea el plan Aura Dynamic y la tarea de arranque).',
    '4. Para desinstalar: .\Aura.exe uninstall   (restaura plan, overlay y brillo, elimina la tarea y los archivos).',
    '5. Opcional: panel\Aura.App.exe muestra batería, consumo, fluidez y modo; solo habla con el daemon por pipe local.',
    '6. aura-probe.exe, si está presente, es el oráculo de sensores Rust: lee, no modifica.',
    '7. Qué hace: gobierna plan de energía, overlay, brillo y EcoQoS según batería/carga/foco; todo reversible.',
    '8. Qué no hace: no toca Defender, servicios, red, firewall ni tu plan de energía original.',
    '9. Sin telemetría: logs y contabilidad de espera viven solo en %ProgramData%\Aura.',
    '10. La donación es opcional; el proyecto es gratuito para la comunidad.'
)
Set-Content -Path (Join-Path $staging 'LEEME.txt') -Value $leemeLines -Encoding utf8

# --- 8. VERIFICACION.txt: SHA-256 de cada archivo incluido ---
$hashLines = Get-ChildItem $staging -Recurse -File |
    Sort-Object { $_.FullName.Substring($staging.Length) } |
    ForEach-Object {
        $rel = $_.FullName.Substring($staging.Length).TrimStart('\').Replace('\','/')
        '{0}  {1}' -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash, $rel
    }
Set-Content -Path (Join-Path $staging 'VERIFICACION.txt') -Value $hashLines -Encoding utf8

# --- 9. Compactar. El staging es una carpeta nueva y controlada: no entra .git, bin,
# obj, target ni artifacts (se construye de cero, no se copia el árbol del repositorio).
# Los PDB no se copian, solo el runtime. Exclusiones documentadas por diseño.
Compress-Archive -Path (Join-Path $staging '*') -DestinationPath $zipPath -Force

# --- 10. Resumen de salida obligatorio ---
$files = Get-ChildItem $staging -Recurse -File
$sizeMb = [math]::Round((Get-Item $zipPath).Length / 1MB, 1)
$zipHash = (Get-FileHash $zipPath -Algorithm SHA256).Hash
Write-Host '----------------------------------------------------------------' -ForegroundColor Green
Write-Host "ZIP:      $zipPath" -ForegroundColor Green
Write-Host "Tamaño:   $sizeMb MB" -ForegroundColor Green
Write-Host "Archivos: $($files.Count)" -ForegroundColor Green
Write-Host "SHA-256:  $zipHash" -ForegroundColor Green
if (-not $panelOk) {
    Write-Host 'AVISO: el panel WPF no compiló; omitido del paquete.' -ForegroundColor Yellow
}
