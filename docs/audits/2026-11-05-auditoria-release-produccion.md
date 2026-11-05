# Auditoría integral de release, producción y publicación en Google Play — PromptVault

| Campo                  | Valor                                                                    |
| ---------------------- | ------------------------------------------------------------------------ |
| Fecha de la auditoría  | 2026-11-05 (requisitos de plataforma consultados el 2026-11-04/05)       |
| Commit auditado        | `fe0efbf` (rama `claude/elegant-cannon-2vwn2j`, idéntica a `main` local) |
| Versión de la app      | 0.1.0 (`package.json`, `Cargo.toml`, `tauri.conf.json`)                  |
| Modo                   | Solo lectura sobre el código; este informe es el único archivo agregado  |
| Entorno de las pruebas | Linux x86_64, Rust 1.97.0, Node 22.23.4, pnpm 10.28.0, JDK 21            |
| **Veredicto**          | **NO-GO**                                                                |

> Un GO técnico futuro **no** equivale a la aprobación de Google Play ni garantiza la
> ausencia de fallos. Ninguna afirmación de este informe implica aprobación de Google.

---

## 1. Resumen ejecutivo y veredicto

PromptVault es una aplicación **local-first** (Tauri 2 + Svelte 5 + Rust + SQLite/FTS5)
para guardar y buscar prompts de IA, con Windows como plataforma primaria y Android como
secundaria. No tiene backend, cuentas, red, pagos ni SDK de terceros.

El núcleo Rust está bien estructurado (capas, transacciones por caso de uso, migrador
con checksum y backup, `clippy` estricto, 30 tests que pasan). Sin embargo, el proyecto
**no está listo para producción ni para Google Play**:

1. **No existe un artefacto Android de release verificable.** El proyecto Android
   (`src-tauri/gen/`) está excluido del repositorio, nunca se compiló un AAB, no hay
   firma, y no se pudo verificar `targetSdk` (Play exige API 36 para apps nuevas desde
   el 31-08-2026) ni la compatibilidad con páginas de 16 KB.
2. **El flujo esencial "recuperar un prompt" no está completo.** El usuario puede
   guardar y buscar, pero no puede ver el cuerpo completo, copiarlo, listar su
   biblioteca, editar, versionar ni borrar; tampoco crear categorías desde la UI.
3. **Defectos confirmados con reproducción**: inyección de HTML desde el contenido de
   los prompts en los resultados de búsqueda (P1, captura en `evidencia/`), búsquedas
   que fallan con `AND`/`OR`/`NOT` (P1), y un fallo de arranque que termina en
   `panic` + `abort` silencioso sin mensaje ni recuperación (P1).
4. **Faltan requisitos obligatorios de publicación**: política de privacidad, ficha,
   declaraciones (Data safety, clasificación de contenido) y, si la cuenta es personal
   y nueva, la prueba cerrada previa a producción.
5. **No hay CI** y la puerta de calidad documentada no es reproducible: `pnpm test` y
   `pnpm lint` fallan en un entorno limpio.

**Decisión: NO-GO.** Hay 3 bloqueantes (P0) y 7 hallazgos altos (P1). La sección 11
detalla el camino a un GO condicionado; se estiman entre 2 y 4 semanas de ingeniería
más el tiempo de prueba cerrada en Play.

---

## 2. Inventario tecnológico y mapa de arquitectura

### 2.1 Stack (versiones resueltas por los lockfiles)

| Capa            | Tecnología                                                                                       | Evidencia                                |
| --------------- | ------------------------------------------------------------------------------------------------ | ---------------------------------------- |
| UI              | Svelte 5.57.1 (Runes), TypeScript 5.9.3, Vite 7.3.6                                              | `pnpm install --frozen-lockfile`         |
| Shell nativo    | Tauri 2.12.1 (`tauri-runtime-wry` 2.12.1, wry 0.57)                                              | `Cargo.lock`                             |
| Núcleo          | Rust, edición 2021, `rust-version = 1.80`                                                        | `src-tauri/Cargo.toml`                   |
| Persistencia    | SQLite empaquetado (`libsqlite3-sys` 0.30.1, FTS5 activado) vía sqlx 0.8.6                       | `Cargo.lock`, `fts5_check.rs`            |
| Plugin SQL (JS) | `tauri-plugin-sql` 2.5.0 (registrado, **sin uso** en el frontend)                                | `lib.rs:88`, `capabilities/main.json:11` |
| Contrato IPC    | `tauri-specta` 2.0.0-rc.25 (tipos generados)                                                     | `src/lib/api/bindings.ts`                |
| Build           | pnpm (versión no fijada), Vite, tauri-cli 2.12.1                                                 | `package.json`                           |
| Android         | Sin proyecto versionado (`src-tauri/gen/` en `.gitignore:7`); `minSdk` por defecto de Tauri = 24 | `tauri-utils-2.10.1/src/config.rs:3690`  |
| CI/CD           | **Inexistente** (no hay `.github/` ni otro pipeline); solo hook `pre-commit` con lint-staged     | `.husky/pre-commit`                      |

### 2.2 Mapa de componentes

```
┌──────────────────── WebView (Svelte 5) ────────────────────┐
│ App.svelte ─ PromptCard.svelte                              │
│   │  stores: search.svelte.ts, taxonomy.svelte.ts            │
│   └─ lib/api/client.ts ──► bindings.ts (generado) ──invoke──┼──┐
│   (tauri-plugin-sql JS API: expuesta por permiso, sin uso) ──┼─┐│
└─────────────────────────────────────────────────────────────┘ ││
┌──────────────────── Proceso Rust ──────────────────────────┐  ││
│ commands/{prompt,taxonomy}.rs  ◄────────────────────────────┼──┘│
│   → services/{prompt_writer,search,category_service,tag_service}│
│   → repositories (traits) → repositories/sqlite/*            │  │
│   → infrastructure/{db (pool sqlx, WAL), migrator, clock}    │  │
│ domain/* (puro: validación, slug, sanitización FTS)          │  │
│ tauri-plugin-sql (pool propio)  ◄────────────────────────────┼──┘
└──────────────────────────────────────────────────────────────┘
       │ app_data_dir/promptvault.db (+ -wal, -shm, backups/)
       │ app_config_dir/promptvault.db  ← creado por el preload del plugin
```

Comandos IPC expuestos (`lib.rs:48-54`): `prompt_create`, `prompt_search`,
`category_create`, `category_list`, `tag_list`.

### 2.3 Datos

Esquema en `migrations/0001_initial_schema.sql` y `0002_sync_seeds.sql`: `category`
(árbol con `path` materializado), `tag`, `prompt`, `prompt_version` (inmutable),
`prompt_tag`, `usage_event`, `app_setting`, `prompt_fts` (FTS5,
`unicode61 remove_diacritics 2`), `schema_version`. Migrador propio con checksum
SHA-256 embebido por `build.rs`, backup previo (retención 3) y una transacción por
migración.

### 2.4 Flujos de negocio y estado de implementación

