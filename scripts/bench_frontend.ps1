# PowerShell 7. Benchmark warm builds or edits on standalone inputs.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Source,
    [string]$Compiler = 'target/release/tn.exe',
    [ValidateRange(1, 101)][int]$Iterations = 5,
    [switch]$EditReturns,
    [switch]$EditBodies,
    [switch]$LongEdits,
    [switch]$Automatic
)

$ErrorActionPreference = 'Stop'
$inputFile = (Resolve-Path -LiteralPath $Source).Path
$run = Join-Path 'target' ('daemon-bench-' + [guid]::NewGuid().ToString('N'))
$dir = (New-Item -ItemType Directory -Path $run).FullName
$out = Join-Path $dir 'program.exe'
if (($inputFile + $out) -match '["\r\n]') { throw 'Path cannot be represented in the daemon protocol' }
$server = [Diagnostics.Process]::new()
$info = $server.StartInfo
$info.FileName = (Resolve-Path -LiteralPath $Compiler).Path
$info.Arguments = 'daemon --stdio'
$info.UseShellExecute = $false
$info.CreateNoWindow = $true
$info.RedirectStandardInput = $true
$info.RedirectStandardOutput = $true
$info.RedirectStandardError = $true
$info.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
$info.Environment['TN_INCR_DIR'] = Join-Path $dir 'cache'
if ($LongEdits) {
    if (!$Automatic) { throw '-LongEdits requires -Automatic' }
    $EditBodies = $true
    $measurements = [Collections.Generic.List[object]]::new()
    $expectedCodes = @(1, 9, 8, 7, 12, 13, 14, 15, 16, 17)
}
if ($EditBodies) {
    if ($EditReturns) { throw 'Choose one edit mode' }
    # Standalone HTTP and HTTPS fixtures with a ProcessContext named ctx.
    $revisions = @('return 1;', 'return 4 + 5;',
        'if (ctx.environment.args().slice().len() > 0) { return 8; } return 2;',
        'let code: i32 = 3; return code + 4;')
    if ($LongEdits) {
        $revisions += @('return 4 * 3;',
            'if (ctx.environment.args().slice().len() > 0) { return 13; } return 3;',
            'let code: i32 = 7; return code * 2;', 'return 21 - 6;',
            'if (ctx.environment.args().slice().len() > 0) { return 16; } return 1;',
            'let code: i32 = 20; return code - 3;')
    }
    $Iterations = $revisions.Count - 1
}
if ($Automatic -and !$EditReturns -and !$EditBodies) { throw '-Automatic requires an edit mode' }
if ($EditReturns -or $EditBodies) {
    # A standalone fixture only. Never rewrite the original or time the source write.
    $original = [IO.File]::ReadAllText($inputFile)
    $literal = [regex]::new('\breturn 1;')
    if (!$literal.IsMatch($original)) { throw 'Expected a return 1; statement in this standalone fixture' }
    $inputFile = Join-Path $dir 'probe.tn'
    if ($Automatic) {
        $info.Arguments = 'build "' + $inputFile + '" -o "' + $out + '"'
        $info.Environment['TN_DAEMON'] = '1'
    }
    $info.Environment['TN_INCR_LOG'] = '1'
}

function Invoke-CompilerRequest([string]$Request) {
    $server.StandardInput.WriteLine($Request)
    while ($null -ne ($line = $server.StandardOutput.ReadLine())) {
        if ($line -eq 'done 0') { return }
        if ($line -match '^done \d+$') { throw "Request failed ($line). See $dir/diagnostics.log" }
        Write-Host $line
    }
    throw "Unexpected end of daemon output. See $dir/diagnostics.log"
}

