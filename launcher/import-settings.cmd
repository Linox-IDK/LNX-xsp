@echo off
rem Drag a larp-settings-export.ini onto this file (or put it on the Desktop). Close the game first.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0bin\share.ps1" -Import -File "%~1"
pause
