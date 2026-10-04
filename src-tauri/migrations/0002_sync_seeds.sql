-- ════════════════════════════════════════════════════════
-- PromptVault · migración 0002 · semillas de sync (D-28)
-- Apénd-only e inmutable. Aditiva: no reescribe datos ni bloquea.
-- Habilita sync LWW incremental en v2 SIN refactor del esquema.
-- ════════════════════════════════════════════════════════

-- Contador de revisión monótono por fila: sync incremental barato
-- (SELECT ... WHERE revision > last_seen) en lugar de escanear todo.
ALTER TABLE prompt   ADD COLUMN revision  INTEGER NOT NULL DEFAULT 1;
ALTER TABLE category ADD COLUMN revision  INTEGER NOT NULL DEFAULT 1;
ALTER TABLE tag      ADD COLUMN revision  INTEGER NOT NULL DEFAULT 1;

-- Tombstone de borrado físico para propagar deletes en sync (LWW).
ALTER TABLE prompt   ADD COLUMN deleted_at TEXT;

CREATE INDEX idx_prompt_sync ON prompt (revision, updated_at)
  WHERE status = 'active' OR deleted_at IS NOT NULL;
