# Changelog

Todos los cambios notables de PromptVault se documentan en este archivo.
El formato sigue [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y el proyecto usa [Versionado Semántico](https://semver.org/lang/es/).

## [No publicado]

### Añadido

- Rediseño de interfaz profesional y móvil primero: shell responsive con navegación lateral/bottom nav, biblioteca con tarjetas rediseñadas, detalle full-screen en móvil con botón primario «Copiar prompt» fijo, y nuevos tokens de diseño en `src/app.css` (ADR-038).
- Variables de plantilla `{{nombre}}`: detección en el detalle, relleno guiado antes de copiar con vista previa compilada y conservación de marcadores vacíos.
- Historial de versiones enriquecido: etiquetas de tipo de cambio (`inicial`, `edición`, `restauración`, `importación`) y comparación línea a línea bajo demanda respecto a la versión anterior.
- Biblioteca local con búsquedas guardadas (hasta 8) y prompts recientes (hasta 6) persistidos en el dispositivo; el buscador admite aplicar y eliminar criterios guardados.
- Guardado de borradores: aviso de cambios sin guardar al abrir otro prompt, con opción de seguir editando o descartar y abrir; `Ctrl+Enter` sigue guardando y `beforeunload` protege la salida.
- Navegación del detalle integrada en el historial del navegador: se cierra con su botón, `Escape` o el gesto/atrás del sistema.
- Base de documentación para el Modo Comunidad opt-in (no activo en esta versión): ADR-038…ADR-044, modelo de amenazas T-01…T-20, esqueleto OpenAPI `/v1` y borrador de privacidad v2 que mantiene intactas las garantías del modo local.
- Flag de compilación `FEATURE_FLAGS.communityMode` desactivado; Ajustes muestra el Modo Comunidad como «Próximamente» sin formularios de cuenta ni conexiones de red nuevas.

### Corregido

- El primer arranque ya no falla de forma intermitente al crear la base de datos: el migrador usa una sola conexión de principio a fin, en lugar de repartir las migraciones entre varias del pool con el esquema desactualizado en memoria.

## [0.1.1] - 2026-12-20

Primera versión con actualizaciones automáticas en escritorio. Disponible en [GitHub Releases](https://github.com/VulnerablePlanet/prompt-classifier/releases/tag/v0.1.1).

### Añadido

- Actualizaciones in-app en escritorio (Windows, Linux y macOS) con `tauri-plugin-updater`: comprobación manual desde Ajustes y automática al iniciar (como máximo una vez cada 24 h y desactivable), aviso de nueva versión, descarga con progreso, verificación de firma de los artefactos e instalación y reinicio siempre bajo confirmación del usuario.
- En Android e iOS no hay updater in-app: la sección de Actualizaciones enlaza a GitHub Releases para descargar la versión nueva.
- El workflow de release firma los instaladores de escritorio y publica `latest.json` con las firmas `.sig` como canal de actualizaciones.

### Corregido

- Restaurar una versión revierte la transacción si falla la lectura de categorías, y la recuperación automática de respaldos serializa ejecuciones concurrentes para evitar restauraciones simultáneas.

### Notas de la versión

- v0.1.1 es la primera base actualizable: quien tenga v0.1.0 debe instalar v0.1.1 manualmente; las versiones posteriores (v0.1.2+) llegarán por el updater integrado.
- Las actualizaciones se descargan desde GitHub Releases y se verifican con la firma incluida en la app; nunca se instalan sin que el usuario lo confirme.
- El APK de Android sigue firmado con la clave de release (esquema v2/v3).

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

[0.1.1]: https://github.com/VulnerablePlanet/prompt-classifier/releases/tag/v0.1.1
[0.1.0]: https://github.com/VulnerablePlanet/prompt-classifier/releases/tag/v0.1.0
