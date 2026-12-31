-- Guardados y estrellas del catálogo comunitario (ADR-046).
--
-- Son dos señales distintas: guardar es un marcador privado ("lo necesito") y
-- la estrella es una valoración que suma a un contador público ("me gusta").

CREATE TABLE community_saves (
  user_id             TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  community_prompt_id TEXT NOT NULL REFERENCES community_prompts(id) ON DELETE CASCADE,
  created_at          TIMESTAMPTZ NOT NULL,
  PRIMARY KEY (user_id, community_prompt_id)
);
CREATE INDEX idx_community_saves_recent
  ON community_saves (user_id, created_at DESC, community_prompt_id DESC);
CREATE INDEX idx_community_saves_prompt ON community_saves (community_prompt_id);

CREATE TABLE community_stars (
  user_id             TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  community_prompt_id TEXT NOT NULL REFERENCES community_prompts(id) ON DELETE CASCADE,
  created_at          TIMESTAMPTZ NOT NULL,
  PRIMARY KEY (user_id, community_prompt_id)
);
CREATE INDEX idx_community_stars_recent
  ON community_stars (user_id, created_at DESC, community_prompt_id DESC);
CREATE INDEX idx_community_stars_prompt ON community_stars (community_prompt_id);

-- Denormalizado como `copy_count`. No incluye la estrella del propio autor.
ALTER TABLE community_prompts
  ADD COLUMN star_count INTEGER NOT NULL DEFAULT 0 CHECK (star_count >= 0);
CREATE INDEX idx_community_starred
  ON community_prompts (star_count DESC, published_at DESC)
  WHERE status = 'published';
