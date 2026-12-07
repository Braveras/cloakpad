# Proceso de publicación (Windows)

Solo se publica el instalador de Windows (NSIS). Linux no tiene binarios y macOS no se distribuye
(ver [PLATAFORMAS.md](PLATAFORMAS.md)).

## 1. Versionado

[SemVer](https://semver.org/lang/es/): `0.x.y` mientras sea experimental (los cambios de ajustes pueden romperse).
La versión debe coincidir en **tres sitios**: `version` de `crates/cloakpad-app/tauri.conf.json` (es la que lleva
el instalador y el nombre del `.exe`), `crates/cloakpad-app/Cargo.toml` y, por orden, los de `cloakpad-core` y
`cloakpad-cli`. Después `cargo build` para actualizar `Cargo.lock`, commit y etiqueta `vX.Y.Z`.

## 2. Comprobaciones previas

```
cargo test --workspace
cargo clippy --workspace
```

Y a mano, con un mando real: activar, ver que el juego/«Dispositivos de juego» ve solo el virtual, desactivar y
comprobar que el real vuelve; cerrar la app a la fuerza estando activa y comprobar que al reabrir restaura.

## 3. Construir el instalador

Requisitos: Rust estable MSVC y `cargo install tauri-cli --version "^2" --locked` (una vez). La primera vez Tauri
descarga NSIS y sus complementos (hace falta Internet; se cachean en `%LOCALAPPDATA%\tauri`).

```
cd crates\cloakpad-app
cargo tauri build
```

Resultado: `target\release\bundle\nsis\Cloakpad_<versión>_x64-setup.exe`.

Configuración (en `tauri.conf.json` > `bundle`): objetivo solo `nsis`; **instalación por usuario**
(`installMode: currentUser`, sin administrador, en `%LOCALAPPDATA%\Cloakpad`); selector de idioma del instalador
(es, en, pt-BR, fr, de, it, ja, zh-Hans); WebView2 se descarga si falta (`downloadBootstrapper`).
El instalador solo contiene `cloakpad-app.exe` (con la interfaz incrustada) y el desinstalador; **no** incluye la CLI,
ni scripts, ni `packaging/`, ni código fuente.

> Aviso: Tauri incrusta *todo* lo que hay en `ui/` en el `.exe`, incluido `ui/I18N.md` (documentación de 3 KB,
> inofensiva). Si molesta, moverlo a `docs/` y actualizar los enlaces.

## 4. Verificar el artefacto

* Tamaño razonable (unos pocos MB).
* `target\release\cloakpad-app.exe` arranca (con `APPDATA` temporal para no tocar tus ajustes).
* Contenido del instalador: `7z l Cloakpad_..._x64-setup.exe`.
* Para probarlo de verdad, en una máquina virtual o un usuario de prueba: instalar, abrir, desinstalar; comprobar que
  la desinstalación elimina la carpeta y la entrada de «Aplicaciones».

## 5. Checksum

```
Get-FileHash .\target\release\bundle\nsis\Cloakpad_*_x64-setup.exe -Algorithm SHA256
```

Publica el hash en las notas de la versión (y opcionalmente un `SHA256SUMS.txt` como activo).

## 6. Firma de código y SmartScreen

El instalador **no está firmado**. Consecuencia: Windows SmartScreen mostrará «Windows protegió su PC / editor
desconocido» y el usuario deberá pulsar *Más información → Ejecutar de todas formas*; algunos antivirus pueden dar
falsos positivos (Cloakpad lee mandos, lista procesos y toca un driver de filtro: suena sospechoso para un heurístico).
Mitigaciones, de menos a más coste:

1. **Sin firmar + transparencia:** publicar checksum, código abierto y explicar el aviso en el README. Gratis.
2. **Azure Trusted Signing (Artifact Signing):** firma gestionada de Microsoft, de pago mensual bajo; verificación de
   identidad; la reputación SmartScreen se construye más rápido. Disponibilidad por país/entidad: comprobar vigente.
3. **Certificado de firma de código OV o EV** de una autoridad comercial (de pago anual). Desde 2023 las claves deben
   estar en hardware/HSM. EV da reputación SmartScreen casi inmediata; OV la va ganando con las descargas.
4. Enviar el instalador a Microsoft Defender («Submit a file») para corregir falsos positivos.

Para firmar con Tauri: `bundle.windows.signCommand` (o `certificateThumbprint`) en `tauri.conf.json`; no guardes
certificados ni contraseñas en el repositorio (usa variables de entorno o secretos de CI).

## 7. Publicar

Crear la versión en GitHub con la etiqueta, adjuntar el instalador y `SHA256SUMS.txt`, pegar el changelog y el hash.
**Antes de la primera publicación**: elegir la licencia ([LICENCIA-OPCIONES.md](LICENCIA-OPCIONES.md)).
No hay actualización automática: los usuarios descargan la versión nueva e instalan encima (los ajustes en
`%APPDATA%\cloakpad` se conservan).