if ($EditReturns -or $EditBodies) {
    try {
        if (!$Automatic) {
            if (!$server.Start()) { throw 'Could not start the compiler' }
            $diagnostics = $server.StandardError.ReadToEndAsync()
            if ($server.StandardOutput.ReadLine() -ne 'ready') { throw 'No daemon greeting' }
        }
        $samples = for ($i = 0; $i -le $Iterations; $i++) {
            $value = if ($i -eq 0) { 1 } elseif ($i -lt 9) { 10 - $i } else { $i + 1 }
            $replacement = if ($EditBodies) { $revisions[$i] } else { "return $value;" }
            [IO.File]::WriteAllText($inputFile, $literal.Replace($original, $replacement, 1), [Text.UTF8Encoding]::new($false))
            $timer = [Diagnostics.Stopwatch]::StartNew()
            if ($Automatic) {
                $client = [Diagnostics.Process]::Start($info)
                try {
                    $stdout = $client.StandardOutput.ReadToEndAsync()
                    $stderr = $client.StandardError.ReadToEndAsync()
                    $client.StandardInput.Close()
                    $client.WaitForExit()
                    $timer.Stop()
                    [IO.File]::AppendAllText((Join-Path $dir 'diagnostics.log'), $stderr.GetAwaiter().GetResult())
                    $null = $stdout.GetAwaiter().GetResult()
                    if ($client.ExitCode) { throw "Build failed. See $dir/diagnostics.log" }
                } finally { $client.Dispose() }
            } else {
                Invoke-CompilerRequest ('build "' + $inputFile + '" -o "' + $out + '"')
                $timer.Stop()
            }
            if ($LongEdits) {
                $trace = $stderr.GetAwaiter().GetResult()
                if ($trace -notmatch '(?m)^worker (\d+) request ') { throw 'Missing daemon PID' }
                $worker = Get-Process -Id $Matches[1]
                if ($i -and $worker.Id -ne $measurements[0].Worker) { throw 'Daemon restarted' }
                $measurements.Add([pscustomobject]@{
                    Edit = $i
                    Worker = $worker.Id
                    BuildMs = [Math]::Round($timer.Elapsed.TotalMilliseconds, 2)
                    PrivateMiB = [Math]::Round($worker.PrivateMemorySize64 / 1MB, 1)
                    PeakResidentMiB = [Math]::Round($worker.PeakWorkingSet64 / 1MB, 1)
                    NativeMisses = ([regex]::Matches($trace, '(?m)^native miss (\d+)') |
                        ForEach-Object { $_.Groups[1].Value }) -join ','
                })
                $probe = [Diagnostics.ProcessStartInfo]::new($out, 'missing-tn-xyz')
                $probe.UseShellExecute = $false
                $probe.CreateNoWindow = $true
                $process = [Diagnostics.Process]::Start($probe)
                try {
                    $process.WaitForExit()
                    if ($process.ExitCode -ne $expectedCodes[$i]) { throw "Unexpected result on edit $i" }
                } finally { $process.Dispose() }
            }
            $timer.Elapsed.TotalMilliseconds
        }
        if ($LongEdits) {
            $measurements | Export-Csv (Join-Path $dir 'measurements.csv') -NoTypeInformation
        }
        if (!$Automatic) {
            Invoke-CompilerRequest 'stats'
            Invoke-CompilerRequest 'quit'
        }
        $sorted = @($samples[1..$Iterations] | Sort-Object)
        $lo = [int][Math]::Floor(($Iterations - 1) / 2)
        $hi = [int][Math]::Floor($Iterations / 2)
        [pscustomobject]@{
            FirstMs = [Math]::Round($samples[0], 2)
            MedianEditMs = [Math]::Round(($sorted[$lo] + $sorted[$hi]) / 2, 2)
            EditSamplesMs = $samples[1..$Iterations]
            Directory = $dir
        }
    } finally {
        if ($null -ne $diagnostics) {
            $server.StandardInput.Close()
            $server.WaitForExit()
            [IO.File]::WriteAllText((Join-Path $dir 'diagnostics.log'), $diagnostics.GetAwaiter().GetResult())
        }
        $server.Dispose()
    }
    return
}

try {
    if (!$server.Start()) { throw 'Could not start the compiler' }
    $diagnostics = $server.StandardError.ReadToEndAsync()
    if ($server.StandardOutput.ReadLine() -ne 'ready') { throw 'No daemon greeting' }
    $request = 'build "' + $inputFile + '" -o "' + $out + '"'
    $samples = for ($i = 0; $i -le $Iterations; $i++) {
        $timer = [Diagnostics.Stopwatch]::StartNew()
        Invoke-CompilerRequest $request
        $timer.Elapsed.TotalMilliseconds
    }
    Invoke-CompilerRequest 'stats'
    Invoke-CompilerRequest 'quit'
    $warm = @($samples[1..$Iterations] | Sort-Object)
    $lo = [int][Math]::Floor(($Iterations - 1) / 2)
    $hi = [int][Math]::Floor($Iterations / 2)
    [pscustomobject]@{
        Source = $inputFile
        FirstMs = [Math]::Round($samples[0], 2)
        MedianWarmMs = [Math]::Round(($warm[$lo] + $warm[$hi]) / 2, 2)
        WarmSamplesMs = $samples[1..$Iterations]
        Directory = $dir
    }
} finally {
    if ($null -ne $diagnostics) {
        $server.StandardInput.Close()
        $server.WaitForExit()
        [IO.File]::WriteAllText((Join-Path $dir 'diagnostics.log'), $diagnostics.GetAwaiter().GetResult())
    }
    $server.Dispose()
}
