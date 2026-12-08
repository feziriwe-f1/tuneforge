@echo off
setlocal
rem Repeatable acceptance run for the final TuneForge build.
rem Usage: scripts\qa\run-final-smoke.cmd [artifact-dir]
rem Defaults to target\ui-smoke\final. Requires target\release\tuneforge.exe.
rem Flags are strict on purpose: accent pixels and real Settings buttons are
rem hard requirements, and --config-dir isolation is verified before any click.

set "ROOT=%~dp0..\.."
set "EXE=%ROOT%\target\release\tuneforge.exe"
if not exist "%EXE%" (
  echo ERROR: %EXE% not found. Build it first: cargo build --release
  exit /b 2
)

set "OUT=%~1"
if "%OUT%"=="" set "OUT=%ROOT%\target\ui-smoke\final"

echo TuneForge final UI smoke
echo   exe: %EXE%
echo   out: %OUT%

powershell -NoProfile -ExecutionPolicy Bypass -File "%ROOT%\scripts\ui-smoke.ps1" ^
  -Exe "%EXE%" ^
  -OutDir "%OUT%" ^
  -Sizes 1200x820,1040x700 ^
  -ThemeCycle Alloy,Pulse,Ember,Atelier,Aurora,Classic,Alloy ^
  -StrictThemePixels ^
  -RequireThemeButtons
exit /b %ERRORLEVEL%
