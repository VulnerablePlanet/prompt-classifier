# Verificación de la auditoría de release (2026-11-05)

Fecha de verificación: **2026-12-20**
Rama analizada: `origin/claude/elegant-cannon-2vwn2j` (`f85efe7`), que solo
añadía el informe `docs/audits/2026-11-05-auditoria-release-produccion.md` y su
evidencia PNG. El informe se elaboró contra el commit `fe0efbf` (anterior a
v0.1.0); esta verificación contrasta cada hallazgo con el estado actual de
`main`.

## Resumen

- **Resueltos o ya cubiertos:** H-02, H-04, H-05, H-06, H-07, H-09, H-10,
  H-12, H-14 (código), H-18, H-19, H-20, H-21, H-22, H-23.
- **Resueltos en esta revisión:** H-11, H-16 (documentación), H-23, H-24
  (tokio/glib), H-19 (3 claves faltantes), paso `pnpm audit --prod` en CI.
- **Parciales / dependen de terceros:** H-01 (firma y pruebas en dispositivo),
  H-03 (publicación en Play Console), H-08 (cargo audit y pin de toolchain no
  automatizados), H-14 (certificado de firma Windows), H-15 (avisos de
  terceros), H-17 (E2E/dispositivo).
- **Diferidos por decisión de producto:** H-13 (log persistente/exportar
  diagnóstico) y H-15 (pantalla de licencias). No bloquean el modo local de
  v0.2.0 y añaden superficie/dependencias; se reevaluarán si se necesita
  soporte o distribución amplia.

## Detalle por hallazgo

| ID   | Estado                   | Notas                                                                                                                                                                                                                                                                                |
| ---- | ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| H-01 | Parcial (externo)        | `src-tauri/gen/android` versionado; `compileSdk/targetSdk = 36`, `minSdk = 24`, `allowBackup=false`; firma vía `key.properties`/secretos; CI compila APK y release genera APK+AAB. Falta validar en dispositivo físico, `bundletool`/16 KB y configurar secretos y Play App Signing. |
| H-02 | Resuelto                 | Comandos de detalle, listado, edición, versiones, favoritos, papelera, restauración, borrado definitivo, uso y categorías; UI de biblioteca/editor/detalle/papelera.                                                                                                                 |
| H-03 | Parcial (externo)        | `PRIVACY.md` v2 y `LICENSE` presentes. Falta publicar la URL de privacidad y completar Play Console.                                                                                                                                                                                 |
| H-04 | Resuelto                 | Sin `{@html}`; excerpt por segmentos escapados en Rust y renderizado como texto + `<mark>`.                                                                                                                                                                                          |
| H-05 | Resuelto                 | `sanitize_fts_match` cita cada término como literal FTS5; cubre `AND/OR/NOT` y errores de sintaxis.                                                                                                                                                                                  |
| H-06 | Resuelto                 | `AppBootstrap` en modo recuperación sin abortar; restauración de backup y `verify_invariants` también en `UpToDate`; tests de integración.                                                                                                                                           |
| H-07 | Resuelto                 | `tauri-plugin-sql` eliminado de Cargo, package.json, registro y capabilities.                                                                                                                                                                                                        |
| H-08 | Resuelto en su mayoría   | CI con frontend, Rust en Linux/Windows, bindings y build Android; `packageManager` fijado; añadido `pnpm audit --prod`. No se añadió `cargo audit` ni `rust-toolchain.toml` para no fijar una toolchain no instalada; CI usa stable.                                                 |
| H-09 | Resuelto                 | `path` incluye el propio id (`/1/`, `/1/3/`), migración 0003 repara datos viejos y tests de dos raíces; UI usa nombres jerárquicos.                                                                                                                                                  |
| H-10 | Resuelto                 | `vault_export`/`vault_import` en JSON con validación y UI en Ajustes; tests de ida y vuelta.                                                                                                                                                                                         |
| H-11 | Resuelto                 | Vite 7.3.8, Vitest 4.1.12, ESLint 10, jsdom 31 y overrides de `cross-spawn`/`semver`; `pnpm audit` sin vulnerabilidades.                                                                                                                                                             |
| H-12 | Resuelto                 | Tokens de color con contraste AA verificado, labels visibles en búsqueda/editor y textos accesibles.                                                                                                                                                                                 |
| H-13 | Diferido                 | `tracing_subscriber` escribe a stderr con filtro de entorno; sin log rotativo persistente ni exportación de diagnóstico. Diferido por privacidad/superficie; el modo recuperación cubre fallos de arranque.                                                                          |
| H-14 | Resuelto (código)        | Updater firmado y proceso de release; identificador `io.github.vulnerableplanet.promptvault`. La firma Authenticode de Windows depende de un certificado externo.                                                                                                                    |
| H-15 | Parcial / diferido       | `LICENSE` MIT añadido. Faltan avisos de terceros y pantalla de licencias; diferido para no inflar el alcance de v0.2.0.                                                                                                                                                              |
| H-16 | Resuelto (documentación) | `PRIVACY.md` v2 declara explícitamente que SQLite, WAL y backups se guardan sin cifrado de aplicación y dependen del cifrado del dispositivo; `threat-model.md` ya lo indicaba. SQLCipher fuera de alcance.                                                                          |
| H-17 | Parcial                  | 110 tests frontend y tests de integración Rust en CI. Sin E2E ni pruebas en dispositivo físico (requiere entorno externo).                                                                                                                                                           |
| H-18 | Resuelto                 | `StorageError`/`sqlx::Error`/`io::Error` se normalizan a códigos estables sin texto crudo ni rutas; tests.                                                                                                                                                                           |
| H-19 | Resuelto                 | Añadidas `category.insert.vanished`, `migration.path` y `search.pagination` en ES/EN con test que lo exige; el locale ya era dinámico.                                                                                                                                               |
| H-20 | Resuelto                 | `sequence` descarta respuestas obsoletas; `has_more` corregido con tests de paginación; botón «Cargar más» en la UI.                                                                                                                                                                 |
| H-21 | Resuelto                 | `taxonomy.reload()` se ejecuta tras guardar y en acciones de biblioteca.                                                                                                                                                                                                             |
| H-22 | Resuelto                 | `resolve_tags` reactiva tags en papelera con el mismo nombre antes del INSERT; tests.                                                                                                                                                                                                |
| H-23 | Resuelto                 | Solo se purgan/restauran archivos `pre-migrate-*.db`; no se crea backup en la primera instalación; tests unitarios e integración.                                                                                                                                                    |
| H-24 | Resuelto en su mayoría   | `tokio` actualizado 1.53.2 → 1.54.2; `glib` 0.22.11; `proc-macro-error` ausente. `paste` 1.0.15 permanece como aviso informativo de mantenimiento vía `specta` rc, sin actualización disponible.                                                                                     |

## Decisión sobre la rama

La rama `origin/claude/elegant-cannon-2vwn2j` solo contenía el informe y su
evidencia; no aportaba código. Se conserva esta verificación en `main` y se
elimina la rama remota tras el análisis.
