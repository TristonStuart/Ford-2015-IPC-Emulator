@echo off
setlocal
cd /d "%~dp0"
where cargo >nul 2>nul
if errorlevel 1 (
    echo Install Rust from https://rust-lang.org/tools/install/ and restart this script.
    exit /b 1
)
cargo build --locked --offline --release
if errorlevel 1 exit /b 1
target\release\full_emulator.exe %*
exit /b %errorlevel%
