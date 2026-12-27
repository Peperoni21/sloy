@echo off
setlocal
if not defined LOCALAPPDATA exit /b 1
set "SMOOTH_HOME=%LOCALAPPDATA%\Smooth-Liquid-Test"
if not exist "%SMOOTH_HOME%\" mkdir "%SMOOTH_HOME%"
if not exist "%SMOOTH_HOME%\" goto fail
if not exist "%~dp0app\smooth.exe" goto fail
if not exist "%~dp0app\WebView2Loader.dll" goto fail
if not exist "%SMOOTH_HOME%\config.toml" (
    copy /b "%~dp0app\test-profile.toml" "%SMOOTH_HOME%\config.toml" >nul
    if errorlevel 1 goto fail
)
start "" /d "%~dp0app" "%~dp0app\smooth.exe" --try
exit /b %errorlevel%
:fail
echo Extract the entire ZIP and check access to the profile directory.
pause
exit /b 1
