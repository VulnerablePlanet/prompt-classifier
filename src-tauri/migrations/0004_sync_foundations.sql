-- PromptVault — migración 0004 — fundamentos de sincronización (D-42)
-- Apénd-only e inmutable (D-20). Aditiva: conserva las PK enteras locales y
-- todos los datos existentes. No editar: publicar una migración nueva.

-- ── `revision` → `rev` (D-42 usa `rev` en la API /v1) ────────────────────
-- 0002 sembró `revision`; la API y el outbox hablan de `rev`. SQLite
-- reescribe también las definiciones de índices que usan la columna.
ALTER TABLE prompt   RENAME COLUMN revision TO rev;
ALTER TABLE category RENAME COLUMN revision TO rev;
ALTER TABLE tag      RENAME COLUMN revision TO rev;

-- ── Identidad global estable (ULID) ──────────────────────────────────────
-- Se conservan las PK enteras y `uuid`; `sync_id` es la identidad que viaja
-- al servidor. NULL temporal hasta el backfill de abajo.
ALTER TABLE prompt         ADD COLUMN sync_id TEXT;
ALTER TABLE category       ADD COLUMN sync_id TEXT;
ALTER TABLE tag            ADD COLUMN sync_id TEXT;
ALTER TABLE prompt_version ADD COLUMN sync_id TEXT;
ALTER TABLE prompt_tag     ADD COLUMN sync_id TEXT;

-- ── Revisión monótona y tombstones en entidades/relaciones ───────────────
-- prompt/category/tag ya tienen `rev` (renombrada arriba). Las versiones y
-- las relaciones N:M también son entidades sincronizables (D-42).
ALTER TABLE prompt_version ADD COLUMN rev INTEGER NOT NULL DEFAULT 1;
ALTER TABLE prompt_tag     ADD COLUMN rev INTEGER NOT NULL DEFAULT 1;

ALTER TABLE category       ADD COLUMN deleted_at TEXT;
ALTER TABLE tag            ADD COLUMN deleted_at TEXT;
ALTER TABLE prompt_version ADD COLUMN deleted_at TEXT;
ALTER TABLE prompt_tag     ADD COLUMN deleted_at TEXT;
-- `prompt.deleted_at` ya existe desde 0002.

-- ── Backfill de ULID para filas existentes ───────────────────────────────
-- ULID = 128 bits en Crockford Base32 (26 caracteres). El alfabeto excluye
-- I, L, O y U para evitar ambigüedad. La subconsulta referencia la fila
-- externa (`<tabla>.id IS NOT NULL`) para que SQLite evalúe `random()` una
-- vez por fila; una subconsulta no correlacionada podría cachear el valor y
-- repetir el mismo sync_id en todas las filas.
UPDATE prompt SET sync_id = (
  WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM c WHERE i < 26)
  SELECT group_concat(
           substr('0123456789ABCDEFGHJKMNPQRSTVWXYZ',
                  (random() % 32 + 32) % 32 + 1, 1), '')
  FROM c WHERE prompt.id IS NOT NULL
) WHERE sync_id IS NULL;

UPDATE category SET sync_id = (
  WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM c WHERE i < 26)
  SELECT group_concat(
           substr('0123456789ABCDEFGHJKMNPQRSTVWXYZ',
                  (random() % 32 + 32) % 32 + 1, 1), '')
  FROM c WHERE category.id IS NOT NULL
) WHERE sync_id IS NULL;

UPDATE tag SET sync_id = (
  WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM c WHERE i < 26)
  SELECT group_concat(
           substr('0123456789ABCDEFGHJKMNPQRSTVWXYZ',
                  (random() % 32 + 32) % 32 + 1, 1), '')
  FROM c WHERE tag.id IS NOT NULL
) WHERE sync_id IS NULL;

