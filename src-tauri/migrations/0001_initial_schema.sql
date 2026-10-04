-- ════════════════════════════════════════════════════════
-- PromptVault · migración 0001 · esquema base
-- Apénd-only e inmutable (D-20). No editar: publicar una nueva.
-- Identificadores en inglés; comentarios en español.
-- ════════════════════════════════════════════════════════

-- ── CATEGORY: árbol auto-referente (RF-03) ────────────────
CREATE TABLE category (
  id          INTEGER PRIMARY KEY,
  uuid        TEXT    NOT NULL UNIQUE,               -- id global (futuro sync)
  parent_id   INTEGER REFERENCES category(id)
              ON DELETE RESTRICT,                   -- RN-15: no borrar con hijas
  name        TEXT    NOT NULL COLLATE NOCASE,
  slug        TEXT    NOT NULL,
  path        TEXT    NOT NULL,                     -- ruta materializada: '/3/7/21/'
  sort_order  INTEGER NOT NULL DEFAULT 0,
  created_at  TEXT    NOT NULL,
  updated_at  TEXT    NOT NULL,
  UNIQUE (parent_id, name)                          -- RN-10
);
CREATE INDEX idx_category_parent ON category (parent_id, sort_order);
CREATE INDEX idx_category_path   ON category (path);  -- subárbol: LIKE '/3/%'

-- ── TAG: vocabulario controlado (RF-04) ───────────────────
CREATE TABLE tag (
  id          INTEGER PRIMARY KEY,
  uuid        TEXT    NOT NULL UNIQUE,
  name        TEXT    NOT NULL UNIQUE COLLATE NOCASE,  -- RN-09
  slug        TEXT    NOT NULL,
  color       TEXT,                                   -- opcional, solo UI
  usage_count INTEGER NOT NULL DEFAULT 0,             -- denormalizado: ordenamiento
  status      TEXT    NOT NULL DEFAULT 'active'
              CHECK (status IN ('active', 'trashed')),
  created_at  TEXT    NOT NULL,
  updated_at  TEXT    NOT NULL
);
CREATE INDEX idx_tag_status_name ON tag (status, name);

-- ── PROMPT: contenedor de identidad + metadata (RF-01) ────
CREATE TABLE prompt (
  id                     INTEGER PRIMARY KEY,
  uuid                   TEXT    NOT NULL UNIQUE,
  category_id            INTEGER REFERENCES category(id)
                         ON DELETE SET NULL,           -- RN-01 (0..1) y RN-15
  current_version_number INTEGER NOT NULL DEFAULT 1,   -- RN-03
  title                  TEXT    NOT NULL,             -- denormalizado de la versión current
  body_preview           TEXT    NOT NULL,             -- denormalizado, acotado a 500 chars
  status                 TEXT    NOT NULL DEFAULT 'active'
                         CHECK (status IN ('active', 'trashed')),  -- RN-11
  is_favorite            INTEGER NOT NULL DEFAULT 0
                         CHECK (is_favorite IN (0, 1)),
  use_count              INTEGER NOT NULL DEFAULT 0,   -- RN-12
  last_used_at           TEXT,
  created_at             TEXT    NOT NULL,
  updated_at             TEXT    NOT NULL,
  trashed_at             TEXT
);
-- Índices parciales: solo filas 'active' en la hot path
CREATE INDEX idx_prompt_list     ON prompt (updated_at DESC)
                         WHERE status = 'active';
CREATE INDEX idx_prompt_category ON prompt (category_id)
                         WHERE status = 'active';
CREATE INDEX idx_prompt_favorite ON prompt (is_favorite, updated_at DESC)
                         WHERE status = 'active' AND is_favorite = 1;
CREATE INDEX idx_prompt_use      ON prompt (use_count DESC, last_used_at DESC)
                         WHERE status = 'active';
CREATE INDEX idx_prompt_trashed  ON prompt (trashed_at)
                         WHERE status = 'trashed';

-- ── PROMPT_VERSION: cadena inmutable (RF-06, RN-04) ───────
CREATE TABLE prompt_version (
  id             INTEGER PRIMARY KEY,
  prompt_id      INTEGER NOT NULL REFERENCES prompt(id) ON DELETE CASCADE,
  version_number INTEGER NOT NULL,                    -- RN-05
  title          TEXT    NOT NULL,
  body           TEXT    NOT NULL,
  body_size      INTEGER NOT NULL,                    -- bytes, métrica
  token_estimate INTEGER NOT NULL DEFAULT 0,          -- ~= bytes/5 (español)
  change_kind    TEXT    NOT NULL DEFAULT 'initial'
                 CHECK (change_kind IN ('initial', 'edit', 'restore', 'import')),
  editor_note    TEXT,                                -- opcional: por qué se cambió
  created_at     TEXT    NOT NULL,
  UNIQUE (prompt_id, version_number)                  -- RN-05 + cubre join a current
);
CREATE INDEX idx_version_prompt_created
  ON prompt_version (prompt_id, created_at DESC);

-- ── PROMPT_TAG: N:M (RF-04, RN-02) ────────────────────────
CREATE TABLE prompt_tag (
  prompt_id   INTEGER NOT NULL REFERENCES prompt(id) ON DELETE CASCADE,
  tag_id      INTEGER NOT NULL REFERENCES tag(id)     ON DELETE CASCADE,
  assigned_at TEXT    NOT NULL,
  PRIMARY KEY (prompt_id, tag_id)
);
CREATE INDEX idx_prompt_tag_reverse ON prompt_tag (tag_id, prompt_id);

-- ── USAGE_EVENT: registro append-only (RF-12, RN-12) ──────
CREATE TABLE usage_event (
  id              INTEGER PRIMARY KEY,
  prompt_id       INTEGER REFERENCES prompt(id) ON DELETE CASCADE,  -- RN-14
  client_event_id TEXT    NOT NULL UNIQUE,           -- idempotencia (RN-12)
  kind            TEXT    NOT NULL DEFAULT 'copy'
                  CHECK (kind IN ('copy', 'open', 'export')),
  occurred_at     TEXT    NOT NULL
);
CREATE INDEX idx_usage_prompt_time ON usage_event (prompt_id, occurred_at DESC);

-- ── APP_SETTING: configuración persistida ─────────────────
CREATE TABLE app_setting (
  key         TEXT PRIMARY KEY,
  value       TEXT NOT NULL,                         -- JSON codificado
  updated_at  TEXT NOT NULL
);

-- ── PROMPT_FTS: índice de texto completo (RF-09) ──────────
-- rowid coincide con prompt.id -> mapeo directo, sin tabla puente.
-- Sin 'porter': perjudica el stemming del español. remove_diacritics=2
-- vuelve la búsqueda insensible a tildes (clave para español).
CREATE VIRTUAL TABLE prompt_fts USING fts5 (
  title, body, tags, category,
  tokenize = 'unicode61 remove_diacritics 2'
);
