@echo off
rem For crashes: starts with every default switch off, and ignores bin\extra-env.txt.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0bin\launch.ps1" -Safe %*
pause
