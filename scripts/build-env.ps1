# Run once in a project PowerShell session, after any toolchain setup.
# Only the current process and its children inherit these settings.
& {
    $ErrorActionPreference = 'Stop'
    $root = Split-Path -Parent $PSScriptRoot
    $target = Join-Path $root 'target'
    $temp = Join-Path $target 'tmp'
    $scratch = Join-Path $target 'test-scratch'
    $runtime = Join-Path $target 'tn_incr-rt'

    foreach ($path in @($target, $temp, $scratch, $runtime)) {
        $directory = [System.IO.Directory]::CreateDirectory($path)
        if ($directory.Attributes -band [System.IO.FileAttributes]::ReparsePoint) {
            throw "Expected a local directory at $path"
        }
    }

    $env:CARGO_TARGET_DIR = $target
    $env:TEMP = $temp
    $env:TMP = $temp
    $env:TMPDIR = $temp
    $env:TN_TEST_SCRATCH = $scratch
    $env:TN_RUNTIME_CACHE_DIR = $runtime
}
