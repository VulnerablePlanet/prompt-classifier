//! Motor de sincronización del modo Comunidad (D-42): push por lotes del
//! outbox local, pull paginado y aplicación atómica con cursor.
//!
//! Los conflictos de dominio nunca se resuelven solos: la operación queda
//! `failed` con prefijo `conflict:` y el `sync_id` se excluye del pull para no
//! pisar datos locales. El cursor solo avanza dentro de la transacción de
//! aplicación exitosa.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde_json::Value;

use crate::domain::sync::SyncEntityType;
use crate::dto::IdString;
use crate::errors::{AppError, ErrorKind};
use crate::infrastructure::clock::now_iso;
use crate::infrastructure::db::Database;
use crate::repositories::sqlite::{SqliteOutboxRepo, SqliteSyncApplyRepo, SqliteSyncStateRepo};
use crate::repositories::{OutboxOp, OutboxRepo, RemoteSyncChange, SyncApplyRepo, SyncStateRepo};

use super::dto::{CommunitySyncStatusDto, SyncConflictDto, SyncRunResultDto};
use super::http::ApiClient;
use super::wire::{
    SyncChangeResponse, SyncOperationRequest, SyncPullResponse, SyncPushRequest, SyncPushResponse,
};

/// Tamaño máximo de lote aceptado por `/v1/sync/push`.
pub const MAX_PUSH_BATCH: i64 = 100;
/// Límite por página de pull; el servidor acepta 1..=200 y usa 100 por defecto.
const PULL_PAGE_LIMIT: i64 = 100;
/// Páginas de pull por sincronización; corta un servidor que no avance.
const MAX_PULL_PAGES: usize = 10_000;

fn sync_storage_error() -> AppError {
    AppError::storage(
        "sync.state_missing",
        "el estado local de sincronización no existe",
    )
}

fn sync_payload_error() -> AppError {
    AppError::storage(
        "sync.payload_invalid",
        "una operación local de sincronización tiene un payload inválido",
    )
}

/// Motor de push/pull sobre la base local y el cliente HTTP.
#[derive(Clone)]
pub struct CommunitySync {
    db: Database,
    client: Arc<ApiClient>,
    outbox: Arc<dyn OutboxRepo>,
    state: Arc<dyn SyncStateRepo>,
    apply: Arc<dyn SyncApplyRepo>,
}

impl std::fmt::Debug for CommunitySync {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommunitySync").finish_non_exhaustive()
    }
}

impl CommunitySync {
    /// Construye el motor sobre la base local y el cliente de sesión.
    #[must_use]
    pub fn new(db: Database, client: Arc<ApiClient>) -> Self {
        Self {
            db,
            client,
            outbox: Arc::new(SqliteOutboxRepo),
            state: Arc::new(SqliteSyncStateRepo),
            apply: Arc::new(SqliteSyncApplyRepo),
        }
    }

    /// Estado local de sincronización expuesto a la UI (sin payloads).
    ///
    /// # Errors
    /// [`AppError`] de almacenamiento si la lectura falla o falta la fila única.
    pub async fn status(&self) -> Result<CommunitySyncStatusDto, AppError> {
        let pool = self.db.pool();
        let state = self.state.get(pool).await?.ok_or_else(sync_storage_error)?;
        let pending_ops = self.outbox.count_pending(pool).await?;
        let conflicts =
            i64::try_from(self.outbox.list_conflicts(pool).await?.len()).unwrap_or(i64::MAX);
        Ok(CommunitySyncStatusDto {
            device_id: state.device_id,
            cursor: state.cursor,
            last_sync_at: state.last_sync_at,
            last_error: state.last_error,
            pending_ops: IdString::from(pending_ops),
            conflicts: IdString::from(conflicts),
        })
    }

    /// Ejecuta una sincronización completa: push del outbox y pull paginado.
    /// Registra el último `code` de error seguro si algo falla.
    ///
    /// # Errors
    /// [`AppError`] de red, sesión, validación o almacenamiento.
    pub async fn sync_now(&self) -> Result<SyncRunResultDto, AppError> {
        match self.run_sync().await {
            Ok(result) => Ok(result),
            Err(error) => {
                let _ = self
                    .state
                    .set_error(self.db.pool(), Some(&error.code))
                    .await;
                Err(error)
            }
        }
    }

