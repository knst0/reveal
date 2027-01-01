#Requires -Version 5
# Build reveal-setup.exe from the release binary using Inno Setup.
#   windows-installer.ps1 <version> <target>
param(
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$Target
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..\..").Path

$iscc = Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'
if (-not (Test-Path $iscc)) {
    choco install innosetup --yes --no-progress
}

$env:REVEAL_VERSION = $Version
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR -replace '/', '\' } else { Join-Path $root 'target' }
$env:REVEAL_EXE = (Resolve-Path (Join-Path $targetDir "$Target\release\reveal.exe")).Path
$env:REVEAL_DIST = $root
$associations = Join-Path $PSScriptRoot 'windows\reveal-associations.iss'

Push-Location $root
try {
    & cargo run --quiet --locked -p xtask --no-default-features -- windows-associations $associations
    if ($LASTEXITCODE -ne 0) { throw "xtask failed with exit code $LASTEXITCODE" }

    & $iscc "$PSScriptRoot\windows\reveal.iss"
    if ($LASTEXITCODE -ne 0) { throw "ISCC failed with exit code $LASTEXITCODE" }

    Get-ChildItem "$root\reveal-setup.exe"
}
finally {
    Pop-Location
    Remove-Item -Force -ErrorAction SilentlyContinue $associations
}
