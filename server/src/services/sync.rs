//! Sincronización servidor: push idempotente por lotes, LWW de metadatos,
//! versiones inmutables (unión), tombstones y pull por cursor opaco (D-42).

use std::collections::HashSet;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{PgConnection, Row};
use time::OffsetDateTime;

use crate::error::{ApiError, ApiResult};
use crate::ids::is_valid_ulid;
use crate::state::AppState;
use crate::time_utils::{format_ts, now_utc, parse_ts};
use crate::validation::{
    is_valid_device_id, MAX_BODY_BYTES, MAX_PAYLOAD_BYTES, MAX_SYNC_OPERATIONS,
    MAX_TAGS_PER_PROMPT, MAX_TAG_LEN, MAX_TITLE_CHARS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncEntityType {
    Prompt,
    PromptVersion,
    Category,
    Tag,
    PromptTag,
}

impl SyncEntityType {
    #[must_use]
    pub fn as_db(self) -> &'static str {
        match self {
            Self::Prompt => "prompt",
            Self::PromptVersion => "prompt_version",
            Self::Category => "category",
            Self::Tag => "tag",
            Self::PromptTag => "prompt_tag",
        }
    }

    /// Nombre de la tabla PostgreSQL que almacena la entidad.
    #[must_use]
    pub fn as_table(self) -> &'static str {
        match self {
            Self::Prompt => "prompts",
            Self::PromptVersion => "prompt_versions",
            Self::Category => "categories",
            Self::Tag => "tags",
            Self::PromptTag => "prompt_tags",
        }
    }

    #[must_use]
    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "prompt" => Some(Self::Prompt),
            "prompt_version" => Some(Self::PromptVersion),
            "category" => Some(Self::Category),
            "tag" => Some(Self::Tag),
            "prompt_tag" => Some(Self::PromptTag),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncOperation {
    pub op_id: String,
    pub entity_type: SyncEntityType,
    pub sync_id: String,
    pub rev: i64,
    #[serde(default)]
    pub deleted_at: Option<String>,
    pub updated_at: String,
    pub payload: Value,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPushRequest {
    pub device_id: String,
    pub operations: Vec<SyncOperation>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AcceptedOp {
    pub op_id: String,
    pub server_rev: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncConflictItem {
    pub sync_id: String,
    pub reason: String,
    pub local_rev: i64,
    pub remote_rev: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPushResponse {
    pub accepted: Vec<AcceptedOp>,
    pub conflicts: Vec<SyncConflictItem>,
    pub cursor: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncChange {
    pub entity_type: SyncEntityType,
    pub sync_id: String,
    pub server_rev: i64,
    pub deleted_at: Option<String>,
    pub payload: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPullResponse {
    pub changes: Vec<SyncChange>,
    pub cursor: String,
    pub has_more: bool,
}

/// Cursor opaco: base64url sin padding de `r:<server_rev>`.
#[must_use]
pub fn encode_cursor(server_rev: i64) -> String {
    URL_SAFE_NO_PAD.encode(format!("r:{server_rev}").as_bytes())
}

fn decode_cursor(raw: &str) -> ApiResult<i64> {
    let invalid = || ApiError::validation("cursor", "validation.invalid", "cursor inválido");
    let bytes = URL_SAFE_NO_PAD
        .decode(raw.as_bytes())
        .map_err(|_| invalid())?;
    let text = String::from_utf8(bytes).map_err(|_| invalid())?;
    let value = text.strip_prefix("r:").ok_or_else(invalid)?;
    let rev = value.parse::<i64>().map_err(|_| invalid())?;
    if rev < 0 {
        return Err(invalid());
    }
    Ok(rev)
}

fn payload_str<'a>(payload: &'a Value, key: &str) -> Option<&'a str> {
    payload.get(key).and_then(Value::as_str)
}

fn payload_i64(payload: &Value, key: &str) -> Option<i64> {
    payload.get(key).and_then(Value::as_i64)
}

#[derive(Debug, Clone)]
struct ValidatedOp {
    op: SyncOperation,
    updated_at: OffsetDateTime,
    deleted_at: Option<OffsetDateTime>,
}

fn validate_payload_shape(index: usize, payload: &Value) -> ApiResult<()> {
    if !payload.is_object() {
        return Err(ApiError::validation(
            format!("operations[{index}].payload"),
            "validation.invalid",
            "el payload debe ser un objeto JSON",
        ));
    }
    let size = serde_json::to_vec(payload)
        .map(|v| v.len())
        .unwrap_or(usize::MAX);
    if size > MAX_PAYLOAD_BYTES {
        return Err(ApiError::validation(
            format!("operations[{index}].payload"),
            "validation.too_large",
            "el payload supera el tamaño máximo permitido",
        ));
    }
    Ok(())
}

fn validate_active_payload(index: usize, entity: SyncEntityType, payload: &Value) -> ApiResult<()> {
    let invalid =
        |field: String, message: &str| ApiError::validation(field, "validation.invalid", message);
    match entity {
        SyncEntityType::Prompt => {
            let title = payload
                .get("title")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    invalid(
                        format!("operations[{index}].payload.title"),
                        "falta el título",
                    )
                })?;
            if title.trim().is_empty() || title.chars().count() > MAX_TITLE_CHARS {
                return Err(invalid(
                    format!("operations[{index}].payload.title"),
                    "título vacío o demasiado largo",
                ));
            }
            let body = payload.get("body").and_then(Value::as_str).ok_or_else(|| {
                invalid(
                    format!("operations[{index}].payload.body"),
                    "falta el cuerpo",
                )
            })?;
            if body.trim().is_empty() || body.len() > MAX_BODY_BYTES {
                return Err(invalid(
                    format!("operations[{index}].payload.body"),
                    "cuerpo vacío o demasiado largo",
                ));
            }
            let version = payload_i64(payload, "currentVersionNumber").unwrap_or(0);
            if version < 1 {
                return Err(invalid(
                    format!("operations[{index}].payload.currentVersionNumber"),
                    "la versión actual debe ser un entero positivo",
                ));
            }
            if let Some(tags) = payload.get("tags").and_then(Value::as_array) {
                validate_tags(index, tags)?;
            }
            if let Some(category) = payload.get("categorySyncId").and_then(Value::as_str) {
                if !is_valid_ulid(category) {
                    return Err(invalid(
                        format!("operations[{index}].payload.categorySyncId"),
                        "categorySyncId debe ser un ULID",
                    ));
                }
            }
        }
        SyncEntityType::PromptVersion => {
            let prompt_sync_id = payload
                .get("promptSyncId")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !is_valid_ulid(prompt_sync_id) {
                return Err(invalid(
                    format!("operations[{index}].payload.promptSyncId"),
                    "promptSyncId debe ser un ULID",
                ));
            }
            let version = payload_i64(payload, "versionNumber").unwrap_or(0);
            if version < 1 {
                return Err(invalid(
                    format!("operations[{index}].payload.versionNumber"),
                    "versionNumber debe ser un entero positivo",
                ));
            }
            if let Some(title) = payload.get("title").and_then(Value::as_str) {
                if title.chars().count() > MAX_TITLE_CHARS {
                    return Err(invalid(
                        format!("operations[{index}].payload.title"),
                        "título demasiado largo",
                    ));
                }
            }
            if let Some(body) = payload.get("body").and_then(Value::as_str) {
                if body.len() > MAX_BODY_BYTES {
                    return Err(invalid(
                        format!("operations[{index}].payload.body"),
                        "cuerpo demasiado largo",
                    ));
                }
            }
        }
        SyncEntityType::Category => {
            let parent = payload.get("parentSyncId").and_then(Value::as_str);
            if let Some(parent) = parent {
                if !is_valid_ulid(parent) {
                    return Err(invalid(
                        format!("operations[{index}].payload.parentSyncId"),
                        "parentSyncId debe ser un ULID",
                    ));
                }
            }
        }
        SyncEntityType::Tag => {}
        SyncEntityType::PromptTag => {
            let prompt_sync_id = payload
                .get("promptSyncId")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let tag_sync_id = payload
                .get("tagSyncId")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !is_valid_ulid(prompt_sync_id) || !is_valid_ulid(tag_sync_id) {
                return Err(invalid(
                    format!("operations[{index}].payload"),
                    "promptSyncId y tagSyncId deben ser ULID",
                ));
            }
        }
    }
    Ok(())
}

fn validate_tags(index: usize, tags: &[Value]) -> ApiResult<()> {
    if tags.len() > MAX_TAGS_PER_PROMPT {
        return Err(ApiError::validation(
            format!("operations[{index}].payload.tags"),
            "validation.invalid",
            "demasiados tags",
        ));
    }
    for tag in tags {
        let Some(value) = tag.as_str() else {
            return Err(ApiError::validation(
                format!("operations[{index}].payload.tags"),
                "validation.invalid",
                "los tags deben ser texto",
            ));
        };
        if value.trim().is_empty() || value.chars().count() > MAX_TAG_LEN {
            return Err(ApiError::validation(
                format!("operations[{index}].payload.tags"),
                "validation.invalid",
                "tag vacío o demasiado largo",
            ));
        }
    }
    Ok(())
}

fn valid_entity_payload(index: usize, payload: &Value) -> ApiResult<()> {
    validate_payload_shape(index, payload)
}

fn validate_request(request: &SyncPushRequest) -> ApiResult<Vec<ValidatedOp>> {
    if !is_valid_device_id(&request.device_id) {
        return Err(ApiError::validation(
            "deviceId",
            "validation.invalid",
            "deviceId inválido",
        ));
    }
    if request.operations.len() > MAX_SYNC_OPERATIONS {
        return Err(ApiError::validation(
            "operations",
            "validation.invalid",
            "demasiadas operaciones en un solo lote",
        ));
    }
    let mut seen_ops = HashSet::with_capacity(request.operations.len());
    let mut validated = Vec::with_capacity(request.operations.len());
    for (index, op) in request.operations.iter().enumerate() {
        if !is_valid_ulid(&op.op_id) {
            return Err(ApiError::validation(
                format!("operations[{index}].opId"),
                "validation.invalid",
                "opId debe ser un ULID",
            ));
        }
        if !seen_ops.insert(op.op_id.clone()) {
            return Err(ApiError::validation(
                format!("operations[{index}].opId"),
                "validation.invalid",
                "opId duplicado en el mismo lote",
            ));
        }
        if !is_valid_ulid(&op.sync_id) {
            return Err(ApiError::validation(
                format!("operations[{index}].syncId"),
                "validation.invalid",
                "syncId debe ser un ULID",
            ));
        }
        if op.rev < 0 {
            return Err(ApiError::validation(
                format!("operations[{index}].rev"),
                "validation.invalid",
                "rev debe ser no negativo",
            ));
        }
        let Some(updated_at) = parse_ts(&op.updated_at) else {
            return Err(ApiError::validation(
                format!("operations[{index}].updatedAt"),
                "validation.invalid",
                "updatedAt debe ser ISO-8601",
            ));
        };
        let deleted_at = match &op.deleted_at {
            None => None,
            Some(raw) => match parse_ts(raw) {
                Some(value) => Some(value),
                None => {
                    return Err(ApiError::validation(
                        format!("operations[{index}].deletedAt"),
                        "validation.invalid",
                        "deletedAt debe ser ISO-8601",
                    ));
                }
            },
        };
        valid_entity_payload(index, &op.payload)?;
        if deleted_at.is_none() {
            validate_active_payload(index, op.entity_type, &op.payload)?;
        }
        validated.push(ValidatedOp {
            op: op.clone(),
            updated_at,
            deleted_at,
        });
    }
    Ok(validated)
}

#[derive(Debug, Clone)]
struct ExistingRow {
    rev: i64,
    server_rev: i64,
    updated_at: OffsetDateTime,
    deleted_at: Option<OffsetDateTime>,
    payload: Value,
    last_device_id: String,
}

#[derive(Debug)]
enum Outcome {
    Accepted {
        server_rev: i64,
    },
    Conflict {
        reason: &'static str,
        remote_rev: i64,
    },
}

async fn next_server_rev(conn: &mut PgConnection) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT nextval('sync_change_seq')")
        .fetch_one(&mut *conn)
        .await
}

async fn current_server_rev(conn: &mut PgConnection) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT CASE WHEN is_called THEN last_value ELSE 0 END FROM sync_change_seq")
        .fetch_one(&mut *conn)
        .await
}

