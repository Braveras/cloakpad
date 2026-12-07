# Proceso de publicación (Windows)

Solo se publica el instalador de Windows (NSIS) y un zip portable. Linux no tiene binarios y macOS no se distribuye
(ver [PLATAFORMAS.md](PLATAFORMAS.md)).

Resumen: **commit → etiqueta `vX.Y.Z` → `git push --tags` → el workflow `release.yml` hace el resto** (compila,
empaqueta, calcula SHA-256, firma si hay SignPath, publica la release y genera los manifiestos de winget y Scoop).
Todo lo que necesita cuentas o secretos está en la sección 7; nada de eso lo hace el código del repositorio por sí solo.

## 1. Versionado

[SemVer](https://semver.org/lang/es/): `0.x.y` mientras sea experimental (los cambios de ajustes pueden romperse).
La versión debe coincidir en **tres sitios**: `version` de `crates/cloakpad-app/tauri.conf.json` (es la que lleva
el instalador y el nombre del `.exe`), `crates/cloakpad-app/Cargo.toml` y, por orden, los de `cloakpad-core` y
`cloakpad-cli`. Después `cargo build` para actualizar `Cargo.lock`, commit y etiqueta `vX.Y.Z`.
`release.yml` aborta si la etiqueta no coincide con `tauri.conf.json`.

## 2. Comprobaciones previas

```
cargo test --workspace
cargo clippy --workspace
node tools/check-i18n.js
```

(El CI, `.github/workflows/ci.yml`, ejecuta `cargo test` + `cargo build` en Windows y la comprobación de i18n con node
en cada push y PR.) Y a mano, con un mando real: activar, ver que el juego/«Dispositivos de juego» ve solo el virtual,
desactivar y comprobar que el real vuelve; cerrar la app a la fuerza estando activa y comprobar que al reabrir restaura.

## 3. Construir el instalador

Requisitos: Rust estable MSVC y `cargo install tauri-cli --version "^2" --locked` (una vez). La primera vez Tauri
descarga NSIS y sus complementos (hace falta Internet; se cachean en `%LOCALAPPDATA%\tauri`).

```
cd crates\cloakpad-app
cargo tauri build
```

Resultado: `target\release\bundle\nsis\Cloakpad_<versión>_x64-setup.exe` (≈2,5 MB; el `.exe` instalado, ≈11 MB).

Configuración verificada (probada de verdad con una instalación y desinstalación silenciosas, ver sección 4):

| Aspecto | Valor | Comprobado |
|---|---|---|
| Alcance | `installMode: currentUser`: **sin administrador**, en `%LOCALAPPDATA%\Cloakpad` por defecto | instalado con `/S` sin UAC |
| WebView2 | `downloadBootstrapper`: si falta, el instalador descarga el *bootstrapper* de Microsoft y lo ejecuta en silencio | por configuración (WebView2 ya estaba instalado: no se pudo ver la descarga) |
| Menú Inicio | `Cloakpad.lnk` (raíz de Programas) con el icono del exe | sí. Tauri crea además un acceso directo en el **Escritorio** |
| Icono | el del exe (`icons/icon.ico`) y, desde esta versión, también el del propio instalador (`installerIcon`) | sí |
| Desinstalador | `uninstall.exe` + entrada en «Aplicaciones» (nombre, versión 0.1.0, editor «Cloakpad», icono, ruta) | sí |
| Idiomas | selector (es, en, pt-BR, fr, de, it, ja, zh-Hans) | por configuración |
| Contenido | solo `cloakpad-app.exe` (con la interfaz incrustada) y el desinstalador; **no** la CLI, scripts, `packaging/` ni código | sí |

Hallazgo corregido: el desinstalador de Tauri **dejaba `HKCU\Software\Cloakpad\Cloakpad`** (la carpeta de instalación)
salvo que se marcase «borrar datos de la aplicación». Se añadió `crates/cloakpad-app/installer-hooks.nsh`
(`installerHooks` en `tauri.conf.json`), que la borra al desinstalar (no al actualizar). El desinstalador **no** toca
`%APPDATA%\cloakpad` (ajustes del usuario) ni el perfil de WebView, salvo con `/DELETEAPPDATA`. Ya lo hace el valor
«Cloakpad» de `HKCU\...\Run` (inicio con Windows).

> Aviso: Tauri incrusta *todo* lo que hay en `ui/` en el `.exe`, incluido `ui/I18N.md` (documentación de 3 KB,
> inofensiva). Si molesta, moverlo a `docs/` y actualizar los enlaces.

## 4. Verificar el artefacto (probar el instalador de verdad)

Receta usada y repetible, sin tocar tus ajustes reales:

1. Instalar en silencio en una carpeta temporal (la `/D=` va la última y sin comillas):
   `Cloakpad_X_x64-setup.exe /S /D=C:\ruta\temporal\inst`
   y comprobar `HKCU\...\Uninstall\Cloakpad`, `Cloakpad.lnk` en Menú Inicio y Escritorio, y `HKCU\Software\Cloakpad`.
2. Arrancar con `APPDATA` apuntando a una carpeta temporal (así no se tocan tus ajustes ni el estado de HidHide) y
   `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=95xx` para mirar la ventana por CDP.
   Con tu propia instancia de Cloakpad abierta **no arranca una segunda** (mutex `Local\CloakpadSingleInstance`) y,
   además, comparte el perfil WebView2 (`%LOCALAPPDATA%\dev.cloakpad.desktop`, con el idioma elegido) y falla con
   `0x8007139F` por argumentos distintos; para probar con ella abierta hay que usar una copia del exe con el
   identificador y el nombre del mutex cambiados (misma longitud) — probado así.
3. Desinstalar y comprobar que no queda nada: `uninstall.exe /S _?=C:\ruta\temporal\inst` (el `_?=` hace que espere;
   después borrar a mano la carpeta, que conserva `uninstall.exe`). Con la instalación real, el desinstalador copia
   `uninstall.exe` a `%TEMP%` y termina enseguida.
4. Tamaño razonable (unos pocos MB) y contenido: `7z l Cloakpad_..._x64-setup.exe`.

«Instalar por mí» se prueba **sin ejecutar ningún instalador** con `cloakpad-cli install-check hidhide|vigem` (descarga a
una carpeta temporal, comprueba firma y hash, muestra el resultado y borra) y, en la app, con la variable de entorno
`CLOAKPAD_INSTALL_DRYRUN=1` (hace todo menos el paso de ejecutar). `cargo test` cubre el parseo del JSON de releases, la
lista cerrada de direcciones, el rechazo de firma inválida con un ejecutable sin firmar real, y los límites.

## 5. Checksum

`release.yml` genera `SHA256SUMS.txt` (formato `hash␣␣nombre`, minúsculas) y lo publica con la release. A mano:

```
Get-FileHash .\target\release\bundle\nsis\Cloakpad_*_x64-setup.exe -Algorithm SHA256
```

## 6. Automatización: CI y release

* `.github/workflows/ci.yml`: en cada push a `main` y en cada PR, en Windows `cargo test --workspace` +
  `cargo build --release -p cloakpad-cli -p cloakpad-app`; y `node tools/check-i18n.js` (carga `core.js`, los ocho
  idiomas y `install.js` como lo hace `index.html` y ejecuta `I18N.selfTest()`).
* `.github/workflows/release.yml`: al empujar una etiqueta `v*`: comprueba que la etiqueta coincide con la versión, pasa
  los tests, compila la CLI, instala `tauri-cli`, ejecuta `cargo tauri build` (NSIS), arma el zip portable
  (`Cloakpad-portable-x64-<ver>.zip` con app + CLI + licencias), **firma con SignPath solo si existe el secreto
  `SIGNPATH_API_TOKEN`**, calcula `SHA256SUMS.txt`, publica la release (marcada *pre-release* mientras sea `v0.x`, con
  notas autogeneradas) y sube como artefacto del workflow los manifiestos winget y Scoop ya rellenados
  (`tools/render-manifests.ps1`).
* Plantillas: `packaging/winget/` (los 3 YAML de la 0.1.0 con `<INSTALLER_SHA256>`) y `packaging/scoop/cloakpad.json`
  (con `<PORTABLE_SHA256>`). Para rellenarlas a mano:
  `pwsh tools/render-manifests.ps1 -Version 0.1.0 -Dist <carpeta con los artefactos> -Out <salida>`.

## 7. Qué cuentas y secretos hacen falta (pasos para ti)

Nada de esto está hecho; el repositorio no solicita firmas, no envía a winget ni crea releases por su cuenta.

**Publicar una release (solo cuenta de GitHub, sin secretos)**

1. `git tag vX.Y.Z && git push origin main --tags` (con la versión ya subida en `tauri.conf.json`).
2. Mirar la pestaña *Actions* → «Release». Al terminar, la release aparece con el instalador, el zip y `SHA256SUMS.txt`.
   (`GITHUB_TOKEN` lo pone Actions solo; el workflow pide `contents: write`.)

**Firma de código gratuita con SignPath Foundation (opcional, recomendado)**

1. Solicitar el programa para proyectos de código abierto en <https://signpath.org/foundation> (formulario de
   solicitud; piden proyecto con licencia OSI —MIT/Apache-2.0 vale—, repositorio público, publicado y mantenido). Revisa
   los requisitos vigentes: suelen exigir una **política de firma de código** y una declaración de privacidad visibles
   en el README (el fragmento de privacidad del README ya describe la única conexión de la app).
