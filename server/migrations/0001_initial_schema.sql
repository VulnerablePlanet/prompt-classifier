-- PromptVault Community API — esquema inicial (D-40 a D-44)
-- Migraciones append-only: no editar una migración ya aplicada; crear 0002+.
-- El modo local no usa esta base. Aquí solo llegan datos de cuentas que
-- activan explícitamente el Modo Comunidad.

CREATE EXTENSION IF NOT EXISTS citext;
CREATE EXTENSION IF NOT EXISTS pg_trgm;

-- Revisión global monótona para el pull incremental (cursores opacos).
CREATE SEQUENCE sync_change_seq;

-- ── Cuentas y sesiones (D-41) ──────────────────────────────────────────────
CREATE TABLE users (
  id                TEXT PRIMARY KEY,
  email             CITEXT NOT NULL UNIQUE,
  password_hash     TEXT NOT NULL,
  email_verified_at TIMESTAMPTZ,
  created_at        TIMESTAMPTZ NOT NULL,
  updated_at        TIMESTAMPTZ NOT NULL
);

-- Una sesión es una familia de rotación de refresh tokens. El claim `sid` del
-- access token apunta aquí; revocar la sesión invalida también los access
-- tokens emitidos para ella (además de los refresh tokens de la familia).
CREATE TABLE auth_sessions (
  id           TEXT PRIMARY KEY,
  user_id      TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at   TIMESTAMPTZ NOT NULL,
  last_used_at TIMESTAMPTZ NOT NULL,
  expires_at   TIMESTAMPTZ NOT NULL,
  revoked_at   TIMESTAMPTZ,
  user_agent   TEXT
);
CREATE INDEX idx_auth_sessions_user ON auth_sessions (user_id, revoked_at);

CREATE TABLE refresh_tokens (
  id             TEXT PRIMARY KEY,
  session_id     TEXT NOT NULL REFERENCES auth_sessions(id) ON DELETE CASCADE,
  token_hash     TEXT NOT NULL UNIQUE,
  created_at     TIMESTAMPTZ NOT NULL,
  expires_at     TIMESTAMPTZ NOT NULL,
  used_at        TIMESTAMPTZ,
  revoked_at     TIMESTAMPTZ,
  replaced_by_id TEXT REFERENCES refresh_tokens(id)
);
CREATE INDEX idx_refresh_tokens_session ON refresh_tokens (session_id);

CREATE TABLE email_verification_tokens (
  id         TEXT PRIMARY KEY,
  user_id    TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  token_hash TEXT NOT NULL UNIQUE,
  created_at TIMESTAMPTZ NOT NULL,
  expires_at TIMESTAMPTZ NOT NULL,
  used_at    TIMESTAMPTZ
);
CREATE INDEX idx_email_verification_user ON email_verification_tokens (user_id);

CREATE TABLE password_reset_tokens (
  id         TEXT PRIMARY KEY,
  user_id    TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  token_hash TEXT NOT NULL UNIQUE,
  created_at TIMESTAMPTZ NOT NULL,
  expires_at TIMESTAMPTZ NOT NULL,
  used_at    TIMESTAMPTZ
);
CREATE INDEX idx_password_reset_user ON password_reset_tokens (user_id);

-- Bloqueo temporal de login por hash de email (no por user_id) para que la
-- respuesta sea uniforme exista o no la cuenta.
CREATE TABLE login_attempts (
  email_hash      TEXT PRIMARY KEY,
  failed_count    INTEGER NOT NULL CHECK (failed_count >= 0),
  first_failed_at TIMESTAMPTZ NOT NULL,
  last_failed_at  TIMESTAMPTZ NOT NULL,
  locked_until    TIMESTAMPTZ
);

-- ── Sincronización local-first (D-42) ──────────────────────────────────────
-- Identidad global = sync_id (ULID). Cada fila guarda el snapshot JSON que
-- envió el dispositivo y la revisión local (`rev`) con la que se resolvió el
-- LWW; `server_rev` es la revisión monótona del servidor usada en pull.
CREATE TABLE prompts (
  user_id        TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  sync_id        TEXT NOT NULL,
  rev            BIGINT NOT NULL CHECK (rev >= 0),
  server_rev     BIGINT NOT NULL,
  updated_at     TIMESTAMPTZ NOT NULL,
  deleted_at     TIMESTAMPTZ,
  payload        JSONB NOT NULL,
  last_device_id TEXT NOT NULL,
  created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (user_id, sync_id)
);
CREATE INDEX idx_prompts_server_rev ON prompts (user_id, server_rev);

