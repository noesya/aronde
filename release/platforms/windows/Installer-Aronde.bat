@echo off
rem SPDX-FileCopyrightText: 2026 noesya
rem SPDX-License-Identifier: EUPL-1.2
rem
rem Aronde - installation (double-click), without administrator rights.
rem Copies aronde.exe and its icon into %LOCALAPPDATA%\Programs\Aronde,
rem creates the Start menu and Desktop shortcuts, adds the folder to
rem the user's PATH (command line). Nothing is written anywhere else.

chcp 65001 >nul
setlocal
set "FOLDER=%LOCALAPPDATA%\Programs\Aronde"
if not exist "%FOLDER%" mkdir "%FOLDER%"
copy /Y "%~dp0aronde.exe" "%FOLDER%\aronde.exe" >nul
if errorlevel 1 (
  echo La copie a échoué : Aronde est peut-être ouvert. Fermez-le et recommencez.
  pause
  exit /b 1
)
copy /Y "%~dp0aronde.ico" "%FOLDER%\aronde.ico" >nul

powershell -NoProfile -Command ^
  "$exe = Join-Path $env:LOCALAPPDATA 'Programs\Aronde\aronde.exe';" ^
  "$ico = Join-Path $env:LOCALAPPDATA 'Programs\Aronde\aronde.ico';" ^
  "$shell = New-Object -ComObject WScript.Shell;" ^
  "foreach ($dir in @([Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('Desktop'))) {" ^
  "  $link = $shell.CreateShortcut((Join-Path $dir 'Aronde.lnk'));" ^
  "  $link.TargetPath = $exe; $link.IconLocation = $ico; $link.WorkingDirectory = $env:USERPROFILE;" ^
  "  $link.Description = 'Des outils d''IA souverains, métier par métier'; $link.Save() };" ^
  "$d = Split-Path $exe; $p = [Environment]::GetEnvironmentVariable('Path','User'); if ($null -eq $p) { $p = '' };" ^
  "if ($p -notlike ('*' + $d + '*')) { [Environment]::SetEnvironmentVariable('Path', ($p.TrimEnd(';') + ';' + $d), 'User') }"

echo.
echo   Aronde est installé. Vous le trouverez dans le menu Démarrer et sur le Bureau.
echo.
start "" "%FOLDER%\aronde.exe"
pause
