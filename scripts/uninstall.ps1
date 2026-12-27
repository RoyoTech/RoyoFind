<#
  Desinstalador de usuario de RoyoFind (sin administrador).
  Uso:
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts\uninstall.ps1 [-RemoveData]
#>
[CmdletBinding()]
param(
    [switch]$RemoveData
)

$ErrorActionPreference = 'Stop'

$installDir = Join-Path $env:LOCALAPPDATA 'Programs\RoyoFind'
$menuDir    = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\RoyoFind'
$startupLnk = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Startup\RoyoFind.lnk'

Get-Process -Name 'busca' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 300

if (Test-Path $startupLnk) { Remove-Item -Force $startupLnk }
if (Test-Path $menuDir) { Remove-Item -Recurse -Force $menuDir }
if (Test-Path $installDir) { Remove-Item -Recurse -Force $installDir }

if ($RemoveData) {
    $dataDir = Join-Path $env:LOCALAPPDATA 'RoyoFind'
    $cfgDir  = Join-Path $env:APPDATA 'RoyoFind'
    if (Test-Path $dataDir) { Remove-Item -Recurse -Force $dataDir }
    if (Test-Path $cfgDir)  { Remove-Item -Recurse -Force $cfgDir }
    Write-Host "RoyoFind desinstalado (incluyendo indice y configuracion)." -ForegroundColor Green
} else {
    Write-Host "RoyoFind desinstalado. Tu indice y configuracion se conservaron." -ForegroundColor Green
}
