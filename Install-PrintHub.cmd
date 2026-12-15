@echo off
start "" /wait "%~dp0YewuPrint-Setup.exe" install
exit /b %errorlevel%
