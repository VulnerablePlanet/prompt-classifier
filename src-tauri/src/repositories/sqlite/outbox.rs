//! Implementación SQLite del outbox local y del estado de sincronización
//! (D-42.2/D-42.3).

use async_trait::async_trait;
use sqlx::{Row, Sqlite, SqlitePool, Transaction};

use crate::repositories::{
    NewOutboxOp, OutboxOp, OutboxRepo, StorageError, SyncStateRecord, SyncStateRepo,
};

#[derive(Debug, Default, Clone, Copy)]
pub struct SqliteOutboxRepo;

const OUTBOX_COLS: &str = "op_id, entity_type, entity_sync_id, rev, deleted_at, payload,
     state, attempt_count, last_error, created_at, updated_at";

fn map_outbox(row: &sqlx::sqlite::SqliteRow) -> OutboxOp {
    OutboxOp {
        op_id: row.get("op_id"),
        entity_type: row.get("entity_type"),
        entity_sync_id: row.get("entity_sync_id"),
        rev: row.get("rev"),
        deleted_at: row.get("deleted_at"),
        payload: row.get("payload"),
        state: row.get("state"),
        attempt_count: row.get("attempt_count"),
        last_error: row.get("last_error"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    }
}

#[async_trait]
impl OutboxRepo for SqliteOutboxRepo {
    async fn enqueue(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        op: &NewOutboxOp<'_>,
    ) -> Result<(), StorageError> {
        sqlx::query(
            "INSERT INTO outbox
                (op_id, entity_type, entity_sync_id, rev, deleted_at, payload,
                 state, attempt_count, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', 0, ?7, ?7)",
        )
        .bind(op.op_id)
        .bind(op.entity_type)
        .bind(op.entity_sync_id)
        .bind(op.rev)
        .bind(op.deleted_at)
        .bind(op.payload)
        .bind(op.created_at)
        .execute(&mut **transaction)
        .await?;
        Ok(())
    }

    async fn list_pending(
        &self,
        pool: &SqlitePool,
        limit: i64,
    ) -> Result<Vec<OutboxOp>, StorageError> {
        let sql = format!(
            "SELECT {OUTBOX_COLS}
             FROM outbox
             WHERE state IN ('pending', 'failed')
             ORDER BY created_at ASC, op_id ASC
             LIMIT ?1"
        );
        let rows = sqlx::query(&sql).bind(limit).fetch_all(pool).await?;
        Ok(rows.iter().map(map_outbox).collect())
    }

    async fn list_pushable(
        &self,
        pool: &SqlitePool,
        limit: i64,
    ) -> Result<Vec<OutboxOp>, StorageError> {
        let sql = format!(
            "SELECT {OUTBOX_COLS}
             FROM outbox
             WHERE state IN ('pending', 'failed')
               AND NOT (state = 'failed' AND last_error LIKE 'conflict:%')
             ORDER BY created_at ASC, op_id ASC
             LIMIT ?1"
        );
        let rows = sqlx::query(&sql).bind(limit).fetch_all(pool).await?;
        Ok(rows.iter().map(map_outbox).collect())
    }

    async fn list_conflicts(&self, pool: &SqlitePool) -> Result<Vec<OutboxOp>, StorageError> {
        let sql = format!(
            "SELECT {OUTBOX_COLS}
             FROM outbox
             WHERE state = 'failed' AND last_error LIKE 'conflict:%'
             ORDER BY created_at ASC, op_id ASC"
        );
        let rows = sqlx::query(&sql).fetch_all(pool).await?;
        Ok(rows.iter().map(map_outbox).collect())
    }

    async fn mark_synced(
        &self,
        pool: &SqlitePool,
        op_ids: &[String],
        now: &str,
    ) -> Result<u64, StorageError> {
        if op_ids.is_empty() {
            return Ok(0);
        }
        let placeholders = std::iter::repeat_n("?", op_ids.len())
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "UPDATE outbox
             SET state = 'synced', last_error = NULL, updated_at = ?
             WHERE state != 'synced' AND op_id IN ({placeholders})"
        );
        let mut query = sqlx::query(&sql).bind(now);
        for op_id in op_ids {
            query = query.bind(op_id);
        }
        let outcome = query.execute(pool).await?;
        Ok(outcome.rows_affected())
    }

    async fn mark_failed(
        &self,
        pool: &SqlitePool,
        op_id: &str,
        error: &str,
        now: &str,
    ) -> Result<bool, StorageError> {
        let outcome = sqlx::query(
            "UPDATE outbox
             SET state = 'failed',
                 attempt_count = attempt_count + 1,
                 last_error = ?2,
                 updated_at = ?3
             WHERE op_id = ?1 AND state != 'synced'",
        )
        .bind(op_id)
        .bind(error)
        .bind(now)
        .execute(pool)
        .await?;
        Ok(outcome.rows_affected() > 0)
    }

    async fn list_conflict_sync_ids(&self, pool: &SqlitePool) -> Result<Vec<String>, StorageError> {
        let rows: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT entity_sync_id
             FROM outbox
             WHERE state = 'failed' AND last_error LIKE 'conflict:%'",
        )
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    async fn count_pending(&self, pool: &SqlitePool) -> Result<i64, StorageError> {
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM outbox WHERE state IN ('pending', 'failed')")
                .fetch_one(pool)
                .await?;
        Ok(count)
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SqliteSyncStateRepo;

#[async_trait]
impl SyncStateRepo for SqliteSyncStateRepo {
    async fn get(&self, pool: &SqlitePool) -> Result<Option<SyncStateRecord>, StorageError> {
        let row = sqlx::query(
            "SELECT device_id, cursor, last_sync_at, last_error
             FROM sync_state
             WHERE singleton = 1",
        )
        .fetch_optional(pool)
        .await?;

        Ok(row.map(|row| SyncStateRecord {
            device_id: row.get("device_id"),
            cursor: row.get("cursor"),
            last_sync_at: row.get("last_sync_at"),
            last_error: row.get("last_error"),
        }))
    }

    async fn update_cursor(
        &self,
        pool: &SqlitePool,
        cursor: Option<&str>,
        synced_at: &str,
    ) -> Result<(), StorageError> {
        sqlx::query(
            "UPDATE sync_state
             SET cursor = ?1, last_sync_at = ?2, last_error = NULL
             WHERE singleton = 1",
        )
        .bind(cursor)
        .bind(synced_at)
        .execute(pool)
        .await?;
        Ok(())
    }

    async fn set_error(&self, pool: &SqlitePool, error: Option<&str>) -> Result<(), StorageError> {
        sqlx::query("UPDATE sync_state SET last_error = ?1 WHERE singleton = 1")
            .bind(error)
            .execute(pool)
            .await?;
        Ok(())
    }
}