async fn fetch_existing(
    conn: &mut PgConnection,
    table: &'static str,
    user_id: &str,
    sync_id: &str,
) -> Result<Option<ExistingRow>, sqlx::Error> {
    let sql = format!(
        "SELECT rev, server_rev, updated_at, deleted_at, payload, last_device_id
         FROM {table} WHERE user_id = $1 AND sync_id = $2 FOR UPDATE"
    );
    let row = sqlx::query(&sql)
        .bind(user_id)
        .bind(sync_id)
        .fetch_optional(&mut *conn)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(ExistingRow {
        rev: row.try_get("rev")?,
        server_rev: row.try_get("server_rev")?,
        updated_at: row.try_get("updated_at")?,
        deleted_at: row.try_get("deleted_at")?,
        payload: row.try_get("payload")?,
        last_device_id: row.try_get("last_device_id")?,
    }))
}

fn ordering_newer(incoming: &ValidatedOp, device_id: &str, existing: &ExistingRow) -> bool {
    let incoming_key = (incoming.op.rev, incoming.updated_at, device_id);
    let existing_key = (
        existing.rev,
        existing.updated_at,
        existing.last_device_id.as_str(),
    );
    incoming_key > existing_key
}

async fn insert_entity_row(
    conn: &mut PgConnection,
    entity: SyncEntityType,
    user_id: &str,
    device_id: &str,
    op: &ValidatedOp,
    server_rev: i64,
    payload: &Value,
) -> Result<(), sqlx::Error> {
    let table = entity.as_table();
    let sql = format!(
        "INSERT INTO {table}
            (user_id, sync_id, rev, server_rev, updated_at, deleted_at, payload, last_device_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)"
    );
    sqlx::query(&sql)
        .bind(user_id)
        .bind(&op.op.sync_id)
        .bind(op.op.rev)
        .bind(server_rev)
        .bind(op.updated_at)
        .bind(op.deleted_at)
        .bind(payload)
        .bind(device_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

async fn update_entity_row(
    conn: &mut PgConnection,
    entity: SyncEntityType,
    user_id: &str,
    device_id: &str,
    op: &ValidatedOp,
    server_rev: i64,
    payload: &Value,
) -> Result<(), sqlx::Error> {
    let table = entity.as_table();
    let sql = format!(
        "UPDATE {table}
         SET rev = $3, server_rev = $4, updated_at = $5, deleted_at = $6,
             payload = $7, last_device_id = $8
         WHERE user_id = $1 AND sync_id = $2"
    );
    sqlx::query(&sql)
        .bind(user_id)
        .bind(&op.op.sync_id)
        .bind(op.op.rev)
        .bind(server_rev)
        .bind(op.updated_at)
        .bind(op.deleted_at)
        .bind(payload)
        .bind(device_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

async fn apply_lww(
    conn: &mut PgConnection,
    entity: SyncEntityType,
    user_id: &str,
    device_id: &str,
    op: &ValidatedOp,
) -> Result<Outcome, sqlx::Error> {
    let existing = fetch_existing(conn, entity.as_table(), user_id, &op.op.sync_id).await?;
    let Some(existing) = existing else {
        if op.deleted_at.is_some() {
            // Tombstone de una entidad que el servidor nunca conoció.
            return Ok(Outcome::Accepted { server_rev: 0 });
        }
        let server_rev = next_server_rev(conn).await?;
        insert_entity_row(
            conn,
            entity,
            user_id,
            device_id,
            op,
            server_rev,
            &op.op.payload,
        )
        .await?;
        return Ok(Outcome::Accepted { server_rev });
    };

    if ordering_newer(op, device_id, &existing) {
        let server_rev = next_server_rev(conn).await?;
        let stored_payload = if op.deleted_at.is_some() {
            json!({})
        } else {
            op.op.payload.clone()
        };
        update_entity_row(
            conn,
            entity,
            user_id,
            device_id,
            op,
            server_rev,
            &stored_payload,
        )
        .await?;
        Ok(Outcome::Accepted { server_rev })
    } else {
        Ok(Outcome::Accepted {
            server_rev: existing.server_rev,
        })
    }
}

/// Superpone solo metadatos no versionados de una base de contenido antigua
/// sobre el snapshot vigente, sin regresar título, cuerpo ni versión.
fn merge_metadata(existing: &Value, incoming: &Value) -> Value {
    let mut merged = existing.clone();
    let (Some(target), Some(source)) = (merged.as_object_mut(), incoming.as_object()) else {
        return merged;
    };
    for key in ["isFavorite", "status", "updatedAt"] {
        if let Some(value) = source.get(key) {
            target.insert(key.to_string(), value.clone());
        }
    }
    merged
}

async fn apply_prompt(
    conn: &mut PgConnection,
    user_id: &str,
    device_id: &str,
    op: &ValidatedOp,
) -> Result<Outcome, sqlx::Error> {
    let existing = fetch_existing(conn, "prompts", user_id, &op.op.sync_id).await?;
    let Some(existing) = existing else {
        if op.deleted_at.is_some() {
            // Borrado de un prompt que el servidor nunca conoció.
            return Ok(Outcome::Accepted { server_rev: 0 });
        }
        let server_rev = next_server_rev(conn).await?;
        insert_entity_row(
            conn,
            SyncEntityType::Prompt,
            user_id,
            device_id,
            op,
            server_rev,
            &op.op.payload,
        )
        .await?;
        return Ok(Outcome::Accepted { server_rev });
    };

    let incoming_deleted = op.deleted_at.is_some();
    let existing_deleted = existing.deleted_at.is_some();

    if incoming_deleted && existing_deleted {
        return Ok(Outcome::Accepted {
            server_rev: existing.server_rev,
        });
    }

    if incoming_deleted {
        if ordering_newer(op, device_id, &existing) {
            let server_rev = next_server_rev(conn).await?;
            let existing_version =
                payload_i64(&existing.payload, "currentVersionNumber").unwrap_or(0);
            // Tombstone mínimo: conserva la versión para trazabilidad.
            let tombstone = json!({ "currentVersionNumber": existing_version });
            update_entity_row(
                conn,
                SyncEntityType::Prompt,
                user_id,
                device_id,
                op,
                server_rev,
                &tombstone,
            )
            .await?;
            Ok(Outcome::Accepted { server_rev })
        } else {
            Ok(Outcome::Accepted {
                server_rev: existing.server_rev,
            })
        }
    } else if existing_deleted {
        if op.op.rev < existing.rev {
            // Edición anterior al borrado confirmado: el tombstone gana.
            Ok(Outcome::Accepted {
                server_rev: existing.server_rev,
            })
        } else {
            // Edición concurrente/posterior contra un borrado: resolución manual.
            Ok(Outcome::Conflict {
                reason: "tombstone_vs_edit",
                remote_rev: existing.rev,
            })
        }
    } else {
        let incoming_version = payload_i64(&op.op.payload, "currentVersionNumber").unwrap_or(0);
        let existing_version = payload_i64(&existing.payload, "currentVersionNumber").unwrap_or(0);
        let body_same =
            payload_str(&op.op.payload, "body") == payload_str(&existing.payload, "body");
        let same_device = device_id == existing.last_device_id;
        let newer = ordering_newer(op, device_id, &existing);

        if incoming_version == existing_version && !body_same && !same_device {
            // Dos dispositivos editaron el cuerpo sobre la misma versión.
            return Ok(Outcome::Conflict {
                reason: "body_diverged",
                remote_rev: existing.rev,
            });
        }
        if !newer {
            // Operación obsoleta o duplicada: el servidor conserva su estado.
            return Ok(Outcome::Accepted {
                server_rev: existing.server_rev,
            });
        }
        let stored_payload = if incoming_version < existing_version {
            // Metadatos de una base de contenido antigua: no pisan el cuerpo
            // ni el título de la versión vigente.
            merge_metadata(&existing.payload, &op.op.payload)
        } else {
            op.op.payload.clone()
        };
        let server_rev = next_server_rev(conn).await?;
        update_entity_row(
            conn,
            SyncEntityType::Prompt,
            user_id,
            device_id,
            op,
            server_rev,
            &stored_payload,
        )
        .await?;
        Ok(Outcome::Accepted { server_rev })
    }
}

async fn apply_prompt_version(
    conn: &mut PgConnection,
    user_id: &str,
    device_id: &str,
    op: &ValidatedOp,
) -> Result<Outcome, sqlx::Error> {
    let existing = fetch_existing(conn, "prompt_versions", user_id, &op.op.sync_id).await?;
    let incoming_tombstone = op.deleted_at.is_some();

    if let Some(existing) = existing {
        if existing.deleted_at.is_some() {
            if incoming_tombstone {
                return Ok(Outcome::Accepted {
                    server_rev: existing.server_rev,
                });
            }
            return Ok(Outcome::Conflict {
                reason: "versioned_duplicate",
                remote_rev: existing.rev,
            });
        }
        if incoming_tombstone {
            if ordering_newer(op, device_id, &existing) {
                let server_rev = next_server_rev(conn).await?;
                update_entity_row(
                    conn,
                    SyncEntityType::PromptVersion,
                    user_id,
                    device_id,
                    op,
                    server_rev,
                    &json!({}),
                )
                .await?;
                Ok(Outcome::Accepted { server_rev })
            } else {
                Ok(Outcome::Accepted {
                    server_rev: existing.server_rev,
                })
            }
        } else if op.op.payload == existing.payload {
            Ok(Outcome::Accepted {
                server_rev: existing.server_rev,
            })
        } else {
            // Las versiones son inmutables: nunca se sobrescriben.
            Ok(Outcome::Conflict {
                reason: "versioned_duplicate",
                remote_rev: existing.rev,
            })
        }
    } else if incoming_tombstone {
        // Versión local que nunca llegó al servidor.
        Ok(Outcome::Accepted { server_rev: 0 })
    } else {
        let prompt_sync_id = payload_str(&op.op.payload, "promptSyncId").unwrap_or_default();
        let version_number =
            i32::try_from(payload_i64(&op.op.payload, "versionNumber").unwrap_or(0)).unwrap_or(0);
        let duplicate = sqlx::query(
            "SELECT rev FROM prompt_versions
             WHERE user_id = $1 AND prompt_sync_id = $2 AND version_number = $3",
        )
        .bind(user_id)
        .bind(prompt_sync_id)
        .bind(version_number)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(row) = duplicate {
            let remote_rev: i64 = row.try_get("rev")?;
            return Ok(Outcome::Conflict {
                reason: "versioned_duplicate",
                remote_rev,
            });
        }

        let server_rev = next_server_rev(conn).await?;
        sqlx::query(
            "INSERT INTO prompt_versions
                (user_id, sync_id, prompt_sync_id, version_number, rev, server_rev,
                 updated_at, deleted_at, payload, last_device_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(user_id)
        .bind(&op.op.sync_id)
        .bind(prompt_sync_id)
        .bind(version_number)
        .bind(op.op.rev)
        .bind(server_rev)
        .bind(op.updated_at)
        .bind(op.deleted_at)
        .bind(&op.op.payload)
        .bind(device_id)
        .execute(&mut *conn)
        .await?;
        Ok(Outcome::Accepted { server_rev })
    }
}

async fn apply_prompt_tag(
    conn: &mut PgConnection,
    user_id: &str,
    device_id: &str,
    op: &ValidatedOp,
) -> Result<Outcome, sqlx::Error> {
    let existing = fetch_existing(conn, "prompt_tags", user_id, &op.op.sync_id).await?;
    let incoming_tombstone = op.deleted_at.is_some();

    if existing.is_none() && incoming_tombstone {
        return Ok(Outcome::Accepted { server_rev: 0 });
    }

    if existing.is_none() {
        let prompt_sync_id = payload_str(&op.op.payload, "promptSyncId").unwrap_or_default();
        let tag_sync_id = payload_str(&op.op.payload, "tagSyncId").unwrap_or_default();
        let other = sqlx::query(
            "SELECT server_rev, rev FROM prompt_tags
             WHERE user_id = $1 AND prompt_sync_id = $2 AND tag_sync_id = $3",
        )
        .bind(user_id)
        .bind(prompt_sync_id)
        .bind(tag_sync_id)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(row) = other {
            // Misma relación con otra identidad: no se duplica el enlace.
            let _server_rev: i64 = row.try_get("server_rev")?;
            let remote_rev: i64 = row.try_get("rev")?;
            return Ok(Outcome::Conflict {
                reason: "versioned_duplicate",
                remote_rev,
            });
        }
        let server_rev = next_server_rev(conn).await?;
        sqlx::query(
            "INSERT INTO prompt_tags
                (user_id, sync_id, prompt_sync_id, tag_sync_id, rev, server_rev,
                 updated_at, deleted_at, payload, last_device_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(user_id)
        .bind(&op.op.sync_id)
        .bind(prompt_sync_id)
        .bind(tag_sync_id)
        .bind(op.op.rev)
        .bind(server_rev)
        .bind(op.updated_at)
        .bind(op.deleted_at)
        .bind(&op.op.payload)
        .bind(device_id)
        .execute(&mut *conn)
        .await?;
        return Ok(Outcome::Accepted { server_rev });
    }

    let Some(existing) = existing else {
        return Ok(Outcome::Accepted { server_rev: 0 });
    };
    if ordering_newer(op, device_id, &existing) {
        let server_rev = next_server_rev(conn).await?;
        let stored_payload = if incoming_tombstone {
            existing.payload.clone()
        } else {
            op.op.payload.clone()
        };
        // Revivir limpia el tombstone si la operación entrante es más nueva.
        update_entity_row(
            conn,
            SyncEntityType::PromptTag,
            user_id,
            device_id,
            op,
            server_rev,
            &stored_payload,
        )
        .await?;
        Ok(Outcome::Accepted { server_rev })
    } else {
        Ok(Outcome::Accepted {
            server_rev: existing.server_rev,
        })
    }
}

async fn record_operation(
    conn: &mut PgConnection,
    user_id: &str,
    op: &ValidatedOp,
    outcome: &Outcome,
) -> Result<(), sqlx::Error> {
    let (status, server_rev, reason, remote_rev) = match outcome {
        Outcome::Accepted { server_rev } => ("accepted", Some(*server_rev), None, None),
        Outcome::Conflict { reason, remote_rev } => {
            ("conflict", None, Some(*reason), Some(*remote_rev))
        }
    };
    sqlx::query(
        "INSERT INTO sync_operations
            (user_id, op_id, entity_type, sync_id, status, server_rev, conflict_reason,
             local_rev, remote_rev, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(user_id)
    .bind(&op.op.op_id)
    .bind(op.op.entity_type.as_db())
    .bind(&op.op.sync_id)
    .bind(status)
    .bind(server_rev)
    .bind(reason)
    .bind(op.op.rev)
    .bind(remote_rev)
    .bind(now_utc())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

async fn replay_operation(
    conn: &mut PgConnection,
    user_id: &str,
    op: &SyncOperation,
) -> Result<Option<Result<AcceptedOp, SyncConflictItem>>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT sync_id, status, server_rev, conflict_reason, local_rev, remote_rev
         FROM sync_operations WHERE user_id = $1 AND op_id = $2",
    )
    .bind(user_id)
    .bind(&op.op_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let sync_id: String = row.try_get("sync_id")?;
    let status: String = row.try_get("status")?;
    if status == "accepted" {
        let server_rev: Option<i64> = row.try_get("server_rev")?;
        Ok(Some(Ok(AcceptedOp {
            op_id: op.op_id.clone(),
            server_rev: server_rev.unwrap_or(0),
        })))
    } else {
        let reason: Option<String> = row.try_get("conflict_reason")?;
        let local_rev: i64 = row.try_get("local_rev")?;
        let remote_rev: Option<i64> = row.try_get("remote_rev")?;
        Ok(Some(Err(SyncConflictItem {
            sync_id,
            reason: reason.unwrap_or_else(|| "body_diverged".to_string()),
            local_rev,
            remote_rev: remote_rev.unwrap_or(0),
        })))
    }
}

async fn apply_operation(
    conn: &mut PgConnection,
    user_id: &str,
    device_id: &str,
    op: &ValidatedOp,
) -> Result<Outcome, sqlx::Error> {
    match op.op.entity_type {
        SyncEntityType::Prompt => apply_prompt(conn, user_id, device_id, op).await,
        SyncEntityType::PromptVersion => apply_prompt_version(conn, user_id, device_id, op).await,
        SyncEntityType::PromptTag => apply_prompt_tag(conn, user_id, device_id, op).await,
        SyncEntityType::Category => {
            apply_lww(conn, SyncEntityType::Category, user_id, device_id, op).await
        }
        SyncEntityType::Tag => apply_lww(conn, SyncEntityType::Tag, user_id, device_id, op).await,
    }
}

/// Empuja un lote de operaciones del outbox de forma idempotente.
///
/// # Errors
/// [`ApiError`] de validación o error interno; los conflictos de dominio se
/// devuelven en `conflicts` con HTTP 200.
pub async fn push(
    state: &AppState,
    user_id: &str,
    request: SyncPushRequest,
) -> ApiResult<SyncPushResponse> {
    let validated = validate_request(&request)?;
    let mut tx = state.pool.begin().await?;
    // Serializa pushes del mismo usuario para que la idempotencia y las
    // restricciones únicas no compitan entre transacciones.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;

    let mut accepted = Vec::new();
    let mut conflicts = Vec::new();
    for op in &validated {
        if let Some(previous) = replay_operation(&mut tx, user_id, &op.op).await? {
            match previous {
                Ok(item) => accepted.push(item),
                Err(item) => conflicts.push(item),
            }
            continue;
        }
        let outcome = apply_operation(&mut tx, user_id, &request.device_id, op).await?;
        record_operation(&mut tx, user_id, op, &outcome).await?;
        match outcome {
            Outcome::Accepted { server_rev } => accepted.push(AcceptedOp {
                op_id: op.op.op_id.clone(),
                server_rev,
            }),
            Outcome::Conflict { reason, remote_rev } => conflicts.push(SyncConflictItem {
                sync_id: op.op.sync_id.clone(),
                reason: reason.to_string(),
                local_rev: op.op.rev,
                remote_rev,
            }),
        }
    }

    let cursor_rev = current_server_rev(&mut tx).await?;
    tx.commit().await?;
    Ok(SyncPushResponse {
        accepted,
        conflicts,
        cursor: encode_cursor(cursor_rev),
    })
}

/// Descarga cambios del usuario desde un cursor opaco por lotes.
///
/// # Errors
/// [`ApiError`] de validación o error interno.
pub async fn pull(
    state: &AppState,
    user_id: &str,
    raw_cursor: Option<&str>,
    limit: Option<i64>,
) -> ApiResult<SyncPullResponse> {
    let cursor_rev = match raw_cursor {
        Some(raw) if !raw.is_empty() => decode_cursor(raw)?,
        _ => 0,
    };
    let limit = match limit {
        None => 100,
        Some(value) if (1..=200).contains(&value) => value,
        Some(_) => {
            return Err(ApiError::validation(
                "limit",
                "validation.invalid",
                "limit debe estar entre 1 y 200",
            ));
        }
    };

    let rows = sqlx::query(
        "SELECT entity_type, sync_id, server_rev, deleted_at, payload FROM (
            SELECT 'prompt'::text AS entity_type, sync_id, server_rev, deleted_at, payload
              FROM prompts WHERE user_id = $1 AND server_rev > $2
            UNION ALL
            SELECT 'prompt_version'::text, sync_id, server_rev, deleted_at, payload
              FROM prompt_versions WHERE user_id = $1 AND server_rev > $2
            UNION ALL
            SELECT 'category'::text, sync_id, server_rev, deleted_at, payload
              FROM categories WHERE user_id = $1 AND server_rev > $2
            UNION ALL
            SELECT 'tag'::text, sync_id, server_rev, deleted_at, payload
              FROM tags WHERE user_id = $1 AND server_rev > $2
            UNION ALL
            SELECT 'prompt_tag'::text, sync_id, server_rev, deleted_at, payload
              FROM prompt_tags WHERE user_id = $1 AND server_rev > $2
         ) changes
         ORDER BY server_rev ASC
         LIMIT $3",
    )
    .bind(user_id)
    .bind(cursor_rev)
    .bind(limit.saturating_add(1))
    .fetch_all(&state.pool)
    .await?;

    let has_more = i64::try_from(rows.len()).unwrap_or(0) > limit;
    let mut changes = Vec::new();
    for row in rows.into_iter().take(usize::try_from(limit).unwrap_or(0)) {
        let entity_raw: String = row.try_get("entity_type")?;
        let Some(entity_type) = SyncEntityType::from_db(&entity_raw) else {
            continue;
        };
        let deleted_at: Option<OffsetDateTime> = row.try_get("deleted_at")?;
        changes.push(SyncChange {
            entity_type,
            sync_id: row.try_get("sync_id")?,
            server_rev: row.try_get("server_rev")?,
            deleted_at: deleted_at.map(format_ts),
            payload: row.try_get("payload")?,
        });
    }

    let new_cursor_rev = changes
        .last()
        .map_or(cursor_rev, |change| change.server_rev);
    Ok(SyncPullResponse {
        cursor: encode_cursor(new_cursor_rev),
        has_more,
        changes,
    })
}
