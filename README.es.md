<h1 align="center">Cloakpad</h1>

<p align="center"><b>Esconde tu mando. Dale a los juegos el que entienden.</b><br>Sin entradas duplicadas. Sin telemetría.</p>

<p align="center">
  <a href="https://github.com/Braveras/cloakpad/actions/workflows/ci.yml"><img src="https://github.com/Braveras/cloakpad/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <img src="https://img.shields.io/badge/plataforma-Windows%2010%20%7C%2011-4de1c8" alt="Windows 10 y 11">
  <img src="https://img.shields.io/badge/licencia-MIT%20%2F%20Apache--2.0-8b7bff" alt="MIT o Apache-2.0">
  <img src="https://img.shields.io/badge/estado-pre--release-orange" alt="Pre-release">
</p>

<p align="center">
  <img src="docs/img/morph.webp" width="62%" alt="El dibujo del mando se transforma de Switch Pro a Xbox y a PlayStation y vuelve: carcasa, sticks, cruceta, botones, hombros y gatillos se mueven a su sitio">
</p>
<p align="center"><sub>Grabación real de la app: al activar Cloak, tu mando se transforma en el que verán los juegos.</sub></p>

Cloakpad es una pequeña aplicación para Windows que toma **cualquier mando, lo esconde y presenta a los juegos un único
Xbox 360 o DualShock 4 virtual** con tus ajustes aplicados. Juega con un mando que el juego no entiende, acaba con el
«veo mi mando duplicado» y ten perfiles por juego, remapeo, vibración y (si el mando lo tiene) apuntado con giroscopio en un solo sitio.

> **Estado: v0.1, pre-release.** La idea vale para cualquier mando, pero hasta ahora solo el **mando Nintendo Switch Pro
> (USB y Bluetooth)** está **verificado con hardware real por el autor**, y un **mando PowerA con cable (USB)** lo ha
> confirmado una persona que lo probó. DualShock 4, DualSense y otros mandos HID genéricos están
> implementados pero son **experimentales**; Joy-Con y otros no están soportados (ver [mandos soportados](docs/CONTROLLERS.md)).
> Plataforma: **Windows 10/11 (verificado en Windows 11)**.

## Demo

<p align="center"><img src="docs/media/cloakpad-demo.webp" width="90%" alt="Demo de Cloakpad: un mando se oculta y se sustituye por un Xbox 360 o un DualShock 4 virtual"></p>
<p align="center"><sub>Recorrido de 20 segundos (animado). [Descarga el MP4](docs/media/cloakpad-trailer.mp4) para compartir.</sub></p>

## Cómo funciona

<p align="center"><img src="docs/img/how-it-works.svg" width="92%" alt="HidHide esconde cualquier mando; Cloakpad lo lee, aplica tus ajustes y emite un Xbox 360 o DualShock 4 virtual al juego"></p>

## Capturas

<p align="center">
  <img src="docs/img/main-nintendo.png" width="32%" alt="Pantalla principal con mando de tipo Nintendo">
  <img src="docs/img/main-xbox.png" width="32%" alt="Pantalla principal con mando de tipo Xbox">
  <img src="docs/img/main-playstation.png" width="32%" alt="Pantalla principal con mando de tipo PlayStation">
</p>
<details>
<summary>Más capturas</summary>
<p align="center">
  <img src="docs/img/settings.png" width="32%" alt="Panel de ajustes">
  <img src="docs/img/gyroscope.png" width="32%" alt="Pestaña de giroscopio con el visor en vivo">
  <img src="docs/img/wizard.png" width="32%" alt="Asistente de primer uso">
</p>
<sub>Las capturas están en inglés; la aplicación sigue el idioma de tu sistema (8 disponibles).</sub>
</details>

## Primeros pasos

1. Descarga el instalador desde la [página de versiones](https://github.com/Braveras/cloakpad/releases) (Cloakpad es aún
   una versión 0.x temprana; por usuario, sin permisos de administrador), o usa Scoop:
   `scoop bucket add braveras https://github.com/Braveras/scoop-bucket` y `scoop install cloakpad`
   (winget llegará pronto: el paquete está en revisión). También puedes [compilarlo](CONTRIBUTING.md).
