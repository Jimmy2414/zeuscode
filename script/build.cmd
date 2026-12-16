@echo off
rem ZeusCode build: runs cargo inside the MSVC developer environment (never from Git Bash).
setlocal
set "PATH=C:\Program Files (x86)\Microsoft Visual Studio\Installer;%PATH%"
set "VCVARS=C:\Program Files\Microsoft Visual Studio\18\Community\VC\Auxiliary\Build\vcvars64.bat"
if not exist "%VCVARS%" set "VCVARS=C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat"
if not exist "%VCVARS%" (
  echo No encontre vcvars64.bat: instala "Desarrollo para el escritorio con C++" en Visual Studio.
  exit /b 1
)
call "%VCVARS%" >nul || exit /b 1
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
set "CARGO_TARGET_DIR=%~dp0..\target"
cargo %*
