@echo off
chcp 65001 >nul
cd /d "%~dp0"
echo Gyroscope test wizard - Cloakpad
echo.
if exist "target\release\cloakpad-cli.exe" (
  "target\release\cloakpad-cli.exe" gyro-test %*
  if errorlevel 2 if not errorlevel 3 where cargo >nul 2>nul && cargo run -q -p cloakpad-cli -- gyro-test %*
) else if exist "target\debug\cloakpad-cli.exe" (
  "target\debug\cloakpad-cli.exe" gyro-test %*
) else (
  cargo run -q -p cloakpad-cli -- gyro-test %*
)
echo.
echo Results are saved in the logs\ folder (send the most recent .txt and .csv if something fails).
pause
