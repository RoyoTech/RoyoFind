<#
  Actualizador explícito de RoyoFind desde GitHub Releases (con backup de rollback).
  Uso:
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts\update.ps1
#>
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem

$repo       = 'RoyoTech/RoyoFind'
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\RoyoFind'
$exePath    = Join-Path $installDir 'busca.exe'
$bakPath    = Join-Path $installDir 'busca.exe.bak'

$currentVer = ''
if (Test-Path $exePath) {
    $out = (& $exePath --version 2>$null) -join ' '
    if ($out -match '(\d+\.\d+\.\d+)') { $currentVer = $Matches[1] }
}

Write-Host "Comprobando ultima version en GitHub ($repo) ..." -ForegroundColor Cyan
$rel = Invoke-RestMethod -Uri "https://api.github.com/repos/$repo/releases/latest" -Headers @{ 'User-Agent' = 'RoyoFind-Updater' }
$latestTag = $rel.tag_name
$latestVer = $latestTag.TrimStart('v')

if ($currentVer -and ($currentVer -eq $latestVer)) {
    Write-Host "RoyoFind ya esta actualizado en v$currentVer." -ForegroundColor Green
    exit 0
}

$asset = $rel.assets | Where-Object { $_.name -like 'RoyoFind-v*-win64.zip' } | Select-Object -First 1
if (-not $asset) {
    throw "No se encontro el paquete zip en el Release $latestTag."
}

Write-Host "Actualizando de v$currentVer a v$latestVer ..." -ForegroundColor Cyan
$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("royofind-update-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $tmp | Out-Null
$zipPath = Join-Path $tmp $asset.name
try {
    Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $zipPath -UseBasicParsing
    [System.IO.Compression.ZipFile]::ExtractToDirectory($zipPath, $tmp)
    $newExe = Join-Path $tmp 'busca.exe'
    if (-not (Test-Path $newExe)) { throw "El zip descargado no contiene busca.exe." }

    Get-Process -Name 'busca' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 300

    New-Item -ItemType Directory -Force -Path $installDir | Out-Null
    if (Test-Path $exePath) { Copy-Item -Force $exePath $bakPath }
    try {
        Copy-Item -Force $newExe $exePath
        if (Test-Path (Join-Path $tmp 'LEEME.txt')) { Copy-Item -Force (Join-Path $tmp 'LEEME.txt') (Join-Path $installDir 'LEEME.txt') }
    } catch {
        if (Test-Path $bakPath) { Copy-Item -Force $bakPath $exePath }
        throw
    }
    Write-Host "Actualizado a v$latestVer." -ForegroundColor Green
    Start-Process -FilePath $exePath -ArgumentList '--oculto' -WorkingDirectory $installDir
} finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
