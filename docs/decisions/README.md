# ADRs de PromptVault

Registro de decisiones de arquitectura. Cada ADR documenta **una** decisión,
su contexto y las alternativas que se descartaron.

## Convenciones

- Un ADR por decisión, numerado con el ID de la decisión original (`D-xx` →
  `adr-0xx.md`).
- **Las decisiones no se editan**: si una queda obsoleta, se marca `Superceded`
  y se escribe un ADR nuevo que la reemplaza, apuntando hacia atrás.
- Estado posible: `Aceptada`, `Superceded`, `Obsoleta`.

## Registro

### Slice de setup (FASE 5)

| ADR                   | Decisión                                            | Estado   |
| --------------------- | --------------------------------------------------- | -------- |
| [adr-007](adr-007.md) | D-07 — enteros como `IdString` en la frontera IPC   | Aceptada |
| [adr-008](adr-008.md) | D-08 — sello ISO-8601 UTC con milisegundos          | Aceptada |
| [adr-009](adr-009.md) | D-09 — FTS5 alimentado por campos denormalizados    | Aceptada |
| [adr-010](adr-010.md) | D-10 — categorías como árbol con ruta materializada | Aceptada |
| [adr-011](adr-011.md) | D-11 — `body_preview` acotado para listas           | Aceptada |
| [adr-014](adr-014.md) | D-14 — una transacción por caso de uso              | Aceptada |
| [adr-015](adr-015.md) | D-15 — adaptadores IPC delgados                     | Aceptada |
| [adr-016](adr-016.md) | D-16 — dominio puro, sin conocer la infra           | Aceptada |
| [adr-017](adr-017.md) | D-17 — la SQL vive detrás de los repositorios       | Aceptada |
| [adr-018](adr-018.md) | D-18 — contrato IPC tipado con tauri-specta         | Aceptada |
| [adr-019](adr-019.md) | D-19 — errores tipados con `code` estable           | Aceptada |
| [adr-020](adr-020.md) | D-20 — migraciones apénd-only + checksum + backup   | Aceptada |
| [adr-021](adr-021.md) | D-21 — reloj inyectable y determinista              | Aceptada |

### Slice de tags + categorías

| ADR                   | Decisión                                            | Estado   |
| --------------------- | --------------------------------------------------- | -------- |
| [adr-033](adr-033.md) | D-33 — find-or-create de tags dentro de la tx       | Aceptada |
| [adr-034](adr-034.md) | D-34 — `usage_count` en un solo `UPDATE … IN (...)` | Aceptada |
| [adr-035](adr-035.md) | D-35 — `path` materializado en dos pasos            | Aceptada |
| [adr-036](adr-036.md) | D-36 — export de bindings sale temprano en CI       | Aceptada |

### Cierre de XSS en resultados de búsqueda

| ADR                   | Decisión                                        | Estado   |
| --------------------- | ----------------------------------------------- | -------- |
| [adr-037](adr-037.md) | D-37 — el excerpt viaja como segmentos, no HTML | Aceptada |

### Rediseño de UI (Fase 1) y Modo Comunidad opt-in (Fase 0)

| ADR                   | Decisión                                                              | Estado   |
| --------------------- | --------------------------------------------------------------------- | -------- |
| [adr-038](adr-038.md) | D-38 — sistema de diseño formal y navegación móvil primero            | Aceptada |
| [adr-039](adr-039.md) | D-39 — Modo Comunidad opt-in con aislamiento de red                   | Aceptada |
| [adr-040](adr-040.md) | D-40 — backend Rust + Axum + SQLx + PostgreSQL bajo `server/`         | Aceptada |
| [adr-041](adr-041.md) | D-41 — auth con Argon2id, refresh rotativo y validación estricta      | Aceptada |
| [adr-042](adr-042.md) | D-42 — sync local-first con SQLite, tombstones y versiones inmutables | Aceptada |
| [adr-043](adr-043.md) | D-43 — publicación por snapshot inmutable y moderación posterior      | Aceptada |
| [adr-044](adr-044.md) | D-44 — privacidad v2: modo local intacto y comunidad opt-in           | Aceptada |
| [adr-045](adr-045.md) | D-45 — backend `/v1` implementado y contrato HTTP precisado           | Aceptada |
| [adr-046](adr-046.md) | D-46 — guardados, estrellas y perfil de Comunidad                     | Aceptada |

## Pendientes (sin fuente en este repositorio)

Las decisiones **D-01…D-06, D-12, D-13 y D-22…D-30** pertenecen a las fases
1–4 del diseño, cuyos documentos **no están en este repositorio**. No hay
ninguna referencia a ellas en el código actual, por lo que no se pueden migrar
sin inventar su contenido.

Cuando esos documentos estén disponibles, cada decisión se escribe como su
propio ADR siguiendo el formato de los existentes. No se completan a ciegas:
un ADR es el registro de una decisión que alguien tomó, no una
reconstrucción post-hoc presentada como original.
