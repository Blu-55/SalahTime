@echo off
setlocal EnableExtensions
title SalahTime - check build requirements
rem ---- Find the project folder (the one that contains Cargo.toml) ------------
set "ROOT=%~dp0"
if exist "%ROOT%Cargo.toml" goto :root_found
for /d %%D in ("%~dp0*") do if exist "%%~fD\Cargo.toml" set "ROOT=%%~fD\"
:root_found
cd /d "%ROOT%"

set /a FAILS=0
set /a WARNS=0

echo ============================================================
echo  SalahTime - checking what is needed to build
echo ============================================================
echo  Project folder: %ROOT%
echo.

rem ---- Windows ---------------------------------------------------------------
echo [Windows]
set "BUILD=0"
for /f "usebackq delims=" %%B in (`powershell -NoProfile -Command "(Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').CurrentBuildNumber"`) do set "BUILD=%%B"
if "%BUILD%"=="0" goto :win_unknown
if %BUILD% LSS 22000 goto :win_old
if %BUILD% LSS 26100 goto :win_mid
call :ok "Windows 11 build %BUILD% (taskbar widget supported)"
goto :win_done
:win_unknown
call :warn "Could not read the Windows build number (PowerShell problem?)"
goto :win_done
:win_old
call :warn "Windows build %BUILD% is older than Windows 11. The app builds, but the taskbar widget needs Windows 11 build 26100 or newer."
goto :win_done
:win_mid
call :warn "Windows 11 build %BUILD%. The app builds, but the taskbar widget needs build 26100 (24H2) or newer."
:win_done

where powershell >nul 2>nul
if errorlevel 1 (call :bad "PowerShell not found (build-all.bat needs it)") else (call :ok "PowerShell found")
echo.

rem ---- Rust ------------------------------------------------------------------
echo [Rust]
where cargo >nul 2>nul
if errorlevel 1 goto :no_cargo
echo       (the first run may download the Rust toolchain listed in rust-toolchain.toml)
set "CARGOV="
for /f "delims=" %%V in ('cargo --version 2^>nul') do set "CARGOV=%%V"
if "%CARGOV%"=="" goto :cargo_broken
call :ok "%CARGOV%"
set "HOST="
for /f "tokens=2" %%H in ('rustc -vV 2^>nul ^| findstr /b "host:"') do set "HOST=%%H"
if "%HOST%"=="x86_64-pc-windows-msvc" (call :ok "Rust target: %HOST%") else (call :bad "Rust target is '%HOST%' but x86_64-pc-windows-msvc is needed (rustup default stable-x86_64-pc-windows-msvc)")
goto :rust_done
:no_cargo
call :bad "Rust (cargo) not found. Install it from https://rustup.rs"
goto :rust_done
:cargo_broken
call :bad "cargo is installed but did not run. Run 'rustup update' or reinstall from https://rustup.rs"
:rust_done
echo.

rem ---- C++ build tools and Windows SDK --------------------------------------
echo [Visual Studio Build Tools - needed by the Rust MSVC toolchain]
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
set "VSPATH="
if exist "%VSWHERE%" for /f "usebackq delims=" %%P in (`"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VSPATH=%%P"
if defined VSPATH (call :ok "MSVC C++ tools found: %VSPATH%") else (call :bad "MSVC C++ build tools not found. Install 'Build Tools for Visual Studio' with the 'Desktop development with C++' workload: https://visualstudio.microsoft.com/downloads/")

set "RC="
for /f "usebackq delims=" %%R in (`powershell -NoProfile -Command "$f = Get-ChildItem -Path (Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin\*\x64\rc.exe') -ErrorAction SilentlyContinue; if ($f) { $f[-1].FullName }"`) do set "RC=%%R"
if defined RC (call :ok "Windows SDK resource compiler found: %RC%") else (call :bad "Windows SDK not found (needed to embed the app icon). It is part of the 'Desktop development with C++' workload, or install the Windows 11 SDK.")
echo.

rem ---- Project files ---------------------------------------------------------
echo [Project files]
call :need "Cargo.toml"
call :need "Cargo.lock"
call :need "rust-toolchain.toml"
call :need "scripts\publish.ps1"
call :need "installer\SalahTime.iss"
call :need "assets\Audio\chime.wav"
call :need "assets\salah-time.ico"
if not exist "%ROOT%Cargo.toml" (
    echo.
    echo   HINT: Cargo.toml was not found. Extract the project zip first, then put
    echo         check-requirements.bat and build-all.bat INSIDE the extracted project
    echo         folder - the one that contains Cargo.toml, apps and crates.
)
echo.

rem ---- Optional: installer ---------------------------------------------------
echo [Installer - optional]
set "ISCC="
if exist "%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe" set "ISCC=%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe"
if not defined ISCC if exist "%ProgramFiles%\Inno Setup 6\ISCC.exe" set "ISCC=%ProgramFiles%\Inno Setup 6\ISCC.exe"
if not defined ISCC if exist "%LocalAppData%\Programs\Inno Setup 6\ISCC.exe" set "ISCC=%LocalAppData%\Programs\Inno Setup 6\ISCC.exe"
if not defined ISCC for /f "delims=" %%I in ('where ISCC.exe 2^>nul') do if not defined ISCC set "ISCC=%%I"
if defined ISCC (call :ok "Inno Setup found: %ISCC%") else (call :warn "Inno Setup 6 not found. The exe and portable zip still build, but not the setup installer. Get it at https://jrsoftware.org/isdl.php")
echo.

rem ---- Optional: internet ----------------------------------------------------
echo [Internet - needed on the first build to download Rust packages]
set "NET=0"
for /f "usebackq delims=" %%N in (`powershell -NoProfile -Command "try { [int](Invoke-WebRequest -Uri 'https://index.crates.io/config.json' -UseBasicParsing -TimeoutSec 8).StatusCode } catch { 0 }"`) do set "NET=%%N"
if "%NET%"=="200" (call :ok "crates.io is reachable") else (call :warn "Could not reach crates.io. This is fine only if the packages were already downloaded before (a previous successful build).")
echo.

rem ---- Result ----------------------------------------------------------------
echo ============================================================
if %FAILS% GTR 0 goto :not_ready
if %WARNS% GTR 0 (echo  READY to build, with %WARNS% warning^(s^) above.) else (echo  ALL GOOD. Everything needed is installed.)
echo ============================================================
echo.
choice /c YN /n /m "Run build-all.bat now? (Y/N) "
if errorlevel 2 goto :end
if exist "%ROOT%build-all.bat" (call "%ROOT%build-all.bat") else (call "%~dp0build-all.bat")
goto :end

:not_ready
echo  NOT READY: %FAILS% required item^(s^) missing. Fix the [FAIL] lines above,
echo  then run this file again.
echo ============================================================
echo.
pause
exit /b 1

:end
exit /b 0

rem ---- helpers ---------------------------------------------------------------
:ok
echo   [ OK ]  %~1
exit /b 0

:warn
echo   [WARN]  %~1
set /a WARNS+=1
exit /b 0

:bad
echo   [FAIL]  %~1
set /a FAILS+=1
exit /b 0

:need
if exist "%ROOT%%~1" (call :ok "%~1") else (call :bad "Missing file: %~1")
exit /b 0
