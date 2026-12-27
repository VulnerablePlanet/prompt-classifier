//! Escritura y lectura de `prompt` y `prompt_version` sobre SQLite.

use async_trait::async_trait;
use sqlx::{sqlite::SqliteRow, QueryBuilder, Row, Sqlite, SqlitePool, Transaction};

use crate::repositories::{
    NewPromptRecord, NewVersionRecord, PromptDetailRecord, PromptListFilter, PromptReaderRepo,
    PromptRowRecord, PromptStatusUpdate, PromptWriterRepo, SearchHit, StorageError,
    UpdatePromptRecord, UsageEventRecord, VersionRecord, VersionRepo,
};

const PROMPT_SELECT_COLS: &str =
    "id, uuid, sync_id, rev, category_id, current_version_number, title, status, is_favorite, use_count, created_at, updated_at";

fn map_prompt_row(row: &SqliteRow) -> PromptRowRecord {
    PromptRowRecord {
        id: row.get("id"),
        uuid: row.get("uuid"),
        sync_id: row.get("sync_id"),
        rev: row.get("rev"),
        category_id: row.get("category_id"),
        current_version_number: row.get("current_version_number"),
        title: row.get("title"),
        status: row.get("status"),
        is_favorite: row.get("is_favorite"),
        use_count: row.get("use_count"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    }
}

fn map_version_row(row: &SqliteRow) -> VersionRecord {
    VersionRecord {
        version_number: row.get("version_number"),
        title: row.get("title"),
        body: row.get("body"),
        body_size: row.get("body_size"),
        token_estimate: row.get("token_estimate"),
        change_kind: row.get("change_kind"),
        editor_note: row.get("editor_note"),
        created_at: row.get("created_at"),
    }
}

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
                (uuid, sync_id, category_id, current_version_number, title, body_preview,
                 status, is_favorite, use_count, created_at, updated_at)
             VALUES (?1, ?2, ?3, 1, ?4, ?5, 'active', 0, 0, ?6, ?6)
             RETURNING id",
        )
        .bind(&record.uuid)
        .bind(&record.sync_id)
        .bind(record.category_id)
        .bind(&record.title)
        .bind(&record.preview)
        .bind(&record.created_at)
        .fetch_one(&mut **transaction)
        .await?;

        Ok(id)
    }

    async fn find_prompt(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
    ) -> Result<Option<PromptRowRecord>, StorageError> {
        let sql = format!("SELECT {PROMPT_SELECT_COLS} FROM prompt WHERE id = ?1");
        let row = sqlx::query(&sql)
            .bind(prompt_id)
            .fetch_optional(&mut **transaction)
            .await?;
        Ok(row.as_ref().map(map_prompt_row))
    }

    async fn update_prompt(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        record: &UpdatePromptRecord<'_>,
    ) -> Result<(), StorageError> {
        sqlx::query(
            "UPDATE prompt
             SET title = ?2,
                 body_preview = ?3,
                 category_id = ?4,
                 current_version_number = ?5,
                 updated_at = ?6,
                 rev = rev + 1
             WHERE id = ?1",
        )
        .bind(record.prompt_id)
        .bind(record.title)
        .bind(record.preview)
        .bind(record.category_id)
        .bind(record.current_version_number)
        .bind(record.updated_at)
        .execute(&mut **transaction)
        .await?;
        Ok(())
    }

    async fn toggle_favorite(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
        now: &str,
    ) -> Result<Option<PromptRowRecord>, StorageError> {
        let sql = format!(
            "UPDATE prompt
             SET is_favorite = CASE WHEN is_favorite = 0 THEN 1 ELSE 0 END,
                 updated_at = ?2,
                 rev = rev + 1
             WHERE id = ?1
             RETURNING {PROMPT_SELECT_COLS}"
        );
        let row = sqlx::query(&sql)
            .bind(prompt_id)
            .bind(now)
            .fetch_optional(&mut **transaction)
            .await?;
        Ok(row.as_ref().map(map_prompt_row))
    }

    async fn set_status(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        update: &PromptStatusUpdate<'_>,
    ) -> Result<Option<PromptRowRecord>, StorageError> {
        let sql = format!(
            "UPDATE prompt
             SET status = ?2,
                 trashed_at = ?3,
                 updated_at = ?4,
                 rev = rev + 1
             WHERE id = ?1
             RETURNING {PROMPT_SELECT_COLS}"
        );
        let row = sqlx::query(&sql)
            .bind(update.prompt_id)
            .bind(update.status)
            .bind(update.trashed_at)
            .bind(update.updated_at)
            .fetch_optional(&mut **transaction)
            .await?;
        Ok(row.as_ref().map(map_prompt_row))
    }

    async fn delete_prompt(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
    ) -> Result<bool, StorageError> {
        let outcome = sqlx::query("DELETE FROM prompt WHERE id = ?1")
            .bind(prompt_id)
            .execute(&mut **transaction)
            .await?;
        Ok(outcome.rows_affected() > 0)
    }

    async fn record_usage(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        event: &UsageEventRecord<'_>,
    ) -> Result<Option<PromptRowRecord>, StorageError> {
        let Some(existing) = self.find_prompt(transaction, event.prompt_id).await? else {
            return Ok(None);
        };

        let inserted = sqlx::query(
            "INSERT OR IGNORE INTO usage_event (prompt_id, client_event_id, kind, occurred_at)
             VALUES (?1, ?2, ?3, ?4)",
        )
        .bind(event.prompt_id)
        .bind(event.client_event_id)
        .bind(event.kind)
        .bind(event.occurred_at)
        .execute(&mut **transaction)
        .await?;

        if inserted.rows_affected() == 0 {
            return Ok(Some(existing));
        }

        let sql = format!(
            "UPDATE prompt
             SET use_count = use_count + 1,
                 last_used_at = ?2
             WHERE id = ?1
             RETURNING {PROMPT_SELECT_COLS}"
        );
        let row = sqlx::query(&sql)
            .bind(event.prompt_id)
            .bind(event.occurred_at)
            .fetch_optional(&mut **transaction)
            .await?;
        Ok(row.as_ref().map(map_prompt_row))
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
                (prompt_id, sync_id, version_number, title, body, body_size,
                 token_estimate, change_kind, editor_note, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )
        .bind(record.prompt_id)
        .bind(&record.sync_id)
        .bind(record.version_number)
        .bind(&record.title)
        .bind(&record.body)
        .bind(record.body_size)
        .bind(record.token_estimate)
        .bind(record.change_kind)
        .bind(&record.editor_note)
        .bind(&record.created_at)
        .execute(&mut **transaction)
        .await?;

        Ok(())
    }

    async fn find_version(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
        version_number: i64,
    ) -> Result<Option<VersionRecord>, StorageError> {
        let row = sqlx::query(
            "SELECT version_number, title, body, body_size, token_estimate, change_kind, editor_note, created_at
             FROM prompt_version
             WHERE prompt_id = ?1 AND version_number = ?2",
        )
        .bind(prompt_id)
        .bind(version_number)
        .fetch_optional(&mut **transaction)
        .await?;

        Ok(row.as_ref().map(map_version_row))
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SqlitePromptReaderRepo;

#[async_trait]
impl PromptReaderRepo for SqlitePromptReaderRepo {
    async fn list_prompts(
        &self,
        pool: &SqlitePool,
        filter: &PromptListFilter,
    ) -> Result<Vec<SearchHit>, StorageError> {
        let status = if filter.trashed_only {
            "trashed"
        } else {
            "active"
        };

        let mut qb: QueryBuilder<'_, Sqlite> = QueryBuilder::new(
            "SELECT p.id, p.title, p.body_preview, p.is_favorite, p.use_count, p.updated_at
             FROM prompt p ",
        );
        if filter.category_path_prefix.is_some() {
            qb.push("JOIN category c ON c.id = p.category_id ");
        }
        qb.push("WHERE p.status = ");
        qb.push_bind(status);
        qb.push(" AND p.deleted_at IS NULL");

        if filter.favorites_only {
            qb.push(" AND p.is_favorite = 1");
        }
        if let Some(prefix) = &filter.category_path_prefix {
            qb.push(" AND c.path LIKE ");
            qb.push_bind(format!("{prefix}%"));
        }

        qb.push(" ORDER BY p.updated_at DESC, p.id DESC LIMIT ");
        qb.push_bind(filter.limit);
        qb.push(" OFFSET ");
        qb.push_bind(filter.offset);

        let rows = qb.build().fetch_all(pool).await?;
        Ok(rows
            .into_iter()
            .map(|row| SearchHit {
                id: row.get("id"),
                title: row.get("title"),
                excerpt: row.get("body_preview"),
                is_favorite: row.get("is_favorite"),
                use_count: row.get("use_count"),
                updated_at: row.get("updated_at"),
            })
            .collect())
    }

    async fn get_prompt_detail(
        &self,
        pool: &SqlitePool,
        prompt_id: i64,
    ) -> Result<Option<PromptDetailRecord>, StorageError> {
        let Some(row) = sqlx::query(
            "SELECT p.id, p.uuid, p.category_id, p.current_version_number, p.title,
                    p.status, p.is_favorite, p.use_count, p.last_used_at, p.created_at, p.updated_at,
                    v.body
             FROM prompt p
             JOIN prompt_version v
               ON v.prompt_id = p.id AND v.version_number = p.current_version_number
             WHERE p.id = ?1
               AND p.deleted_at IS NULL
               AND v.deleted_at IS NULL",
        )
        .bind(prompt_id)
        .fetch_optional(pool)
        .await?
        else {
            return Ok(None);
        };

        let tags: Vec<String> = sqlx::query_scalar(
            "SELECT t.name
             FROM tag t
             JOIN prompt_tag pt ON pt.tag_id = t.id
             WHERE pt.prompt_id = ?1
               AND pt.deleted_at IS NULL
               AND t.deleted_at IS NULL
             ORDER BY t.name COLLATE NOCASE ASC",
        )
        .bind(prompt_id)
        .fetch_all(pool)
        .await?;

        let version_rows = sqlx::query(
            "SELECT version_number, title, body, body_size, token_estimate, change_kind, editor_note, created_at
             FROM prompt_version
             WHERE prompt_id = ?1 AND deleted_at IS NULL
             ORDER BY version_number DESC",
        )
        .bind(prompt_id)
        .fetch_all(pool)
        .await?;

        let versions = version_rows.iter().map(map_version_row).collect();

        Ok(Some(PromptDetailRecord {
            id: row.get("id"),
            uuid: row.get("uuid"),
            category_id: row.get("category_id"),
            current_version_number: row.get("current_version_number"),
            title: row.get("title"),
            body: row.get("body"),
            status: row.get("status"),
            is_favorite: row.get("is_favorite"),
            use_count: row.get("use_count"),
            last_used_at: row.get("last_used_at"),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
            tags,
            versions,
        }))
    }
}
