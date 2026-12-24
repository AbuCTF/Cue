@echo off
rem A mock meeting: a model plays a buyer and speaks, and Cue answers on your screen. Quit Cue first. See checks\meeting.sh.
rem Git Bash is found through git, because "bash" alone can be the one from WSL.
for /f "delims=" %%i in ('git --exec-path') do set "core=%%i"
if not defined core echo Git is not installed, so this cannot start.& pause & exit /b 1
set "bash=%core:/=\%\..\..\..\bin\bash.exe"
cd /d "%~dp0"
start "Mock meeting" "%bash%" checks/meeting.sh --window
