@echo off
start "" /wait "%~dp0YewuPrint-Setup.exe" update
exit /b %errorlevel%