2. Si te aceptan: en SignPath crear organización/proyecto (slug `cloakpad`), una *artifact configuration* para un
   `.exe` suelto (el instalador NSIS) y una *signing policy* (`release-signing`), y conectar «GitHub.com» como sistema de
   compilación de confianza (instalar su GitHub App en el repositorio).
3. En GitHub → Settings → Secrets and variables → Actions: **secreto** `SIGNPATH_API_TOKEN` (token de API de un usuario
   CI de SignPath) y **variables** `SIGNPATH_ORGANIZATION_ID`, y si tus slugs son otros `SIGNPATH_PROJECT_SLUG` y
   `SIGNPATH_SIGNING_POLICY_SLUG`.
4. La siguiente etiqueta firmará sola: el workflow sube el instalador sin firmar, espera la firma, comprueba
   `Get-AuthenticodeSignature` = `Valid` y publica el firmado (los SHA-256 se calculan *después* de firmar).
   Sin el secreto esos pasos se saltan y se publica sin firmar, como hasta ahora.
5. Límites honestos: con SignPath Foundation el editor que verá Windows es «SignPath Foundation», no tu nombre; solo se
   firma el instalador (no el `cloakpad-app.exe` de dentro: firmarlo también exigiría dos pasadas de compilación); y la
   reputación de SmartScreen se construye con las descargas (la firma OV quita el aviso de «editor desconocido», no
   necesariamente el de «poco descargado»).

