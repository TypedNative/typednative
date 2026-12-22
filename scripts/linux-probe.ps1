<#
.SYNOPSIS
  Run the TypedNative compiler and its corpus on a real Linux kernel (WSL2), with the smallest footprint.

.DESCRIPTION
  One-time, manual, needs an administrator (the script never does it):
      wsl --install --no-distribution        (reboot if Windows asks)
  Everything else is automated and idempotent:
    1. imports a minimal Ubuntu base rootfs (~30 MB download) as the WSL distro "tn-linux"
       under %LOCALAPPDATA%\tn-linux (nothing else of the distro is installed besides clang);
    2. cross-builds `tn` for x86_64-unknown-linux-gnu ON WINDOWS with zig (no Rust inside Linux);
    3. copies tn and tests/ to the ext4 filesystem of the distro (never /mnt/c: drvfs/9p has
       different link and rename semantics and would invalidate confinement tests);
    4. runs a smoke program and `tn test tests` there.

  Memory: the WSL2 VM is capped by %USERPROFILE%\.wslconfig. This script only ADDS the keys
  below when the file has no [wsl2] section; an existing file is never rewritten.
      memory=2GB, processors=4, vmIdleTimeout=60000 (the VM shuts down 60 s after idle;
      Windows 11 only), autoMemoryReclaim=gradual

.PARAMETER Corpus     'tests' (default), or any path under the repo to pass to `tn test`.
.PARAMETER SkipBuild  Reuse the last cross-built binary.
.PARAMETER Shell      Open an interactive shell in the distro after the run.
.PARAMETER Zig        Skip apt and use zig (downloaded by Windows) as the distro's clang; automatic when the distro has no network.
.PARAMETER RuntimeTests  Also cross-build and run the runtime-c POSIX layer tests (os_files, process_env) in the distro.
.PARAMETER Confinement  Also cross-build and run the std.fs confinement suite (crates/driver/tests/os_confinement.rs) in the distro.
.PARAMETER Reset    Unregister the distro and delete its disk (asks nothing, then exits).
.PARAMETER Jobs       Parallel test jobs inside Linux (TN_TEST_JOBS), default 4.
.PARAMETER OnlyTests  With -Confinement, run only these driver test binaries instead of the default list.
#>
param(
    [string]$Corpus = "tests",
    [switch]$SkipBuild,
    [switch]$Shell,
    [switch]$Reset,
    [switch]$Zig,
    [switch]$RuntimeTests,
    [switch]$Confinement,
    [string[]]$OnlyTests = @(),
    [int]$Jobs = 4
)

$ErrorActionPreference = "Stop"
$Distro = "tn-linux"
$Triple = "x86_64-unknown-linux-gnu"
# No glibc-version suffix (".2.28"): with it cargo-zigbuild generates a .bat wrapper that was not found here.
$ZigTarget = $Triple
$Repo = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$DistroDir = Join-Path $env:LOCALAPPDATA "tn-linux"
$TargetDir = Join-Path $env:TEMP "tn-linux-target"

function Fail($msg) { Write-Host "error: $msg" -ForegroundColor Red; exit 2 }
function Step($msg) { Write-Host "==> $msg" -ForegroundColor Cyan }

# wsl.exe prints UTF-16; decode its listing without mangling.
function Get-WslDistros {
    $old = [Console]::OutputEncoding
    [Console]::OutputEncoding = [System.Text.Encoding]::Unicode
    try { $out = & wsl.exe -l -q 2>$null } finally { [Console]::OutputEncoding = $old }
    if ($LASTEXITCODE -ne 0) { return @() }
    return @($out | ForEach-Object { $_.Trim() } | Where-Object { $_ })
}

# C:\a\b -> /mnt/c/a/b (wslpath loses the backslashes when called through wsl.exe from PowerShell).
function ConvertTo-WslPath([string]$p) {
    $f = $p -replace '\\', '/'
    return "/mnt/" + $f.Substring(0, 1).ToLower() + $f.Substring(2)
}

function Invoke-Linux([string]$cmd) {
    # stderr of a native command must not become a terminating error under $ErrorActionPreference = Stop.
    $prev = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    if ($cmd.Contains("`n")) {
        # Multi-line scripts go through a file: wsl.exe does not pass newlines in arguments reliably.
        $file = Join-Path $env:TEMP "tn-linux-script.sh"
        [IO.File]::WriteAllText($file, $cmd.Replace("`r`n", "`n"))
        $p = $file -replace '\\', '/'
        $cmd = "bash /mnt/" + $p.Substring(0, 1).ToLower() + $p.Substring(2)
    }
    try { & wsl.exe -d $Distro -u root -- bash -lc $cmd 2>&1 | ForEach-Object { "$_" } | Write-Host }
    finally { $ErrorActionPreference = $prev }
    return $LASTEXITCODE
}

