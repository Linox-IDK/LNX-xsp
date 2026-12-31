@echo off
rem Copies the launcher's Blood logic into logic\, as a package this window can use.
rem ..\blood builds a DLL and has its own exports, so it cannot be a member here itself.
setlocal
set "HERE=%~dp0"
if exist "%HERE%logic" rmdir /s /q "%HERE%logic"
mkdir "%HERE%logic" || exit /b 1
for %%f in ("%HERE%..\blood\*.blood") do if /i not "%%~nxf"=="export.blood" if /i not "%%~nxf"=="main.blood" if /i not "%%~nxf"=="package.blood" copy /y "%%f" "%HERE%logic\" >nul || exit /b 1
> "%HERE%logic\package.blood" echo Package { name: "launcher", version: "0.1.0" }
rem The icon of the program itself: a package takes only files of its own.
copy /y "%HERE%..\icons\icon.ico" "%HERE%app\icon.ico" >nul || exit /b 1
