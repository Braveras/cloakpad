> **Decisión tomada (2026-12-07): MIT o Apache-2.0, a elección del usuario.** El resto del documento se conserva como histórico.

# Elegir licencia para Cloakpad

**Pendiente de decisión del dueño.** No hay fichero `LICENSE`: mientras no exista, el código es «todos los derechos
reservados» y nadie más puede legalmente usarlo, modificarlo ni redistribuirlo, aunque el repositorio sea público.
Esto no es asesoramiento legal.

Hechos que condicionan la elección:

* Dependencias directas (Rust): `hidapi` (crate MIT; la biblioteca C subyacente admite licencia BSD), `vigem-client` (MIT), `windows-sys`
  (MIT/Apache-2.0), `tauri` (MIT/Apache-2.0), `serde` (MIT/Apache-2.0). Por lo que sé (no verificado con herramienta) son compatibles con cualquiera de las
  opciones de abajo. Conviene pasar `cargo license` o `cargo deny` antes de publicar para confirmarlo con el árbol completo.
* La fuente Inter incluida va con SIL OFL 1.1 (`ui/fonts/OFL.txt`): se puede redistribuir dentro de cualquier licencia.
* HidHide y ViGEmBus **no** se incluyen ni enlazan: son programas externos que el usuario instala. (ViGEmBus es
  de licencia propia/BSD-3 y está archivado; no afecta a la del proyecto.)

## Opciones

### 1. MIT (o MIT OR Apache-2.0)
* **Pros:** muy corta y conocida; máxima adopción; cualquiera puede usarlo, incluso en productos cerrados; encaja
  con el ecosistema Rust (la combinación `MIT OR Apache-2.0` es la convención). Apache-2.0 añade concesión explícita de patentes.
* **Contras:** nada impide que alguien haga un derivado cerrado y comercial sin devolver mejoras; sin protección
  de la marca «Cloakpad» más allá de la ley de marcas.
* **Elige esto si** quieres que se use y se mejore sin fricción y no te importa que haya forks propietarios.

### 2. GPL-3.0 (o AGPL-3.0)
* **Pros:** copyleft fuerte: cualquier derivado distribuido debe publicar su código con la misma licencia; protege
  contra apropiación cerrada. GPL-3.0 incluye cláusula de patentes. (AGPL solo añade obligaciones por uso en red: aquí irrelevante.)
* **Contras:** desanima a empresas y a quien quiera integrarlo en software no GPL; algunos colaboradores la evitan;
  mezclar con dependencias solo-Apache-2.0/MIT es válido, pero no al revés.
* **Elige esto si** te importa que las mejoras vuelvan a la comunidad.

### 3. MPL-2.0
* **Pros:** copyleft **por fichero**: quien modifique tus ficheros debe publicar esos cambios, pero puede combinarlos
  con código propio cerrado. Término medio entre MIT y GPL; compatible con GPL y con Apache; incluye patentes.
* **Contras:** menos conocida; a veces confunde el límite «por fichero»; menor adopción en proyectos pequeños.
* **Elige esto si** quieres mejoras de vuelta sin cerrar la puerta al uso en proyectos mixtos.

## Recomendación orientativa

Para una utilidad pequeña de escritorio que quiere comunidad y contribuciones de mandos nuevos: **MIT OR Apache-2.0**.
Si prefieres que los forks sigan abiertos: **GPL-3.0**.

## Pasos una vez decidido

1. Crear `LICENSE` (y `LICENSE-APACHE` si es doble) en la raíz.
2. Añadir `license = "..."` en el `Cargo.toml` de cada crate y `"copyright"` en `tauri.conf.json` > `bundle`.
3. Sustituir el bloque «[PENDIENTE]» de `README.md` y `README.es.md`.
4. Si hay otros contribuyentes además del dueño, decidir ya si hará falta un acuerdo de contribución o sólo «inbound = outbound».
