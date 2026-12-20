# Changelog

Todos los cambios notables de PromptVault se documentan en este archivo.
El formato sigue [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y el proyecto usa [Versionado Semántico](https://semver.org/lang/es/).

## [0.1.0] - 2026-12-20

Primera release pública. Disponible en [GitHub Releases](https://github.com/VulnerablePlanet/prompt-classifier/releases/tag/v0.1.0).

### Añadido

- Captura y edición versionada de prompts con historial inmutable de versiones y restauración a versiones anteriores.
- Búsqueda de texto completo con SQLite FTS5 y ranking BM25, resaltado seguro por segmentos, filtro por categoría jerárquica, favoritos y papelera.
- Árbol materializado de categorías editable desde la UI y vocabulario de etiquetas ordenado por uso.
- Copia rápida al portapapeles con registro de usos idempotente.
- Respaldo portable en JSON (exportación e importación idempotentes), verificación de integridad al arranque y recuperación automática desde el último respaldo si falla la base local.
- Distribución para Windows x64 (`.exe`/`.msi`), Linux x64 (`.AppImage`/`.deb`/`.rpm`), macOS universal (`.dmg`) y Android 7.0+ (`.apk`/`.aab`).
- Workflows de CI (frontend, Rust en Linux y Windows, sincronía de bindings IPC y build Android) y de release por tag `v*`.
- Política de privacidad bilingüe en [PRIVACY.md](PRIVACY.md).

### Notas de la versión

- Los builds de escritorio no están firmados con certificado de código: Windows SmartScreen y macOS Gatekeeper muestran advertencias en la primera ejecución (ver instrucciones en las notas de la release).
- El APK de Android está firmado con la clave de release (esquema v2/v3).
- Aún no hay actualizaciones automáticas desde la aplicación: las versiones nuevas se descargan manualmente.
- Los datos residen solo en una base SQLite local; desinstalar la app los elimina, así que conviene exportar un respaldo JSON antes.

[0.1.0]: https://github.com/VulnerablePlanet/prompt-classifier/releases/tag/v0.1.0