CREATE TABLE prompt_versions (
  user_id         TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  sync_id         TEXT NOT NULL,
  prompt_sync_id  TEXT NOT NULL,
  version_number  INTEGER NOT NULL CHECK (version_number >= 1),
  rev             BIGINT NOT NULL CHECK (rev >= 0),
  server_rev      BIGINT NOT NULL,
  updated_at      TIMESTAMPTZ NOT NULL,
  deleted_at      TIMESTAMPTZ,
  payload         JSONB NOT NULL,
  last_device_id  TEXT NOT NULL,
  created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (user_id, sync_id),
  UNIQUE (user_id, prompt_sync_id, version_number)
);
CREATE INDEX idx_prompt_versions_server_rev ON prompt_versions (user_id, server_rev);
CREATE INDEX idx_prompt_versions_prompt ON prompt_versions (user_id, prompt_sync_id);

CREATE TABLE categories (
  user_id        TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  sync_id        TEXT NOT NULL,
  rev            BIGINT NOT NULL CHECK (rev >= 0),
  server_rev     BIGINT NOT NULL,
  updated_at     TIMESTAMPTZ NOT NULL,
  deleted_at     TIMESTAMPTZ,
  payload        JSONB NOT NULL,
  last_device_id TEXT NOT NULL,
  created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (user_id, sync_id)
);
CREATE INDEX idx_categories_server_rev ON categories (user_id, server_rev);

CREATE TABLE tags (
  user_id        TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  sync_id        TEXT NOT NULL,
  rev            BIGINT NOT NULL CHECK (rev >= 0),
  server_rev     BIGINT NOT NULL,
  updated_at     TIMESTAMPTZ NOT NULL,
  deleted_at     TIMESTAMPTZ,
  payload        JSONB NOT NULL,
  last_device_id TEXT NOT NULL,
  created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (user_id, sync_id)
);
CREATE INDEX idx_tags_server_rev ON tags (user_id, server_rev);

CREATE TABLE prompt_tags (
  user_id        TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  sync_id        TEXT NOT NULL,
  prompt_sync_id TEXT NOT NULL,
  tag_sync_id    TEXT NOT NULL,
  rev            BIGINT NOT NULL CHECK (rev >= 0),
  server_rev     BIGINT NOT NULL,
  updated_at     TIMESTAMPTZ NOT NULL,
  deleted_at     TIMESTAMPTZ,
  payload        JSONB NOT NULL,
  last_device_id TEXT NOT NULL,
  created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (user_id, sync_id),
  UNIQUE (user_id, prompt_sync_id, tag_sync_id)
);
CREATE INDEX idx_prompt_tags_server_rev ON prompt_tags (user_id, server_rev);

-- Idempotencia de push: una op_id ya procesada devuelve el mismo resultado.
CREATE TABLE sync_operations (
  user_id         TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  op_id           TEXT NOT NULL,
  entity_type     TEXT NOT NULL
                  CHECK (entity_type IN
                         ('prompt', 'prompt_version', 'prompt_tag', 'category', 'tag')),
  sync_id         TEXT NOT NULL,
  status          TEXT NOT NULL CHECK (status IN ('accepted', 'conflict')),
  server_rev      BIGINT,
  conflict_reason TEXT,
  local_rev       BIGINT NOT NULL,
  remote_rev      BIGINT,
  created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (user_id, op_id)
);

-- ── Catálogo comunitario y moderación (D-43) ───────────────────────────────
CREATE TABLE community_prompts (
  id                    TEXT PRIMARY KEY,
  author_id             TEXT REFERENCES users(id) ON DELETE SET NULL,
  author_name           TEXT NOT NULL,
  local_sync_id         TEXT NOT NULL,
  source_version_number INTEGER NOT NULL CHECK (source_version_number >= 1),
  title                 TEXT NOT NULL CHECK (char_length(title) <= 200),
  body                  TEXT NOT NULL
                        CHECK (char_length(body) <= 32768 AND btrim(body) <> ''),
  excerpt               TEXT NOT NULL CHECK (char_length(excerpt) <= 500),
  category              TEXT CHECK (char_length(category) <= 120),
  license               TEXT NOT NULL
                        CHECK (license IN ('CC0-1.0', 'CC-BY-4.0', 'MIT')),
  status                TEXT NOT NULL DEFAULT 'published'
                        CHECK (status IN ('published', 'hidden', 'removed', 'pending_review')),
  copy_count            INTEGER NOT NULL DEFAULT 0 CHECK (copy_count >= 0),
  published_at          TIMESTAMPTZ NOT NULL,
  updated_at            TIMESTAMPTZ NOT NULL,
  removed_at            TIMESTAMPTZ
);
CREATE UNIQUE INDEX ux_community_author_source
  ON community_prompts (author_id, local_sync_id, source_version_number)
  WHERE author_id IS NOT NULL AND status <> 'removed';
