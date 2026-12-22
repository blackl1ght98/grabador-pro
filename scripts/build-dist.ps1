# Genera los artefactos de distribución de Grabador Pro:
#   dist\GrabadorPro-Setup-<versión>.exe      (instalador)
#   dist\GrabadorPro-Portable-<versión>.zip   (versión portable)
#   dist\grabador-pro.exe                    (ejecutable suelto)
#
# Uso:  pwsh -File scripts\build-dist.ps1
# Requiere: Rust y, para el instalador, Inno Setup 6.

param(
    [string]$Configuration = "release"
)

$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build falló" }

    $version = (Select-String -Path "Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
    $dist = Join-Path $root "dist"
    New-Item -ItemType Directory -Force -Path $dist | Out-Null

    Copy-Item "target\release\grabador-pro.exe" (Join-Path $dist "grabador-pro.exe") -Force

    # Instalador (Inno Setup)
    $iscc = @(
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
    ) | Where-Object { Test-Path $_ } | Select-Object -First 1
    if ($iscc) {
        & $iscc "/DMyAppVersion=$version" "installer\GrabadorPro.iss"
        if ($LASTEXITCODE -ne 0) { throw "ISCC falló" }
    } else {
        Write-Warning "Inno Setup no encontrado: se omite el instalador."
    }

    # Versión portable (zip con marcador para guardar la configuración al lado)
    $portable = Join-Path $dist "portable"
    Remove-Item $portable -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Path $portable | Out-Null
    Copy-Item "target\release\grabador-pro.exe" $portable
    Copy-Item "README.md" $portable
    Copy-Item "ARCHITECTURE.md" $portable -ErrorAction SilentlyContinue
    Set-Content -Path (Join-Path $portable "portable.txt") -Value "" -NoNewline
    $zip = Join-Path $dist "GrabadorPro-Portable-$version.zip"
    Remove-Item $zip -Force -ErrorAction SilentlyContinue
    Compress-Archive -Path "$portable\*" -DestinationPath $zip
    Remove-Item $portable -Recurse -Force

    Write-Host ""
    Write-Host "Artefactos generados en ${dist}:"
    Get-ChildItem $dist -File | ForEach-Object { "  {0}  ({1:N1} MB)" -f $_.Name, ($_.Length / 1MB) }
} finally {
    Pop-Location
}
