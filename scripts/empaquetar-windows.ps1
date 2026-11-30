# Empaqueta CraftLink para Windows x64.
#
#   pwsh -File scripts\empaquetar-windows.ps1
#   pwsh -File scripts\empaquetar-windows.ps1 -SkipBuild
#
# Deja en dist\:
#   CraftLink\                            carpeta lista para ejecutar
#   CraftLink-<versión>-win64.zip         paquete para repartir
#
# La versión se lee de Cargo.toml; no hay que tocarla aquí.

param(
    [string]$Version = "",
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not $Version) {
    $texto = Get-Content (Join-Path $root 'Cargo.toml') -Raw
    if ($texto -match '(?m)^version\s*=\s*"([^"]+)"') {
        $Version = $Matches[1]
    } else {
        throw 'No pude leer la versión de Cargo.toml'
    }
}

Write-Host "CraftLink $Version — empaquetando para Windows x64"

if (-not $SkipBuild) {
    $jobs = if ($env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS } else { '4' }
    Write-Host "cargo build --release -j $jobs"
    & cargo build --release -j $jobs
    if ($LASTEXITCODE -ne 0) { throw "cargo build falló (código $LASTEXITCODE)" }
}

$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$exe = Join-Path $targetDir 'release\craftlink.exe'
if (-not (Test-Path $exe)) {
    throw "Falta $exe. Compila antes con 'cargo build --release'."
}

# `steam_api64.dll` la copia el build script de `steamworks-sys` a OUT_DIR, no
# al directorio del binario. Se busca en los sitios donde puede estar.
$candidatos = @(
    (Join-Path $targetDir 'release\steam_api64.dll')
    (Get-ChildItem (Join-Path $targetDir 'release\build') -Directory -Filter 'steamworks-sys-*' -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending |
        ForEach-Object { Join-Path $_.FullName 'out\steam_api64.dll' } |
        Select-Object -First 1)
    (Get-ChildItem (Join-Path $env:USERPROFILE '.cargo\registry\src') -Directory -ErrorAction SilentlyContinue |
        ForEach-Object { Join-Path $_.FullName 'steamworks-sys-0.13.0\lib\steam\redistributable_bin\win64\steam_api64.dll' } |
        Where-Object { Test-Path $_ } |
        Select-Object -First 1)
) | Where-Object { $_ -and (Test-Path $_) }

$steamApi = $candidatos | Select-Object -First 1
if (-not $steamApi) {
    throw "No encuentro steam_api64.dll en target ni en el registro de Cargo."
}

$dist = Join-Path $root 'dist'
$stage = Join-Path $dist 'CraftLink'
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Path $stage | Out-Null

# Programa y SDK de Steam que se enlaza al arrancar.
Copy-Item $exe (Join-Path $stage 'craftlink.exe')
Copy-Item $steamApi (Join-Path $stage 'steam_api64.dll')
Set-Content -Path (Join-Path $stage 'steam_appid.txt') -Value '480' -NoNewline -Encoding ascii

# Textos y utilidades que van con el paquete.
foreach ($f in @('CraftLink.cmd', 'autorizar-firewall.ps1', 'LEEME.txt', 'README.txt')) {
    Copy-Item (Join-Path $root "packaging\windows\$f") (Join-Path $stage $f)
}

# El cliente embebido (steamclient64.dll y compañía) lo copia el propio
# programa la primera vez; si estaban en target\release, mejor no repartirlos:
# son de Valve y pesan 28 MB. Se excluyen a propósito.

$zip = Join-Path $dist "CraftLink-$Version-win64.zip"
if (Test-Path $zip) { Remove-Item $zip -Force }

$temporal = Join-Path ([System.IO.Path]::GetTempPath()) "craftlink-pkg-$PID"
if (Test-Path $temporal) { Remove-Item $temporal -Recurse -Force }
New-Item -ItemType Directory -Path $temporal | Out-Null
Copy-Item $stage (Join-Path $temporal 'CraftLink') -Recurse
Compress-Archive -Path (Join-Path $temporal 'CraftLink') -DestinationPath $zip -CompressionLevel Optimal
Remove-Item $temporal -Recurse -Force

$mb = [math]::Round((Get-Item $zip).Length / 1MB, 2)
Write-Host "Listo: $zip ($mb MB)"
