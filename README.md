# PromptVault

Clasificador de prompts de IA **local-first**: guardar, organizar, versionar y recuperar
prompts sin depender de la nube. Privacidad por diseño (RNF-02): nada sale del dispositivo.

## Stack

| Capa          | Tecnología                                                |
| ------------- | --------------------------------------------------------- |
| UI            | Svelte 5 (Runes) + TypeScript                             |
| Desktop/móvil | Tauri 2                                                   |
| Núcleo        | Rust (capas: commands → services → repositories → SQLite) |
| Persistencia  | SQLite vía `sqlx` (migraciones versionadas + FTS5)        |
| Contrato IPC  | `tauri-specta` (tipos generados, sin drift)               |
| Build         | pnpm + Vite + tauri-cli                                   |

## Requisitos

### Windows (primario)

- **Node.js** ≥ 20 y **pnpm** ≥ 9
- **Rust** (stable) con MSVC toolchain
- **WebView2 Runtime** (preinstalado en Windows 10/11)

### Linux (CI o desarrollo)

`cargo test`/`clippy` compilan Tauri, que enlaza GTK y WebKitGTK del sistema. En
Debian/Ubuntu:

```bash
sudo apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev \
  libayatana-appindicator3-dev libsoup-3.0-dev pkg-config build-essential
```

### Android (secundario)

> ⚠️ El SDK de Android **no es necesario** para desarrollar en Windows. Se requiere solo
> para compilar el APK/AAB. `tauri android` inicializa lo que falte la primera vez.

- **JDK 21** (obligatorio para AGP 8.x; Gradle falla con versiones anteriores)
- **Android SDK** + **Build Tools** + **NDK** (la versión exacta la elige `tauri android init`)
- Variables de entorno: `ANDROID_HOME` (o `ANDROID_SDK_ROOT`) y `JAVA_HOME` apuntando a JDK 21
- Target de Rust: `rustup target add aarch64-linux-android`

```bash
# Una vez instalado el SDK (con ANDROID_HOME y JAVA_HOME configurados):
pnpm tauri android init
pnpm tauri android dev
pnpm tauri android build
```

Limitaciones conocidas de Android (ver FASE 4 del diseño):

- **FTS5** depende de cómo se compiló el SQLite embebido en `sqlx`, no del
  dispositivo. Hay un test que lo verifica (`src-tauri/tests/fts5_check.rs`).
- El **share-sheet** (US-03) queda para v1.1: necesita `intent-filter` nativo.
- WebView del sistema: probar en dispositivo físico, no solo emulador.

## Comandos

```bash
pnpm install                 # dependencias del frontend
pnpm dev                     # Vite en desarrollo (sin Tauri)
pnpm tauri dev               # app completa (Rust + frontend)
pnpm tauri build             # instalador de Windows

pnpm check                   # typecheck del frontend
pnpm lint                    # ESLint + clippy
pnpm test                    # tests del frontend y de Rust
                             # (componentes: jsdom vía `// @vitest-environment jsdom`)
pnpm run gen:bindings        # regenera src/lib/api/bindings.ts
```

## Estructura

```
src/            # Frontend Svelte 5
  lib/api/      # única frontera con invoke(); bindings.ts es GENERADO
  lib/stores/   # estado con Runes ($state/$derived/$effect)
  lib/i18n/     # catálogos ES/EN; idioma reactivo (locale.svelte.ts)
  app.css       # design tokens (color claro/oscuro, espaciado, tipografía)
src-tauri/      # Núcleo Rust
  migrations/   # SQL versionado, apénd-only e inmutable
docs/decisions/ # ADRs (D-07…D-21, D-33…D-36; ver README del directorio)
odd/tasks/      # tracking ODD
```

## Reglas de oro

- Identificadores en **inglés**; comentarios y UI en **español**.
- Prohibido `invoke()` fuera de `src/lib/api/`.
- Prohibido `unwrap()`/`expect()`/`panic!()` en productivo (clippy deny).
- Las migraciones publicadas **no se editan**: se agrega una nueva.

## Trazos de Windows ( troubleshooting )

### `STATUS_ENTRYPOINT_NOT_FOUND` (0xc0000139) al ejecutar cualquier binario

Síntoma: `TaskDialogIndirect could not be located in ... comctl32.dll`.

Causa: `build.rs` **debe** llamar a `tauri_build::try_build(Attributes::new())`. Esa
llamada embebe el manifiesto de aplicación con la dependencia `Microsoft.Windows
.Common-Controls 6.0.0.0`. Sin él, el loader enlaza `comctl32.dll` v5.80, que **no
exporta** `TaskDialogIndirect` (referenciada por `tauri-runtime-wry`), y el proceso muere
**antes** de entrar a `main()`. Afecta a todos los binarios del crate, incluyendo los de
`cargo test`.

### Generar los bindings TypeScript

```bash
pnpm run gen:bindings   # = cargo build --release && PROMPTVAULT_EXPORT_BINDINGS=1 cargo run
```

En `tauri dev` se regeneran solos (`cfg!(debug_assertions)`). Para CI,
`pnpm run test:bindings` regenera y falla si el archivo commiteado quedó desactualizado.
