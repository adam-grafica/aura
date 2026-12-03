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