@echo off
setlocal EnableExtensions
title SalahTime - build exe, portable zip and installer
rem ---- Find the project folder (the one that contains Cargo.toml) ------------
set "ROOT=%~dp0"
if exist "%ROOT%Cargo.toml" goto :root_found
for /d %%D in ("%~dp0*") do if exist "%%~fD\Cargo.toml" set "ROOT=%%~fD\"
:root_found
cd /d "%ROOT%"

echo ============================================================
echo  SalahTime build: exe + portable zip + setup installer
echo ============================================================
echo.

rem ---- 1. Tools -------------------------------------------------------------
if not exist "%ROOT%Cargo.toml" goto :no_project
where cargo >nul 2>nul
if errorlevel 1 goto :no_cargo

set "VERSION="
for /f "tokens=2 delims==" %%V in ('findstr /b /c:"version = " "%ROOT%Cargo.toml"') do if not defined VERSION set "VERSION=%%V"
if defined VERSION set "VERSION=%VERSION: =%"
if defined VERSION set "VERSION=%VERSION:"=%"
if "%VERSION%"=="" set "VERSION=2.1.2"
echo Version: %VERSION%
echo.

set "OUT=%ROOT%artifacts"
set "STAGE=%OUT%\SalahTime-win-x64"
set "PORTABLE=%OUT%\SalahTime-Portable-%VERSION%-x64"
set "PORTABLE_ZIP=%OUT%\SalahTime-Portable-%VERSION%-x64.zip"

rem ---- 2. Build the release exe and stage exe + Audio + notices -------------
echo [1/3] Building the release exe (this can take a few minutes the first time)...
powershell -NoProfile -ExecutionPolicy Bypass -File "%ROOT%scripts\publish.ps1"
if errorlevel 1 goto :build_failed
if not exist "%STAGE%\SalahTime.exe" goto :build_failed
echo       OK: %STAGE%\SalahTime.exe
echo.

rem ---- 3. Portable copy + zip ------------------------------------------------
echo [2/3] Creating the portable version...
if exist "%PORTABLE%" rmdir /s /q "%PORTABLE%"
if exist "%PORTABLE_ZIP%" del /q "%PORTABLE_ZIP%"
xcopy "%STAGE%" "%PORTABLE%\" /e /i /y /q >nul
if errorlevel 1 goto :portable_failed
> "%PORTABLE%\README-PORTABLE.txt" echo SalahTime %VERSION% - portable
>> "%PORTABLE%\README-PORTABLE.txt" echo.
>> "%PORTABLE%\README-PORTABLE.txt" echo Run SalahTime.exe. No installation is needed. Keep the Audio folder next to the exe.
>> "%PORTABLE%\README-PORTABLE.txt" echo Settings are stored in %%LocalAppData%%\SalahTray on this PC.
powershell -NoProfile -Command "Compress-Archive -Path '%PORTABLE%\*' -DestinationPath '%PORTABLE_ZIP%' -Force"
if errorlevel 1 goto :portable_failed
echo       OK: %PORTABLE_ZIP%
echo.

rem ---- 4. Installer (Inno Setup) ---------------------------------------------
echo [3/3] Creating the setup installer...
rem Any Inno Setup version: 6 installs into "Inno Setup 6" under Program Files (x86),
rem 7 installs into "Inno Setup 7" under Program Files. ISCC.exe is in both.
rem Set INNO_SETUP_ISCC to the full path of ISCC.exe to override the search.
set "ISCC="
if defined INNO_SETUP_ISCC if exist "%INNO_SETUP_ISCC%" set "ISCC=%INNO_SETUP_ISCC%"
if not defined ISCC for %%R in ("%ProgramFiles%" "%ProgramFiles(x86)%" "%LocalAppData%\Programs") do for /d %%D in ("%%~fR\Inno Setup*") do if not defined ISCC if exist "%%~fD\ISCC.exe" set "ISCC=%%~fD\ISCC.exe"
if not defined ISCC for /f "delims=" %%I in ('where ISCC.exe 2^>nul') do if not defined ISCC set "ISCC=%%I"
if not defined ISCC goto :no_inno
echo       Using: %ISCC%

"%ISCC%" /Qp "/DAppVersion=%VERSION%" "%ROOT%installer\SalahTime.iss"
if errorlevel 1 goto :installer_failed
if not exist "%OUT%\SalahTime-Setup-%VERSION%-x64.exe" goto :installer_failed
echo       OK: %OUT%\SalahTime-Setup-%VERSION%-x64.exe
echo.

rem ---- 5. Drop the staging folder: only the three deliverables stay ----------
if exist "%STAGE%" rmdir /s /q "%STAGE%"

echo ============================================================
echo  DONE. Files are in: %OUT%
echo    SalahTime-Portable-%VERSION%-x64\         (portable, run SalahTime.exe)
echo    SalahTime-Portable-%VERSION%-x64.zip      (portable, zipped)
echo    SalahTime-Setup-%VERSION%-x64.exe         (installer)
echo ============================================================
start "" "%OUT%"
goto :end

:no_project
echo ERROR: Cargo.toml was not found. Put this file inside the extracted project folder
echo        (the one that contains Cargo.toml, apps and crates) and run it again.
goto :fail

:no_cargo
echo ERROR: Rust (cargo) was not found. Install it from https://rustup.rs and run this file again.
goto :fail

:build_failed
echo ERROR: the build failed. Read the messages above.
goto :fail

:portable_failed
echo ERROR: the portable version could not be created.
goto :fail

:no_inno
if exist "%STAGE%" rmdir /s /q "%STAGE%"
echo.
echo ERROR: Inno Setup was not found, so the setup installer was NOT created.
echo        Install Inno Setup (6 or 7, both work) from https://jrsoftware.org/isdl.php
echo        with the default options, then run this file again.
echo        Checked for ISCC.exe in:
echo          %ProgramFiles%\Inno Setup*
echo          %ProgramFiles(x86)%\Inno Setup*
echo          %LocalAppData%\Programs\Inno Setup*
echo          and on PATH.
echo        If yours is elsewhere, run:  set INNO_SETUP_ISCC=^<full path to ISCC.exe^>
echo        and start this file again from the same window.
echo        The portable folder and the portable zip were created in: %OUT%
goto :fail

:installer_failed
if exist "%STAGE%" rmdir /s /q "%STAGE%"
echo ERROR: the setup installer could not be created. Read the messages above.
goto :fail

:fail
echo.
pause
exit /b 1

:end
echo.
pause
exit /b 0
