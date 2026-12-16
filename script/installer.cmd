@echo off
rem Builds ZeusCode in release and the Windows installer: installer\Output\ZeusCode-Setup-<version>.exe
setlocal
set ROOT=%~dp0..
call "%~dp0build.cmd" build --release -p zeus-app || exit /b 1
for /f "tokens=3 delims= " %%v in ('findstr /b /c:"version = " "%ROOT%\Cargo.toml"') do set VER=%%~v
set ISCC=%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe
if not exist "%ISCC%" set ISCC=%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe
if not exist "%ISCC%" ( echo Inno Setup 6 no esta instalado: winget install JRSoftware.InnoSetup & exit /b 1 )
"%ISCC%" /Q /DAppVersion=%VER% "%ROOT%\installer\zeuscode.iss" || exit /b 1
echo Listo: installer\Output\ZeusCode-Setup-%VER%.exe
