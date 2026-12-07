## Qué cambia y por qué

<!-- Describe el cambio en pocas líneas. -->

## Cómo se ha probado

- [ ] `cargo test --workspace`
- [ ] `cargo clippy --workspace` sin avisos nuevos
- [ ] Probado a mano en Windows (indica con qué mando, o «sin hardware»)

## Lista de comprobación

- [ ] Si toco texto de la UI: añadidas las claves a **los 8** idiomas (`ui/i18n`) y `I18N.selfTest()` da `ok`
- [ ] Si cambio un mensaje de Rust: actualizada su clave `m.*`/`d.*` en todos los idiomas
- [ ] Si añado un mando: está marcado como experimental hasta probarlo con hardware real
- [ ] No añade telemetría ni peticiones de red
- [ ] Documentación actualizada si procede
