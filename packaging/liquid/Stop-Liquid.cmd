@echo off
setlocal
if not defined LOCALAPPDATA exit /b 1
set "SMOOTH_HOME=%LOCALAPPDATA%\Smooth-Liquid-Test"
if not exist "%~dp0app\smooth.exe" exit /b 1
"%~dp0app\smooth.exe" --quit
exit /b %errorlevel%
