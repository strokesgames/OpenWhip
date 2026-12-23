@echo off
rem Builds OpenWhip.exe into the folder above. Quit OpenWhip from the tray first.
setlocal
cd /d "%~dp0"
if exist D:\Rust\cargo\bin\cargo.exe (
  set "RUSTUP_HOME=D:\Rust\rustup"
  set "CARGO_HOME=D:\Rust\cargo"
  set "PATH=D:\Rust\cargo\bin;%PATH%"
)
cargo test --lib || exit /b 1
cargo build --release || exit /b 1
copy /y target\release\openwhip.exe ..\OpenWhip.exe
