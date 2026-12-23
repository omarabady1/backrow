@echo off
rem Opens two BackRow windows for trying a party on one PC: you, with your own settings, and a
rem friend with separate ones. The friend's downloads go in the second folder, not yours.
cd /d "%~dp0"
start "" backrow-player.exe
set "BACKROW_FOLDER=%LOCALAPPDATA%\BackRow player test friend"
start "" backrow-player.exe --name Friend
