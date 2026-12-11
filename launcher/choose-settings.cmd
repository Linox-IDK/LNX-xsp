@echo off
rem Asks for Xbox, resolution and ultrawide mod, then starts the game. play.cmd reuses the answers.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0bin\menu.ps1" -Ask %*
pause
