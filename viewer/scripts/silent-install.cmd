@echo off
setlocal EnableExtensions
chcp 65001 >nul

set "SCRIPT_DIR=%~dp0"
set "INSTALLER=%~1"

if not defined INSTALLER (
  for /f "delims=" %%F in ('dir /b /a-d /o-d "%SCRIPT_DIR%TailRemote Desktop_*_x64-setup.exe" 2^>nul') do (
    if not defined INSTALLER set "INSTALLER=%SCRIPT_DIR%%%F"
  )
)

if not defined INSTALLER (
  for /f "delims=" %%F in ('dir /b /a-d /o-d "%SCRIPT_DIR%..\src-tauri\target\release\bundle\nsis\TailRemote Desktop_*_x64-setup.exe" 2^>nul') do (
    if not defined INSTALLER set "INSTALLER=%SCRIPT_DIR%..\src-tauri\target\release\bundle\nsis\%%F"
  )
)

if not defined INSTALLER (
  echo [TailRemote Desktop] Installer file ^(TailRemote Desktop_*_x64-setup.exe^) not found.
  echo Place this script in the same folder as the setup .exe, or drag and drop the .exe onto this file.
  pause
  exit /b 1
)

echo [TailRemote Desktop] Starting silent install:
echo   "%INSTALLER%" /S
echo (Remote session may disconnect for 5-10 seconds while TailRemote Remote Unlock Service restarts.)

powershell -NoProfile -ExecutionPolicy Bypass -Command "Start-Process -FilePath '%INSTALLER%' -ArgumentList '/S' -Verb RunAs"
exit /b %ERRORLEVEL%
