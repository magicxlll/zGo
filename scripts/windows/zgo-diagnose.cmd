@echo off
title zGo - Diagnostic & Cleanup Probe
echo ========================================================================
echo   zGo Windows Diagnostic ^& Cleanup Probe
echo ========================================================================
echo.
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0zgo-diagnose.ps1" %*
echo.
echo Neu can ho tro, hay gui noi dung file:
echo   %USERPROFILE%\Desktop\zgo-diag-report.txt
echo.
pause
