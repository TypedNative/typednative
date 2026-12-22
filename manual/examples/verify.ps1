# Run the same checked examples used by the Rust workspace. Goldens are reviewed,
# never rewritten automatically. Scratch files are managed by test_support.
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
Push-Location -LiteralPath $repo
try {
    cargo test --locked --release -p driver --test manual_examples -- --nocapture
    if ($LASTEXITCODE -ne 0) { throw "Manual example tests failed (exit $LASTEXITCODE)" }
} finally {
    Pop-Location
}
