# Publishes SalahTime for Windows x64 from the Rust workspace.
# Usage (from rust-app):
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\publish.ps1

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$output = Join-Path $root 'artifacts\SalahTime-win-x64'

if (-not (Test-Path (Join-Path $root 'rust-toolchain.toml'))) {
    throw "rust-toolchain.toml not found in $root"
}

Write-Output "Building SalahTime (release, locked)..."
& cargo build --release --locked
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

if (Test-Path $output) { Remove-Item -Recurse -Force $output }
New-Item -ItemType Directory -Force -Path $output | Out-Null

$built = Join-Path $root 'target\release\SalahTime.exe'
if (-not (Test-Path $built)) { throw "SalahTime.exe was not produced at $built" }
$exe = Join-Path $output 'SalahTime.exe'
Copy-Item $built $exe -Force
if (-not (Test-Path $exe)) { throw "SalahTime.exe could not be copied to $output" }

$audioDir = Join-Path $output 'Audio'
New-Item -ItemType Directory -Force -Path $audioDir | Out-Null
Copy-Item (Join-Path $root 'assets\Audio\chime.wav') (Join-Path $audioDir 'chime.wav') -Force

# Notices shipped with the installer input files.
Copy-Item (Join-Path $root 'THIRD_PARTY_NOTICES.txt') (Join-Path $output 'THIRD_PARTY_NOTICES.txt') -Force
Copy-Item (Join-Path $root 'docs\AUDIO_LICENSES.md') (Join-Path $output 'AUDIO_LICENSES.md') -Force

Write-Output "Done: $output"
