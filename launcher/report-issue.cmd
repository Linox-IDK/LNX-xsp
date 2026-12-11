@echo off
rem Asks for a detailed description of a problem, gathers the logs by itself, and sends both to the developer after you say yes.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0bin\report-issue.ps1" %*
pause
