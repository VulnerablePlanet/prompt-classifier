# PromptVault

Clasificador de prompts de IA **local-first**: guardar, organizar, versionar, buscar, respaldar y recuperar prompts sin depender de la nube. Privacidad por diseño (RNF-02): nada sale del dispositivo (ver [PRIVACY.md](PRIVACY.md)).

## Funcionalidades principales (v0.1.0)

- **Captura y edición versionada**: creación y edición de prompts con historial inmutable de versiones (`prompt_version`) y restauración a versiones anteriores.
- **Búsqueda FTS5 + navegación**: búsqueda de texto completo con ranking BM25, resaltado seguro por segmentos, listado por actualización reciente, filtro por categoría jerárquica, favoritos y papelera.
- **Categorías y etiquetas**: árbol materializado de categorías con creación desde la UI y vocabulario de etiquetas ordenado por uso.
- **Uso idempotente**: copia rápida al portapapeles con registro de usos.
- **Respaldo portátil (JSON) y recuperación**: exportación e importación JSON idempotente, verificación de integridad al arranque y recuperación desde el último respaldo automático si falla la base local.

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

- **Node.js** ≥ 20 y **pnpm** ≥ 11
- **Rust** (stable) con MSVC toolchain
- **WebView2 Runtime** (preinstalado en Windows 10/11)

### Linux (CI o desarrollo)

`cargo test`/`clippy` compilan Tauri, que enlaza GTK y WebKitGTK del sistema. En Debian/Ubuntu:

```bash
sudo apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev \
  libayatana-appindicator3-dev libsoup-3.0-dev pkg-config build-essential
```

### Android

El proyecto Android ya está inicializado y versionado en `src-tauri/gen/android/` con `compileSdk = 36`, `targetSdk = 36`, `minSdk = 24` y `android:allowBackup="false"`.

- **JDK 21** (o JBR compatible con Gradle 9)
- **Android SDK 36** + **Build Tools 36.0.0** + **NDK r28+** (`28.2.13676358`, soporte para páginas de 16 KB)
- Variables de entorno: `ANDROID_HOME`, `NDK_HOME` y `JAVA_HOME`
- Targets de Rust: `rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android`

```bash
pnpm tauri android dev
pnpm tauri android build --apk --aab --ci
```

Para firmar releases de Android en CI o en local, configura `src-tauri/gen/android/key.properties` (ignorado por Git) o las variables/secretos de GitHub:

- `ANDROID_KEYSTORE_BASE64` (keystore `.jks`/`.keystore` codificado en base64)
- `ANDROID_KEYSTORE_PASSWORD`
- `ANDROID_KEY_ALIAS`
- `ANDROID_KEY_PASSWORD`

## Comandos

```bash
pnpm install                 # dependencias del frontend
pnpm dev                     # Vite en desarrollo (sin Tauri)
pnpm tauri dev               # app completa (Rust + frontend)
pnpm tauri build             # instalador de Windows

pnpm check                   # typecheck del frontend
pnpm lint                    # ESLint + Prettier + clippy
pnpm test                    # tests de Rust y frontend
pnpm run gen:bindings        # regenera src/lib/api/bindings.ts
pnpm run test:bindings       # verifica que bindings.ts está sincronizado
```

## Publicar una Release en GitHub

Los workflows en `.github/workflows/` automatizan la verificación y publicación:

1. `ci.yml`: ejecuta `frontend`, `rust` (Linux y Windows), `bindings` y `android` en cada push/PR a `main`.
2. `release.yml`: al crear un tag `v*` (por ejemplo `v0.1.0`), valida todas las pruebas y genera un **borrador (Draft) de GitHub Release** con instaladores de escritorio (Windows `.msi`/`.exe`, Linux `.AppImage`/`.deb`, macOS `.dmg`) y artefactos Android (`.apk` y `.aab`).

Antes de publicar el borrador: actualiza `CHANGELOG.md` con la versión correspondiente, adjunta un archivo `SHA256SUMS` generado a partir de los assets y revisa las notas de la release.

## Changelog

Los cambios por versión se documentan en [CHANGELOG.md](CHANGELOG.md).
