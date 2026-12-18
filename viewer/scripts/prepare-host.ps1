[CmdletBinding()]
param(
    [switch]$Build
)
$ErrorActionPreference = 'Stop'

$viewerDir = Split-Path $PSScriptRoot -Parent
$repoRoot  = Split-Path $viewerDir -Parent
$destDir   = Join-Path $viewerDir 'src-tauri\host-bin'
New-Item -ItemType Directory -Force $destDir | Out-Null

if ($Build) {
    & (Join-Path $repoRoot 'windows\build.ps1') -Architecture x64 | Out-Host
}

$candidates = @(
    (Join-Path $env:LOCALAPPDATA 'TailRemoteBuild\build-x64\Release'),
    'C:\Program Files\TailRemote'
)

$sourceDir = $null
foreach ($dir in $candidates) {
    if (Test-Path -LiteralPath (Join-Path $dir 'TailRemote.exe')) {
        $sourceDir = $dir
        break
    }
}

if (-not $sourceDir) {
    throw "TailRemote.exe not found. Run '.\windows\build.ps1 -Architecture x64' first or install TailRemote."
}

foreach ($file in @('TailRemote.exe', 'tailremote.com')) {
    $src = Join-Path $sourceDir $file
    if (Test-Path -LiteralPath $src) {
        Copy-Item -LiteralPath $src -Destination (Join-Path $destDir $file) -Force
        Write-Host "Staged $file from $sourceDir"
    }
}
