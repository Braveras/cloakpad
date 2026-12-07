# Comentarios, registros y privacidad

**Cloakpad no tiene telemetría y no hace peticiones de red.** Todo lo de este documento ocurre en tu equipo; lo único
que puede salir de él es lo que tú decidas copiar y pegar en una incidencia de GitHub, después de verlo entero.

## Qué se registra y dónde

Un registro local, siempre activo, en `%APPDATA%\cloakpad\logs\` (Linux: `~/.config/cloakpad/logs/`):

| Fichero | Contenido |
|---|---|
| `cloakpad.log` (+ `cloakpad.1.log` … `cloakpad.4.log`) | Eventos, una línea por evento, con marca de tiempo UTC y nivel `INFO` / `WARN` / `ERROR`. Rotación: 5 ficheros de ~512 KB como máximo (lo más antiguo se borra solo). |
| `crash-AAAAMMDD-HHMMSS.txt` | Informe de cierre inesperado: mensaje, ubicación y *backtrace* del fallo interno. Se conservan los 5 últimos. |
| `running.flag` | Marca de «sesión en curso». Se borra al cerrar con normalidad; si sigue ahí al arrancar, la sesión anterior terminó mal. |

**Se anota:** arranque y versión; Windows; mandos que aparecen o desaparecen (modelo, VID:PID y tipo de conexión USB /
Bluetooth); apertura del mando; Cloak activado / desactivado (con la salida elegida) y sus errores; estado de HidHide y
ViGEmBus; restauraciones (incluida la de un cierre anterior); errores al leer o escribir el mando y al guardar ajustes;
calibraciones de sticks o giroscopio fallidas; cierres inesperados detectados.

**No se anota:** pulsaciones ni posiciones de sticks, títulos de ventanas, contenido de nada que escribas. Los nombres de
perfil/proceso solo aparecen cuando un perfil por juego activa Cloak, y siempre entre marcas `[[proc:…]]`, para poder
omitirlos al compartir un informe (ver abajo). La carpeta de registros se abre desde **Ajustes → Experto → Ayuda y
comentarios → Abrir carpeta de registros**; puedes leer, copiar o borrar esos ficheros cuando quieras.

La hora del registro es UTC (termina en `Z`).

## Cierres inesperados

Si Cloakpad se cae por un error interno, un *panic hook* escribe el `crash-*.txt` y lo anota en el registro. En el
arranque siguiente la aplicación detecta que la sesión anterior terminó mal (con informe, o sin él si el proceso
desapareció de golpe) y muestra un aviso con **Informar de lo ocurrido**. Un apagado o reinicio de Windows no cuenta como
cierre inesperado. El aviso no envía nada: solo abre el mismo diálogo de informe de abajo.

## El «paquete de informe»

**Ajustes → Experto → Ayuda y comentarios → Informar de un problema** genera un texto con:

* versión de Cloakpad y de Windows, y si HidHide / ViGEmBus responden;
* los mandos detectados (VID:PID, tipo de conexión, modelo);
* un **resumen** de ajustes (valores, no nombres): salida, vibración, sticks, número de remapeos, giroscopio, número de
  perfiles. Los **nombres de perfiles y de procesos se omiten** salvo que marques «Incluir nombres de procesos y perfiles»;
* el resultado del diagnóstico;
* si hubo un cierre inesperado, el informe `crash-*.txt`;
* las últimas 150 líneas del registro.

**Redacción automática** antes de mostrarlo: tu nombre de usuario de Windows y el nombre del equipo (como palabras
completas, desde 3 caracteres), la ruta de tu carpeta de usuario (`%USERPROFILE%`, también cualquier `Users\<nombre>` o
`/home/<nombre>`) y las direcciones de correo. Es una ayuda, no una garantía: **el diálogo te enseña el texto completo
y exacto**, y debes leerlo antes de compartirlo. (El informe está en español para que los mantenedores lo lean igual
con cualquier idioma de la interfaz.)

## Cómo informar (todo lo hace el navegador y tú)

1. Pulsa **Informar de un problema** (o **Informar de lo ocurrido** en el aviso de cierre inesperado). Verás la vista previa.
2. **Copiar al portapapeles** si quieres usar el texto en otro sitio.
3. **Abrir incidencia en GitHub**: copia el informe al portapapeles y abre en **tu navegador** la plantilla
   `informe_app.yml` de `github.com/Braveras/cloakpad` con un **resumen corto** ya escrito (las URL tienen límite de
   longitud; por eso el texto completo va por el portapapeles). Pega con **Ctrl+V** en el campo «Paquete de informe»,
   revisa y pulsa «Submit» tú. Si no lo pulsas, no se envía nada.
4. **Informar de compatibilidad de mi mando**: igual, pero rellena la plantilla `mando_nuevo.yml` con modelo, VID:PID,
   tipo de conexión, salida y lo que detecta la app. Faltará lo que solo tú sabes (qué funciona, capturas).

## Por qué esto no es telemetría

* Cloakpad no incluye ninguna biblioteca ni código de red. La interfaz solo puede abrir en el navegador una lista
  cerrada de direcciones (`launch::ALLOWED_URLS` y `issue::is_allowed`): las dos páginas de descarga de HidHide y
  ViGEmBus, y `github.com/Braveras/cloakpad/issues/new?template=…` con plantilla y campos de una lista fija, valores
  codificados y longitud acotada. Cualquier otra dirección se rechaza (hay tests).
* La conexión a GitHub la hace el navegador, a petición tuya, mostrándote la página antes de enviar nada.
* Nada se sube en segundo plano, ni siquiera los registros.

## Para desarrolladores

* Código: `cloakpad-core/src/applog.rs` (registro, rotación, panic hook, detección de cierre malo), `redact.rs`
  (redacción), `report.rs` (paquete de informe y plantilla de compatibilidad), `issue.rs` (URL de GitHub y lista cerrada).
  Comandos de la app: `crates/cloakpad-app/src/feedback.rs`. Interfaz: sección «Ayuda y comentarios» e
  `ui/feedback.js` (con las cadenas `fb.*` en los 8 idiomas).
* Para anotar algo: `applog::info/warn/error(...)`. **No registres entradas del usuario ni títulos de ventana.** Un nombre de
  proceso o de perfil va con `applog::proc_tag(nombre)`.
* Los nombres de campo de la URL deben coincidir con los `id` de `.github/ISSUE_TEMPLATE/*.yml`: lo comprueba un test
  (`issue::tests::los_campos_coinciden_con_las_plantillas_de_github`). Si cambias una plantilla, actualiza `issue::TEMPLATES`.
* Prueba de extremo a extremo del panic hook: `cargo test -p cloakpad-core panic_hook_e2e -- --ignored`.
