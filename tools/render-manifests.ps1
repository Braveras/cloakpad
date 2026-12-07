# Rellena las plantillas de packaging/ (winget + Scoop) con la versión y los SHA-256 de una release.
# Uso:  pwsh tools/render-manifests.ps1 -Version 0.1.0 -Dist dist -Out dist/manifests
#   -Dist = carpeta con Cloakpad_<ver>_x64-setup.exe y Cloakpad-portable-x64-<ver>.zip (se calculan los SHA-256).
# No sube nada a ningún sitio: solo escribe ficheros en -Out.
param(
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$Dist,
    [Parameter(Mandatory)][string]$Out
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Versión no válida: $Version" }

$setup = Join-Path $Dist "Cloakpad_${Version}_x64-setup.exe"
$zip = Join-Path $Dist "Cloakpad-portable-x64-$Version.zip"
$setupHash = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash          # winget: mayúsculas
$zipHash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLower()    # Scoop: minúsculas

function Convert-Template([string]$path, [hashtable]$marks) {
    $t = [IO.File]::ReadAllText($path, [Text.Encoding]::UTF8)
    $t = $t.Replace('0.1.0', $Version)
    foreach ($k in $marks.Keys) { $t = $t.Replace($k, $marks[$k]) }
    if ($t -match '<[A-Z_0-9]+_SHA256>') { throw "Quedó un marcador sin sustituir en $path" }
    return $t
}

$wdir = Join-Path $Out "winget/manifests/b/Braveras/Cloakpad/$Version"
New-Item -ItemType Directory -Force $wdir | Out-Null
foreach ($f in Get-ChildItem (Join-Path $root 'packaging/winget') -Filter '*.yaml') {
    $text = Convert-Template $f.FullName @{ '<INSTALLER_SHA256>' = $setupHash }
    [IO.File]::WriteAllText((Join-Path $wdir $f.Name), $text, (New-Object Text.UTF8Encoding $false))
}
$sdir = Join-Path $Out 'scoop'
New-Item -ItemType Directory -Force $sdir | Out-Null
$text = Convert-Template (Join-Path $root 'packaging/scoop/cloakpad.json') @{ '<PORTABLE_SHA256>' = $zipHash }
[IO.File]::WriteAllText((Join-Path $sdir 'cloakpad.json'), $text, (New-Object Text.UTF8Encoding $false))
$null = $text | ConvertFrom-Json   # JSON válido
Write-Host "winget -> $wdir`nscoop  -> $sdir"
