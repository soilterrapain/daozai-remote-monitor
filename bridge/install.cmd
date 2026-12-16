@echo off
chcp 65001 >nul
powershell.exe -STA -NoLogo -NoProfile -ExecutionPolicy Bypass -File "%~dp0files\install.ps1" -Guide
if errorlevel 1 pause