# --- 0. WSL present? (the only manual step) ---------------------------------------------
if (-not (Get-Command wsl.exe -ErrorAction SilentlyContinue)) { Fail "wsl.exe not found. Run once, as administrator: wsl --install --no-distribution" }
& wsl.exe --status *> $null
if ($LASTEXITCODE -ne 0) {
    Fail "WSL is not enabled. Run once, as administrator: wsl --install --no-distribution (reboot if asked), then rerun this script."
}

if ($Reset) {
    if ((Get-WslDistros) -contains $Distro) { & wsl.exe --unregister $Distro | Out-Null }
    if (Test-Path $DistroDir) { Remove-Item -Recurse -Force $DistroDir }
    Write-Host "distro '$Distro' removed"
    exit 0
}

# --- 1. memory cap (only if the user has no WSL2 configuration) -------------------------
$cfg = Join-Path $env:USERPROFILE ".wslconfig"
if (-not (Test-Path $cfg)) {
    Step "writing $cfg (memory cap)"
    Set-Content -Path $cfg -Encoding ASCII -Value "[wsl2]`r`nmemory=2GB`r`nprocessors=4`r`nvmIdleTimeout=60000`r`n`r`n[experimental]`r`nautoMemoryReclaim=gradual"
    & wsl.exe --shutdown
} elseif (-not (Select-String -Path $cfg -Pattern "^\s*memory\s*=" -Quiet)) {
    Write-Host "note: $cfg has no memory= limit; WSL2 may use up to half of the RAM. Not modified." -ForegroundColor Yellow
}

# --- 2. the distro ----------------------------------------------------------------------
if ((Get-WslDistros) -notcontains $Distro) {
    Step "importing a minimal Ubuntu base as '$Distro'"
    $index = "https://cdimage.ubuntu.com/ubuntu-base/releases/noble/release/"
    $page = Invoke-WebRequest -UseBasicParsing -Uri $index
    $names = [regex]::Matches($page.Content, 'ubuntu-base-24\.04(?:\.\d+)?-base-amd64\.tar\.gz') | ForEach-Object { $_.Value } | Sort-Object -Unique
    if (-not $names) { Fail "no ubuntu-base rootfs listed at $index" }
    $name = $names | Select-Object -Last 1
    $tar = Join-Path $env:TEMP $name
    if (-not (Test-Path $tar)) { Invoke-WebRequest -UseBasicParsing -Uri ($index + $name) -OutFile $tar }
    New-Item -ItemType Directory -Force -Path $DistroDir | Out-Null
    & wsl.exe --import $Distro $DistroDir $tar --version 2
    if ($LASTEXITCODE -ne 0) { Fail "wsl --import failed" }
}

# A `clang` for the distro. With network: apt. Without (a firewall can block the VM's adapter while
# Windows is fine): the Linux build of zig, downloaded by Windows, behind a `clang` shim that calls
# `zig cc` (zig bundles the glibc headers and the clang frontend; `tn` only ever runs `clang`).
function Install-ZigClang {
    if (-not (Get-Command zig -ErrorAction SilentlyContinue)) { Fail "zig not found in PATH (needed for the no-network fallback)" }
    $ver = (& zig version).Trim()
    $dir = Join-Path $env:TEMP "tn-zig-linux-$ver"
    if (-not (Test-Path (Join-Path $dir "zig"))) {
        Step "downloading zig $ver for Linux (via Windows)"
        $tarball = Join-Path $env:TEMP "zig-linux-$ver.tar.xz"
        $ok = $false
        foreach ($name in @("zig-x86_64-linux-$ver.tar.xz", "zig-linux-x86_64-$ver.tar.xz")) {
            try { Invoke-WebRequest -UseBasicParsing -Uri "https://ziglang.org/download/$ver/$name" -OutFile $tarball; $ok = $true; break } catch { }
        }
        if (-not $ok) { Fail "could not download the Linux zig $ver from ziglang.org" }
        $stage = Join-Path $env:TEMP "tn-zig-extract"
        if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
        New-Item -ItemType Directory -Force -Path $stage | Out-Null
        & tar.exe -xf $tarball -C $stage
        if ($LASTEXITCODE -ne 0) { Fail "could not extract the zig archive" }
        $inner = Get-ChildItem $stage -Directory | Select-Object -First 1
        if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
        Move-Item $inner.FullName $dir
    }
    Step "installing zig and the clang shim in the distro"
    $winDir = ConvertTo-WslPath $dir
    $install = @"
set -e
rm -rf /opt/zig; mkdir -p /opt; cp -r '$winDir' /opt/zig; chmod +x /opt/zig/zig
printf '%s\n' '#!/bin/sh' 'export ZIG_GLOBAL_CACHE_DIR=/root/.cache/zig' 'exec /opt/zig/zig cc -fno-sanitize=undefined "`$@"' > /usr/local/bin/clang
chmod +x /usr/local/bin/clang
/usr/local/bin/clang --version | head -1
"@
    if ((Invoke-Linux ($install.Replace("`r`n", "`n"))) -ne 0) { Fail "could not install the zig clang shim" }
}

