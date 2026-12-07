@echo off
chcp 65001 >nul
cd /d "%~dp0"
echo Prueba corta del giroscopio: solo el giro sobre la mesa (2 movimientos, 1 minuto) - Cloakpad
echo Cierra Cloakpad antes de empezar.
echo.
if exist "target\release\cloakpad-cli.exe" (
  "target\release\cloakpad-cli.exe" gyro-test --pasos 2 %*
) else if exist "target\debug\cloakpad-cli.exe" (
  "target\debug\cloakpad-cli.exe" gyro-test --pasos 2 %*
) else (
  cargo run -q -p cloakpad-cli -- gyro-test --pasos 2 %*
)
echo.
echo Los resultados quedan en la carpeta logs\ (envia el .txt y el .csv mas recientes).
pause