| Flujo                                 | Backend    | UI  | Estado                                    |
| ------------------------------------- | ---------- | --- | ----------------------------------------- |
| Guardar prompt (con tags y categoría) | Sí         | Sí  | Implementado                              |
| Buscar (FTS5, ranking, resaltado)     | Sí         | Sí  | Con defectos (H-04, H-05)                 |
| Listar biblioteca sin buscar          | No         | No  | Ausente                                   |
| Ver cuerpo completo / copiar          | No         | No  | Ausente                                   |
| Editar / versionar / restaurar        | Esquema    | No  | Ausente                                   |
| Papelera / borrar                     | Esquema    | No  | Ausente                                   |
| Favoritos / contador de uso           | Esquema    | No  | Ausente                                   |
| Crear categoría                       | Sí         | No  | Solo backend                              |
| Clasificación sugerida (RF-11)        | Stub vacío | No  | Placeholder (`classifier/mod.rs:43`)      |
| Exportar / importar                   | No         | No  | Ausente (`CaptureSource::Import` sin uso) |
| Share-sheet Android (US-03)           | No         | No  | Diferido a v1.1 (README)                  |

---

## 3. Matriz de controles

Estados: PASS · PARTIAL · FAIL · UNKNOWN · N/A.

| #    | Control                                                     | Estado       | Evidencia / comentario                                                                                                                  |
| ---- | ----------------------------------------------------------- | ------------ | --------------------------------------------------------------------------------------------------------------------------------------- |
| C-01 | Compila el núcleo Rust                                      | PASS         | `cargo test --locked` compila y ejecuta                                                                                                 |
| C-02 | Tests Rust                                                  | PASS         | 30/30: 18 unitarios, 4 `categories`, 1 `fts5_check`, 7 `tags_categories`                                                                |
| C-03 | `cargo fmt --check`                                         | PASS         | Sin diferencias                                                                                                                         |
| C-04 | `cargo clippy --all-targets -- -D warnings`                 | FAIL         | 8 errores `clippy::doc_markdown` con Rust 1.97 (sin toolchain fijado; ver H-08)                                                         |
| C-05 | `svelte-check`                                              | PASS         | 122 archivos, 0 errores, 0 warnings                                                                                                     |
| C-06 | `eslint .`                                                  | PASS         | Sin salida                                                                                                                              |
| C-07 | `prettier --check .`                                        | FAIL         | `odd/tasks/promptvault-tags-categories.md`                                                                                              |
| C-08 | Tests de frontend (`pnpm test:fe`)                          | FAIL         | `vitest`: "No test files found", exit 1 → `pnpm test` falla                                                                             |
| C-09 | Build del frontend (`vite build`)                           | PASS         | 48,48 KB JS (18,51 KB gzip)                                                                                                             |
| C-10 | Build release de escritorio (`tauri build --no-bundle`)     | PASS (Linux) | Binario de 8,1 MB; Windows (plataforma primaria) no verificado aquí                                                                     |
| C-11 | Arranque del binario release y migración inicial            | PASS (Linux) | Xvfb: esquema v1+v2, WAL, 9 tablas, backup creado                                                                                       |
| C-12 | Manejo de fallo de arranque                                 | FAIL         | Checksum alterado → `panic` en `tauri-2.12.1/src/app.rs:1444`, exit 134, sin mensaje (H-06)                                             |
| C-13 | Auditoría de dependencias npm (producción)                  | PASS         | `pnpm audit --prod`: 0 vulnerabilidades                                                                                                 |
| C-14 | Auditoría de dependencias npm (desarrollo)                  | FAIL         | 12 avisos: 2 críticos (tinypool), 1 alto (vite/launch-editor) (H-11)                                                                    |
| C-15 | Auditoría de dependencias Rust (RustSec)                    | PARTIAL      | `rsa` RUSTSEC-2023-0071 en el lockfile pero **no se compila** (`cargo tree -i rsa` vacío); avisos unmaintained/unsound informativos     |
| C-16 | Validación de entradas en IPC                               | PARTIAL      | Cuerpo, título, tags y nombres validados en Rust; sanitizador FTS incompleto (H-05)                                                     |
| C-17 | Codificación de salida / XSS                                | FAIL         | `{@html hit.excerpt}` con contenido de usuario (H-04)                                                                                   |
| C-18 | CSP                                                         | PASS         | `script-src 'self'`; bloqueó el handler inline en la reproducción                                                                       |
| C-19 | Capabilities mínimas                                        | FAIL         | `sql:default` concede `load`/`select` sin uso (H-07)                                                                                    |
| C-20 | Secretos en el repositorio                                  | PASS         | Sin claves, tokens ni keystores; `.env*` ignorado                                                                                       |
| C-21 | Transaccionalidad e integridad                              | PASS         | Tests de "sin estado parcial" (`tags_categories.rs:137,219`)                                                                            |
| C-22 | Modelo de categorías coherente con su ADR                   | FAIL         | Raíces comparten `path = "/"`; el id de la raíz no aparece en los `path` (H-09)                                                         |
| C-23 | Migraciones: checksum, backup y transacción                 | PASS         | `migrator.rs`; backup verificado en la prueba de humo                                                                                   |
| C-24 | Restauración de backups probada                             | UNKNOWN      | No hay procedimiento ni test de restauración                                                                                            |
| C-25 | Exportación / respaldo de datos por el usuario              | FAIL         | No existe (H-10)                                                                                                                        |
| C-26 | Observabilidad en producción                                | FAIL         | Sin log persistente; en Android `tracing` va a stdout, fuera de logcat                                                                  |
| C-27 | CI/CD                                                       | FAIL         | Inexistente                                                                                                                             |
| C-28 | Reproducibilidad (toolchains fijadas)                       | FAIL         | Sin `rust-toolchain.toml` ni `packageManager`; `pnpm-workspace.yaml:2` contiene un valor de relleno                                     |
| C-29 | Accesibilidad (WCAG 2 A/AA, axe-core 4.10.2)                | FAIL         | `color-contrast` (serious) en el botón Guardar y en el excerpt (H-12)                                                                   |
| C-30 | i18n de códigos de error                                    | PARTIAL      | Faltan `category.insert.vanished`, `migration.path`, `search.pagination`                                                                |
| C-31 | Proyecto Android versionado                                 | FAIL         | `src-tauri/gen/` ignorado (`.gitignore:7`)                                                                                              |
| C-32 | AAB de release firmado                                      | FAIL         | Nunca generado; sin configuración de firma                                                                                              |
| C-33 | `targetSdk` ≥ 36 (apps nuevas, desde 31-08-2026)            | UNKNOWN      | No hay proyecto Android que inspeccionar                                                                                                |
| C-34 | Páginas de 16 KB (código nativo Rust)                       | UNKNOWN      | Requiere NDK r28+ y verificación con `zipalign -P 16`                                                                                   |
| C-35 | FTS5 en Android                                             | UNKNOWN      | R-01 abierto para Android; `libsqlite3-sys` bundled compila con `-DSQLITE_ENABLE_FTS5` (`build.rs:129`), riesgo bajo pero no verificado |
| C-36 | Manifest, permisos y `allowBackup`                          | UNKNOWN      | Manifest no versionado                                                                                                                  |
| C-37 | Política de privacidad                                      | FAIL         | No existe                                                                                                                               |
| C-38 | Ficha de Play (textos, capturas, gráfico destacado)         | FAIL         | No existen; solo icono de 512×512 (`icons/icon.png`)                                                                                    |
| C-39 | Data safety / clasificación de contenido / público objetivo | UNKNOWN      | Tareas manuales en Play Console                                                                                                         |
| C-40 | Prueba cerrada previa a producción (cuenta personal)        | UNKNOWN      | Depende del tipo y la antigüedad de la cuenta                                                                                           |
| C-41 | Eliminación de cuenta                                       | N/A          | La app no crea cuentas                                                                                                                  |
| C-42 | Pagos, suscripciones, anuncios, UGC compartido              | N/A          | No implementados                                                                                                                        |
| C-43 | Licencias y avisos de terceros                              | FAIL         | No hay `LICENSE` ni `THIRD-PARTY-NOTICES`                                                                                               |
| C-44 | Firma de código y actualizador en Windows                   | FAIL         | Sin `certificateThumbprint` ni plugin updater                                                                                           |

