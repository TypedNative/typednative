# Invoke from a trusted checkout. Never change execution policy or require elevation.
$ErrorActionPreference = 'Stop'
$script = Join-Path $PSScriptRoot 'scripts/phase66/sdk.py'
if (Get-Command py.exe -ErrorAction SilentlyContinue) {
    & py.exe -3 -I -B $script @args
} elseif (Get-Command python.exe -ErrorAction SilentlyContinue) {
    & python.exe -I -B $script @args
} else {
    throw 'Install Python 3.12+ and Minisign, and enable OpenSSH Client.'
}
exit $LASTEXITCODE
