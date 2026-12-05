$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dotnet = Join-Path $env:USERPROFILE '.dotnet\dotnet.exe'
if (-not (Test-Path $dotnet)) { $dotnet = 'dotnet' }

Write-Host 'Publicando Aura v0 (self-contained, single-file)...' -ForegroundColor Cyan
$arguments = @(
    'publish', (Join-Path $root 'src\Aura.Cli\Aura.Cli.csproj'),
    '-c', 'Release', '-r', 'win-x64', '--self-contained', 'true',
    '-p:PublishSingleFile=true',
    '-p:IncludeNativeLibrariesForSelfExtract=true',
    '-o', (Join-Path $root 'artifacts\publish')
)
& $dotnet @arguments
if ($LASTEXITCODE -ne 0) { throw "dotnet publish falló con código $LASTEXITCODE." }

$exe = Join-Path $root 'artifacts\publish\Aura.Cli.exe'
if (-not (Test-Path $exe)) { throw 'La publicación no generó Aura.Cli.exe.' }

$size = [math]::Round((Get-Item $exe).Length / 1MB, 1)
Write-Host "Listo: $exe ($size MB)" -ForegroundColor Green

Write-Host 'Publicando el panel (WPF, self-contained, single-file)...' -ForegroundColor Cyan
$panelOut = Join-Path $root 'artifacts\publish\panel'
$panelArguments = @(
    'publish', (Join-Path $root 'src\Aura.App\Aura.App.csproj'),
    '-c', 'Release', '-r', 'win-x64', '--self-contained', 'true',
    '-p:PublishSingleFile=true',
    '-p:IncludeNativeLibrariesForSelfExtract=true',
    '-o', $panelOut
)
& $dotnet @panelArguments
if ($LASTEXITCODE -ne 0) { throw "dotnet publish del panel falló con código $LASTEXITCODE." }

$panelExe = Join-Path $panelOut 'Aura.App.exe'
if (-not (Test-Path $panelExe)) { throw 'La publicación no generó Aura.App.exe.' }

$panelSize = [math]::Round((Get-Item $panelExe).Length / 1MB, 1)
Write-Host "Panel: $panelExe ($panelSize MB)" -ForegroundColor Green