---

## 4. Hallazgos priorizados

Formato: **ID — título** · severidad · confianza. Cada hallazgo incluye evidencia,
impacto, reproducción, solución, validación y riesgo residual.

### P0 — Bloqueantes

#### H-01 — No existe un pipeline Android de release reproducible ni un AAB verificable

- **Severidad / confianza**: P0 · Alta.
- **Evidencia**: `.gitignore:7` excluye `src-tauri/gen/` (allí viven `AndroidManifest.xml`,
  `build.gradle.kts`, la firma y `targetSdk`). `odd/tasks/promptvault-setup.md` registra
  "SDK de Android ausente". No hay keystore, `key.properties` ni configuración de firma.
  `tauri.conf.json` no tiene sección `bundle.android`. No hay evidencia de que la app se
  haya ejecutado nunca en Android.
- **Impacto**: no se puede publicar. Cada `tauri android init` regenera el proyecto desde
  la plantilla de la versión de CLI instalada, así que `targetSdk`, permisos, `allowBackup`
  y firma no quedan controlados ni trazables.
- **Reproducción**: clonar el repositorio → no hay proyecto Gradle → no se puede producir
  un `.aab` sin pasos manuales no documentados.
- **Solución**:
  1. Ejecutar `pnpm tauri android init` con NDK r28 o superior y **versionar**
     `src-tauri/gen/android` (dejar ignorados solo `build/`, `.gradle/` y `local.properties`).
  2. Fijar `compileSdk`/`targetSdk = 36` y revisar `minSdk` (Tauri usa 24 por defecto).
  3. Configurar la firma de carga leyendo `key.properties` desde secretos (nunca en git)
     y activar Play App Signing.
  4. Fijar `bundle.android.versionCode` o una estrategia monotónica (Tauri deriva
     `major*1000000 + minor*1000 + patch`).
  5. Generar el AAB con `pnpm tauri android build --aab` y validarlo con
     `bundletool dump config` (alineación `PAGE_ALIGNMENT_16K`) y `zipalign -c -P 16 -v 4`
     sobre los APK derivados.
  6. Ejecutar `fts5_check` y una prueba de humo en un dispositivo físico arm64 y en el
     emulador de 16 KB.
- **Validación**: un AAB firmado con la clave de carga, `aapt2 dump badging` que muestre
  `targetSdkVersion:'36'`, `llvm-objdump -p libpromptvault_lib.so | grep LOAD` con
  `align 2**14`, y la app arrancando y migrando en el dispositivo.
- **Riesgo residual / dependencias**: requiere SDK, NDK y JDK 21 (presente). En este
  entorno `dl.google.com` está bloqueado por la política de red, por eso no se pudo
  intentar.

#### H-02 — El flujo esencial de recuperación está incompleto (funcionalidad mínima)

- **Severidad / confianza**: P0 · Alta.
- **Evidencia**: el IPC solo expone 5 comandos (`lib.rs:48-54`). La UI (`App.svelte`)
  muestra resultados como título + fragmento de unas 24 palabras (`search.rs:27`). No
  existe un comando para leer el cuerpo de un prompt, listar sin texto de búsqueda
  (`services/search.rs:38-43` devuelve vacío), copiar, editar, borrar ni marcar
  favorito. `category_create` no tiene UI, así que el selector de categorías queda
  siempre vacío. El README promete "guardar, organizar, versionar y recuperar".
- **Impacto**: el usuario guarda prompts que no puede volver a leer ni copiar completos.
  La app incumple su propia promesa y queda expuesta a rechazo por la política de
  funcionalidad mínima de Google Play y a reseñas negativas.
- **Reproducción**: guardar un prompt de más de 30 palabras → buscarlo → el resultado
  solo muestra un fragmento; no hay acción para abrirlo o copiarlo. Con el buscador
  vacío la lista queda vacía.
- **Solución (mínimo para v1)**: `prompt_get(id)` con el cuerpo de la versión vigente;
  `prompt_list` paginado por `updated_at` (ya existe el índice `idx_prompt_list`);
  vista de detalle con "Copiar" (registrando `usage_event`); papelera; UI para crear
  categorías. Editar y versionar pueden quedar para v1.1 si la ficha no los promete.
- **Validación**: pruebas de integración de cada comando y una E2E "guardar → listar →
  abrir → copiar → borrar".
- **Riesgo residual**: el alcance funcional es una decisión de producto; si se reduce,
  hay que ajustar el README y la ficha de Play.

#### H-03 — Faltan requisitos obligatorios de publicación en Google Play

- **Severidad / confianza**: P0 · Alta para la ausencia en el repositorio; Media para
  el estado en Play Console, al que no se tuvo acceso.
- **Evidencia**: no existe política de privacidad, textos de ficha, capturas ni
  gráfico destacado. No se conoce el tipo ni la antigüedad de la cuenta de
  desarrollador.