    async fn run_sync(&self) -> Result<SyncRunResultDto, AppError> {
        let state = self
            .state
            .get(self.db.pool())
            .await?
            .ok_or_else(sync_storage_error)?;

        let (accepted, remote_revs) = self.push_all(&state.device_id).await?;
        let (applied, skipped) = self.pull_all().await?;
        let conflicts = self.conflict_dtos(&remote_revs).await?;

        Ok(SyncRunResultDto {
            accepted: IdString::from(accepted),
            conflicts,
            applied: IdString::from(applied),
            skipped: IdString::from(skipped),
        })
    }

    /// Empuja el outbox en lotes de hasta 100 operaciones hasta vaciarlo o
    /// encontrar un conflicto. Devuelve cuántas operaciones se aceptaron y el
    /// `remoteRev` reportado para los conflictos de esta corrida.
    async fn push_all(&self, device_id: &str) -> Result<(i64, HashMap<String, i64>), AppError> {
        let pool = self.db.pool();
        let mut accepted_total: i64 = 0;
        let mut remote_revs: HashMap<String, i64> = HashMap::new();

        loop {
            let ops = self.outbox.list_pushable(pool, MAX_PUSH_BATCH).await?;
            if ops.is_empty() {
                break;
            }

            let operations = Self::build_operations(&ops)?;
            let request = SyncPushRequest {
                device_id: device_id.to_string(),
                operations,
            };
            let response: SyncPushResponse = match self.client.sync_push(&request).await {
                Ok(response) => response,
                Err(error) => {
                    let now = now_iso();
                    for op in &ops {
                        let _ = self
                            .outbox
                            .mark_failed(pool, &op.op_id, &error.code, &now)
                            .await;
                    }
                    return Err(error);
                }
            };

            let now = now_iso();
            let batch_ids: HashSet<&str> = ops.iter().map(|op| op.op_id.as_str()).collect();
            let accepted_ids: Vec<String> = response
                .accepted
                .iter()
                .filter(|accepted| batch_ids.contains(accepted.op_id.as_str()))
                .map(|accepted| accepted.op_id.clone())
                .collect();
            let accepted_set: HashSet<&str> = accepted_ids.iter().map(String::as_str).collect();

            if !accepted_ids.is_empty() {
                self.outbox.mark_synced(pool, &accepted_ids, &now).await?;
                accepted_total = accepted_total
                    .saturating_add(i64::try_from(accepted_ids.len()).unwrap_or(i64::MAX));
            }

            let mut marked_conflicts: usize = 0;
            for conflict in &response.conflicts {
                let reason = conflict.reason.trim();
                let reason = if reason.is_empty() { "unknown" } else { reason };
                let error_text = format!("conflict:{reason}");
                remote_revs.insert(conflict.sync_id.clone(), conflict.remote_rev);
                for op in ops.iter().filter(|op| {
                    op.entity_sync_id == conflict.sync_id
                        && !accepted_set.contains(op.op_id.as_str())
                }) {
                    if self
                        .outbox
                        .mark_failed(pool, &op.op_id, &error_text, &now)
                        .await?
                    {
                        marked_conflicts = marked_conflicts.saturating_add(1);
                    }
                }
            }

            // Sin progreso real no se insiste: evita un bucle infinito si el
            // servidor responde algo inesperado para el lote enviado.
            if accepted_ids.is_empty() && marked_conflicts == 0 {
                break;
            }
        }

        Ok((accepted_total, remote_revs))
    }

    fn build_operations(ops: &[OutboxOp]) -> Result<Vec<SyncOperationRequest>, AppError> {
        let mut operations = Vec::with_capacity(ops.len());
        for op in ops {
            let entity_type =
                SyncEntityType::from_db(&op.entity_type).ok_or_else(sync_payload_error)?;
            let payload: Value =
                serde_json::from_str(&op.payload).map_err(|_| sync_payload_error())?;
            if !payload.is_object() {
                return Err(sync_payload_error());
            }
            operations.push(SyncOperationRequest {
                op_id: op.op_id.clone(),
                entity_type: entity_type.as_db().to_string(),
                sync_id: op.entity_sync_id.clone(),
                rev: op.rev,
                deleted_at: op.deleted_at.clone(),
                updated_at: op.created_at.clone(),
                payload,
            });
        }
        Ok(operations)
    }

