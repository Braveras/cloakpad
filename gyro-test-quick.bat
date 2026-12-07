@echo off
chcp 65001 >nul
cd /d "%~dp0"
echo Short gyroscope test: only the on-the-table turn (2 movements, 1 minute) - Cloakpad
echo Close Cloakpad before starting.
echo.
if exist "target\release\cloakpad-cli.exe" (
  "target\release\cloakpad-cli.exe" gyro-test --steps 2 %*
) else if exist "target\debug\cloakpad-cli.exe" (
  "target\debug\cloakpad-cli.exe" gyro-test --steps 2 %*
) else (
  cargo run -q -p cloakpad-cli -- gyro-test --steps 2 %*
)
echo.
echo Results are saved in the logs\ folder (send the most recent .txt and .csv).
pause
