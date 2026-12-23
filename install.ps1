# Use a trusted native bootstrap from the checkout, never a PATH lookup.
$ErrorActionPreference = 'Stop'
$manager = Join-Path $PSScriptRoot 'tn-sdk.exe'
if (-not (Test-Path -LiteralPath $manager -PathType Leaf)) {
    $manager = Join-Path $PSScriptRoot 'tools/target/release/tn-sdk.exe'
}
if (-not (Test-Path -LiteralPath $manager -PathType Leaf)) {
    throw 'Missing tn-sdk.exe. From a trusted checkout run cargo build --locked --release --manifest-path tools/Cargo.toml -p tn-sdk --target-dir tools/target'
}
& $manager @args
exit $LASTEXITCODE
