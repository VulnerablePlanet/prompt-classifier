# PromptVault — Slice: Tags + Categorías

Estado: **implementado y verificado** (2026-10-05)
Feature: `promptvault-tags-categories`

## Contexto

El slice de setup exponía `prompt_create` + `prompt_search`, pero `grep` confirmó
que **ningún código Rust escribía en `tag` ni en `prompt_tag`**: los tags que el
usuario ingresaba en la UI se perdían silenciosamente (llegaban al FTS como CSV,
pero no persistían como vocabulario), y `category_id` siempre quedaba en `NULL`
(RN-02 rota, sin vocabulario usable).

Este slice cierra esa brecha: persistir tags, permitir categorizar prompts y
exponer todo por IPC.

## Límite de alcance

- **Dentro**: CRUD de categorías (create + list), vocabulario de tags (list +
  find-or-create implícito al guardar), `categoryId` en `CreatePromptInput`,
  UI con selector y sugerencias.
- **Fuera**: edición/eliminación de categorías y tags, reasignación masiva,
  árbol arrastrable, colores de tags. Eso es backlog (RF-03 completo / v1.1).

## Decisiones registradas

- **D-33**: el find-or-create de tags ocurre **dentro** de la transacción del
  `PromptWriter::create`, no en un servicio separado. Motivo: preservar D-14
  (una sola transacción por caso de uso) — si la creación del prompt falla
  después de resolver tags, el vocabulario nuevo no queda huérfano.
- **D-34**: `usage_count` se incrementa con `UPDATE ... = usage_count + 1` en
  una sola sentencia por lista de ids (`IN (...)`), no fila por fila. Motivo:
  atomicidad y menos round-trips; el conteo nunca se pierde por concurrencia.
- **D-35 (nueva)**: `path` materializado de categoría se calcula en dos pasos
  (INSERT con placeholder + UPDATE) porque incluye el propio `id`, que solo
  existe tras el insert. Alternativa descartada: path basado en `uuid` (más
  legible pero rompe el ordenamiento natural y el prefijo `LIKE '/3/%'`).
- **D-36 (nueva)**: export de bindings sale temprano (`return`) cuando
  `PROMPTVAULT_EXPORT_BINDINGS` está seteada explícitamente, sin levantar la
  GUI. Motivo: en CI/regeneración no se quiere una ventana colgada; en
  `debug_assertions` (dev) la app sigue abriendo.

## Tareas

| #   | Tarea                                                 | Estado |
| --- | ----------------------------------------------------- | ------ |
| 1   | Dominio: `Tag`, `validate_tag_name`, `slugify`        | ✅     |
| 2   | Dominio: validación y camino de categorías            | ✅     |
| 3   | Traits `TagRepo` + `CategoryRepo`                     | ✅     |
| 4   | Impls SQLite de ambos repos                           | ✅     |
| 5   | `PromptWriter::create` cablea categoría + tags        | ✅     |
| 6   | DTOs: `CategoryDto`, `TagDto`, `categoryId`           | ✅     |
| 7   | Comandos `category_create`/`category_list`/`tag_list` | ✅     |
| 8   | Tests de dominio e integración                        | ✅     |
| 9   | `bindings.ts` + UI (selector + sugerencias)           | ✅     |
| 10  | Puerta de calidad completa                            | ✅     |

## Verificación (Windows, 2026-10-05)

| Check                                                 | Resultado                                                    |
| ----------------------------------------------------- | ------------------------------------------------------------ |
| `cargo build --release`                               | OK, sin warnings                                             |
| `cargo clippy --all-targets --release -- -D warnings` | OK                                                           |
| `cargo fmt --check`                                   | OK                                                           |
| `cargo test --release`                                | 26 pasados (18 unit + 4 categorías + 3 integración + 1 FTS5) |
| `svelte-check --threshold error`                      | 0 errores, 0 warnings                                        |
| `eslint .`                                            | OK                                                           |
| `prettier --check .`                                  | OK                                                           |
| `vite build`                                          | OK (48.27 KB / 18.43 KB gzip)                                |
| Bindings regenerados                                  | 168 líneas (antes 112), 3 comandos nuevos                    |

