$ErrorActionPreference = "Stop"
$start = New-Object System.Diagnostics.ProcessStartInfo
$start.FileName = (Resolve-Path .\providers.exe).Path
$start.UseShellExecute = $false
$start.RedirectStandardOutput = $true
$server = [System.Diagnostics.Process]::Start($start)
try {
    $line = $server.StandardOutput.ReadLineAsync()
    if (!$line.Wait(10000) -or $line.Result -notmatch '^\d+$') { throw "No TLS port" }
    $client = & .\providers.exe $line.Result
    if ($LASTEXITCODE -or !$server.WaitForExit(25000) -or $server.ExitCode) { throw "Exchange failed" }
    $exchange = "false true true true false true"
    $response = $server.StandardOutput.ReadToEnd().Trim() -split '\s+'
    if (($response -join ' ') -cne "client-required $exchange" -or
        ($client -join ' ') -cne "dns-crypto-ok rejected $exchange") {
        throw "Unexpected output from providers. Server $response. Client $client"
    }
    Write-Output "Passed DNS, crypto, mutual TLS and resumption"
} finally {
    if (!$server.HasExited) { $server.Kill() }
    $server.Dispose()
}
