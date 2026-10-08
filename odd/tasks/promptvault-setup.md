# PromptVault — Setup inicial ejecutable

Estado: **completo** · Fase: 5 (setup ejecutable) · Plataforma primaria verificada: Windows.

Resuelve el cierre del diseño (FASE 1–4) con un vertical slice que compila: crear y
buscar prompts, con migraciones SQLite + FTS5 y contrato IPC tipado de punta a punta.

## Contexto del entorno

- Node v22.22.3, pnpm 11.20.0, Rust 1.98 — OK.
- **SDK de Android ausente** (`ANDROID_HOME` vacío, sin `java`, sin target
  `aarch64-linux-android`). No bloquea el setup; los pasos exactos quedan en `README.md`.
- R-01 (FTS5 en SQLite bundled) se resuelve con un test de `sqlite_compileoption_used`.

## Tareas

1. [x] Inicializar repo + estructura base del monorepo
2. [x] Scaffold frontend Svelte 5 + Vite + TS
3. [x] Scaffold src-tauri (config, capabilities deny-by-default, build.rs)
4. [x] Infraestructura Rust: pool, PRAGMAs, migrador + migración 0001/0002 + check FTS5
5. [x] Dominio, repositorios y servicios (vertical slice prompt)
6. [x] Contrato IPC tauri-specta + consumo tipado en Svelte 5
7. [x] Calidad y verificación: clippy, eslint, svelte-check, tests, build

## Verificación final (Windows, 2026-10-04)

| Check                                                 | Resultado                                           |
| ----------------------------------------------------- | --------------------------------------------------- |
| `cargo build --release`                               | OK, sin warnings                                    |
| `cargo clippy --all-targets --release -- -D warnings` | OK                                                  |
| `cargo fmt --check`                                   | OK                                                  |
| `cargo test --release`                                | 5 pasados (4 sanitización FTS5 + 1 FTS5 disponible) |
| `pnpm check` (svelte-check)                           | 0 errores, 0 warnings                               |
| `eslint .`                                            | OK                                                  |
| `prettier --check .`                                  | OK                                                  |
| `vite build`                                          | OK (120 módulos, 16.66 KB gzip)                     |
| App arrancando                                        | OK: abre DB y verifica esquema `UpToDate`           |
| `bindings.ts` generado                                | OK, 112 líneas, commiteado                          |

## Hallazgos clave (lecciones del setup)

- **`build.rs` debe llamar a `tauri_build::try_build(Attributes::new())`**. Sin eso no se
  embebe el manifiesto de Common-Controls v6 y TODO binario (app y `cargo test`) muere con
  `STATUS_ENTRYPOINT_NOT_FOUND` / `TaskDialogIndirect` antes de `main()`. Documentado en
  `README.md` (troubleshooting).
- **Specta prohibe `i64`/`usize` en DTOs** (pérdida de precisión en JS). Se introdujo
  `IdString` en `dto/prompt.rs`: ids, contadores, versiones y paginación cruzan la frontera
  como `string`. En Rust la conversión es `From<i64>`; en TS es `string` directo.
- **El cliente IPC mapea `{status, data}` de tauri-specta al `Result<T,E>` del frontend**
  (D-19), de modo que los stores operan sobre valores y nunca try/catch.
- **R-01 cerrado en escritorio**: `fts5_check.rs` prueba CREATE/INSERT/MATCH contra el
  SQLite bundled y pasa. En Android queda pendiente del build del plugin.
- **ESLint** necesita `svelte-eslint-parser` para `.svelte` y `.svelte.ts` (runes), con
  `tseslint.parser` como parser interno; `.ts`/`.js` usan TS plano.

## Criterios de cierre

- `pnpm install` y `cargo check` verdes.
- `cargo test` pasa (incluido el test de FTS5 disponible).
- Un comando `#[tauri::command]` funcional consumido desde Svelte 5 con tipos generados.
- `tauri.conf.json` con capabilities mínimas (deny-by-default).

## Notas de diseño (no reabrir)

Decisiones D-01…D-30 (de las fases 1–4) migradas a `docs/decisions/` en la
medida que hay evidencia: **D-07…D-21 sí** están en el código y se persistieron
como `adr-007…adr-021` (ver el `README.md` del directorio). **D-01…D-06,
D-12, D-13 y D-22…D-30 no tienen ninguna referencia en este repo** — los
documentos de las fases 1–4 nunca se commitearon acá, así que quedan pendientes
hasta que se recuperen esas fuentes; no se reconstruyeron a ciegas para no
inventar decisiones.

## Evidencia

- Work-unit commit: `3825dd8` (`feat: setup inicial ejecutable de PromptVault (FASE 5)`),
  116 archivos, 11 319 inserciones, rama `main`.