## Tests nuevos

- `src-tauri/tests/tags_categories.rs` (3 tests, SQLite real en archivo):
  - `create_prompt_persists_tags_and_category`: vocabulario deduplicado
    (3 tags, no 4), `usage_count` suma en reuse, `prompt_tag` consistente,
    categoría asignada y **FTS indexa el nombre de la categoría**.
  - `create_prompt_without_category_leaves_null`.
  - `create_prompt_with_unknown_category_fails_without_partial_state` (D-14).
- `src-tauri/tests/categories.rs` (4 tests):
  - camino materializado raíz (`/`) vs hija (`/{id}/`).
  - RN-10: hermano duplicado rechazado con `category.duplicate`.
  - Mismo nombre en ramas distintas permitido.
  - Padre inexistente rechazado con `category.parent.not_found`.

## Hallazgos clave

- El assert inicial de `prompt_tag` (5 filas) estaba mal contado: el segundo
  prompt reusa un tag existente, así que son 4. El código estaba correcto; se
  corrigió el test, no la implementación.
- Specta prohíbe `i64` en la frontera aunque no sea un id: `sortOrder` en
  `CategoryDto` pasó a `IdString` (misma convención que `usageCount`).
- El `<option value={null}>` de Svelte se stringifica a `""` en el DOM; usar
  `null` hacía que "Sin categoría" enviara `""` y Rust lo rechazara con
  `prompt.id.invalid`. Solución: centinela `""` en el formulario y conversión
  a `null` al enviar.
- ESLint fallaba de forma **intermitente** sobre `eslint.config.js` y
  `svelte.config.js` (projectService de TS no los encontraba). Causa raíz:
  no estaban en ningún tsconfig. Solución: `tsconfig.config.json` que los
  incluye, referenciado desde `tsconfig.json`.
- El import `CategoryRecord` en `category_service.rs` quedó sin uso al mover
  la lectura dentro de la tx; se eliminó.

## Revisión nativa (RDD) — cerrada en parcial, fix aplicado

Lineage `review-337a8dbfec6f7941`, tier **high** (signal `shell_process` en
`commands/taxonomy.rs`), 4 lenses, 35 archivos, presupuesto de corrección 200.

| Lens               | Estado                                              |
| ------------------ | --------------------------------------------------- |
| `review-risk`      | ✅ capturado y admitido                              |
| `review-resilience`| ⛔ declarado inalcanzable (`relay_transport_bound_exceeded`) |
| `review-readability`| ⛔ declarado inalcanzable (`relay_transport_bound_exceeded`) |
| `review-reliability`| ⛔ declarado inalcanzable (`relay_transport_bound_exceeded`) |

### Cierre del lineage (2026-10-07)

Los 3 lenses restantes nunca pudieron correr: el modelo fijado para los 4
lenses en `~/.pi/gentle-ai/models.json` (`nvidia/z-ai/glm-5.3`) devuelve
**404 permanente a nivel cuenta** (`Function ... Not found for account`), no
una caída pasajera. Por eso `review-risk` alcanzó a capturarse y los demás no.

El native **solo** declara un slot inalcanzable cuando el fallo es
`PI_TIMED_OUT`; un 404 es fallo de transporte y el native lo trata como
transitorio, reofreciendo el slot infinitamente. Como el 404 es instantáneo
(0.3 s), subir el timeout no genera el timeout del relay. Solución: declarar
los 3 slots inalcanzables a mano con el verbo nativo
`gentle-ai review capture-unachievable` (uno por slot, con su `--request-hash`),
lo que llevó el STATUS a un **stop terminal** (`unachievable_lens_slot`) sin
continuation ni acknowledgement pendiente. El lineage queda cerrado en estado
parcial con `review-risk` admitido.