**winget** (cuenta de GitHub; cada versión es un PR a `microsoft/winget-pkgs`)

1. Descargar el artefacto `manifests` del workflow de la release (o ejecutar `tools/render-manifests.ps1`).
2. Validar y probar: `winget validate --manifest <carpeta>`; en Windows Sandbox `winget settings --enable
   LocalManifestFiles` y `winget install --manifest <carpeta>`.
3. Primera vez: *fork* de `microsoft/winget-pkgs`, copiar los 3 YAML a `manifests/b/Braveras/Cloakpad/<versión>/` y abrir el
   PR (o `wingetcreate submit <carpeta>`; `wingetcreate token --store` guarda un PAT de GitHub con permiso `public_repo`).
   El PackageIdentifier `Braveras.Cloakpad` y el editor «Braveras» son una suposición a partir del usuario de GitHub:
   cámbialos antes si prefieres otro.
4. Versiones siguientes: `wingetcreate update Braveras.Cloakpad --version X.Y.Z --urls <URL del setup> --submit`.
   Un instalador sin firmar puede pasar la validación pero Microsoft Defender SmartScreen puede marcarlo.

**Scoop** (sin cuenta aparte; hace falta un repositorio-bucket)

1. Crear en GitHub el repositorio `Braveras/scoop-bucket`, copiar el JSON rellenado a `bucket/cloakpad.json` y subirlo.
2. Los usuarios: `scoop bucket add braveras https://github.com/Braveras/scoop-bucket` y `scoop install cloakpad`
   (instala el zip portable, crea el acceso directo y expone `cloakpad-cli`). `checkver`/`autoupdate` ya están en el JSON
   (la plantilla de bucket de Scoop trae el flujo que lo actualiza solo). Entrar en el bucket *Extras* oficial exige
   cumplir sus criterios de popularidad: más adelante.

## 8. Firma de código y SmartScreen

Mientras no se solicite SignPath, el instalador **no está firmado**. Consecuencia: Windows SmartScreen mostrará «Windows
protegió su PC / editor desconocido» y el usuario deberá pulsar *Más información → Ejecutar de todas formas*; algunos
antivirus pueden dar falsos positivos (Cloakpad lee mandos, lista procesos y toca un driver de filtro: suena sospechoso
para un heurístico). Mitigaciones, de menos a más coste:

1. **Sin firmar + transparencia:** publicar checksum, código abierto y explicar el aviso en el README. Gratis.
2. **SignPath Foundation (gratis para OSS):** sección 7; ya integrado en `release.yml`.
3. **Azure Trusted Signing (Artifact Signing):** firma gestionada de Microsoft, de pago mensual bajo; verificación de
   identidad; la reputación SmartScreen se construye más rápido. Disponibilidad por país/entidad: comprobar vigente.
