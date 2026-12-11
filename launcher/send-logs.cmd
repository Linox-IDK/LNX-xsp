@echo off
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0bin\send-logs.ps1"
pause