$probe = Invoke-Linux 'command -v clang >/dev/null'
if ($probe -ne 0) {
    $net = if ($Zig) { 1 } else { Invoke-Linux 'timeout 6 bash -c "exec 3<>/dev/tcp/1.1.1.1/443"' }
    if ($net -eq 0) {
        Step "installing clang in the distro (the only package besides the base)"
        $rc = Invoke-Linux 'export DEBIAN_FRONTEND=noninteractive; apt-get update -qq && apt-get install -y -qq --no-install-recommends clang ca-certificates && rm -rf /var/lib/apt/lists/*'
        if ($rc -ne 0) { Fail "could not install clang in the distro" }
    } else {
        Write-Host "no outbound network in the distro: using the zig fallback" -ForegroundColor Yellow
        Install-ZigClang
    }
}

# --- 3. cross-build tn on Windows with zig ----------------------------------------------
$exe = Join-Path $TargetDir "$Triple\debug\tn"
if (-not $SkipBuild) {
    # rustup and cargo print progress on stderr; success is decided by exit codes below, not by stderr.
    $ErrorActionPreference = "Continue"
    if (-not (Get-Command zig -ErrorAction SilentlyContinue)) { Fail "zig not found in PATH (needed to link the Linux binary)" }
    Step "cross-building tn for $ZigTarget"
    & rustup target add $Triple
    if ($LASTEXITCODE -ne 0) { Fail "rustup target add failed" }
    if (-not (Get-Command cargo-zigbuild -ErrorAction SilentlyContinue)) {
        Step "installing cargo-zigbuild"
        & cargo install cargo-zigbuild --locked
        if ($LASTEXITCODE -ne 0) { Fail "cargo install cargo-zigbuild failed" }
    }
    $env:CARGO_TARGET_DIR = $TargetDir
    Push-Location $Repo
    try { & cargo zigbuild -p driver --target $ZigTarget } finally { Pop-Location }
    if ($LASTEXITCODE -ne 0) { Fail "cross build failed" }
}
if (-not (Test-Path $exe)) { Fail "binary not found: $exe (run without -SkipBuild)" }

# --- 4. stage on ext4 and run -----------------------------------------------------------
Step "copying tn and $Corpus to the distro (ext4)"
$winExe = ConvertTo-WslPath $exe
$winCorpus = ConvertTo-WslPath (Join-Path $Repo $Corpus)
$stage = "set -e; rm -rf /root/work; mkdir -p /root/work /root/bin; cp '$winExe' /root/bin/tn; chmod +x /root/bin/tn; cp -r '$winCorpus' /root/work/"
if ((Invoke-Linux $stage) -ne 0) { Fail "staging failed" }

Step "smoke: uname, version, hello"
$smoke = @'
set -e
uname -srm
cd /root/work
cat > hello.tn <<'EOF'
function main(): void { println("hello from linux"); }
EOF
/root/bin/tn run hello.tn
'@
if ((Invoke-Linux $smoke) -ne 0) { Fail "smoke program failed on Linux" }

Step "tn test $Corpus (TN_TEST_JOBS=$Jobs)"
$leaf = Split-Path $Corpus -Leaf
$rc = Invoke-Linux "cd /root/work && TN_TEST_JOBS=$Jobs /root/bin/tn test $leaf"
Write-Host "exit code of tn test on Linux: $rc"

