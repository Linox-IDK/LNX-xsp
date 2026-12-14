@echo off
echo "%~dp0"| "%SystemRoot%\System32\find.exe" /i ".zip\" >nul && goto lnx_in_zip
if not exist "%~dp0bin\launch.ps1" goto lnx_in_zip
rem Same as play.cmd. choose-settings.cmd changes the choices.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0bin\menu.ps1" -Quick %*
pause
goto :eof
:lnx_in_zip
echo.
echo  This was started from INSIDE the zip, or the zip was not fully extracted.
echo  Right-click the zip, choose Extract All, open the new folder and run it from there.
echo.
pause
exit /b 1
