<#
  Empaqueta RoyoFind v1.0.0 como portable de Windows x64 (AC-16).

  Uso:
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts\package.ps1 [-SkipBuild]

  Comprueba que el toolchain es x86_64-pc-windows-msvc y que Cargo.toml está en la
  versión 1.0.0, compila en release con Cargo.lock bloqueado, prepara un staging
  limpio en dist\ (ignorado por git), comprime SOLO busca.exe y LEEME.txt en la raíz
  de RoyoFind-v1.0.0-win64.zip, reextrae el zip para verificarlo e imprime su SHA256.
#>
[CmdletBinding()]
param(
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem

$expectedVersion = '1.0.0'
$expectedTarget  = 'x86_64-pc-windows-msvc'
$root      = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$zipName   = "RoyoFind-v$expectedVersion-win64.zip"
$zipPath   = Join-Path $root $zipName
$distDir   = Join-Path $root 'dist'
$stageDir  = Join-Path $distDir "RoyoFind-v$expectedVersion-win64"
$files     = @('busca.exe', 'LEEME.txt')

function Fail([string]$msg) {
    Write-Host "ERROR: $msg" -ForegroundColor Red
    exit 1
}

Push-Location $root
try {
    # 0. Toolchain accesible (cargo del perfil si no está en PATH).
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
        if (Test-Path (Join-Path $cargoBin 'cargo.exe')) { $env:PATH = "$cargoBin;$env:PATH" }
    }
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        Fail 'No se encontró cargo. Este script se ejecuta en la máquina de desarrollo con Rust MSVC instalado.'
    }

    # 1. Destino MSVC x64.
    $cargoInfo = (& cargo -vV) -join "`n"
    if ($LASTEXITCODE -ne 0) { Fail 'cargo -vV ha fallado.' }
    $mh = [regex]::Match($cargoInfo, '(?m)^host:\s*(\S+)')
    if (-not $mh.Success) { Fail 'No se pudo determinar el host de cargo.' }
    $hostTarget = $mh.Groups[1].Value
    if ($hostTarget -ne $expectedTarget) {
        Fail "Target no soportado: $hostTarget (se requiere $expectedTarget)."
    }

    # 2. Versión 1.0.0 declarada en Cargo.toml.
    $cargoToml = Get-Content -Raw -Encoding UTF8 (Join-Path $root 'Cargo.toml')
    $mv = [regex]::Match($cargoToml, '(?m)^version\s*=\s*"([^"]+)"')
    if (-not $mv.Success) { Fail 'Cargo.toml no declara la versión del paquete.' }
    $version = $mv.Groups[1].Value
    if ($version -ne $expectedVersion) {
        Fail "Versión inesperada en Cargo.toml: $version (se espera $expectedVersion)."
    }

    # 3. Build release con Cargo.lock bloqueado.
    if (-not $SkipBuild) {
        Write-Host "Compilando release v$version ($hostTarget)..."
        & cargo build --release --locked
        if ($LASTEXITCODE -ne 0) { Fail 'cargo build --release --locked ha fallado.' }
    }
    $exe   = Join-Path $root 'target\release\busca.exe'
    $leeme = Join-Path $root 'LEEME.txt'
    if (-not (Test-Path $exe))   { Fail "No existe $exe (vuelve a ejecutar sin -SkipBuild)." }
    if (-not (Test-Path $leeme)) { Fail "No existe $leeme." }

    # 4. Staging limpio en dist\ (ignorado por git).
    if (Test-Path $distDir) { Remove-Item -Recurse -Force $distDir }
    New-Item -ItemType Directory -Path $stageDir -Force | Out-Null
    Copy-Item $exe   (Join-Path $stageDir 'busca.exe') -Force
    Copy-Item $leeme (Join-Path $stageDir 'LEEME.txt') -Force

    # 5. Zip con SOLO busca.exe y LEEME.txt en la raíz.
    if (Test-Path $zipPath) { Remove-Item -Force $zipPath }
    Compress-Archive -Path (Join-Path $stageDir 'busca.exe'), (Join-Path $stageDir 'LEEME.txt') `
        -DestinationPath $zipPath -CompressionLevel Optimal
    if (-not (Test-Path $zipPath)) { Fail 'No se generó el zip.' }

    # 6. Lista exacta de 2 entradas en la raíz.
    $archive = [System.IO.Compression.ZipFile]::OpenRead($zipPath)
    try {
        $entries = @($archive.Entries | ForEach-Object { $_.FullName })
    } finally {
        $archive.Dispose()
    }
    if ($entries.Count -ne 2 -or -not ($entries -contains 'busca.exe') -or -not ($entries -contains 'LEEME.txt')) {
        Fail "Contenido inesperado del zip: $($entries -join ', ') (se esperaban exactamente busca.exe y LEEME.txt en la raíz)."
    }

    # 7. Reextrae a un temporal y compara SHA256 con los originales del staging.
    $tmp = Join-Path ([System.IO.Path]::GetTempPath()) ('royofind-pack-' + [Guid]::NewGuid().ToString('N'))
    try {
        [System.IO.Compression.ZipFile]::ExtractToDirectory($zipPath, $tmp)
        $extraidos = @(Get-ChildItem -LiteralPath $tmp -Recurse -File | ForEach-Object { $_.FullName.Substring($tmp.Length + 1) })
        if ($extraidos.Count -ne 2) {
            Fail "Tras extraer se esperaban 2 archivos y hay $($extraidos.Count): $($extraidos -join ', ')."
        }
        foreach ($f in $files) {
            $a = (Get-FileHash -LiteralPath (Join-Path $tmp $f) -Algorithm SHA256).Hash
            $b = (Get-FileHash -LiteralPath (Join-Path $stageDir $f) -Algorithm SHA256).Hash
            if ($a -ne $b) { Fail "El archivo extraído $f no coincide con el original." }
        }
    } finally {
        if (Test-Path $tmp) { Remove-Item -Recurse -Force $tmp }
    }

    # 8. Huella del paquete.
    $hash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash
    $size = (Get-Item -LiteralPath $zipPath).Length
    $exeHash = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
    $exeSize = (Get-Item -LiteralPath $exe).Length

    Write-Host ''
    Write-Host 'Paquete portable listo:'
    Write-Host "  Archivo : $zipPath"
    Write-Host "  Tamaño  : $size bytes"
    Write-Host "  SHA256  : $hash"
    Write-Host "  Contenido: busca.exe ($exeSize bytes, SHA256 $exeHash) + LEEME.txt en la raíz"
    Write-Host "  Staging : $stageDir (dist\ está ignorado por git)"
    exit 0
}
finally {
    Pop-Location
}
