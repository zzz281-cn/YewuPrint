@echo off
setlocal
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -ExecutionPolicy Bypass -File "%~dp0install.ps1" -OpenBrowser
if errorlevel 1 (
  echo Install failed. Check the message above.
  pause
  exit /b 1
)
exit /b 0