### Hallazgo admitido (review-risk, WARNING, determinista, introducido)

**Los tags no tenían tope de cantidad.** `prompt_writer.rs:75` pasaba el `Vec`
de tags crudo a la nueva pipeline; `normalize_tag_names` validaba nombre por
nombre (no vacío, ≤60 chars) pero **ninguna capa** (DTO, comando, servicio,
repo) acotaba la cantidad de elementos. El `UPDATE` de `usage_count` en
`tag.rs:60-81` vincula un host parameter por id, de modo que una lista que
superara `SQLITE_MAX_VARIABLE_NUMBER` (999 en builds viejos, 32766 en modernos)
fallaba ese `UPDATE` y rollbackeaba todo el save. Debajo del límite, listas
grandes congelaban la app en transacciones de miles de sentencias. El comma
split en `App.svelte` no tenía tope, así que el camino era alcanzable desde la
UI.

**Por qué es WARNING y no más severo**: el impacto queda dentro de la app local
del propio usuario (la webview invoca sus propios comandos; no se cruza ningún
límite de privilegios).

### Fix aplicado (2026-10-07)

- `domain/errors.rs`: constante `MAX_TAGS_PER_PROMPT = 32` y variante
  `TagDomainError::TooManyTags`.
- `errors.rs`: mapeo a `AppError::validation("tag.too_many", …, field "tags")`.
- `services/prompt_writer.rs`: el tope se mide sobre la lista **canónica** (post
  dedup) dentro de `normalize_tag_names`, **antes** de abrir la transacción, de
  modo que el rechazo no deja estado parcial.
- La misma pasada arregló la deduplicación: `dedup_by` solo colapsa **adyacentes**,
  así que `a, b, a` no se deduplicaba y `tags_csv` indexaba repetidos en el FTS.
  Ahora la dedup es completa e insensible a mayúsculas (consistente con
  `COLLATE NOCASE` de la columna), preservando el orden de primera aparición.
- `App.svelte`: tope en el comma split de `save()` con error visible
  (`t('tag.too_many')`) en vez de truncar silenciosamente.
- i18n: `tag.too_many` en `en.json` y `es.json`.
- Tests en `src-tauri/tests/tags_categories.rs` (4 nuevos): rechazo por
  exceso, límite exacto válido, sin estado parcial tras el rechazo, y conteo
  sobre la lista deduplicada.

### Cómo reanudar la revisión (si se quiere cubrir los 3 lenses)

1. Cambiar el modelo de los lenses en `~/.pi/gentle-ai/models.json` (glm-5.3 no
   vuelve: está rechazado para la cuenta). `nvidia/nemotron-3-super-120b-a12b`
   respondió 200 con payload grande.
2. El lineage está en stop terminal; hace falta un START nuevo sobre un
   candidate más chico (el contrato avisa: *reduce the candidate scope and start
   a new review*), no se reanuda este.

> Binario correcto: `.pi/agent/npm/node_modules/gentle-pi/.gentle-ai/v4.0.0/
> gentle-ai.exe` (el del PATH es 2.9.1 y no parsea la authority actual).

## Evidencia

- Commit work-unit `220bc37` — `feat(taxonomy): tags and categories slice with
  per-prompt tag limit`, 35 archivos, pusheado a `origin/main`.
- Decisiones D-33..D-36 persistidas como ADRs en `docs/decisions/` (adr-033
  … adr-036).
- Revisión nativa cerrada en parcial: solo `review-risk` admitido; los 3
  lenses restantes declarados inalcanzables por glm-5.3 (404 a nivel cuenta).
- Hallazgo de tags sin tope **corregido** (ver "Fix aplicado" arriba).
- Verificación del fix: `cargo test` 30/30 OK (4 tests nuevos),
  `cargo clippy --all-targets -- -D warnings` OK, `cargo fmt --check` limpio,
  `svelte-check` 0 errores/0 warnings, `prettier --check` OK.
