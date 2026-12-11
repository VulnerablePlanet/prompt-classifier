//! Indexación `FTS5` (D-09).
//!
//! El índice es una tabla FTS5 propia sincronizada por servicio, no por
//! triggers: los triggers deberían disparar desde 4 tablas (prompt, versión,
//! `prompt_tag`, `category`) y ocultarían el comportamiento al servicio.

use async_trait::async_trait;
use sqlx::{Sqlite, Transaction};

use crate::repositories::{FtsIndex, FtsRecord, StorageError};

#[derive(Debug, Default, Clone, Copy)]
pub struct SqliteFtsIndex;

#[async_trait]
impl FtsIndex for SqliteFtsIndex {
    async fn index_new_prompt(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        record: FtsRecord<'_>,
    ) -> Result<(), StorageError> {
        // rowid == prompt.id: mapeo directo, sin tabla puente.
        sqlx::query(
            "INSERT INTO prompt_fts (rowid, title, body, tags, category)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .bind(record.prompt_id)
        .bind(record.title)
        .bind(record.body)
        .bind(record.tags)
        .bind(record.category)
        .execute(&mut **transaction)
        .await?;

        Ok(())
    }

    async fn reindex_prompt(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        record: FtsRecord<'_>,
    ) -> Result<(), StorageError> {
        self.delete_prompt(transaction, record.prompt_id).await?;
        self.index_new_prompt(transaction, record).await
    }

    async fn delete_prompt(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
    ) -> Result<(), StorageError> {
        sqlx::query("DELETE FROM prompt_fts WHERE rowid = ?1")
            .bind(prompt_id)
            .execute(&mut **transaction)
            .await?;
        Ok(())
    }
}