UPDATE prompt_version SET sync_id = (
  WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM c WHERE i < 26)
  SELECT group_concat(
           substr('0123456789ABCDEFGHJKMNPQRSTVWXYZ',
                  (random() % 32 + 32) % 32 + 1, 1), '')
  FROM c WHERE prompt_version.id IS NOT NULL
) WHERE sync_id IS NULL;

UPDATE prompt_tag SET sync_id = (
  WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM c WHERE i < 26)
  SELECT group_concat(
           substr('0123456789ABCDEFGHJKMNPQRSTVWXYZ',
                  (random() % 32 + 32) % 32 + 1, 1), '')
  FROM c WHERE prompt_tag.prompt_id IS NOT NULL
) WHERE sync_id IS NULL;

-- Unicidad global: un sync_id identifica una entidad en todos los dispositivos.
CREATE UNIQUE INDEX ux_prompt_sync_id         ON prompt (sync_id);
CREATE UNIQUE INDEX ux_category_sync_id       ON category (sync_id);
CREATE UNIQUE INDEX ux_tag_sync_id            ON tag (sync_id);
CREATE UNIQUE INDEX ux_prompt_version_sync_id ON prompt_version (sync_id);
CREATE UNIQUE INDEX ux_prompt_tag_sync_id     ON prompt_tag (sync_id);

-- ── Índices de sincronización incremental ────────────────────────────────
CREATE INDEX idx_category_rev        ON category (rev, updated_at);
CREATE INDEX idx_tag_rev             ON tag (rev, updated_at);
CREATE INDEX idx_prompt_version_rev  ON prompt_version (rev, created_at);
CREATE INDEX idx_prompt_tag_rev      ON prompt_tag (rev, assigned_at);
CREATE INDEX idx_prompt_deleted      ON prompt (deleted_at) WHERE deleted_at IS NOT NULL;
CREATE INDEX idx_category_deleted    ON category (deleted_at) WHERE deleted_at IS NOT NULL;
CREATE INDEX idx_tag_deleted         ON tag (deleted_at) WHERE deleted_at IS NOT NULL;

-- ── Outbox local (D-42.2) ────────────────────────────────────────────────
-- Cada escritura de dominio encola una operación en la MISMA transacción.
-- `op_id` es ULID idempotente: el servidor puede recibir el mismo lote dos
-- veces sin duplicar. `payload` guarda el snapshot JSON de la entidad.
CREATE TABLE outbox (
  op_id          TEXT PRIMARY KEY,
  entity_type    TEXT NOT NULL
                 CHECK (entity_type IN
                        ('prompt', 'prompt_version', 'prompt_tag', 'category', 'tag')),
  entity_sync_id TEXT NOT NULL,
  rev            INTEGER NOT NULL,
  deleted_at     TEXT,
  payload        TEXT NOT NULL,
  state          TEXT NOT NULL DEFAULT 'pending'
                 CHECK (state IN ('pending', 'inflight', 'synced', 'failed')),
  attempt_count  INTEGER NOT NULL DEFAULT 0,
  last_error     TEXT,
  created_at     TEXT NOT NULL,
  updated_at     TEXT NOT NULL
);
CREATE INDEX idx_outbox_pending ON outbox (state, created_at, op_id);
CREATE INDEX idx_outbox_entity  ON outbox (entity_type, entity_sync_id, rev);

-- ── Estado de sincronización (D-42.3) ────────────────────────────────────
-- Una sola fila (`singleton = 1`). `device_id` se genera al migrar y no
-- cambia; `cursor` es el último server_rev aplicado.
CREATE TABLE sync_state (
  singleton    INTEGER PRIMARY KEY CHECK (singleton = 1),
  device_id    TEXT NOT NULL,
  cursor       TEXT,
  last_sync_at TEXT,
  last_error   TEXT
);

INSERT INTO sync_state (singleton, device_id) VALUES (
  1,
  (WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM c WHERE i < 26)
   SELECT group_concat(
            substr('0123456789ABCDEFGHJKMNPQRSTVWXYZ',
                   (random() % 32 + 32) % 32 + 1, 1), '')
   FROM c)
);
