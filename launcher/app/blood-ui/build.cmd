@echo off
rem Builds LNX-xsp-blood.exe beside this file. Give it the path of blood.exe (0.0.28), or have
rem blood in PATH. Visual Studio's C++ build tools are needed for the few lines of C; run this
rem from their command prompt.
setlocal
set "BLOOD=%~1"
if not defined BLOOD set "BLOOD=blood"
call "%~dp0sync.cmd" || exit /b 1
cd /d "%~dp0"
"%BLOOD%" build launcher_ui.main -o LNX-xsp-blood.exe
