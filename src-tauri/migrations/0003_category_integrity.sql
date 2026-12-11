-- ════════════════════════════════════════════════════════
-- PromptVault · migración 0003 · integridad del árbol de categorías
-- Apénd-only e inmutable (D-20). No editar: publicar una nueva.
-- ════════════════════════════════════════════════════════

-- ── RN-10 en la raíz ──────────────────────────────────────
-- `UNIQUE (parent_id, name)` no protege a las raíces: SQLite trata cada NULL
-- como distinto. Antes de crear el índice parcial se renombran los duplicados
-- que ya existan (se conserva el más antiguo); si no, el índice fallaría y la
-- migración abortaría el arranque.
UPDATE category
   SET name = name || ' (' || id || ')'
 WHERE parent_id IS NULL
   AND id NOT IN (SELECT MIN(id)
                    FROM category
                   WHERE parent_id IS NULL
                   GROUP BY name COLLATE NOCASE);

-- Hereda `COLLATE NOCASE` de la columna: 'X' y 'x' chocan, igual que RN-09.
CREATE UNIQUE INDEX ux_category_root_name ON category (name)
  WHERE parent_id IS NULL;

-- ── D-10: ruta materializada canónica ─────────────────────
-- Las raíces se guardaban con path '/' (sin su propio id), así que los hijos
-- de raíces distintas quedaban indistinguibles ('/3/' y '/4/'). Se recalcula
-- todo el árbol desde las raíces: '/1/', '/1/3/', '/1/3/5/'.
WITH RECURSIVE tree (id, path) AS (
  SELECT id, '/' || id || '/'
    FROM category
   WHERE parent_id IS NULL
  UNION ALL
  SELECT child.id, tree.path || child.id || '/'
    FROM category AS child
    JOIN tree ON child.parent_id = tree.id
)
UPDATE category
   SET path = (SELECT tree.path FROM tree WHERE tree.id = category.id)
 WHERE id IN (SELECT id FROM tree);