# --- 5. the runtime's POSIX layer, executed (Phase 51 I6 evidence) --------------------------
# The integration tests of crates/runtime-c are cross-built for Linux on Windows and run in the distro:
# `os_files` (openat/O_NOFOLLOW/pread/pwrite, link refusal, errno kinds) and `process_env`. They call
# `clang` (the zig shim) and write under ../target relative to the working directory.
if ($RuntimeTests) {
    Step "cross-building the runtime-c POSIX tests"
    $ErrorActionPreference = "Continue"
    $env:CARGO_TARGET_DIR = $TargetDir
    Push-Location $Repo
    try { $json = & cargo zigbuild -p runtime-c --tests --target $ZigTarget --message-format=json 2>$null } finally { Pop-Location }
    if ($LASTEXITCODE -ne 0) { Fail "cross build of the runtime tests failed" }
    $wanted = @("os_files", "os_links", "os_pipe", "os_signal", "os_watch", "os_reopen", "process_env", "os_process", "net", "net_failures", "net_udp", "net_split", "net_dns", "net_policy", "tz", "unicode")
    $exes = @{}
    foreach ($line in $json) {
        if ($line -notmatch '^\{') { continue }
        $m = $line | ConvertFrom-Json
        if ($m.reason -eq "compiler-artifact" -and $m.executable -and $wanted -contains $m.target.name) {
            $exes[$m.target.name] = $m.executable
        }
    }
    foreach ($name in $wanted) {
        if (-not $exes.ContainsKey($name)) { Fail "test binary '$name' was not produced" }
        $src = ConvertTo-WslPath $exes[$name]
        $run = "set -e -o pipefail; mkdir -p /root/work/rt /root/bin; cp '$src' /root/bin/rt_$name; chmod +x /root/bin/rt_$name; cd /root/work/rt && TN_TEST_REPO_ROOT=/root/work/rt /root/bin/rt_$name --test-threads=1 2>&1 | tail -25"
        Step "runtime-c POSIX test: $name"
        $trc = Invoke-Linux $run
        if ($trc -ne 0) { Write-Host "runtime test '$name' FAILED on Linux" -ForegroundColor Red; $rc = 1 }
    }
}
# --- 6. the confinement conformance suite on POSIX (Phase 51 I5) ----------------------------
# crates/driver/tests/os_confinement.rs, cross-built for Linux. It drives the public std.fs surface
# through the Linux `tn` staged above (TN_TEST_TN replaces the baked CARGO_BIN_EXE_tn path).
if ($Confinement) {
    # The std.fs confinement suite, the std.process end-to-end test and the exact-environment test: all drive the Linux `tn`.
    $driverTests = @("os_confinement", "os_dir", "os_fs", "os_links", "os_pipe", "os_signal", "os_watch", "os_close_errors", "os_walk", "os_process", "os_env_exact", "scope_path", "public_abi", "net", "net_udp", "net_split", "net_dns", "net_adapters", "net_contracts", "os_fs_tree", "os_fs_atomic", "os_fs_times", "os_fs_lock", "os_fs_hardlink", "os_fs_unix_mode")
    if ($OnlyTests.Count -gt 0) { $driverTests = $OnlyTests }
    Step "cross-building the driver tests ($($driverTests -join ', '))"
    $ErrorActionPreference = "Continue"
    $env:CARGO_TARGET_DIR = $TargetDir
    Push-Location $Repo
    try {
        $testArgs = @()
        foreach ($t in $driverTests) { $testArgs += @("--test", $t) }
        $json = & cargo zigbuild -p driver @testArgs --target $ZigTarget --message-format=json 2>$null
    } finally { Pop-Location }
    if ($LASTEXITCODE -ne 0) { Fail "cross build of the driver tests failed" }
    $suites = @{}
    foreach ($line in $json) {
        if ($line -notmatch '^\{') { continue }
        $m = $line | ConvertFrom-Json
        if ($m.reason -eq "compiler-artifact" -and $m.executable -and $driverTests -contains $m.target.name) { $suites[$m.target.name] = $m.executable }
    }
    foreach ($name in $driverTests) {
        if (-not $suites.ContainsKey($name)) { Fail "the $name test binary was not produced" }
        $src = ConvertTo-WslPath $suites[$name]
        $run = "set -e -o pipefail; mkdir -p /root/work/rt; cp '$src' /root/bin/rt_$name; chmod +x /root/bin/rt_$name; cd /root/work/rt && TN_TEST_TN=/root/bin/tn /root/bin/rt_$name --test-threads=1 --nocapture 2>&1 | tail -40"
        Step "$name on Linux"
        if ((Invoke-Linux $run) -ne 0) { Write-Host "$name FAILED on Linux" -ForegroundColor Red; $rc = 1 }
    }
}
if ($Shell) { & wsl.exe -d $Distro -u root --cd /root/work }
exit $rc
