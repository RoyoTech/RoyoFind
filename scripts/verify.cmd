@echo off
setlocal
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
cargo %*
exit /b %ERRORLEVEL%
