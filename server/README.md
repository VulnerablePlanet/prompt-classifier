# PromptVault Community API (`server/`)

Backend `/v1` del Modo Comunidad: Rust + Axum + SQLx + PostgreSQL (ADR-040,
ADR-045). Es un crate independiente del cliente Tauri: el modo local de la app
no lo compila ni lo llama.

## Requisitos

- Rust estable (edition 2021, `rust-version = 1.88`)
- PostgreSQL 16+ con extensiones `citext` y `pg_trgm` (las crea la migración)

## Desarrollo local

```powershell
# 1. PostgreSQL de pruebas con Docker (el 55432 puede estar ocupado)
docker run --name promptvault-pg-test -d `
  -e POSTGRES_USER=promptvault -e POSTGRES_PASSWORD=promptvault `
  -e POSTGRES_DB=promptvault_test -p 55433:5432 postgres:18

# 2. Variables (copia server/.env.example a server/.env o expórtalas)
$env:DATABASE_URL = 'postgres://promptvault:promptvault@127.0.0.1:55433/promptvault_test'
$env:EMAIL_OUTBOX_DIR = './server-outbox'

# 3. Arrancar (aplica migraciones automáticamente)
cargo run
```

En desarrollo, si no se define `JWT_SIGNING_KEY_DER_B64`, el servidor genera
una clave Ed25519 efímera al arrancar (las sesiones se invalidan al
reiniciar). En producción (`APP_ENV=production`) son obligatorias la clave de
firma y un proveedor de correo configurado; el arranque falla si faltan.

Los correos de desarrollo se escriben como JSON en `EMAIL_OUTBOX_DIR`; el
token de verificación/restablecimiento nunca se registra en logs.

## Configuración

Todas las variables están documentadas en `.env.example`: TTLs de tokens,
bloqueo de login, cuota diaria de publicación, umbral de ocultación
automática, rate limits por IP y `TRUST_PROXY`. Con `TRUST_PROXY=true` el
servidor confía en la primera IP de `X-Forwarded-For` (solo detrás de un
proxy inverso con TLS).

## Pruebas

Las pruebas de integración usan `#[sqlx::test(migrations = "./migrations")]`:
crean una base de datos temporal por test y la eliminan al terminar.

```powershell
$env:DATABASE_URL = 'postgres://promptvault:promptvault@127.0.0.1:55433/promptvault_test'
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

Cobertura: 14 tests unitarios + 38 de integración (`tests/auth.rs`,
`tests/sync.rs`, `tests/community.rs`, `tests/community_marks.rs`, `tests/reports.rs`, `tests/account.rs`).

## Estructura

- `migrations/0001_initial_schema.sql` — esquema completo (usuarios,
  sesiones, tokens, sync, catálogo comunitario, reportes, moderación,
  auditoría). Migraciones append-only.
- `migrations/0002_community_saves_stars.sql` — guardados y estrellas (ADR-046).
- `src/routes/` — handlers `/v1/*`, cabeceras de seguridad, rate limit,
  límite de cuerpo y logging sin query strings ni cuerpos.
- `src/services/` — casos de uso: `auth`, `sync`, `community`, `reports`,
  `account`, `audit`.
- `src/security/` — Argon2id, JWT EdDSA (Ed25519).
- `src/error.rs` — sobre `{ error: { code, message, field? } }`,
  `Cache-Control: no-store` y `Retry-After`.
- `src/email.rs` — trait `EmailSender`, `OutboxEmailSender` (dev) y
  `DisabledEmailSender`.

El contrato HTTP completo vive en [`docs/api/openapi.yaml`](../docs/api/openapi.yaml).

## Contenedor

```powershell
docker build -t promptvault-server server/
docker run --rm -p 8080:8080 `
  -e DATABASE_URL=postgres://promptvault:promptvault@host.docker.internal:55433/promptvault_test `
  -e EMAIL_OUTBOX_DIR=/tmp/outbox promptvault-server
```
