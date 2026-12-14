@echo off
echo "%~dp0"| "%SystemRoot%\System32\find.exe" /i ".zip\" >nul && goto lnx_in_zip
if not exist "%~dp0bin\launch.ps1" goto lnx_in_zip
rem Asks for administrator rights, then makes the NVIDIA profile. Add -Remove to undo.
net session >nul 2>&1
if errorlevel 1 (
  if "%~1"=="" (powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -Verb RunAs") else (powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -ArgumentList '%*' -Verb RunAs")
  exit /b
)
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0bin\nvidia-profile.ps1" %*
pause
goto :eof
:lnx_in_zip
echo.
echo  This was started from INSIDE the zip, or the zip was not fully extracted.
echo  Right-click the zip, choose Extract All, open the new folder and run it from there.
echo.
pause
exit /b 1
