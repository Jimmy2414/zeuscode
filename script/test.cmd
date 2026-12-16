@echo off
call "%~dp0build.cmd" test --release --workspace %*
