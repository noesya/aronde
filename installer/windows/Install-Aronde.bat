@echo off
rem SPDX-FileCopyrightText: 2026 noesya
rem SPDX-License-Identifier: EUPL-1.2
rem
rem Aronde - install (double-click).
rem Copies aronde.exe into %USERPROFILE%\.local\bin (created if missing)
rem and adds that folder to the user's PATH. Nothing is written
rem anywhere else.

setlocal
set "FOLDER=%USERPROFILE%\.local\bin"
if not exist "%FOLDER%" mkdir "%FOLDER%"
copy /Y "%~dp0aronde.exe" "%FOLDER%\aronde.exe" >nul
if errorlevel 1 (
  echo The copy failed.
  pause
  exit /b 1
)

rem Add the folder to the user's PATH if it is not there yet.
powershell -NoProfile -Command "$d='%FOLDER%'; $p=[Environment]::GetEnvironmentVariable('Path','User'); if($null -eq $p){$p=''}; if($p -notlike ('*'+$d+'*')){[Environment]::SetEnvironmentVariable('Path', ($p.TrimEnd(';')+';'+$d), 'User')}"

echo.
echo   Aronde is installed: %FOLDER%\aronde.exe
echo   Close then reopen your command prompt, then type:
echo       aronde list
echo.
pause
