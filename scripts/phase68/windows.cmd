@echo off
setlocal EnableExtensions
set "PATH=%SystemRoot%\System32;%SystemRoot%"
set "TN_TOOLCHAIN="
set "TN_LLVM_MINGW="
set "TN_DAEMON=0"
set "INCLUDE="
set "LIB="
set "LIBPATH="
set "VSINSTALLDIR="
for %%t in (cl link msbuild clang zig cargo python git minisign ssh-keygen) do (
  where %%t.exe >nul 2>&1 && goto fail
)
if exist "%ProgramFiles%\Microsoft Visual Studio" goto fail
if exist "%ProgramFiles(x86)%\Microsoft Visual Studio" goto fail
if exist "%ProgramFiles(x86)%\Windows Kits\10\Include" goto fail
if exist "%ProgramData%\Microsoft\VisualStudio\Packages\_Instances" goto fail
echo No host developer tools found
set "work=%TEMP%\tn68-%RANDOM%"
if exist "%work%" goto fail
mkdir "%work%" || goto fail
cd /d "%work%" || goto fail
set "TN_RUNTIME_CACHE_DIR=%work%\rt"
set "TN_INCR_DIR=%work%\inc"
set "manager=%~dp0tn-sdk-0.0.2-windows-x64.exe"
set "prefix=%work%\managed sdk"
"%manager%" install --offline "%~d0\." --version v0.0.2 --prefix "%prefix%" || goto fail
reg query HKCU\Environment /v Path | findstr /i /l /c:"%prefix%\sdk\bin" >nul || goto fail
set "PATH=%prefix%\sdk\bin;%PATH%"
tn --version >version.txt || goto fail
call :expect version.txt "tn 0.0.2" || goto fail
tn doctor --json || goto fail
tn init hello || goto fail
cd hello || goto fail
tn check || goto fail
tn run >out.txt || goto fail
call :expect out.txt "Hello, TypedNative" || goto fail
tn test || goto fail
tn build -O2 || goto fail
for %%o in (-O0 -O2) do (
  call :mode %%o gc || goto fail
  call :mode %%o owned --no-gc || goto fail
)
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "if ((Get-Content runtime-hits.txt | Sort-Object -Unique).Count -ne 4) { exit 1 }" || goto fail
cd .. || goto fail
"%manager%" uninstall --prefix "%prefix%" || goto fail
if exist "%prefix%" goto fail
reg query HKCU\Environment /v Path | findstr /i /l /c:"%prefix%\sdk\bin" >nul && goto fail
echo TN_68_OK
exit /b 0
:expect
rem Rust writes LF even on Windows. Compare exactly one line with either line ending.
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "$s=[IO.File]::ReadAllText('%~1'); if (($s -creplace '\r?\n\z','') -cne '%~2') { Write-Output $s; exit 1 }"
exit /b %errorlevel%
:mode
setlocal
set "TN_NATIVE_LOG=1"
set "TN_INCR_DIR=%work%\check-%1-%2"
tn build %1 %3 -o sample.exe 2>native.log || (type native.log & exit /b 1)
findstr /b /c:"native-pack hit object-" native.log >>runtime-hits.txt || exit /b 1
endlocal
sample.exe >build.txt || exit /b 1
fc /b out.txt build.txt || exit /b 1
tn run %1 %3 >run.txt || exit /b 1
fc /b out.txt run.txt || exit /b 1
echo passed %1 %2
exit /b 0
:fail
echo TN_68_FAILED %errorlevel%
exit /b 1
