@echo off
chcp 65001 >nul
cd /d "%~dp0"
echo Asistente de prueba del giroscopio - Cloakpad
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
echo Los resultados quedan en la carpeta logs\ (envia el .txt y el .csv mas recientes si algo falla).
pause
