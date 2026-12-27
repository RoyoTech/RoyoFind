<#
  Instalador de usuario de RoyoFind (sin administrador).
  Instala busca.exe en %LOCALAPPDATA%\Programs\RoyoFind\, crea accesos directos
  en el Menú de Inicio (RoyoFind, Actualizar RoyoFind, Desinstalar RoyoFind) y
  opcionalmente en Inicio de Windows (--oculto) para que Ctrl+Alt+F funcione siempre.

  Uso directo desde GitHub:
    irm https://raw.githubusercontent.com/RoyoTech/RoyoFind/main/scripts/install.ps1 | iex

  Uso local:
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts\install.ps1 [-NoStartup] [-LocalZip ruta.zip]
#>
[CmdletBinding()]
param(
    [switch]$NoStartup,
    [string]$LocalZip = '',
    [string]$LocalExe = ''
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem

$repo       = 'RoyoTech/RoyoFind'
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\RoyoFind'
$exePath    = Join-Path $installDir 'busca.exe'
$menuDir    = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\RoyoFind'
$startupDir = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Startup'
$rawBase    = "https://raw.githubusercontent.com/$repo/main/scripts"

Write-Host "Instalando RoyoFind en $installDir ..." -ForegroundColor Cyan

# Detener instancia previa si está corriendo.
Get-Process -Name 'busca' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 300

New-Item -ItemType Directory -Force -Path $installDir | Out-Null

# Obtener busca.exe desde local o desde GitHub Releases (latest).
if ($LocalExe -and (Test-Path $LocalExe)) {
    Copy-Item -Force $LocalExe $exePath
} elseif ($LocalZip -and (Test-Path $LocalZip)) {
    $tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("royofind-install-" + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force -Path $tmp | Out-Null
    try {
        [System.IO.Compression.ZipFile]::ExtractToDirectory((Resolve-Path $LocalZip).Path, $tmp)
        Copy-Item -Force (Join-Path $tmp 'busca.exe') $exePath
        if (Test-Path (Join-Path $tmp 'LEEME.txt')) { Copy-Item -Force (Join-Path $tmp 'LEEME.txt') (Join-Path $installDir 'LEEME.txt') }
    } finally {
        Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
    }
} else {
    $apiUrl = "https://api.github.com/repos/$repo/releases/latest"
    $rel = Invoke-RestMethod -Uri $apiUrl -Headers @{ 'User-Agent' = 'RoyoFind-Installer' }
    $asset = $rel.assets | Where-Object { $_.name -like 'RoyoFind-v*-win64.zip' } | Select-Object -First 1
    if (-not $asset) {
        throw "No se encontro el paquete zip en el ultimo Release de $repo."
    }
    Write-Host "Descargando $($asset.name) ($($rel.tag_name)) ..."
    $tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("royofind-install-" + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force -Path $tmp | Out-Null
    $zipPath = Join-Path $tmp $asset.name
    try {
        Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $zipPath -UseBasicParsing
        [System.IO.Compression.ZipFile]::ExtractToDirectory($zipPath, $tmp)
        Copy-Item -Force (Join-Path $tmp 'busca.exe') $exePath
        if (Test-Path (Join-Path $tmp 'LEEME.txt')) { Copy-Item -Force (Join-Path $tmp 'LEEME.txt') (Join-Path $installDir 'LEEME.txt') }
    } finally {
        Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
    }
}

# Guardar scripts de actualización y desinstalación localmente.
foreach ($scriptName in @('update.ps1', 'uninstall.ps1')) {
    $dest = Join-Path $installDir $scriptName
    $localSrc = if ($PSScriptRoot) { Join-Path $PSScriptRoot $scriptName } else { '' }
    if ($localSrc -and (Test-Path $localSrc)) {
        Copy-Item -Force $localSrc $dest
    } else {
        try {
            Invoke-WebRequest -Uri "$rawBase/$scriptName" -OutFile $dest -UseBasicParsing
        } catch {
            Write-Host "Aviso: no se pudo descargar $scriptName ($($_.Exception.Message))." -ForegroundColor Yellow
        }
    }
}

# Crear accesos directos en el Menú de Inicio.
New-Item -ItemType Directory -Force -Path $menuDir | Out-Null
$shell = New-Object -ComObject WScript.Shell

$lnkApp = $shell.CreateShortcut((Join-Path $menuDir 'RoyoFind.lnk'))
$lnkApp.TargetPath = $exePath
$lnkApp.WorkingDirectory = $installDir
$lnkApp.Description = 'RoyoFind - buscador de archivos, contenido y apps'
$lnkApp.Save()

$updateScript = Join-Path $installDir 'update.ps1'
if (Test-Path $updateScript) {
    $lnkUpd = $shell.CreateShortcut((Join-Path $menuDir 'Actualizar RoyoFind.lnk'))
    $lnkUpd.TargetPath = 'powershell.exe'
    $lnkUpd.Arguments = "-NoProfile -ExecutionPolicy Bypass -File `"$updateScript`""
    $lnkUpd.WorkingDirectory = $installDir
    $lnkUpd.Description = 'Actualiza RoyoFind desde GitHub Releases'
    $lnkUpd.Save()
}

$uninstallScript = Join-Path $installDir 'uninstall.ps1'
if (Test-Path $uninstallScript) {
    $lnkUni = $shell.CreateShortcut((Join-Path $menuDir 'Desinstalar RoyoFind.lnk'))
    $lnkUni.TargetPath = 'powershell.exe'
    $lnkUni.Arguments = "-NoProfile -ExecutionPolicy Bypass -File `"$uninstallScript`""
    $lnkUni.WorkingDirectory = $installDir
    $lnkUni.Description = 'Desinstala RoyoFind del usuario'
    $lnkUni.Save()
}

# Inicio automático silencioso para que Ctrl+Alt+F funcione siempre.
$startupLnk = Join-Path $startupDir 'RoyoFind.lnk'
if (-not $NoStartup) {
    $lnkRun = $shell.CreateShortcut($startupLnk)
    $lnkRun.TargetPath = $exePath
    $lnkRun.Arguments = '--oculto'
    $lnkRun.WorkingDirectory = $installDir
    $lnkRun.Description = 'RoyoFind en segundo plano (Ctrl+Alt+F)'
    $lnkRun.Save()
    Start-Process -FilePath $exePath -ArgumentList '--oculto' -WorkingDirectory $installDir
    Write-Host "Listo: RoyoFind quedo instalado y escuchando Ctrl+Alt+F en segundo plano." -ForegroundColor Green
} else {
    Write-Host "Listo: RoyoFind quedo instalado en el Menu de Inicio (sin arranque automatico)." -ForegroundColor Green
}
Write-Host "Carpeta: $installDir"
Write-Host "Para desactivar o cambiar el atajo: %APPDATA%\RoyoFind\shortcuts.txt (launch_search = Ctrl+Alt+F | none)"
