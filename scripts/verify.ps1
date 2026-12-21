# Verifies the Rust workspace build, clippy, tests and the release build.
# Usage (from rust-app):
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify.ps1

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

$failures = New-Object System.Collections.Generic.List[string]

function Assert-Command($name) {
    if (-not (Get-Command $name -ErrorAction SilentlyContinue)) {
        $script:failures.Add("$name is not available")
        throw "Command not found: $name"
    }
}

Assert-Command 'cargo'

Write-Output '== cargo fmt --all -- --check'
& cargo fmt --all -- --check
if ($LASTEXITCODE -ne 0) { $script:failures.Add('cargo fmt --check failed') }

Write-Output '== cargo clippy --workspace --all-targets -- -D warnings'
& cargo clippy --workspace --all-targets -- -D warnings
if ($LASTEXITCODE -ne 0) { $script:failures.Add('cargo clippy failed') }

Write-Output '== cargo test --workspace'
& cargo test --workspace
if ($LASTEXITCODE -ne 0) { $script:failures.Add('cargo test failed') }

Write-Output '== cargo build --release --locked'
& cargo build --release --locked
if ($LASTEXITCODE -ne 0) { $script:failures.Add('cargo build --release --locked failed') }

if ($script:failures.Count -gt 0) {
    Write-Output 'FAILURES:'
    foreach ($failure in $script:failures) { Write-Output " - $failure" }
    exit 1
}
Write-Output 'All verification steps passed.'
exit 0
