# Requires a trusted, installed SDK and verified VSIX. Never use the user's Code profile.
param(
    [Parameter(Mandatory)][string]$Compiler,
    [Parameter(Mandatory, ParameterSetName='Manual')][string]$Vsix,
    [Parameter(Mandatory, ParameterSetName='Managed')][string]$Offline,
    [Parameter(Mandatory)][string]$DebuggerPath
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/../..").Path
$profileRoot = Join-Path $root ("target/phase69/editor-" + [guid]::NewGuid().ToString("N"))
$extensions = Join-Path $profileRoot "extensions"
$env:TN_VSCODE_INSTALLED_DIR = $extensions
$env:TN_VSCODE_HOST_ROOT = $profileRoot
$env:TN_VSCODE_HOST_ENTRY = "journey.js"
$env:TYPEDNATIVE_TN = (Resolve-Path -LiteralPath $Compiler).Path
$env:TN_TEST_DAP = (Resolve-Path -LiteralPath $DebuggerPath).Path
$cli = (Get-Command code.cmd).Source
$env:VSCODE_EXECUTABLE = (Resolve-Path (Join-Path (Split-Path $cli) "../Code.exe")).Path
New-Item -ItemType Directory -Path $extensions -Force | Out-Null
if ($Offline) {
    # The temporary launcher forwards only to the isolated CLI profile.
    $shim = Join-Path $profileRoot "Programs/Microsoft VS Code/bin"
    New-Item -ItemType Directory -Path $shim | Out-Null
    Set-Content -LiteralPath "$shim/code.cmd" -Encoding ascii -Value '@"%TN_TEST_CODE%" --user-data-dir "%LOCALAPPDATA%\install-profile" --extensions-dir "%TN_VSCODE_INSTALLED_DIR%" --disable-telemetry %*'
    $start = [Diagnostics.ProcessStartInfo]::new($env:TYPEDNATIVE_TN)
    $start.UseShellExecute = $false
    $start.Environment['LOCALAPPDATA'] = $profileRoot
    $start.Environment['ProgramFiles'] = $profileRoot
    $start.Environment['TN_TEST_CODE'] = $cli
    foreach ($arg in @('sdk', 'vscode', '--offline', (Resolve-Path -LiteralPath $Offline).Path)) {
        $start.ArgumentList.Add($arg)
    }
    $process = [Diagnostics.Process]::Start($start)
    $process.WaitForExit()
    if ($process.ExitCode) { throw "Managed VSIX installation failed" }
} else {
    $vsixFile = (Resolve-Path -LiteralPath $Vsix).Path
    & $cli --user-data-dir "$profileRoot/install-profile" --extensions-dir "$extensions" --disable-telemetry --install-extension "$vsixFile"
    if ($LASTEXITCODE) { throw "VSIX installation failed" }
}
$packages = @(Get-ChildItem -LiteralPath $extensions -Directory -Filter 'typednative.typednative-*')
if ($packages.Count -ne 1) { throw "Expected one local TypedNative extension" }
$env:TN_VSCODE_PACKAGE_ROOT = $packages[0].FullName
Push-Location "$root/editors/vscode"
try {
    npm.cmd run compile
    if ($LASTEXITCODE) { throw "Extension tests did not compile" }
    node scripts/test-host.mjs
    if ($LASTEXITCODE) { throw "VS Code journey failed. Inspect $profileRoot" }
} finally {
    Pop-Location
}
