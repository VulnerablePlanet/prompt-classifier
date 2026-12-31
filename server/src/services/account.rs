//! Cuenta: perfil, sesiones activas, exportación (GDPR) y eliminación con
//! anonimización del contenido público (D-41/D-44).

use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use time::OffsetDateTime;

use crate::auth_extractor::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::services::audit::record_audit;
use crate::services::auth::{SessionDto, UserDto};
use crate::services::community_marks::release_stars;
use crate::state::AppState;
use crate::time_utils::{format_ts, now_utc};

/// Lee el perfil actualizado de la cuenta autenticada.
///
/// # Errors
/// [`ApiError`] si la consulta falla o el usuario ya no existe.
pub async fn get_me(state: &AppState, auth: &AuthUser) -> ApiResult<UserDto> {
    let row = sqlx::query(
        "SELECT id, email::text AS email, email_verified_at, created_at
         FROM users WHERE id = $1",
    )
    .bind(&auth.user_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some(row) = row else {
        return Err(ApiError::unauthorized(
            "auth.unauthorized",
            "sesión inválida o expirada",
        ));
    };
    let verified_at: Option<OffsetDateTime> = row.try_get("email_verified_at")?;
    let created_at: OffsetDateTime = row.try_get("created_at")?;
    Ok(UserDto {
        id: row.try_get("id")?,
        email: row.try_get("email")?,
        email_verified: verified_at.is_some(),
        created_at: format_ts(created_at),
    })
}

/// Lista sesiones no revocadas ni expiradas del usuario.
///
/// # Errors
/// [`ApiError`] si la consulta falla.
pub async fn list_sessions(state: &AppState, auth: &AuthUser) -> ApiResult<Vec<SessionDto>> {
    let rows = sqlx::query(
        "SELECT id, created_at, last_used_at, user_agent
         FROM auth_sessions
         WHERE user_id = $1 AND revoked_at IS NULL AND expires_at > now()
         ORDER BY created_at DESC, id DESC",
    )
    .bind(&auth.user_id)
    .fetch_all(&state.pool)
    .await?;

    let mut sessions = Vec::with_capacity(rows.len());
    for row in rows {
        let id: String = row.try_get("id")?;
        let created_at: OffsetDateTime = row.try_get("created_at")?;
        let last_used_at: OffsetDateTime = row.try_get("last_used_at")?;
        let user_agent: Option<String> = row.try_get("user_agent")?;
        sessions.push(SessionDto {
            current: id == auth.session_id,
            id,
            created_at: format_ts(created_at),
            last_used_at: format_ts(last_used_at),
            user_agent,
        });
    }
    Ok(sessions)
}

/// Revoca todas las sesiones del usuario (incluida la actual).
///
/// # Errors
/// [`ApiError`] si la transacción falla.
pub async fn revoke_all_sessions(state: &AppState, auth: &AuthUser) -> ApiResult<()> {
    let now = now_utc();
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE auth_sessions SET revoked_at = $2
         WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(&auth.user_id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE refresh_tokens rt SET revoked_at = $2
         FROM auth_sessions s
         WHERE rt.session_id = s.id AND s.user_id = $1 AND rt.revoked_at IS NULL",
    )
    .bind(&auth.user_id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    record_audit(
        &mut tx,
        Some(&auth.user_id),
        "user",
        "auth.sessions_revoked",
        Some("user"),
        Some(&auth.user_id),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn sync_table_export(
    pool: &PgPool,
    table: &'static str,
    user_id: &str,
) -> Result<Vec<Value>, sqlx::Error> {
    let sql = format!(
        "SELECT sync_id, rev, server_rev, updated_at, deleted_at, last_device_id, payload
         FROM {table} WHERE user_id = $1 ORDER BY server_rev ASC"
    );
    let rows = sqlx::query(&sql).bind(user_id).fetch_all(pool).await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let sync_id: String = row.try_get("sync_id")?;
        let rev: i64 = row.try_get("rev")?;
        let server_rev: i64 = row.try_get("server_rev")?;
        let updated_at: OffsetDateTime = row.try_get("updated_at")?;
        let deleted_at: Option<OffsetDateTime> = row.try_get("deleted_at")?;
        let last_device_id: String = row.try_get("last_device_id")?;
        let payload: Value = row.try_get("payload")?;
        items.push(json!({
            "syncId": sync_id,
            "rev": rev,
            "serverRev": server_rev,
            "updatedAt": format_ts(updated_at),
            "deletedAt": deleted_at.map(format_ts),
            "lastDeviceId": last_device_id,
            "payload": payload,
        }));
    }
    Ok(items)
}

/// Marcas propias (guardados o estrellas): solo el id y la fecha, porque el
/// contenido es de otra persona.
async fn marks_export(
    pool: &PgPool,
    table: &'static str,
    user_id: &str,
) -> Result<Vec<Value>, sqlx::Error> {
    let sql = format!(
        "SELECT community_prompt_id, created_at FROM {table}
         WHERE user_id = $1 ORDER BY created_at ASC"
    );
    let rows = sqlx::query(&sql).bind(user_id).fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let created_at: OffsetDateTime = row.try_get("created_at")?;
            Ok(json!({
                "communityPromptId": row.try_get::<String, _>("community_prompt_id")?,
                "createdAt": format_ts(created_at),
            }))
        })
        .collect()
}

/// Exporta en JSON los datos de la cuenta (acceso GDPR).
///
/// Incluye perfil, datos sincronizados, contenido comunitario propio y las
/// marcas (guardados y estrellas). No
/// incluye hashes de contraseña, tokens ni secretos.
///
/// # Errors
/// [`ApiError`] si alguna consulta falla.
pub async fn export_account(state: &AppState, auth: &AuthUser) -> ApiResult<Value> {
    let user = get_me(state, auth).await?;
    let prompts = sync_table_export(&state.pool, "prompts", &auth.user_id).await?;
    let prompt_versions = sync_table_export(&state.pool, "prompt_versions", &auth.user_id).await?;
    let categories = sync_table_export(&state.pool, "categories", &auth.user_id).await?;
    let tags = sync_table_export(&state.pool, "tags", &auth.user_id).await?;
    let prompt_tags = sync_table_export(&state.pool, "prompt_tags", &auth.user_id).await?;

    let prompt_rows = sqlx::query(
        "SELECT cp.id, cp.local_sync_id, cp.source_version_number, cp.title, cp.body,
                cp.excerpt, cp.category, cp.license, cp.status, cp.copy_count, cp.star_count,
                cp.published_at, cp.updated_at, cp.removed_at,
                COALESCE(array_agg(t.tag ORDER BY t.tag) FILTER (WHERE t.tag IS NOT NULL), '{}') AS tags
         FROM community_prompts cp
         LEFT JOIN community_prompt_tags t ON t.community_prompt_id = cp.id
         WHERE cp.author_id = $1
         GROUP BY cp.id
         ORDER BY cp.published_at ASC",
    )
    .bind(&auth.user_id)
    .fetch_all(&state.pool)
    .await?;
    let mut community_prompts = Vec::with_capacity(prompt_rows.len());
    for row in prompt_rows {
        let published_at: OffsetDateTime = row.try_get("published_at")?;
        let updated_at: OffsetDateTime = row.try_get("updated_at")?;
        let removed_at: Option<OffsetDateTime> = row.try_get("removed_at")?;
        let tags: Vec<String> = row.try_get("tags")?;
        let category: Option<String> = row.try_get("category")?;
        community_prompts.push(json!({
            "id": row.try_get::<String, _>("id")?,
            "localSyncId": row.try_get::<String, _>("local_sync_id")?,
            "sourceVersionNumber": row.try_get::<i32, _>("source_version_number")?,
            "title": row.try_get::<String, _>("title")?,
            "body": row.try_get::<String, _>("body")?,
            "excerpt": row.try_get::<String, _>("excerpt")?,
            "category": category,
            "license": row.try_get::<String, _>("license")?,
            "status": row.try_get::<String, _>("status")?,
            "copyCount": row.try_get::<i32, _>("copy_count")?,
            "starCount": row.try_get::<i32, _>("star_count")?,
            "publishedAt": format_ts(published_at),
            "updatedAt": format_ts(updated_at),
            "removedAt": removed_at.map(format_ts),
            "tags": tags,
        }));
    }

    let report_rows = sqlx::query(
        "SELECT id, community_prompt_id, reason, detail, severity, status, created_at, resolved_at
         FROM reports WHERE reporter_user_id = $1
         ORDER BY created_at ASC",
    )
    .bind(&auth.user_id)
    .fetch_all(&state.pool)
    .await?;
    let mut reports = Vec::with_capacity(report_rows.len());
    for row in report_rows {
        let created_at: OffsetDateTime = row.try_get("created_at")?;
        let resolved_at: Option<OffsetDateTime> = row.try_get("resolved_at")?;
        reports.push(json!({
            "id": row.try_get::<String, _>("id")?,
            "communityPromptId": row.try_get::<String, _>("community_prompt_id")?,
            "reason": row.try_get::<String, _>("reason")?,
            "detail": row.try_get::<Option<String>, _>("detail")?,
            "severity": row.try_get::<String, _>("severity")?,
            "status": row.try_get::<String, _>("status")?,
            "createdAt": format_ts(created_at),
            "resolvedAt": resolved_at.map(format_ts),
        }));
    }

    let saved = marks_export(&state.pool, "community_saves", &auth.user_id).await?;
    let starred = marks_export(&state.pool, "community_stars", &auth.user_id).await?;

    Ok(json!({
        "exportedAt": format_ts(now_utc()),
        "user": user,
        "sync": {
            "prompts": prompts,
            "promptVersions": prompt_versions,
            "categories": categories,
            "tags": tags,
            "promptTags": prompt_tags,
        },
        "community": {
            "prompts": community_prompts,
            "reports": reports,
            "saved": saved,
            "starred": starred,
        },
    }))
}

/// Elimina la cuenta del usuario.
///
/// El contenido público ya publicado se conserva anonimizado (autor eliminado);
/// el resto de datos personales se borra en cascada y las sesiones quedan
/// invalidadas. El evento de auditoría no conserva el email.
///
/// # Errors
/// [`ApiError`] si la transacción falla.
pub async fn delete_account(state: &AppState, auth: &AuthUser) -> ApiResult<()> {
    let mut tx = state.pool.begin().await?;
    release_stars(&mut tx, &auth.user_id).await?;
    let anonymized = sqlx::query(
        "UPDATE community_prompts
         SET author_id = NULL, author_name = 'Cuenta eliminada'
         WHERE author_id = $1",
    )
    .bind(&auth.user_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();

    // Borra users: cascada sobre sesiones, tokens, sync, copias; SET NULL en
    // reportes/moderación/auditoría y autoría ya anonimizada arriba.
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(&auth.user_id)
        .execute(&mut *tx)
        .await?;

    record_audit(
        &mut tx,
        None,
        "user",
        "account.deleted",
        Some("user"),
        Some(&auth.user_id),
        Some(json!({ "anonymizedPrompts": anonymized })),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
