//! Sincronización local: payloads del outbox, encolado atómico y estado (D-42).
//!
//! La red vive en Rust (D-39); esta capa es la base local que la Fase 3 usará
//! para empujar el outbox y traer cambios del servidor sin bloquear la UI.

use std::sync::Arc;

use serde::Serialize;
use sqlx::{Sqlite, Transaction};

use crate::domain::sync::{new_ulid, SyncEntityType};
use crate::errors::AppError;
use crate::infrastructure::db::Database;
use crate::repositories::sqlite::{SqliteOutboxRepo, SqliteSyncStateRepo};
use crate::repositories::{NewOutboxOp, OutboxOp, OutboxRepo, StorageError, SyncStateRepo};

/// Snapshot sincronizable de un prompt (metadatos + cuerpo vigente).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptSyncPayload<'a> {
    pub title: &'a str,
    pub body: &'a str,
    pub category_sync_id: Option<&'a str>,
    pub tags: &'a [String],
    pub is_favorite: bool,
    pub status: &'a str,
    pub current_version_number: i64,
    pub created_at: &'a str,
    pub updated_at: &'a str,
}

/// Snapshot inmutable de una versión de prompt (RF-06, RN-04).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionSyncPayload<'a> {
    pub prompt_sync_id: &'a str,
    pub version_number: i64,
    pub title: &'a str,
    pub body: &'a str,
    pub body_size: i64,
    pub token_estimate: i64,
    pub change_kind: &'a str,
    pub editor_note: Option<&'a str>,
    pub created_at: &'a str,
}

/// Enlace prompt↔tag sincronizable.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptTagSyncPayload<'a> {
    pub prompt_sync_id: &'a str,
    pub tag_sync_id: &'a str,
    pub assigned_at: &'a str,
}

/// Snapshot de una categoría.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategorySyncPayload<'a> {
    pub name: &'a str,
    pub slug: &'a str,
    pub parent_sync_id: Option<&'a str>,
    pub path: &'a str,
    pub sort_order: i64,
    pub created_at: &'a str,
    pub updated_at: &'a str,
}

/// Snapshot de un tag del vocabulario.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagSyncPayload<'a> {
    pub name: &'a str,
    pub slug: &'a str,
    pub color: Option<&'a str>,
    pub status: &'a str,
    pub created_at: &'a str,
    pub updated_at: &'a str,
}

/// Metadatos de una operación de outbox que se encola en la transacción del
/// caso de uso (D-42.2).
#[derive(Debug, Clone, Copy)]
pub(crate) struct SyncOp<'a> {
    pub entity: SyncEntityType,
    pub entity_sync_id: &'a str,
    pub rev: i64,
    pub deleted_at: Option<&'a str>,
    pub now: &'a str,
}

/// Encola una operación con payload JSON en la transacción del caso de uso
/// (D-42.2 / D-14). Si el commit falla, la operación se revierte con el resto.
///
/// # Errors
/// [`StorageError`] si la serialización o la inserción fallan.
pub(crate) async fn enqueue_payload<T: Serialize>(
    outbox: &Arc<dyn OutboxRepo>,
    transaction: &mut Transaction<'_, Sqlite>,
    op: &SyncOp<'_>,
    payload: &T,
) -> Result<(), StorageError> {
    let payload = serde_json::to_string(payload)?;
    let op_id = new_ulid();
    outbox
        .enqueue(
            transaction,
            &NewOutboxOp {
                op_id: &op_id,
                entity_type: op.entity.as_db(),
                entity_sync_id: op.entity_sync_id,
                rev: op.rev,
                deleted_at: op.deleted_at,
                payload: &payload,
                created_at: op.now,
            },
        )
        .await
}

/// Estado de la sincronización local para la UI y el futuro cliente HTTP.
#[derive(Debug, Clone)]
pub struct SyncStatus {
    pub device_id: String,
    pub cursor: Option<String>,
    pub last_sync_at: Option<String>,
    pub last_error: Option<String>,
    pub pending_ops: i64,
}

/// Servicio de estado de sincronización (D-42.3).
#[derive(Clone)]
pub struct SyncService {
    db: Database,
    outbox: Arc<dyn OutboxRepo>,
    state: Arc<dyn SyncStateRepo>,
}

impl SyncService {
    #[must_use]
    pub fn new(db: Database) -> Self {
        Self {
            db,
            outbox: Arc::new(SqliteOutboxRepo),
            state: Arc::new(SqliteSyncStateRepo),
        }
    }

    /// Lee el estado local y cuántas operaciones quedan pendientes.
    ///
    /// # Errors
    /// [`AppError`] de almacenamiento si la lectura falla o falta la fila única.
    pub async fn status(&self) -> Result<SyncStatus, AppError> {
        let state = self.state.get(self.db.pool()).await?.ok_or_else(|| {
            AppError::storage(
                "sync.state_missing",
                "la fila de estado de sincronización no existe",
            )
        })?;
        let pending_ops = self.outbox.count_pending(self.db.pool()).await?;
        Ok(SyncStatus {
            device_id: state.device_id,
            cursor: state.cursor,
            last_sync_at: state.last_sync_at,
            last_error: state.last_error,
            pending_ops,
        })
    }

    /// Lista operaciones pendientes o fallidas para el próximo push.
    ///
    /// # Errors
    /// [`AppError`] de almacenamiento si la lectura falla.
    pub async fn pending(&self, limit: i64) -> Result<Vec<OutboxOp>, AppError> {
        Ok(self.outbox.list_pending(self.db.pool(), limit).await?)
    }

    /// Marca operaciones aceptadas por el servidor como sincronizadas.
    ///
    /// # Errors
    /// [`AppError`] de almacenamiento si la actualización falla.
    pub async fn mark_synced(&self, op_ids: &[String], now: &str) -> Result<u64, AppError> {
        Ok(self.outbox.mark_synced(self.db.pool(), op_ids, now).await?)
    }

    /// Registra un fallo de envío de una operación y su contador de intentos.
    ///
    /// # Errors
    /// [`AppError`] de almacenamiento si la actualización falla.
    pub async fn mark_failed(&self, op_id: &str, error: &str, now: &str) -> Result<bool, AppError> {
        Ok(self
            .outbox
            .mark_failed(self.db.pool(), op_id, error, now)
            .await?)
    }

    /// Avanza el cursor de pull y actualiza `last_sync_at`.
    ///
    /// # Errors
    /// [`AppError`] de almacenamiento si la actualización falla.
    pub async fn set_cursor(&self, cursor: Option<&str>, now: &str) -> Result<(), AppError> {
        Ok(self
            .state
            .update_cursor(self.db.pool(), cursor, now)
            .await?)
    }

    /// Guarda o limpia el último error de sincronización.
    ///
    /// # Errors
    /// [`AppError`] de almacenamiento si la actualización falla.
    pub async fn set_error(&self, error: Option<&str>) -> Result<(), AppError> {
        Ok(self.state.set_error(self.db.pool(), error).await?)
    }
}
