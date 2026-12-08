@echo off
rem Mara server: double-click to start. Closing this window stops the server.
title Mara server
cd /d "%~dp0"
echo Starting the Mara server...
echo   Data folder: %LOCALAPPDATA%\mara-server (if moved on the admin page: see below)
echo   Your browser opens the admin page. Keep this window open while you use Mara:
echo   closing it stops the server.
echo.
"%~dp0mara-server.exe" serve --data "%LOCALAPPDATA%\mara-server" --open
echo.
echo The Mara server stopped (the lines above say why).
pause
