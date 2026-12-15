@echo off
start "" /wait "%~dp0YewuPrint-Setup.exe" rollback
exit /b %errorlevel%
