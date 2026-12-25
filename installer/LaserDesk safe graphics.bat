@echo off
rem Starts LaserDesk without the graphics card (software drawing).
set ICED_BACKEND=tiny-skia
start "" "%~dp0LaserDesk.exe" %*
