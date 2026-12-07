# Seguridad / Security

Cloakpad es una aplicación de escritorio para Windows que **no hace peticiones de red**, pero interactúa con dos
drivers (HidHide y ViGEmBus) y modifica la lista de dispositivos ocultos de HidHide, así que un fallo podría dejar
un mando oculto o permitir abusar de esa lista.

## Versiones con soporte

Solo la última versión publicada. El proyecto está en fase 0.x.

## Cómo informar de una vulnerabilidad

**No abras un issue público.** Usa el aviso privado de seguridad de GitHub del repositorio
(*Security → Report a vulnerability*) o contacta con el mantenedor por el medio indicado en el perfil del repositorio.
Incluye versión, pasos para reproducirlo e impacto. Responderemos lo antes posible (es un proyecto personal: sin plazos
garantizados). Pedimos no divulgarlo hasta que haya corrección.

## Fuera de alcance

Vulnerabilidades de HidHide, ViGEmBus (archivado desde nov-2023) o Windows: repórtalas a sus proyectos. Un instalador
sin firmar que SmartScreen señala no es una vulnerabilidad (ver [docs/RELEASE.md](docs/RELEASE.md)).

*English:* please do not open public issues for vulnerabilities; use GitHub's private vulnerability reporting.