    /// Trae todas las páginas de pull aplicando cada una en su propia
    /// transacción con el cursor nuevo. Devuelve `(applied, skipped)`.
    async fn pull_all(&self) -> Result<(i64, i64), AppError> {
        let pool = self.db.pool();
        let mut cursor = self.state.get(pool).await?.and_then(|state| state.cursor);
        let mut applied_total: i64 = 0;
        let mut skipped_total: i64 = 0;
        let mut pages: usize = 0;

        loop {
            let response: SyncPullResponse = self
                .client
                .sync_pull(cursor.as_deref(), PULL_PAGE_LIMIT)
                .await?;
            pages = pages.saturating_add(1);

            let mut unknown_skipped: i64 = 0;
            let mut changes = Vec::with_capacity(response.changes.len());
            for change in response.changes {
                match Self::remote_change(change) {
                    Some(remote) => changes.push(remote),
                    None => {
                        unknown_skipped = unknown_skipped.saturating_add(1);
                    }
                }
            }

            let next_cursor = if response.cursor.is_empty() {
                cursor.clone().unwrap_or_default()
            } else {
                response.cursor
            };
            // Validar antes de aplicar: si el servidor dice `hasMore` pero el
            // cursor no avanza, no se persiste este lote ni se reintenta.
            let stalled = next_cursor.is_empty() || cursor.as_deref() == Some(next_cursor.as_str());
            if response.has_more && (pages > MAX_PULL_PAGES || stalled) {
                return Err(AppError::network(
                    "network.invalid_response",
                    "la paginación de sincronización no avanzó",
                ));
            }

            let excluded = self.outbox.list_conflict_sync_ids(pool).await?;
            let applied_at = now_iso();
            let report = self
                .apply
                .apply_batch(
                    pool,
                    crate::repositories::SyncApplyBatch {
                        changes: &changes,
                        excluded: &excluded,
                        cursor: &next_cursor,
                        applied_at: &applied_at,
                    },
                )
                .await
                .map_err(AppError::from)?;

            applied_total = applied_total.saturating_add(report.applied);
            skipped_total = skipped_total
                .saturating_add(report.skipped)
                .saturating_add(unknown_skipped);

            if !response.has_more {
                break;
            }
            cursor = Some(next_cursor);
        }

        Ok((applied_total, skipped_total))
    }

    fn remote_change(change: SyncChangeResponse) -> Option<RemoteSyncChange> {
        let entity_type = SyncEntityType::from_db(&change.entity_type)?;
        Some(RemoteSyncChange {
            entity_type,
            sync_id: change.sync_id,
            server_rev: change.server_rev,
            deleted_at: change.deleted_at,
            payload: change.payload,
        })
    }

    async fn conflict_dtos(
        &self,
        remote_revs: &HashMap<String, i64>,
    ) -> Result<Vec<SyncConflictDto>, AppError> {
        let ops = self.outbox.list_conflicts(self.db.pool()).await?;
        Ok(ops
            .into_iter()
            .map(|op| {
                let reason = op
                    .last_error
                    .as_deref()
                    .and_then(|value| value.strip_prefix("conflict:"))
                    .filter(|value| !value.is_empty())
                    .unwrap_or("unknown")
                    .to_string();
                let remote_rev = remote_revs.get(&op.entity_sync_id).copied().unwrap_or(0);
                SyncConflictDto {
                    sync_id: op.entity_sync_id,
                    entity_type: op.entity_type,
                    reason,
                    op_id: Some(op.op_id),
                    local_rev: IdString::from(op.rev),
                    remote_rev: IdString::from(remote_rev),
                }
            })
            .collect())
    }
}

/// Un error de sesión caducada obliga a borrar tokens; se expone solo para
/// pruebas y diagnóstico interno.
#[must_use]
pub fn is_auth_failure(error: &AppError) -> bool {
    error.kind == ErrorKind::Unauthorized
}