4. **Certificado de firma de código OV o EV** de una autoridad comercial (de pago anual). Desde 2023 las claves deben
   estar en hardware/HSM. EV da reputación SmartScreen casi inmediata; OV la va ganando con las descargas.
5. Enviar el instalador a Microsoft Defender («Submit a file») para corregir falsos positivos.

Para firmar con Tauri sin SignPath: `bundle.windows.signCommand` (o `certificateThumbprint`) en `tauri.conf.json`; no guardes
certificados ni contraseñas en el repositorio (usa secretos de CI).

## 9. «Instalar por mí»: HidHide y ViGEmBus (licencias y decisión)

El asistente tiene un botón por componente (`cloakpad-core/src/install.rs`). Es la **única conexión de red de la app** y
solo ocurre al pulsarlo: `curl.exe` de System32 pide `api.github.com/repos/nefarius/{HidHide,ViGEmBus}/releases/latest`
y el `.exe` de `github.com/nefarius/<repo>/releases/download/…` (siguiendo, comprobada una a una contra la lista, las
redirecciones a `objects.githubusercontent.com` / `release-assets.githubusercontent.com`); tamaño máximo 32 MB, límites de
20 s (API) y 180 s (descarga), carpeta temporal propia que se borra al terminar. Antes de ejecutar nada: firma Authenticode
`Valid` **y** editor `Nefarius Software Solutions e.U.` (comprobado con los instaladores reales HidHide 1.5.230 y
ViGEmBus 1.22.0: firmados por DigiCert con sello de tiempo) y, si la API informa `digest`, el SHA-256; mientras se
comprueba y ejecuta, el archivo queda abierto sin permiso de escritura (nadie puede cambiarlo entre la comprobación y
el uso). Después se ejecuta con elevación UAC (`Start-Process -Verb RunAs`, el aviso de Windows muestra al editor
firmado) con `/exenoui /quiet /norestart` (ambos son instaladores *Advanced Installer* que envuelven un MSI; los
conmutadores salen de los propios binarios), se interpretan los códigos de salida (0 bien; 3010/1641 reiniciar; 1223 UAC
cancelado; 1602 cancelado; 1618 otra instalación en curso) y se vuelve a comprobar que el componente responde.

**Licencias** (consultadas en los repositorios oficiales, 2026-12-07):

| Componente | Licencia | Estado |
|---|---|---|
| HidHide | MIT (© Eric Korff de Gidts 2020; © Benjamin Höglinger-Stelzer 2021–2024) | activo |
| ViGEmBus | BSD-3-Clause (© 2016–2020 Nefarius Software Solutions e.U.) | **archivado** desde nov. 2023; sigue descargable |

**Decisión: descargar al pulsar el botón, no empaquetar.** Aunque ambas licencias permitirían redistribuir (MIT: conservar
el aviso; BSD-3: conservar aviso/condiciones y no usar el nombre del autor para promocionar), empaquetar:
(1) obligaría a incluir avisos y a seguir las versiones (HidHide se actualiza; ViGEmBus quedó fijo) y a re-publicar
nuestro instalador por cada una; (2) inflaría el instalador (≈14 MB más) y mezclaría dos drivers de kernel con nuestro
`.exe`, lo que **empeora** los falsos positivos de antivirus/SmartScreen que ya preocupan; (3) haría a Cloakpad
responsable de distribuir un driver de terceros. Descargar el instalador oficial firmado por su autor conserva la cadena de
confianza original y mantiene el instalador de Cloakpad pequeño y sin privilegios. Contrapartida: hace falta Internet
para «Instalar por mí»; sin él, el botón «Descargar» (navegador) y la instalación manual siguen disponibles. Si algún día
ViGEmBus desapareciera de GitHub, habría que empaquetar su último instalador firmado (la BSD-3 lo permite) — la
comprobación de firma de este módulo serviría igual.

## 10. Publicar a mano (plan B)

Si el workflow falla: construir (sección 3), calcular el hash (sección 5), crear la versión en GitHub con la etiqueta,
adjuntar el instalador y `SHA256SUMS.txt`, pegar el changelog y el hash.
**Licencia**: decidida, MIT o Apache-2.0 (ver `LICENSE-MIT` y `LICENSE-APACHE`).
No hay actualización automática: los usuarios descargan la versión nueva e instalan encima (los ajustes en
`%APPDATA%\cloakpad` se conservan).
