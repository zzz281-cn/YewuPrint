@echo off
start "" /wait "%~dp0YewuPrint-Setup.exe" uninstall
exit /b %errorlevel%
