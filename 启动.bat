@echo off
setlocal
cd /d "%~dp0"
set "app=codex-sessions-view.exe"
if exist "%app%" goto launch
set "app=target\release\codex-sessions-view.exe"
where cargo >nul 2>nul
if errorlevel 1 (
    if exist "%app%" goto launch
    echo Install Rust with the MSVC toolchain or download the Windows ZIP from Releases.
    pause
    exit /b 1
)
cargo build --locked --release
if errorlevel 1 (
    pause
    exit /b 1
)
:launch
start "Codex Session Ledger" "%~dp0%app%" %*
endlocal
