//! Escritura de `prompt` y `prompt_version` sobre SQLite.

use async_trait::async_trait;
use sqlx::{Sqlite, Transaction};

use crate::repositories::{
    NewPromptRecord, NewVersionRecord, PromptWriterRepo, StorageError, VersionRepo,
};

#[derive(Debug, Default, Clone, Copy)]
pub struct SqlitePromptWriterRepo;

#[async_trait]
impl PromptWriterRepo for SqlitePromptWriterRepo {
    async fn create_prompt(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        record: &NewPromptRecord,
    ) -> Result<i64, StorageError> {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO prompt
                (uuid, category_id, current_version_number, title, body_preview,
                 status, is_favorite, use_count, created_at, updated_at)
             VALUES (?1, ?2, 1, ?3, ?4, 'active', 0, 0, ?5, ?5)
             RETURNING id",
        )
        .bind(&record.uuid)
        .bind(record.category_id)
        .bind(&record.title)
        .bind(&record.preview)
        .bind(&record.created_at)
        .fetch_one(&mut **transaction)
        .await?;

        Ok(id)
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SqliteVersionRepo;

#[async_trait]
impl VersionRepo for SqliteVersionRepo {
    async fn insert_version(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        record: &NewVersionRecord,
    ) -> Result<(), StorageError> {
        sqlx::query(
            "INSERT INTO prompt_version
                (prompt_id, version_number, title, body, body_size,
                 token_estimate, change_kind, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .bind(record.prompt_id)
        .bind(record.version_number)
        .bind(&record.title)
        .bind(&record.body)
        .bind(record.body_size)
        .bind(record.token_estimate)
        .bind(record.change_kind)
        .bind(&record.created_at)
        .execute(&mut **transaction)
        .await?;

        Ok(())
    }
}
