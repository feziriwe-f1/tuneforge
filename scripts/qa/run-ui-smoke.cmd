@echo off
rem TuneForge native UI smoke test wrapper.
rem Passes all arguments through; requires scripts\ui-smoke.ps1 next to ..\qa.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0..\ui-smoke.ps1" %*
exit /b %ERRORLEVEL%
