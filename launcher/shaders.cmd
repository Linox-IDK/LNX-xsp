@echo off
rem Will the next launch compile shaders? While the game runs: how many are left and how long.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0bin\shaders.ps1"
pause
