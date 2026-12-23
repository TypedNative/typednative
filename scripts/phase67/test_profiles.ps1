# Run from an isolated SDK test directory containing the gate sources.
param([Parameter(Mandatory)][string]$Compiler)
$ErrorActionPreference = 'Stop'
$env:TN_NATIVE_LOG = '1'
function Build-Profile([string]$Profile, [string]$Name, [string]$Output, [string[]]$Flags) {
    $env:TN_TLS_PROFILE = $Profile
    $ErrorActionPreference = 'Continue'
    $log = & $Compiler build $Name @Flags -o $Output 2>&1
    $ErrorActionPreference = 'Stop'
    if ($LASTEXITCODE) { throw ($log -join [Environment]::NewLine) }
    $hit = $log | Where-Object { "$_" -match 'native-pack hit tls-' } | Select-Object -First 1
    if (!$hit -or ($Profile -ne 'auto' -and "$hit" -notmatch "hit tls-$Profile-")) {
        throw "Wrong provider for $Profile. $hit"
    }
    Write-Output "$Profile $hit"
}

$fallback = Build-Profile auto bench.tn generic.exe @('-O2', '--target-cpu=x86-64')
if ($fallback -notmatch 'hit tls-portable-') { throw "Generic target selected $fallback" }
Write-Output "generic $fallback"

foreach ($mode in 'gc','owned') {
    $flags = @()
    if ($mode -eq 'owned') { $flags += '--no-gc' }
    foreach ($opt in '-O0','-O2') {
        foreach ($profile in 'portable','asm') {
            Build-Profile $profile providers.tn providers.exe ($flags + $opt)
            & .\provide.ps1
            Write-Output "passed $opt $mode $profile"
        }
    }
    foreach ($profile in 'auto','portable','asm') {
        Build-Profile $profile bench.tn "$profile.exe" ($flags + '-O2')
    }
    foreach ($profile in 'portable','asm') {
        $samples = & ".\$profile.exe" | ForEach-Object { [long]$_ } | Sort-Object
        if ($LASTEXITCODE -or $samples.Count -ne 9) { throw 'Incomplete benchmark' }
        Write-Output "bench $mode $profile $($samples[4])"
    }
}