CREATE INDEX idx_community_published
  ON community_prompts (published_at DESC)
  WHERE status = 'published';
CREATE INDEX idx_community_popular
  ON community_prompts (copy_count DESC, published_at DESC)
  WHERE status = 'published';
CREATE INDEX idx_community_author ON community_prompts (author_id);
CREATE INDEX idx_community_title_trgm
  ON community_prompts USING GIN (title gin_trgm_ops);
CREATE INDEX idx_community_body_trgm
  ON community_prompts USING GIN (body gin_trgm_ops);

CREATE TABLE community_prompt_tags (
  community_prompt_id TEXT NOT NULL REFERENCES community_prompts(id) ON DELETE CASCADE,
  tag                 TEXT NOT NULL CHECK (char_length(tag) BETWEEN 1 AND 64),
  PRIMARY KEY (community_prompt_id, tag)
);
CREATE INDEX idx_community_tags_tag ON community_prompt_tags (tag);

CREATE TABLE community_copy_events (
  community_prompt_id TEXT NOT NULL REFERENCES community_prompts(id) ON DELETE CASCADE,
  user_id             TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  client_event_id     TEXT NOT NULL CHECK (char_length(client_event_id) BETWEEN 1 AND 128),
  created_at          TIMESTAMPTZ NOT NULL,
  PRIMARY KEY (community_prompt_id, user_id, client_event_id)
);

CREATE TABLE reports (
  id                  TEXT PRIMARY KEY,
  community_prompt_id TEXT NOT NULL REFERENCES community_prompts(id) ON DELETE CASCADE,
  reporter_user_id    TEXT REFERENCES users(id) ON DELETE SET NULL,
  reason              TEXT NOT NULL
                      CHECK (reason IN ('spam', 'abusive', 'malware', 'copyright', 'personal_data', 'other')),
  detail              TEXT CHECK (char_length(detail) <= 1000),
  severity            TEXT NOT NULL CHECK (severity IN ('low', 'medium', 'high')),
  status              TEXT NOT NULL DEFAULT 'open'
                      CHECK (status IN ('open', 'reviewing', 'resolved', 'dismissed')),
  created_at          TIMESTAMPTZ NOT NULL,
  resolved_at         TIMESTAMPTZ
);
CREATE INDEX idx_reports_prompt_status ON reports (community_prompt_id, status);
CREATE UNIQUE INDEX ux_reports_open_reporter
  ON reports (community_prompt_id, reporter_user_id)
  WHERE status IN ('open', 'reviewing') AND reporter_user_id IS NOT NULL;

CREATE TABLE moderation_actions (
  id                  TEXT PRIMARY KEY,
  community_prompt_id TEXT NOT NULL REFERENCES community_prompts(id) ON DELETE CASCADE,
  actor_user_id       TEXT REFERENCES users(id) ON DELETE SET NULL,
  actor_role          TEXT NOT NULL CHECK (actor_role IN ('system', 'moderator', 'admin')),
  action              TEXT NOT NULL
                      CHECK (action IN ('hide', 'restore', 'remove', 'resolve_report', 'dismiss_report')),
  reason              TEXT,
  created_at          TIMESTAMPTZ NOT NULL
);
CREATE INDEX idx_moderation_prompt ON moderation_actions (community_prompt_id, created_at);

-- Auditoría sin cuerpos de prompts, contraseñas ni tokens en metadatos.
CREATE TABLE audit_events (
  id            TEXT PRIMARY KEY,
  actor_user_id TEXT REFERENCES users(id) ON DELETE SET NULL,
  actor_role    TEXT NOT NULL,
  event_type    TEXT NOT NULL,
  target_type   TEXT,
  target_id     TEXT,
  metadata      JSONB NOT NULL DEFAULT '{}'::jsonb,
  created_at    TIMESTAMPTZ NOT NULL
);
CREATE INDEX idx_audit_created ON audit_events (created_at);
CREATE INDEX idx_audit_actor ON audit_events (actor_user_id);
