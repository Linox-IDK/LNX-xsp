@echo off
echo "%~dp0"| "%SystemRoot%\System32\find.exe" /i ".zip\" >nul && goto lnx_in_zip
if not exist "%~dp0bin\launch.ps1" goto lnx_in_zip
rem Asks for Xbox, resolution and ultrawide mod, then starts the game. play.cmd reuses the answers.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0bin\menu.ps1" -Ask %*
pause
goto :eof
:lnx_in_zip
echo.
echo  This was started from INSIDE the zip, or the zip was not fully extracted.
echo  Right-click the zip, choose Extract All, open the new folder and run it from there.
echo.
pause
exit /b 1