2. Al abrirlo por primera vez, el asistente detecta [HidHide](https://github.com/nefarius/HidHide) y
   [ViGEmBus](https://github.com/nefarius/ViGEmBus) y ofrece **Instalar por mí** lo que falte.
3. Conecta o empareja tu mando, elige lo que verán los juegos y pulsa **Activar**.

Más en [docs/INSTALL.md](docs/INSTALL.md) (requisitos, SmartScreen, nota sobre ViGEmBus archivado; en inglés).
La herramienta de línea de comandos y el servidor MCP (`cloakpad-cli`) vienen en el zip portable y en el paquete de Scoop, no en el instalador.

## Lo principal

- 🎮 Salida **Xbox 360 o DualShock 4 virtual**, con tu mando real oculto para el resto de programas.
- 🧭 **Perfiles por juego** que se activan solos mientras el juego está abierto, más una **biblioteca de perfiles de la comunidad** a la que puedes aportar: **comparte** cualquier perfil (vista previa primero; luego copiar, guardar o abrir una incidencia de GitHub rellenada; Cloakpad no envía nada) e importa los que otros comparten.
- 🎯 **Apuntado con giroscopio** (mandos con giroscopio; verificado en Switch Pro): sensibilidad real, ratchet, activar manteniendo un botón, flick stick, vista previa en vivo. Las opciones avanzadas (flick stick, ratchet, aceleración, unidades) se han probado solo con entrada sintética, aún no en juegos reales.
- 🔧 Zonas muertas y curvas, **remapeo** completo, **turbo**, **capas Shift**, intercambios rápidos, detector de drift.
- 📳 **Vibración de vuelta** al mando, nivel de batería, USB y Bluetooth.
- 🛟 **Restauración integrada**: se restaura al desactivar Cloak o al cerrar, automáticamente en el siguiente arranque tras un cierre inesperado, y siempre a un clic (*Restaurar mi mando ahora*). Diagnóstico integrado para el problema del mando doble.
- 🌍 **8 idiomas**, 🔒 **sin telemetría ni cuentas**, código abierto (MIT o Apache-2.0).
- 🤖 **Automatizable**: CLI con JSON, canal de control local y servidor MCP para agentes de IA ([docs/automation.md](docs/automation.md)); la CLI/MCP viene en el zip portable y en Scoop, no en el instalador.

Todo el detalle: [docs/FEATURES.md](docs/FEATURES.md).

## Mandos soportados

| Mando | Estado |
|---|---|
| Nintendo **Switch Pro**, USB y Bluetooth | ✅ **Verificado** con hardware real (el único por ahora) |
| DualShock 4, DualSense / Edge, otros mandos HID | 🧪 Experimental, nunca probado con hardware real |
| Joy-Con, adaptador GameCube, Switch 2, DualShock 3, Steam Controller/Deck | ❌ No soportados |

Tabla completa y diagnóstico: [docs/CONTROLLERS.md](docs/CONTROLLERS.md). **¿Has probado uno no verificado?** Cuéntanoslo con la
[plantilla «nuevo mando»](https://github.com/Braveras/cloakpad/issues/new/choose): es la forma más rápida de pasarlo de «experimental» a «verificado».

## Privacidad

Sin telemetría, sin cuentas, sin actualizaciones automáticas, y Cloakpad nunca envía nada sobre ti. Los únicos usos de
red son: el botón opcional **Instalar por mí** (instaladores oficiales de HidHide/ViGEmBus desde GitHub, con la firma
comprobada), el bootstrapper de WebView2 de Microsoft (lo descarga el instalador, no la aplicación, solo si falta WebView2)
y un **aviso de actualización** opcional que viene **desactivado** (Ajustes > Experto): como máximo una vez al día pregunta a
la API de GitHub cuál es la versión más reciente y, si hay una nueva, muestra un aviso. No envía ningún identificador y no
descarga nada por sí solo: solo si pulsas **Actualizar** descarga el instalador, comprueba su SHA-256 con el `SHA256SUMS.txt`
de la versión, cierra Cloakpad limpiamente y lo ejecuta (solo copias instaladas; las portables o de Scoop abren la página de la
versión). `cloakpad-cli update-check` solo informa.
Los registros se quedan en tu PC; los informes de problemas son manuales, con vista previa y los pegas tú.
Detalles: [docs/PRIVACY.md](docs/PRIVACY.md).

## Ayuda y documentación

La documentación técnica está en inglés: [Problemas](docs/TROUBLESHOOTING.md) · [Funciones](docs/FEATURES.md) ·
[Plataformas](docs/PLATFORMS.md) · [Automatización e IA](docs/automation.md) · [Publicación](docs/RELEASE.md) ·
[Contribuir](CONTRIBUTING.md) · [Seguridad](SECURITY.md) · [Traducir](crates/cloakpad-app/ui/I18N.md) · [Añadir un perfil](profiles/README.md)

Linux tiene código experimental sin probar y sin binarios; macOS no está soportado ([detalles](docs/PLATFORMS.md)).

## Licencia

MIT o Apache-2.0, a tu elección ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)). La tipografía Inter incluida
tiene su propia licencia (SIL OFL). Cloakpad no está afiliado a Nintendo, Sony, Microsoft, Valve ni a los autores de HidHide
y ViGEmBus; los nombres son marcas de sus propietarios y se usan solo para indicar compatibilidad.

<p align="center"><sub><a href="README.md">English</a> · Español</sub></p>
