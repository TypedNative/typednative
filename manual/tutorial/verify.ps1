# Runs every tutorial example and compares its output with the `.expected` file
# beside it. Build the compiler first:  cargo build -p driver
#
#   powershell -File manual/tutorial/verify.ps1            # check
#   powershell -File manual/tutorial/verify.ps1 -Update    # rewrite .expected (review the diff!)
#
# Set TN_MANUAL_TN to use a compiler built in another target directory.
param([switch]$Update)

$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$examples = Join-Path $here 'examples'
$tn = if ($env:TN_MANUAL_TN) { $env:TN_MANUAL_TN } else { Join-Path $here '..\..\target\debug\tn.exe' }
if (-not (Test-Path $tn)) { throw "build the compiler first: cargo build -p driver (or set TN_MANUAL_TN)" }

# `tn run` publishes next to where it runs, so work in a scratch copy.
$scratch = Join-Path ([System.IO.Path]::GetTempPath()) ("tn_tutorial_" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $scratch | Out-Null
Copy-Item (Join-Path $examples '*.tn') $scratch
Copy-Item (Join-Path $examples 'package') (Join-Path $scratch 'package') -Recurse

function Invoke-Tn([string[]]$tnArgs, [string]$dir = $scratch) {
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = (Resolve-Path $tn).Path
    $info.WorkingDirectory = $dir
    $info.Arguments = ($tnArgs | ForEach-Object { if ($_ -match '\s') { '"' + $_ + '"' } else { $_ } }) -join ' '
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.UseShellExecute = $false
    $process = [System.Diagnostics.Process]::Start($info)
    $errTask = $process.StandardError.ReadToEndAsync()
    $out = $process.StandardOutput.ReadToEnd()
    $process.WaitForExit()
    return @{
        out = (($out.TrimEnd() + "`n").Replace("`r`n", "`n"))
        err = $errTask.Result
        code = $process.ExitCode
    }
}

function Check([string]$name, [string]$actual, [string]$expectedPath) {
    if ($Update) {
        [System.IO.File]::WriteAllText($expectedPath, $actual)
        Write-Host "updated $name"
        return $false
    }
    $expected = (Get-Content $expectedPath -Raw).Replace("`r`n", "`n")
    if ($actual -ne $expected) {
        Write-Host "FAIL $name`n  expected: $expected  actual:   $actual"
        return $true
    }
    Write-Host "ok   $name"
    return $false
}

$failed = 0

# One file per lesson; `tests.tn` and the package are handled below.
$programs = Get-ChildItem $examples -Filter '*.tn' | Where-Object { $_.BaseName -ne 'tests' }
foreach ($file in $programs) {
    $result = Invoke-Tn @('run', $file.Name)
    if ($result.code -ne 0) {
        Write-Host "FAIL $($file.Name) (exit $($result.code))`n$($result.err)"
        $failed++
        continue
    }
    if (Check $file.Name $result.out (Join-Path $examples ($file.BaseName + '.expected'))) { $failed++ }
}

# Native tests: the report order is not fixed, so check the summary and every name.
$native = Invoke-Tn @('test', 'tests.tn')
if ($native.code -ne 0 -or $native.out -notmatch '3 passed, 0 failed' -or
    $native.out -notmatch 'tests::addition' -or $native.out -notmatch 'arithmetic still works' -or
    $native.out -notmatch 'tests::out_of_bounds') {
    Write-Host "FAIL tests.tn`n$($native.out)$($native.err)"
    $failed++
} else {
    Write-Host 'ok   tests.tn'
}

# The package example: run its entry point from the package root.
$package = Join-Path $scratch 'package'
$result = Invoke-Tn @('run', 'src/main.tn') $package
if ($result.code -ne 0) {
    Write-Host "FAIL package/src/main.tn (exit $($result.code))`n$($result.err)"
    $failed++
} elseif (Check 'package/src/main.tn' $result.out (Join-Path $examples 'package\main.expected')) {
    $failed++
}

Remove-Item $scratch -Recurse -Force
if ($failed -gt 0) { exit 1 }
