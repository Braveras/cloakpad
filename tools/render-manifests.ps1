# Fills in the packaging/ templates (winget + Scoop) with a release's version and SHA-256 hashes.
# Usage: pwsh tools/render-manifests.ps1 -Version 0.1.0 -Dist dist -Out dist/manifests
#   -Dist = folder with Cloakpad_<ver>_x64-setup.exe and Cloakpad-portable-x64-<ver>.zip (the SHA-256 hashes are computed).
# It uploads nothing anywhere: it only writes files into -Out.
param(
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$Dist,
    [Parameter(Mandatory)][string]$Out
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Invalid version: $Version" }

$setup = Join-Path $Dist "Cloakpad_${Version}_x64-setup.exe"
$zip = Join-Path $Dist "Cloakpad-portable-x64-$Version.zip"
$setupHash = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash          # winget: uppercase
$zipHash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLower()    # Scoop: lowercase

function Convert-Template([string]$path, [hashtable]$marks) {
    $t = [IO.File]::ReadAllText($path, [Text.Encoding]::UTF8)
    $t = $t.Replace('0.1.0', $Version)
    foreach ($k in $marks.Keys) { $t = $t.Replace($k, $marks[$k]) }
    if ($t -match '<[A-Z_0-9]+_SHA256>') { throw "A placeholder was left unreplaced in $path" }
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
$null = $text | ConvertFrom-Json   # valid JSON
Write-Host "winget -> $wdir`nscoop  -> $sdir"
