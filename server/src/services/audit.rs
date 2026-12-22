//! Registro de auditoría y acciones de moderación (sin datos sensibles).

use serde_json::Value;
use sqlx::PgConnection;

use crate::ids::new_ulid;
use crate::time_utils::now_utc;

const EMPTY_METADATA: &str = "{}";

/// Inserta un evento de auditoría en la conexión/transacción actual.
///
/// `metadata` solo debe llevar IDs y códigos; nunca cuerpos, tokens,
/// contraseñas ni emails.
///
/// # Errors
/// Propaga errores de SQLx.
pub async fn record_audit(
    conn: &mut PgConnection,
    actor_user_id: Option<&str>,
    actor_role: &str,
    event_type: &str,
    target_type: Option<&str>,
    target_id: Option<&str>,
    metadata: Option<Value>,
) -> Result<(), sqlx::Error> {
    let metadata = metadata.unwrap_or_else(|| serde_json::json!({}));
    if metadata == serde_json::json!({}) {
        sqlx::query(
            "INSERT INTO audit_events
                (id, actor_user_id, actor_role, event_type, target_type, target_id, metadata, created_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7::jsonb, $8)",
        )
        .bind(new_ulid())
        .bind(actor_user_id)
        .bind(actor_role)
        .bind(event_type)
        .bind(target_type)
        .bind(target_id)
        .bind(EMPTY_METADATA)
        .bind(now_utc())
        .execute(conn)
        .await?;
    } else {
        sqlx::query(
            "INSERT INTO audit_events
                (id, actor_user_id, actor_role, event_type, target_type, target_id, metadata, created_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(new_ulid())
        .bind(actor_user_id)
        .bind(actor_role)
        .bind(event_type)
        .bind(target_type)
        .bind(target_id)
        .bind(metadata)
        .bind(now_utc())
        .execute(conn)
        .await?;
    }
    Ok(())
}

/// Registra una acción de moderación en la transacción actual.
///
/// # Errors
/// Propaga errores de SQLx.
pub async fn record_moderation_action(
    conn: &mut PgConnection,
    community_prompt_id: &str,
    actor_user_id: Option<&str>,
    actor_role: &str,
    action: &str,
    reason: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO moderation_actions
            (id, community_prompt_id, actor_user_id, actor_role, action, reason, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(new_ulid())
    .bind(community_prompt_id)
    .bind(actor_user_id)
    .bind(actor_role)
    .bind(action)
    .bind(reason)
    .bind(now_utc())
    .execute(conn)
    .await?;
    Ok(())
}
