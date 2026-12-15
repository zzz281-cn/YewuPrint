@echo off
start "" /wait "%~dp0YewuPrint-Setup.exe" check
exit /b %errorlevel%
