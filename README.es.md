# Cloakpad

[English](README.md) · **Español**

### Esconde tu mando. Dale a los juegos el que entienden.
**Sin entradas duplicadas. Sin telemetría.** [Vídeo demo de 20 segundos](docs/media/cloakpad-trailer.mp4)

Cloakpad es una aplicación para Windows que hace que tu mando funcione bien en cualquier juego, sin que el
juego lo vea duplicado: **esconde tu mando real y presenta a los juegos uno virtual** (Xbox 360 o DualShock 4)
con tus ajustes aplicados.

<p align="center">
  <img src="docs/img/morfeo.webp" width="46%" alt="El dibujo del mando se transforma de Switch Pro a Xbox y a PlayStation: la carcasa, los sticks, la cruceta, los botones, los hombros y los gatillos se mueven a su sitio">
</p>
<p align="center"><sub>Al activar Cloak, el dibujo pasa de <b>tu mando</b> al <b>mando que verán los juegos</b>: la forma, los sticks, la cruceta, los botones y los gatillos se reordenan con una animación. (Grabación real de la aplicación.)</sub></p>

> **Estado: versión 0.1.0, en desarrollo.** Probada de verdad solo con un mando Switch Pro en Windows 11.
> Mira la [tabla de mandos](#mandos-soportados) antes de esperar que funcione con el tuyo.

## Qué es y para quién

Es para ti si usas un mando que muchos juegos de PC no entienden bien (por ejemplo un Switch Pro) o si ves
el mando **doble** en un juego (aparece el real y uno emulado por Steam u otro programa y los controles se
mezclan). También si quieres ajustar zonas muertas, intercambiar botones o tener ajustes distintos por juego
sin tocar cada juego.

## Cómo funciona, en tres frases

1. Cloakpad **esconde tu mando real** del resto de programas (con HidHide), para que los juegos no puedan verlo.
2. Cloakpad **crea un mando virtual** (con ViGEmBus), un Xbox 360 o un DualShock 4 a tu elección, que es el único
   que los juegos ven.
3. Mientras tanto Cloakpad lee tu mando real y le pasa al virtual lo que haces, aplicando tus ajustes
   (zonas muertas, botones intercambiados…): tú juegas igual que siempre.

## Capturas

<sub>Las capturas están en inglés; la aplicación se ve en tu idioma (8 disponibles).</sub>

<p align="center">
  <img src="docs/img/principal-nintendo.png" width="31%" alt="Pantalla principal con un mando de tipo Nintendo">
  <img src="docs/img/principal-xbox.png" width="31%" alt="Pantalla principal con un mando de tipo Xbox">
  <img src="docs/img/principal-playstation.png" width="31%" alt="Pantalla principal con un mando de tipo PlayStation">
</p>
<p align="center">
  <img src="docs/img/ajustes.png" width="32%" alt="Panel de ajustes">
  <img src="docs/img/giroscopio.png" width="32%" alt="Pestaña de giroscopio con el visor en vivo">
  <img src="docs/img/asistente.png" width="32%" alt="Asistente de primer uso">
</p>

## Requisitos

* **Windows 10 u 11** (64 bits). Es el único sistema para el que se distribuye Cloakpad.
* **[HidHide](https://github.com/nefarius/HidHide/releases/latest)**: oculta el mando real. Gratuito.
* **[ViGEmBus](https://github.com/nefarius/ViGEmBus/releases/latest)**: crea el mando virtual. Gratuito.
* Un mando conectado **por cable USB** o, de forma experimental, **por Bluetooth** (ver «Mandos soportados»). Por Wi-Fi no existe ningún mando de PC: los inalámbricos con dongle (Xbox Wireless Adapter, 8BitDo 2.4G, Steam Controller…) aparecen como un dispositivo USB.
* WebView2 (viene con Windows 11 y con las versiones actuales de Windows 10; el instalador lo descarga si falta).

Al abrirla por primera vez, un asistente te lleva a instalar lo que falte.

### Aviso sobre ViGEmBus

**ViGEmBus está archivado y sin mantenimiento desde noviembre de 2023** (su autor lo retiró). Qué significa:

* Las instalaciones existentes **siguen funcionando** y el driver sigue descargable desde su repositorio.
* No recibirá correcciones. Si una futura versión de Windows lo rompiera, Cloakpad dejaría de poder crear el
  mando virtual hasta que exista un sustituto. No hay plan B incluido hoy.
* Es un driver de kernel firmado por terceros: instálalo solo desde la página oficial enlazada arriba.

## Instalación

No hay todavía una versión publicada: de momento se compila desde el código (ver [CONTRIBUTING.md](CONTRIBUTING.md)).
Cuando exista, el instalador será un `.exe` que se instala **sin permisos de administrador**, solo para tu usuario
(descarga WebView2 si falta), y la versión también se ofrecerá por `winget` y `scoop`. Cada versión publicará un
`SHA256SUMS.txt`; ver [docs/RELEASE.md](docs/RELEASE.md).

Al abrirlo por primera vez, el asistente detecta HidHide y ViGEmBus y ofrece **Instalar por mí** lo que falte
(en [Privacidad](#privacidad) se explica exactamente qué hace).

Mientras el instalador no esté firmado con un certificado de firma de código, Windows SmartScreen puede avisar de un
editor desconocido: comprueba el SHA-256 y elige *Más información → Ejecutar de todas formas*. Tenemos previsto
solicitar la firma gratuita para código abierto (SignPath Foundation); hasta entonces el aviso es lo esperado.

## Mandos soportados

| Mando | Estado | Notas |
|---|---|---|
| Nintendo Switch Pro (USB) | **Verificado** con mando real | Calibración automática del centro de los sticks |
| Nintendo Switch Pro (Bluetooth) | **Verificado** con mando real | Detección, botones, giroscopio, vibración y reconexión automática comprobados con un mando real |
| DualShock 4 (USB) | Experimental, **sin probar con hardware real** | Escrito a partir de documentación del driver de Linux |
| DualSense y DualSense Edge (USB) | Experimental, **sin probar con hardware real** | Igual |
| DualShock 4 y DualSense (Bluetooth) | Experimental, **sin hardware** | Informes 0x11 / 0x31 con CRC32, según `hid-sony` / `hid-playstation`; vibración desactivada |
| Otros mandos HID genéricos | Experimental, **sin probar con hardware real** | Se interpretan por su descriptor HID; cruceta, sticks y botones 1–11 en el orden DirectInput habitual. Probado solo con informes sintéticos |
| Joy-Con, adaptador GameCube, Switch 2, DualShock 3, Steam Controller / Steam Deck | **No soportados** | Protocolo propietario; se ignoran a propósito |
| Mandos Xbox (XInput) | No soportados como entrada | Ya los entienden los juegos; no se detectan |

La tarjeta «Tu mando» indica si el mando está por **USB** o **Bluetooth**. Para diagnosticar un mando (sobre todo por
Bluetooth) ejecuta `cloakpad-cli pad-info --probe` y, si algo falla, envía su salida: lista cada dispositivo de juego
con VID:PID, ruta, conexión y usage page, y muestra qué informes llegan durante 2 s. **Wi-Fi:** ningún mando de PC habla
Wi-Fi directo; los mandos inalámbricos con dongle USB (Xbox Wireless Adapter, 8BitDo 2.4G, Steam Controller) aparecen como
dispositivo USB HID/XInput: los HID los lee el lector genérico y los XInput de Xbox no se soportan como entrada.

Salida virtual: Xbox 360 (la entienden casi todos los juegos) o DualShock 4 (iconos de PlayStation).
Un mando experimental se marca como tal en la propia aplicación. **Si pruebas uno, cuéntanos cómo fue**:
[plantilla «Mando nuevo»](.github/ISSUE_TEMPLATE/mando_nuevo.yml).

Otros sistemas: Linux tiene código portado pero **experimental y sin binarios** (nunca se ha ejecutado contra el
kernel real); macOS **no está soportado**. Detalles en [docs/PLATAFORMAS.md](docs/PLATAFORMAS.md).

## Funciones

* Ocultar el mando real y emular un Xbox 360 o un DualShock 4 virtual.
* Zona muerta, recorte exterior y curva de respuesta por stick; detector de drift; calibración del centro.
* Intercambio rápido A↔B, X↔Y, sticks, gatillos↔hombros, y **remapeo completo** de botones.
* **Turbo** por botón y **capas Shift** (un botón que cambia el mapa de los demás).
* **Giroscopio del Switch Pro** convertido en apuntado con el stick derecho o en ratón, con calibración y visor en vivo.
  *Verificado con un Switch Pro real:* escala dentro del 8 % en giros de 90° hechos a mano y los tres ejes confirmados (el
  acelerómetro fija el marco y la prueba de giro sobre la mesa confirma el giro). Hay un asistente guiado por si
  quieres comprobar el tuyo: cierra Cloakpad y ejecuta `probar-giroscopio.bat` (o `probar-giro-mesa.bat`, versión de
  un minuto). Deja un informe y un CSV en `logs\`, que puedes analizar con `cloakpad-cli gyro-analyze`.
* **Apuntado con giroscopio avanzado**: sensibilidad en unidades reales («vuelta completa del juego = N grados de
  muñeca»), salida al stick derecho o al ratón, activar solo mientras mantienes un botón o desactivar mientras lo
  mantienes, botón de ratchet que pausa el giro, suavizado de ventana corta, aceleración opcional y flick stick (con
  ratón es exacto; con stick es una rampa aproximada), con vista previa en vivo. Por perfil y exportable. *Los ejes y la
  escala están verificados con un Switch Pro real; estas opciones nuevas solo se han probado con movimiento sintético.*
* **Vibración de vuelta al mando**: la vibración que mandan los juegos llega a tu Switch Pro (salida Xbox 360).
* **Batería** del mando en la pantalla principal.
* **Perfiles por juego**: Cloak se activa solo mientras el juego está abierto, con su salida y ajustes propios.
  Para juegos que ya usan el giroscopio nativo de tu mando, un perfil puede decir «usar el mando directamente»
  (Ajustes → Experto): mientras esté abierto, Cloak se pausa.
* Monitor en vivo de entradas, prueba sin juego (Dispositivos de juego de Windows) y **diagnóstico**
  (drivers, programas en conflicto, si el mando real queda realmente oculto).
* **Biblioteca de perfiles de la comunidad** con importación de un clic y sugerencias automáticas al detectar un juego conocido.
* **Instalar por mí**: el asistente instala HidHide y ViGEmBus por ti (con la firma comprobada).
* Exportar e importar la configuración como texto; informes de fallos y de compatibilidad manuales y con vista previa (sin telemetría).
* Iniciar con Windows, bandeja del sistema, instancia única.
* Interfaz en 8 idiomas: es, en, pt-BR, fr, de, it, ja, zh-Hans.
* **Restauración garantizada**: si Cloakpad se cierra mal, la próxima vez devuelve la visibilidad a tu mando.

### Biblioteca de perfiles

Cloakpad incluye una biblioteca de perfiles de la comunidad (`profiles/*.json`, dentro de la app, sin red). Abre
Ajustes → Perfiles → Biblioteca para añadir uno con un clic; Cloakpad también puede sugerirte un perfil cuando
detecta un juego conocido en marcha. Con **Compartir** exportas cualquiera de tus perfiles y lo propones con un
pull request. Las entradas se marcan «Sin probar» salvo que alguien las haya jugado de verdad:
mira [profiles/README.md](profiles/README.md).

## Privacidad

* **Sin telemetría, sin cuentas, sin actualizaciones automáticas.** Cloakpad nunca envía nada por sí mismo.
* **La única conexión de red que hace Cloakpad ocurre si, y solo si, pulsas «Instalar por mí»** en el asistente:
  pide a la API de GitHub la última versión del repositorio oficial de HidHide / ViGEmBus (`nefarius/HidHide`,
  `nefarius/ViGEmBus`), descarga ese instalador de GitHub, comprueba que lleva una firma digital válida de «Nefarius
  Software Solutions e.U.» (y su SHA-256 cuando GitHub lo publica) y solo entonces lo ejecuta, pidiendo permiso de
  administrador a Windows. Si la firma no es válida, no se ejecuta nada. Usa el `curl.exe` de Windows con una lista
  cerrada de direcciones, límites de tamaño y de tiempo y una carpeta temporal que se borra al terminar. El botón
  «Descargar» solo abre la página en tu navegador.
* **Registro local, nunca se sube.** Cloakpad guarda un registro de eventos pequeño (máx. 5 ficheros de ~512 KB) en
  `%APPDATA%\cloakpad\logs`: arranque, mando conectado/desconectado (modelo, VID:PID, USB/Bluetooth), Cloak on/off,
  estado de los drivers y errores. Nunca anota pulsaciones, valores de los sticks ni títulos de ventanas. Si la app se
  cae, escribe un informe `crash-*.txt` ahí y el siguiente arranque te ofrece informar de ello.
* **Los comentarios son manuales y visibles.** Ajustes → Experto → *Ayuda y comentarios* genera un informe que ves
  entero antes de hacer nada. Se quitan solos tu nombre de usuario, el nombre del equipo, las rutas de tu carpeta de
  usuario y los correos; los nombres de procesos y perfiles se omiten salvo que marques la casilla. Cloakpad no envía
  nada: puedes copiar el texto o abrir **en tu navegador** una incidencia de GitHub ya rellenada (solo se permiten las
  plantillas de incidencias de `github.com/Braveras/cloakpad`) y pegarlo tú. Detalles:
  [docs/FEEDBACK-Y-PRIVACIDAD.md](docs/FEEDBACK-Y-PRIVACIDAD.md).
* La ventana usa Microsoft WebView2 (componente de Windows); su comportamiento de red propio queda fuera del control de Cloakpad.
* Los ajustes se guardan en local, en `%APPDATA%\cloakpad`.
* Lo que sí hace, y es inherente a lo que es: lee tu mando, lista los procesos abiertos (para los perfiles por
  juego) y modifica la lista de dispositivos ocultos de HidHide. Siempre lo restaura al desactivarse.

## Resolución de problemas

**Veo el mando doble en el juego.** Abre Ajustes → Experto → **Ejecutar diagnóstico**. Causas típicas: Steam
Input activo (desactívalo para ese juego), otro programa de mandos en marcha (DS4Windows, reWASD, otro HidHide,
algunos antivirus) o Cloak desactivado. El diagnóstico te dice cuál y a veces ofrece «Arreglar».

**El juego no ve ningún mando.** Comprueba que Cloak está **activado**, que ViGEmBus está instalado y que el
juego admite mandos XInput (Xbox 360) o PlayStation (según la salida elegida). En Ajustes → Experto,
«Comprobar en Windows» abre *Dispositivos de juego* y debe mostrar el mando virtual. Algunos juegos solo leen
el mando al arrancar: ábrelos después de activar Cloak.

**Mi mando real no aparece en ningún sitio, ni siquiera en Windows.** Ajustes → General → **Restaurar mi
mando ahora**. Si Cloakpad no puede abrirse: `cloakpad-cli hh-restore` (herramienta de línea de comandos del
repositorio) o, a mano, desmarca tu mando en la pestaña *Devices* de HidHide Configuration Client y desactiva
*Enable device hiding*.

**Windows SmartScreen avisa al ejecutar el instalador.** Normal con instaladores sin certificado de firma;
ver [docs/RELEASE.md](docs/RELEASE.md).

## Cómo reportar un mando

Usa la plantilla [«Mando nuevo»](.github/ISSUE_TEMPLATE/mando_nuevo.yml): pide modelo, VID:PID, cómo lo
conectas, una captura del Monitor en vivo y del diagnóstico, y qué funciona y qué no. Es lo que más ayuda a
pasar un mando de «experimental» a «verificado».

## Contribuir

[CONTRIBUTING.md](CONTRIBUTING.md) · [SECURITY.md](SECURITY.md) · [Cómo traducir](crates/cloakpad-app/ui/I18N.md)

## Licencia

Cloakpad se distribuye bajo la licencia **MIT o Apache-2.0, a tu elección** ([LICENSE-MIT](LICENSE-MIT) y
[LICENSE-APACHE](LICENSE-APACHE)). La tipografía Inter incluida tiene su propia licencia (SIL OFL,
`crates/cloakpad-app/ui/fonts/OFL.txt`).

Cloakpad no está afiliado a Nintendo, Sony, Microsoft, Valve ni a los autores de HidHide y ViGEmBus; los
nombres son marcas de sus propietarios y se usan solo para indicar compatibilidad.
