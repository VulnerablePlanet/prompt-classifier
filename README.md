# PromptVault

Clasificador de prompts de IA **local-first**: guardar, organizar, versionar, buscar, respaldar y recuperar prompts sin depender de la nube. Privacidad por diseño (RNF-02): tus prompts nunca salen del dispositivo; la única conexión saliente posible es la comprobación de actualizaciones de escritorio (ver [PRIVACY.md](PRIVACY.md)).

## Funcionalidades principales (v0.1.1)

- **Captura y edición versionada**: creación y edición de prompts con historial inmutable de versiones (`prompt_version`) y restauración a versiones anteriores.
- **Búsqueda FTS5 + navegación**: búsqueda de texto completo con ranking BM25, resaltado seguro por segmentos, listado por actualización reciente, filtro por categoría jerárquica, favoritos y papelera.
- **Categorías y etiquetas**: árbol materializado de categorías con creación desde la UI y vocabulario de etiquetas ordenado por uso.
- **Uso idempotente**: copia rápida al portapapeles con registro de usos.
- **Respaldo portátil (JSON) y recuperación**: exportación e importación JSON idempotente, verificación de integridad al arranque y recuperación desde el último respaldo automático si falla la base local.
- **Actualizaciones in-app (escritorio)**: comprobación manual en Ajustes y automática al iniciar (cada 24 h, desactivable), aviso de versión nueva, descarga con progreso, verificación de firma e instalación/reinicio solo con confirmación del usuario. En Android/iOS no hay updater y se enlaza a GitHub Releases.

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
- **Rust** ≥ 1.92 (stable) con MSVC toolchain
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
pnpm run test:bindings       # verifica que los bindings están sincronizados
```

### Modo Comunidad (en desarrollo, apagado en las versiones publicadas)

Con el servidor de [`server/`](server/README.md) en marcha, esta orden abre la app con Comunidad y Perfil:

```bash
pnpm dev:community
```

La app busca el servidor en `http://127.0.0.1:8080`; la variable `PROMPTVAULT_API_BASE_URL` lo cambia.

## Actualizaciones in-app (escritorio)

La app usa `tauri-plugin-updater` (Windows, Linux y macOS) con firma obligatoria de los artefactos y `requireSignedVersion` para vincular cada firma a su versión:

- Endpoint: `https://github.com/VulnerablePlanet/prompt-classifier/releases/latest/download/latest.json`.
- En Ajustes → **Actualizaciones** se puede buscar una versión nueva manualmente y activar o desactivar la búsqueda automática al iniciar (cada 24 h como máximo). Nunca se instala nada sin confirmación explícita.
- En Windows se prefiere el instalador NSIS (`updaterJsonPreferNsis: true` en el workflow).
- Android e iOS no soportan el updater: la sección enlaza a GitHub Releases.

### Clave de firma

La clave privada **no se versiona**. Se genera una sola vez (el ejemplo usa `--ci` para no pedir contraseña; si se omite, el CLI pide una y hay que configurar también `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`):

```bash
pnpm tauri signer generate --ci -w ~/.tauri/promptvault-updater.key
```

- La clave pública (contenido de `promptvault-updater.key.pub`) está en `src-tauri/tauri.conf.json` → `plugins.updater.pubkey`.
- La clave privada se carga como secreto de GitHub `TAURI_SIGNING_PRIVATE_KEY` (contenido del archivo `.key`). Si se protegió con contraseña, agregar el secreto `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` y la variable de entorno equivalente en el paso de `tauri-action` de `release.yml`.
- Si se pierde la clave privada no se pueden firmar actualizaciones nuevas para las apps ya instaladas.

## Publicar una Release en GitHub

Los workflows en `.github/workflows/` automatizan la verificación y publicación:

1. `ci.yml`: ejecuta `frontend`, `rust` (Linux y Windows), `bindings` y `android` en cada push/PR a `main`.
2. `release.yml`: al crear un tag `v*` (por ejemplo `v0.1.1`), valida todas las pruebas y genera un **borrador (Draft) de GitHub Release** con instaladores de escritorio (Windows `.msi`/`.exe`, Linux `.AppImage`/`.deb`, macOS `.dmg`), artefactos Android (`.apk` y `.aab`) y, en escritorio, los artefactos del updater (`latest.json` y firmas `.sig`).

Antes de publicar el borrador:

1. Actualiza `CHANGELOG.md` y la versión en `package.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` y `Cargo.lock`.
2. Verifica que el borrador incluya `latest.json`, las firmas `.sig` de los instaladores de escritorio y todos los assets esperados.
3. Adjunta un archivo `SHA256SUMS` generado a partir de todos los assets de la release (incluidos `latest.json` y los `.sig`) y revisa las notas de la release.
4. Publica la release (no como borrador ni prerelease) para que `/releases/latest/download/latest.json` empiece a servir la versión nueva.

> v0.1.1 es la primera base actualizable: quien tenga v0.1.0 debe instalarla manualmente. Las versiones posteriores (v0.1.2+) llegan por el updater integrado.

## Changelog

Los cambios por versión se documentan en [CHANGELOG.md](CHANGELOG.md).
