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
set "work=%TEMP%\tn-i10-%RANDOM%"
set "TN_RUNTIME_CACHE_DIR=%work%\rt"
set "TN_INCR_DIR=%work%\inc"
mkdir "%work%\clean sdk" || goto fail
cd /d "%work%" || goto fail
tar.exe -xf "%~dp0SDK.TAR" -C "clean sdk" || goto fail
copy /y "%~dp0RUNTIME.TN" app.tn >nul || goto fail
"%~dp0TN_SDK.EXE" --help || goto fail
set "tn=%work%\clean sdk\bin\tn.exe"
"%tn%" doctor --json || goto fail
<nul set /p "=ok" >expected.txt
ver >nul
for %%o in (-O0 -O2) do (
  call :mode %%o gc || goto fail
  call :mode %%o owned --no-gc || goto fail
)
copy /y "%~dp0PROVIDE.TN" providers.tn >nul || goto fail
copy /y "%~dp0PROVIDE.PS1" provide.ps1 >nul || goto fail
copy /y "%~dp0BENCH.TN" bench.tn >nul || goto fail
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -File "%~dp0PROFILES.PS1" -Compiler "%tn%" || goto fail
echo TN_I10_PASS
exit /b 0
:mode
echo building %1 %2
"%tn%" build app.tn %1 %3 -o hello.exe || exit /b 1
echo executing hello.exe
hello.exe >build.txt || exit /b 1
fc /b expected.txt build.txt || exit /b 1
echo running %1 %2
"%tn%" run app.tn %1 %3 >run.txt || exit /b 1
fc /b expected.txt run.txt || exit /b 1
echo passed %1 %2
exit /b 0
:fail
echo TN_I10_FAILED %errorlevel%
exit /b 1
