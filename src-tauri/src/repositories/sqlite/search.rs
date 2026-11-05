//! Consulta de búsqueda FTS5 con ranking bm25 y resaltado (CU-03).

use async_trait::async_trait;
use sqlx::{Row, SqlitePool};

use crate::domain::excerpt::{ELLIPSIS, MATCH_BEGIN, MATCH_END};
use crate::repositories::{SearchHit, SearchRepo, StorageError};

#[derive(Debug, Default, Clone, Copy)]
pub struct SqliteSearchRepo;

#[async_trait]
impl SearchRepo for SqliteSearchRepo {
    async fn search(
        &self,
        pool: &SqlitePool,
        pattern: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SearchHit>, StorageError> {
        // `snippet()` exige que los marcadores sean LITERALES en el SQL, por eso
        // el texto se compone con `format!`. Los tres valores salen de
        // constantes de `domain::excerpt` —nunca de entrada del usuario—, así
        // que no hay superficie de inyección.
        //
        // Antes se marcaba con `<mark>`/`</mark>` y el frontend pintaba el
        // resultado con `{@html}`: el cuerpo del prompt se ejecutaba como HTML.
        // Con delimitadores de control el texto vuelve plano y el cliente lo
        // escapa al renderizar.
        let sql = format!(
            "SELECT
                p.id            AS id,
                p.title         AS title,
                p.is_favorite   AS is_favorite,
                p.use_count     AS use_count,
                p.updated_at    AS updated_at,
                snippet(prompt_fts, 1, '{MATCH_BEGIN}', '{MATCH_END}', '{ELLIPSIS}', 24) AS excerpt
             FROM prompt_fts
             JOIN prompt p ON p.id = prompt_fts.rowid
             WHERE prompt_fts MATCH ?1
               AND p.status = 'active'
             ORDER BY bm25(prompt_fts), p.updated_at DESC
             LIMIT ?2 OFFSET ?3"
        );

        let rows = sqlx::query(&sql)
            .bind(pattern)
            .bind(limit)
            .bind(offset)
            .fetch_all(pool)
            .await?;

        let hits = rows
            .into_iter()
            .map(|row| SearchHit {
                id: row.get("id"),
                title: row.get("title"),
                excerpt: row.get("excerpt"),
                is_favorite: row.get("is_favorite"),
                use_count: row.get("use_count"),
                updated_at: row.get("updated_at"),
            })
            .collect();

        Ok(hits)
    }
}
