//! Consulta de búsqueda FTS5 con ranking bm25 y resaltado (CU-03).

use async_trait::async_trait;
use sqlx::{Row, SqlitePool};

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
        let rows = sqlx::query(
            "SELECT
                p.id            AS id,
                p.title         AS title,
                p.is_favorite   AS is_favorite,
                p.use_count     AS use_count,
                p.updated_at    AS updated_at,
                snippet(prompt_fts, 1, '<mark>', '</mark>', '…', 24) AS excerpt
             FROM prompt_fts
             JOIN prompt p ON p.id = prompt_fts.rowid
             WHERE prompt_fts MATCH ?1
               AND p.status = 'active'
             ORDER BY bm25(prompt_fts), p.updated_at DESC
             LIMIT ?2 OFFSET ?3",
        )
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
