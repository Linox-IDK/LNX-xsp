@echo off
rem Same as play.cmd. choose-settings.cmd changes the choices.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0bin\menu.ps1" -Quick %*
pause