- **Impacto**: sin política de privacidad publicada y sin las declaraciones completas,
  Play Console no permite enviar a revisión. Para cuentas **personales** creadas después
  del 13-11-2023, fuentes de terceros indican que se exige una prueba cerrada con al
  menos 12 testers durante 14 días consecutivos antes de pedir acceso a producción
  ([testerscommunity](https://www.testerscommunity.com/guides/how-many-testers-do-you-need-google-play),
  [featurebase](https://openpolicy.featurebase.app/p/google-playstore-production)).
  No se pudo confirmar en la ayuda oficial porque `support.google.com` está bloqueado
  en este entorno: hay que verificarlo en Play Console.
- **Solución**: redactar y publicar la política de privacidad en una URL estable,
  enlazarla también desde la app (pantalla "Acerca de"), y completar en Play Console
  Data safety, clasificación de contenido, público objetivo, declaración de anuncios
  (no tiene) y acceso de la app (no hay áreas restringidas). Planificar la prueba
  cerrada en el calendario.
- **Validación**: el panel de Play Console sin tareas pendientes; la URL de la política
  responde 200 y su contenido coincide con la sección 5.
- **Riesgo residual**: la revisión de Google puede pedir cambios adicionales.

### P1 — Altos

#### H-04 — Inyección de HTML desde el contenido de los prompts en los resultados de búsqueda

- **Severidad / confianza**: P1 · Alta (reproducido).
- **Evidencia**: `src/lib/components/PromptCard.svelte:10` usa `{@html hit.excerpt}`. El
  excerpt sale de `snippet(prompt_fts, …)` (`repositories/sqlite/search.rs:27`), que
  devuelve el texto **crudo** del cuerpo con `<mark>` intercalado. El comentario de la
  línea 9 ("ya viene sanitizado") es incorrecto. Prueba directa en SQLite:
  `hola <img src=x onerror=…>` se devuelve sin escapar.
- **Reproducción**: se renderizó `dist/` en Chromium con el IPC simulado y la CSP de
  `tauri.conf.json` aplicada como cabecera. Un excerpt con
  `<div style="position:fixed;inset:0">` cubrió toda la interfaz
  (`evidencia/2026-11-05-inyeccion-html-busqueda.png`). El `onerror` inline **no** se
  ejecutó gracias a `script-src 'self'`.
- **Impacto**: muchos prompts reales contienen HTML ("genera esta página: `<div>…`"),
  así que basta pegar uno de internet para romper o suplantar la UI (botones falsos,
  ocultar contenido). La CSP evita la ejecución de scripts, pero es la única barrera:
  si llegara a fallar, el atacante tendría acceso a todos los comandos IPC y al plugin
  SQL (H-07).
- **Solución**: no usar `{@html}` con datos de usuario. Opciones: (a) que FTS5 use
  marcadores no HTML (p. ej. `\u0001`/`\u0002`) y el componente los convierta en nodos
  `<mark>` escapando el resto; (b) escapar HTML en Rust antes de construir el snippet
  y conservar solo `<mark>`.
- **Validación**: test de componente (vitest + `@testing-library/svelte`) con un cuerpo
  `<img src=x onerror=…><div style=…>` que verifique texto literal y que solo existan
  nodos `<mark>`; test de Rust del mapeo del excerpt.
- **Riesgo residual**: bajo una vez corregido.

#### H-05 — Las búsquedas con `AND`, `OR` o `NOT` fallan o cambian de significado

- **Severidad / confianza**: P1 · Alta (reproducido con el mismo FTS5 y el mismo
  tokenizador).
- **Evidencia**: `domain/search.rs:13-29` conserva palabras alfanuméricas, incluidos los
  operadores de FTS5 en mayúsculas. El test `neutraliza_operadores_de_fts5` **afirma**
  que la salida contiene `AND`/`OR`/`NEAR`.
- **Reproducción** (resultados reales):
  - `NOT`, `OR`, `AND` → `fts5: syntax error near "NOT"` (y equivalentes).
  - `hola NOT`, `hola OR` → `fts5: syntax error near ""`.
  - `hola AND mundo` → interpretado como operador, no como texto.
- **Impacto**: el usuario ve "error de almacenamiento" al escribir palabras comunes en
  inglés (o al ir tecleando "OR…"), y como la búsqueda es incremental el error aparece
  mientras escribe.
- **Solución**: citar cada término como cadena FTS5 (`"término"` duplicando las comillas
  internas) y unirlos con espacio, que FTS5 interpreta como AND implícito; opcionalmente
  agregar `*` al último término para búsqueda por prefijo.
- **Validación**: casos de test con `NOT`, `OR`, `AND`, `NEAR`, `hola OR`, comillas y
  emojis contra una base real.
- **Riesgo residual**: ninguno relevante.

#### H-06 — Un fallo de arranque termina en `panic` + `abort` silencioso, sin recuperación

- **Severidad / confianza**: P1 · Alta (reproducido).
- **Evidencia**: `AppState::build` devuelve error en `setup` → Tauri hace `panic!` en
  `tauri-2.12.1/src/app.rs:1444` → con `panic = "abort"` (`Cargo.toml`, perfil release)
  el proceso muere. El manejo de `lib.rs:97-99` nunca se ejecuta.
- **Reproducción**: arrancar el binario release una vez, alterar
  `schema_version.checksum` y volver a arrancar → exit 134, solo un mensaje en stderr.
  En Windows (`windows_subsystem = "windows"`) y Android el usuario no ve nada.
- **Impacto**: cualquier error de E/S, disco lleno, base corrupta o migración fallida
  deja la app inutilizable sin explicación. En Android, Play lo contará como crash.
  Además, `verify_invariants` solo se ejecuta después de migrar
  (`migrator.rs:65-67`), así que una base dañada que ya está en la última versión no se
  detecta al arrancar.
- **Solución**: capturar el error de `AppState::build` sin propagarlo a `setup`, levantar
  una ventana en "modo recuperación" que muestre el código i18n y ofrezca restaurar el
  último backup o exportar la base, y registrar el error en un archivo de log local
  rotativo (por ejemplo `tauri-plugin-log`, que en Android escribe en logcat). Ejecutar
  `verify_invariants` y `PRAGMA quick_check` también en cada arranque.
- **Validación**: test de integración que altera el checksum y verifica la respuesta de
  recuperación; prueba manual en Windows y Android.
- **Riesgo residual**: la restauración automática debe pedir confirmación al usuario
  para no perder datos recientes.

#### H-07 — El plugin SQL expone lectura de bases arbitrarias al WebView y no se usa

- **Severidad / confianza**: P1 · Alta.
- **Evidencia**: `lib.rs:88` registra `tauri_plugin_sql`; `capabilities/main.json:11`
  concede `sql:default` = `allow-load`, `allow-select` y `allow-close`
  (`tauri-plugin-sql-2.5.0/permissions/default.toml`). El frontend no lo usa (no hay
  imports de `@tauri-apps/plugin-sql` en `src/`). `path_mapper` hace
  `PathBuf::push(<ruta del usuario>)` (`wrapper.rs:329-336`): con una ruta absoluta se
  reemplaza el directorio base, y `load` **crea** el archivo si no existe
  (`wrapper.rs:98-99`). La prueba de humo confirmó que el `preload` crea una segunda
  base vacía en `app_config_dir` (en Linux distinto de `app_data_dir`; en Windows ambos
  apuntan a `%APPDATA%\com.promptvault.app`, así que el plugin abre la **base real**).
- **Impacto**: viola el principio de mínimo privilegio declarado ("deny-by-default").
  Con cualquier ejecución de script en el WebView, se podrían leer todos los prompts y
  cualquier archivo SQLite accesible por el usuario, y crear archivos arbitrarios.
- **Solución**: quitar `tauri-plugin-sql` del `Cargo.toml`, de `lib.rs`, de
  `package.json`, el `plugins.sql` de `tauri.conf.json` y `sql:default` de las
  capabilities. sqlx ya cubre toda la persistencia.
- **Validación**: `cargo tree | grep tauri-plugin-sql` vacío; el archivo de capabilities
  generado sin permisos `sql:*`; la prueba de humo sin la base en `app_config_dir`.
- **Riesgo residual**: en Windows, comprobar que la eliminación no afecta la base
  existente (es la misma ruta y el mismo archivo).

#### H-08 — Sin CI y con una puerta de calidad no reproducible

- **Severidad / confianza**: P1 · Alta.
- **Evidencia**: no hay pipeline. `pnpm test` falla porque no hay tests de frontend
  (`vitest` sale con 1). `pnpm lint` falla por Prettier (C-07) y por `clippy` con Rust
  1.97 (8 × `doc_markdown`, por `lib.rs:29` + `-D warnings`). Los registros de
  `odd/tasks` dicen que todo pasaba con Rust 1.98 y pnpm 11 en Windows: el resultado
  depende de la máquina. No existe `rust-toolchain.toml` ni el campo `packageManager`, y
  `pnpm-workspace.yaml:2` contiene el texto literal "set this to true or false".
- **Impacto**: no hay garantía de que el artefacto publicado salga de un commit probado
  ni de que una regresión se detecte antes del release.
- **Solución**: fijar las toolchains (`rust-toolchain.toml` con la versión y los
  componentes; `"packageManager": "pnpm@x.y.z"`); corregir los 8 doc-comments y el
  Markdown; agregar `vitest --passWithNoTests` solo como transición y escribir tests
  reales; crear un workflow (por ejemplo GitHub Actions) con jobs `fmt`, `clippy`,
  `cargo test`, `svelte-check`, `eslint`, `prettier`, `vitest`, `test:bindings`,
  `pnpm audit --prod`, `cargo audit`, build de Windows y build del AAB, guardando los
  artefactos y el commit SHA.
- **Validación**: CI en verde sobre un runner limpio y protección de rama que lo exija.

#### H-09 — El `path` materializado de categorías no respeta su propio diseño

- **Severidad / confianza**: P1 · Alta.
- **Evidencia**: `category_service.rs:99-102` asigna `"/"` a **toda** raíz y calcula los
  hijos con `child_path(parent_path, id)`, de modo que el id de la raíz nunca aparece:
  la hija de la raíz 1 queda en `"/3/"`. El test lo fija como esperado
  (`tests/categories.rs:50`). ADR-035 afirma "la raíz es la única con `/`" y promete
  consultas `LIKE '/3/%'`, pero el modelo admite varias raíces (el test
  `same_name_in_different_branches_is_allowed` crea dos). `is_descendant_path(x, "/")`
  es verdadero para todo nodo, así que la futura detección de ciclos rechazaría
  cualquier movimiento. La UI muestra el path crudo: el selector renderiza
  `"/ Escritura"`, `"/ Código"`, `"/3/ Emails"` (reproducido), sin indicar el padre.
  `ORDER BY path` ordena como texto (`/10/` antes de `/9/`).
- **Impacto**: los datos persistidos quedan semánticamente incorrectos. Corregirlo
  después del lanzamiento exige una migración sobre datos reales de usuarios.
- **Solución**: `path = "/{id}/"` para las raíces y `parent.path + id + "/"` para el
  resto; una migración 0003 que recalcule los paths desde `parent_id` (CTE recursiva);
  en la UI mostrar el nombre jerárquico ("Escritura › Emails"), no ids.
- **Validación**: tests de dos raíces con hijos, de subárbol con `LIKE` y de la
  migración sobre una base con datos en el formato viejo.

#### H-10 — No hay exportación ni respaldo accesible al usuario

- **Severidad / confianza**: P1 · Media-alta.
- **Evidencia**: no hay comandos ni UI de exportar o importar. Los backups del migrador
  solo se crean cuando hay migraciones pendientes y viven en el directorio privado de
  la app (`migrator.rs:154-164`).
- **Impacto**: en una app "vault" local-first, perder el dispositivo, desinstalar o
  borrar los datos de la app significa perder todo. En Android dependerá de que la
  copia automática de Android esté activa (manifest no verificado, C-36).
- **Solución**: exportar e importar en JSON o Markdown con el diálogo de archivos del
  sistema (SAF en Android); decidir y documentar `android:allowBackup` y
  `dataExtractionRules`.
- **Validación**: test de ida y vuelta exportar → importar sobre una base vacía que
  preserve conteos, versiones, tags y categorías.

### P2 — Medios

| ID   | Hallazgo                                                                                                                                                                                                                                                   | Evidencia                              | Recomendación                                                                                                                                                 |
| ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| H-11 | Vulnerabilidades en dependencias de desarrollo: `tinypool` (2 críticas, vía vitest 3.2.7), `vite` 7.3.6 (alta: launch-editor en Windows; moderadas: `server.fs`)                                                                                           | `pnpm audit`                           | Subir a vite ≥ 7.3.7 y vitest ≥ 4.1.12. No llegan al binario (`--prod` limpio), pero sí afectan a las máquinas de desarrollo y a CI                           |
| H-12 | Accesibilidad: contraste insuficiente (axe `color-contrast`, _serious_) en el botón Guardar (blanco sobre `oklch(62% .19 255)`) y en el excerpt (`oklch(60% 0 0)`); el textarea y la búsqueda se etiquetan solo con placeholder; `u{useCount}` es críptico | axe-core 4.10.2 en viewport de 412×915 | Ajustar tokens a ≥ 4,5:1, añadir `<label>` visibles, revisar con TalkBack/Narrator y escalado de texto al 200 %                                               |
| H-13 | Observabilidad: sin log persistente; filtro por defecto en ERROR; en Android stdout no llega a logcat; sin crash reporting (coherente con la privacidad, pero sin alternativa)                                                                             | `lib.rs:60-62`                         | `tauri-plugin-log` local rotativo y un botón "exportar diagnóstico" a demanda                                                                                 |
| H-14 | Distribución en Windows: sin firma de código (alertas de SmartScreen), sin actualizador; el identificador termina en `.app` (Tauri lo desaconseja por conflicto en macOS)                                                                                  | `tauri.conf.json:5,27-31`              | Certificado de firma, `tauri-plugin-updater` con firma de actualizaciones, y decidir el identificador definitivo **antes** de publicar (en Play es inmutable) |
| H-15 | Licencias: no hay `LICENSE` ni avisos de terceros, aunque se redistribuyen dependencias MIT/Apache-2.0                                                                                                                                                     | raíz del repo                          | `cargo about` o `cargo-deny` + `license-checker`, y una pantalla de licencias                                                                                 |
| H-16 | Datos sin cifrar en reposo (prompts, backups y WAL)                                                                                                                                                                                                        | `db.rs`; RNF-11 difiere SQLCipher      | Documentarlo en la política de privacidad; evaluar SQLCipher o el keystore del SO si el producto promete "bóveda"                                             |
| H-17 | Sin tests de frontend, E2E ni de compatibilidad; no hay pruebas en dispositivos                                                                                                                                                                            | —                                      | Ver el plan de la sección 12                                                                                                                                  |

### P3 — Bajos

| ID   | Hallazgo                                                                                                                                                                           | Evidencia                                         |
| ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------- |
| H-18 | Los errores de almacenamiento envían el texto crudo de sqlx al frontend, contra lo que dice el comentario                                                                          | `errors.rs:180-192`                               |
| H-19 | Faltan 3 códigos en el catálogo i18n (`category.insert.vanished`, `migration.path`, `search.pagination`); el locale está fijo en `es`                                              | `src/lib/i18n/*.json`, `i18n/index.ts:12`         |
| H-20 | La búsqueda no descarta respuestas viejas: una respuesta lenta puede pisar a una más nueva; `has_more` da falso positivo en el borde exacto de página y no hay paginación en la UI | `search.svelte.ts:23-41`, `services/search.rs:53` |
| H-21 | Las sugerencias de tags no se recargan después de guardar (`taxonomy.reload` no se llama)                                                                                          | `App.svelte:61-66`                                |
| H-22 | Tag en `trashed` con el mismo nombre: `resolve_tags` no lo encuentra e `INSERT` viola `UNIQUE` (latente hasta que exista la papelera de tags)                                      | `repositories/sqlite/tag.rs:24-26`                |
| H-23 | `retain_last_n` borra **cualquier** archivo de `backups/`, no solo `pre-migrate-*`; en la primera instalación se respalda una base vacía                                           | `migrator.rs:170-193`                             |
| H-24 | Avisos de RustSec informativos: `paste` y `proc-macro-error` sin mantenimiento; `glib` 0.18 (solo Linux) y `tokio` 1.53.2 (`AsyncFd`) _unsound_                                    | `cargo audit`                                     |

---

## 5. Seguridad y privacidad

### 5.1 Modelo de amenaza

Sin red, sin backend y sin cuentas, la superficie relevante es: (1) contenido no
confiable que el usuario pega (prompts copiados de internet) → H-04; (2) el WebView como
frontera de privilegio hacia el IPC y los plugins → H-07 y la CSP; (3) el
almacenamiento local en un dispositivo compartido o perdido → H-16 y H-10; (4) la cadena
de suministro → H-11 y H-24.

### 5.2 Controles revisados (OWASP ASVS / MASVS, según aplique)

| Área                                              | Resultado                                                                                                                     |
| ------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| Inyección SQL                                     | PASS: todas las consultas usan parámetros; el único `format!` SQL (`tag.rs:73`) genera solo `?`                               |
| Inyección FTS                                     | FAIL parcial (H-05): provoca errores de sintaxis, no exfiltración                                                             |
| XSS / inyección de HTML                           | FAIL (H-04), mitigado por la CSP                                                                                              |
| CSP                                               | PASS: `script-src 'self'`, `connect-src` limitado a IPC; `style-src 'unsafe-inline'` permite estilos inyectados (agrava H-04) |
| Mínimo privilegio en el IPC                       | FAIL (H-07)                                                                                                                   |
| `unsafe`, `unwrap` y `panic` en código productivo | PASS: `#![forbid(unsafe_code)]` y `clippy` deny (`lib.rs:11-28`)                                                              |
| Secretos                                          | PASS: no hay ninguno; no hay claves de firma en el repositorio                                                                |
| Red y TLS                                         | N/A: la app no hace llamadas de red (verificado por código y CSP)                                                             |
| MASVS-STORAGE                                     | PARTIAL: datos en el sandbox de la app, sin cifrar; `allowBackup` sin verificar                                               |
| MASVS-PLATFORM                                    | UNKNOWN: manifest, componentes exportados y deep links no versionados (el share-sheet está diferido)                          |
| MASVS-RESILIENCE                                  | N/A para el perfil de riesgo (sin datos financieros ni DRM)                                                                   |

### 5.3 Privacidad y ciclo de vida de los datos

- **Datos tratados**: textos de prompts, títulos, tags, categorías y marcas de tiempo.
  Pueden contener **datos personales o confidenciales** que el usuario pegue (nombres,
  correos, secretos de empresa). La app no los envía a ningún lado.
- **Almacenamiento**: `app_data_dir/promptvault.db` + WAL + `backups/` (hasta 3 copias).
  En Windows, `%APPDATA%` es el perfil _Roaming_: en entornos corporativos con perfiles
  itinerantes la base puede sincronizarse a servidores de dominio. Conviene valorar
  `app_local_data_dir`.
- **Retención y eliminación**: no hay borrado en la UI (H-02). Al desinstalar en
  Android se borra todo; en Windows depende del instalador.
- **Terceros**: ninguno (no hay SDK de analítica, anuncios ni crashes).
- **Data safety (borrador sujeto a verificación)**: "no se recopilan ni comparten
  datos" es coherente con el código _siempre que_ la copia automática de Android se
  considere procesamiento del sistema y no del desarrollador. **Verificar** con la guía
  vigente de Play y con asesoría legal.
- **Puntos para revisión jurídica (no es una conclusión legal)**: si la ficha afirma
  "privado" o "seguro", debe coincidir con la falta de cifrado (H-16); obligaciones de
  información según los mercados objetivo (RGPD/UE, LGPD, leyes de LATAM); aviso de
  licencias de terceros (H-15).

---

## 6. Pruebas ejecutadas y faltantes

### 6.1 Ejecutadas en esta auditoría (seguras, locales)

| Comando / prueba                                                   | Resultado                                                         |
| ------------------------------------------------------------------ | ----------------------------------------------------------------- |
| `pnpm install --frozen-lockfile`                                   | OK                                                                |
| `pnpm check`                                                       | OK: 0 errores                                                     |
| `pnpm exec eslint .`                                               | OK                                                                |
| `pnpm exec prettier --check .`                                     | FAIL: 1 archivo                                                   |
| `pnpm test:fe`                                                     | FAIL: no hay tests                                                |
| `pnpm build`                                                       | OK                                                                |
| `pnpm audit` / `pnpm audit --prod`                                 | 12 avisos (dev) / 0 (prod)                                        |
| `cargo fmt --check`                                                | OK                                                                |
| `cargo test --locked`                                              | OK: 30/30                                                         |
| `cargo clippy --locked --all-targets -- -D warnings`               | FAIL: 8 errores (Rust 1.97)                                       |
| `cargo audit`                                                      | 1 vulnerabilidad no compilada en el binario (`rsa`) + 4 avisos    |
| `pnpm tauri build --no-bundle` (Linux)                             | OK: 3 min 58 s, binario de 8,1 MB                                 |
| Prueba de humo del binario release con Xvfb y directorios aislados | OK: migra a v2, WAL, backup; plugin SQL crea una base vacía extra |
| Checksum de migración alterado → arranque                          | FAIL: `panic`, exit 134 (H-06)                                    |
| Sanitizador + FTS5 con `AND`/`OR`/`NOT` (SQLite + la misma lógica) | FAIL (H-05)                                                       |
| Render de `dist/` en Chromium con IPC simulado + CSP real          | FAIL: HTML inyectado renderizado (H-04); script inline bloqueado  |
| axe-core 4.10.2 (WCAG 2 A/AA)                                      | 1 regla _serious_ (contraste)                                     |

### 6.2 Cobertura existente

Los tests de Rust validan el dominio (slug, validación, sanitizador) y la integración
real con SQLite (transacciones sin estado parcial, límite de tags, deduplicación,
categorías). Las aserciones validan comportamiento, no solo cobertura. Hay dos tests que
**fijan defectos como correctos**: `tests/categories.rs:50` (H-09) y
`domain/search.rs:36-41` (H-05).

### 6.3 Faltantes prioritarias

1. Tests de servicio de `SearchService` (operadores, comillas, paginación,
   `has_more`).
2. Tests de componente: `PromptCard` (escapado), `App` (validaciones, toasts), stores.
3. E2E en la app real: `tauri-driver` + WebDriver en Windows/Linux; en Android,
   instrumentación o Appium sobre el AAB firmado.
4. Migraciones: base generada por la versión N-1 con datos → abrir con la versión N.
5. Recuperación: checksum alterado, base corrupta, disco lleno, `backups/` sin permisos.
6. Rendimiento: 10 000 y 50 000 prompts (sección 7).
7. Compatibilidad: Android 7.0 (API 24) a 16, WebView del sistema desactualizado,
   arm64 + emulador de 16 KB, tablet, modo oscuro y escalado de fuente; Windows 10/11
   con y sin WebView2 preinstalado.
8. Validación del artefacto final: `aapt2 dump badging`, `bundletool`, `zipalign`,
   firma (`apksigner verify`).

---

## 7. Rendimiento, escalabilidad y confiabilidad

- **Sin mediciones**: no existen benchmarks ni métricas; no se afirma ninguna capacidad.
- **Diseño**: FTS5 con bm25 y `LIMIT` acotado (≤ 200), índices parciales para listados,
  WAL con `synchronous=NORMAL` (puede perder la última transacción ante un corte de
  energía, pero no corrompe), pool de 8 conexiones y `busy_timeout` de 5 s. Es adecuado
  para un usuario y decenas de miles de prompts, **pendiente de medición**.
- **Bundle**: frontend de 18,5 KB gzip; binario Linux de 8,1 MB (opt-level `s`, LTO).
  El tamaño del AAB no se conoce.
- **Pruebas propuestas**:
  - _Volumen_: sembrar 10k y 50k prompts de 2 KB → medir p50/p95/p99 de `prompt_search`
    (umbral propuesto p95 < 50 ms en escritorio y < 150 ms en un Android de gama media),
    `prompt_create` (p95 < 30 ms), arranque en frío (< 1,5 s en escritorio y < 2,5 s en
    Android) y tamaño de la base.
  - _Resistencia_: 1 hora de búsquedas incrementales continuas → memoria del proceso y
    del WebView estables (sin crecimiento > 10 %).
  - _Android_: Android Vitals de la prueba cerrada (ANR < 0,47 %, crashes < 1,09 % son
    los umbrales de "mal comportamiento" que publica Play; **verificar** los valores
    vigentes), batería sin trabajo en segundo plano.
  - Herramientas: `criterion` o tests con `Instant` en Rust; Android Studio Profiler y
    Macrobenchmark; `perfetto`.

---

## 8. Infraestructura, datos y CI/CD

- **Infraestructura de servidor**: N/A (no hay backend). La "operación" es la
  distribución de binarios y la compatibilidad de datos entre versiones.
- **Compatibilidad entre versiones**: el migrador es forward-only. Un usuario no puede
  volver a una versión anterior si ya migró, porque la versión vieja no conoce la
  migración nueva y **ni siquiera lo detecta**: `ensure_schema` solo mira las versiones
  que conoce, devuelve `UpToDate` y arranca contra un esquema más nuevo
  (`migrator.rs:54-67`).
  **Recomendación**: si la base declara una versión superior a la conocida, abrir en
  solo lectura o mostrar "actualiza la app".
- **Backup y restauración**: backup automático antes de migrar (PASS), pero no hay
  procedimiento ni prueba de restauración (UNKNOWN) ni backup accesible al usuario
  (H-10).
- **CI/CD**: inexistente (H-08). Controles automáticos propuestos para impedir
  publicar algo que incumpla criterios críticos:
  1. Todos los checks de calidad en verde (lista de H-08).
  2. `pnpm audit --prod` y `cargo audit` sin vulnerabilidades altas o críticas
     alcanzables.
  3. `test:bindings` (contrato IPC sin drift).
  4. AAB: `targetSdkVersion ≥ 36`, alineación de 16 KB, firma de carga presente y
     `versionCode` mayor que el publicado.
  5. Etiqueta git `vX.Y.Z` = versión de `package.json` = `Cargo.toml` =
     `tauri.conf.json`.
  6. Aprobación manual del entorno "production" antes de subir a Play.
  7. Artefactos, `mapping`/símbolos nativos y reportes conservados 90 días.

---

## 9. Requisitos de Android y Google Play aplicables (verificados 2026-11-04/05)

| Requisito                                                                                                                                                                                                            | Fuente                                                                                                  | Estado en el proyecto                                                                           |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| Apps nuevas y actualizaciones deben apuntar a **API 36** desde el 31-08-2026 (prórroga posible hasta el 01-11-2026, ya vencida)                                                                                      | [developer.android.com — target SDK](https://developer.android.com/google/play/requirements/target-sdk) | UNKNOWN (H-01)                                                                                  |
| Apps con `targetSdk ≥ 35` deben soportar **páginas de 16 KB** en 64 bits; desde el **01-02-2027** no se podrán publicar actualizaciones sin soporte. NDK r28+ alinea a 16 KB por defecto; AGP ≥ 8.5.1 empaqueta bien | [developer.android.com — page sizes](https://developer.android.com/guide/practices/page-sizes)          | UNKNOWN: la app incluye código nativo (Rust `cdylib`)                                           |
| Formato Android App Bundle + Play App Signing para apps nuevas                                                                                                                                                       | Play Console                                                                                            | FAIL (no hay AAB)                                                                               |
| Código nativo de 64 bits (`arm64-v8a`)                                                                                                                                                                               | Política de Play                                                                                        | UNKNOWN: Tauri compila los targets que se le indiquen; incluir arm64 (y x86_64 para emuladores) |
| Prueba cerrada de 12 testers × 14 días (cuentas personales nuevas)                                                                                                                                                   | Fuentes de terceros; ayuda oficial no accesible desde este entorno                                      | UNKNOWN (H-03)                                                                                  |
| Política de privacidad, Data safety, clasificación de contenido, público objetivo                                                                                                                                    | Play Console                                                                                            | FAIL / pendiente                                                                                |
| Funcionalidad mínima                                                                                                                                                                                                 | Política de Play                                                                                        | Riesgo (H-02)                                                                                   |

---

## 10. Checklist de publicación

Leyenda: ✅ verificado · ❌ falla · ⏳ tarea manual pendiente en Play Console · ❓ sin
verificar.

**Código y artefacto**

- ❌ Proyecto Android versionado y reproducible (H-01)
- ❌ AAB de release firmado con la clave de carga; clave respaldada fuera del repositorio
  (gestor de secretos + copia cifrada offline)
- ❓ `applicationId` definitivo (`com.promptvault.app`; es inmutable en Play)
- ❓ `versionCode`/`versionName` y su estrategia
- ❓ `targetSdk 36`, `compileSdk 36`, `minSdk` decidido
- ❓ Alineación de 16 KB y arm64-v8a
- ❓ Símbolos nativos (`native-debug-symbols.zip`) subidos para desofuscar crashes
- ❓ Manifest: solo los permisos necesarios (sin red, valorar quitar `INTERNET` en
  release), `allowBackup`/`dataExtractionRules` decididos, sin componentes exportados
  innecesarios
- ❌ Flujos críticos completos (H-02) y defectos P1 corregidos
- ✅ Sin secretos en el repositorio
- ✅ Icono de 512×512 disponible (`src-tauri/icons/icon.png`); mipmaps de Android generados

**Ficha y declaraciones (manual)**

- ⏳ Nombre, descripción breve (≤ 80) y completa (≤ 4000), coherentes con lo que
  realmente hace la app
- ⏳ Capturas de teléfono (y tablet si aplica) y gráfico destacado de 1024×500
- ⏳ Categoría (Productividad), idioma predeterminado, países, correo de contacto
- ⏳ Clasificación de contenido (cuestionario IARC)
- ⏳ Público objetivo (no dirigida a menores; confirmar)
- ⏳ Declaración de anuncios: "no contiene anuncios"
- ⏳ Acceso de la app: sin áreas restringidas
- ❌ Política de privacidad publicada y enlazada desde la ficha y desde la app
- ⏳ Data safety coherente con la sección 5.3
- ✅ N/A: eliminación de cuentas, pagos, suscripciones, UGC compartido, permisos
  sensibles (si el manifest final lo confirma)

**Pruebas y lanzamiento**

- ⏳ Pista de prueba interna → prueba cerrada (≥ 12 testers × 14 días si aplica) →
  solicitud de acceso a producción
- ⏳ Revisar el informe previo al lanzamiento (Pre-launch report) y Android Vitals
- ⏳ Producción con despliegue gradual (por ejemplo 5 % → 20 % → 50 % → 100 %)
- ❓ Plan para detener el despliegue (Play Console permite _halt_; no hay rollback de
  versión, solo subir un `versionCode` mayor)

---

## 11. Plan de corrección

| Orden | ID                  | Acción                                                                | Esfuerzo                  | Dependencias | Impacto                                 |
| ----- | ------------------- | --------------------------------------------------------------------- | ------------------------- | ------------ | --------------------------------------- |
| 1     | H-07                | Quitar el plugin SQL y su permiso                                     | XS (≤ 2 h)                | —            | Reduce la superficie de ataque          |
| 2     | H-04                | Excerpt sin `{@html}` + tests                                         | S (½–1 d)                 | —            | Elimina la inyección                    |
| 3     | H-05                | Citar términos FTS5 + tests                                           | S (½ d)                   | —            | Búsqueda robusta                        |
| 4     | H-08                | Fijar toolchains, arreglar lint, CI básica                            | M (1–2 d)                 | —            | Puerta de calidad confiable             |
| 5     | H-09                | Corregir `path` + migración 0003 + UI jerárquica                      | M (1–2 d)                 | 4            | Datos correctos antes de tener usuarios |
| 6     | H-06, H-13          | Modo recuperación + log local + invariantes en cada arranque          | M (2–3 d)                 | 4            | Sin crashes silenciosos                 |
| 7     | H-02                | Detalle, copiar, listar, papelera, crear categoría                    | L (4–7 d)                 | 2, 5         | Funcionalidad mínima                    |
| 8     | H-10                | Exportar / importar                                                   | M (2–3 d)                 | 7            | Evita pérdida de datos                  |
| 9     | H-01                | Proyecto Android versionado, firma, AAB, 16 KB, prueba en dispositivo | M (2–4 d)                 | 4            | Habilita la publicación                 |
| 10    | H-12, H-19          | Accesibilidad e i18n                                                  | S–M (1–2 d)               | 7            | Calidad y cumplimiento                  |
| 11    | H-03                | Política de privacidad, ficha, declaraciones, prueba cerrada          | M + 14 días de calendario | 9            | Publicación                             |
| 12    | H-11, H-14–H-17, P3 | Dependencias, firma de Windows, licencias, cifrado, resto             | Variable                  | —            | Higiene y deuda técnica                 |

---

## 12. Plan de validación y regresión

Criterio de aceptación para pasar a **GO condicionado**: todos los P0 y P1 cerrados con
evidencia en CI, y la matriz C-01…C-44 sin FAIL en los controles obligatorios (C-04,
C-07, C-08, C-12, C-17, C-19, C-22, C-25, C-27, C-28, C-31, C-32, C-37, C-38) y sin
UNKNOWN en C-33…C-36.

Suite mínima de regresión por release:

1. `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`
2. `pnpm check && pnpm lint && pnpm test && pnpm test:bindings`
3. `pnpm audit --prod && cargo audit`
4. E2E en escritorio: guardar (con tags y categoría) → listar → buscar (con `OR`,
   tildes y HTML en el cuerpo) → abrir → copiar → exportar → importar en un perfil limpio.
5. Actualización: instalar N-1, crear datos, actualizar a N → los datos están intactos,
   se creó el backup y la búsqueda funciona.
6. Android (dispositivo físico + emulador de 16 KB): instalación limpia, actualización
   sobre la versión anterior, rotación, proceso terminado en segundo plano y
   restauración, modo avión, fuente al 200 %, TalkBack.
7. Validación del AAB: firma, `targetSdk`, alineación, permisos, tamaño.

---

## 13. Despliegue, monitorización y recuperación

1. **Preparación**: etiqueta `vX.Y.Z` desde `main` con CI verde; AAB y MSI/NSIS firmados
   generados por CI; changelog.
2. **Android**: prueba interna (equipo) → prueba cerrada (≥ 14 días si aplica) →
   producción con despliegue gradual al 5 %.
3. **Señales para detener el despliegue** (Play Console → _Halt rollout_): crash rate o
   ANR por encima de los umbrales de Android Vitals; cualquier crash al arrancar (H-06);
   reseñas que reporten pérdida de datos; fallo de migración en el informe previo al
   lanzamiento.
4. **Recuperación**: Play no permite volver a una versión anterior. La "reversión" es
   publicar un `versionCode` mayor con el código anterior **y** compatible con el
   esquema ya migrado (forward-only). Por eso cada migración debe ser aditiva y probada
   antes de publicarla.
5. **Monitorización**: Android Vitals, reseñas, informe previo al lanzamiento, y en
   escritorio los logs locales exportables (H-13), ya que no hay telemetría por diseño.
6. **Posterior al despliegue**: instalar desde Play en un dispositivo limpio, crear y
   buscar un prompt, y verificar la versión mostrada.
7. **Responsables**: definir quién tiene la clave de carga, el acceso a Play Console y
   el soporte (correo de contacto de la ficha). No hay evidencia de que existan.

---

## 14. Riesgos residuales y limitaciones de la auditoría

- **Sin acceso a Play Console** ni a la cuenta de desarrollador: no se conoce su tipo,
  antigüedad ni estado.
- **`dl.google.com` y `support.google.com` están bloqueados** por la red de este
  entorno: no se pudo instalar el SDK/NDK, compilar el AAB ni leer la ayuda oficial de
  Play. Los requisitos de testers provienen de fuentes de terceros y deben confirmarse.
- **Windows (plataforma primaria) no se probó**: las pruebas de build y arranque se
  hicieron en Linux. El comportamiento de rutas (`app_config_dir` = `app_data_dir`) y
  de WebView2 debe verificarse en Windows.
- No se ejecutaron E2E sobre la app real (no hay `tauri-driver` configurado). La
  reproducción de H-04 usó el `dist/` real con IPC simulado en Chromium y la misma CSP;
  WebView2 y WebKitGTK aplican la CSP de forma equivalente, pero no se verificó en ellos.
- La reproducción de H-05 usó el FTS5 de SQLite del sistema (vía Python) con una copia
  fiel del sanitizador; el comportamiento de sintaxis de FTS5 es el mismo en la versión
  empaquetada.
- No se hicieron mediciones de rendimiento.
- Las conclusiones de privacidad y legales son **orientativas** y requieren revisión
  jurídica.
- Las decisiones D-01…D-06, D-12, D-13 y D-22…D-30 no están en el repositorio
  (`docs/decisions/README.md`); algunos requisitos (RF/RN/RNF) solo se conocen por
  referencias en el código.

---

### Anexo A — Reproducción de H-04

Se sirvió `dist/` (salida de `pnpm build`) con la cabecera
`Content-Security-Policy` copiada de `tauri.conf.json` y se definió
`window.__TAURI_INTERNALS__.invoke` para que `prompt_search` devolviera un excerpt con
`<img src=x onerror="window.__pwned=1">` y un `<div style="position:fixed;inset:0">`.
Resultado: el `<div>` se renderiza y tapa la app; `window.__pwned` sigue en `0` (la CSP
bloqueó el handler). Captura: `evidencia/2026-11-05-inyeccion-html-busqueda.png`.

### Anexo B — Reproducción de H-06

```bash
# 1) arrancar el binario release una vez (crea la base y migra)
# 2) alterar el checksum
sqlite3 "<app_data_dir>/promptvault.db" "UPDATE schema_version SET checksum='x' WHERE version=1"
# 3) arrancar de nuevo → panic en tauri/src/app.rs:1444, exit 134, sin UI
```
