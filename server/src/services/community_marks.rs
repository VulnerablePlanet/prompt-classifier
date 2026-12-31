//! Guardados, estrellas y colecciones personales del catálogo (ADR-046).
//!
//! Guardar es un marcador privado; la estrella suma a un contador público. Las
//! dos marcas son independientes e idempotentes. La estrella del propio autor
//! se registra, pero no cuenta: nadie puede inflar sus publicaciones.

use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, Row};
use time::OffsetDateTime;

use crate::error::{ApiError, ApiResult};
use crate::services::community::{
    decode_offset, load_tags_map, next_cursor, not_found, page_limit, row_to_summary,
    CommunityPromptSummary, ViewerMarks, SUMMARY_COLUMNS,
};
use crate::state::AppState;
use crate::time_utils::{format_ts, now_utc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Save,
    Star,
}

impl Mark {
    const fn table(self) -> &'static str {
        match self {
            Self::Save => "community_saves",
            Self::Star => "community_stars",
        }
    }
}

/// Estado de las marcas del usuario sobre un prompt tras una operación.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptMarks {
    pub saved: bool,
    pub starred: bool,
    pub star_count: i64,
}

async fn read_marks(conn: &mut PgConnection, user_id: &str, id: &str) -> ApiResult<PromptMarks> {
    let row = sqlx::query(
        "SELECT cp.star_count,
                EXISTS (SELECT 1 FROM community_saves m
                        WHERE m.user_id = $2 AND m.community_prompt_id = cp.id) AS saved,
                EXISTS (SELECT 1 FROM community_stars m
                        WHERE m.user_id = $2 AND m.community_prompt_id = cp.id) AS starred
         FROM community_prompts cp WHERE cp.id = $1",
    )
    .bind(id)
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await?;
    Ok(PromptMarks {
        saved: row.try_get("saved")?,
        starred: row.try_get("starred")?,
        star_count: i64::from(row.try_get::<i32, _>("star_count")?),
    })
}

/// Pone o quita una marca de forma idempotente.
///
/// Marcar exige que el prompt siga publicado; desmarcar no, para que siempre se
/// pueda limpiar la propia lista.
///
/// # Errors
/// [`ApiError`] 404 si el prompt no existe (o, al marcar, si no está publicado).
pub async fn set_mark(
    state: &AppState,
    user_id: &str,
    id: &str,
    mark: Mark,
    active: bool,
) -> ApiResult<PromptMarks> {
    let mut tx = state.pool.begin().await?;
    // Serializa las marcas del mismo prompt: el contador se actualiza después.
    let Some(row) = sqlx::query(
        "SELECT author_id, status FROM community_prompts WHERE id = $1 FOR NO KEY UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Err(not_found());
    };
    let author_id: Option<String> = row.try_get("author_id")?;
    let status: String = row.try_get("status")?;
    if active && status != "published" {
        return Err(not_found());
    }

    let table = mark.table();
    let changed = if active {
        sqlx::query(&format!(
            "INSERT INTO {table} (user_id, community_prompt_id, created_at)
             VALUES ($1, $2, $3) ON CONFLICT DO NOTHING"
        ))
        .bind(user_id)
        .bind(id)
        .bind(now_utc())
        .execute(&mut *tx)
        .await?
    } else {
        sqlx::query(&format!(
            "DELETE FROM {table} WHERE user_id = $1 AND community_prompt_id = $2"
        ))
        .bind(user_id)
        .bind(id)
        .execute(&mut *tx)
        .await?
    }
    .rows_affected()
        == 1;

    if changed && mark == Mark::Star && author_id.as_deref() != Some(user_id) {
        sqlx::query("UPDATE community_prompts SET star_count = star_count + $2 WHERE id = $1")
            .bind(id)
            .bind(if active { 1_i32 } else { -1_i32 })
            .execute(&mut *tx)
            .await?;
    }
    let marks = read_marks(&mut tx, user_id, id).await?;
    tx.commit().await?;
    Ok(marks)
}

/// Descuenta las estrellas que dio una cuenta antes de borrarla: las filas caen
/// en cascada, pero el contador está denormalizado.
///
/// # Errors
/// [`sqlx::Error`] si la consulta falla.
pub async fn release_stars(conn: &mut PgConnection, user_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE community_prompts cp SET star_count = cp.star_count - 1
         FROM community_stars s
         WHERE s.user_id = $1 AND s.community_prompt_id = cp.id
           AND cp.author_id IS DISTINCT FROM $1",
    )
    .bind(user_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Collection {
    Published,
    Saved,
    Starred,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionQuery {
    pub limit: Option<i64>,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionItem {
    pub id: String,
    /// Cuándo se publicó, guardó o marcó con estrella.
    pub added_at: String,
    /// `published`; `unavailable` en guardados y estrellas que ya no se pueden
    /// ver; `hidden` o `pending_review` solo en las publicaciones propias.
    pub status: String,
    /// `null` si ya no está disponible: lo retirado no se sigue mostrando.
    pub prompt: Option<CommunityPromptSummary>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionPage {
    pub items: Vec<CollectionItem>,
    pub next_cursor: Option<String>,
}

/// Lista una colección personal, de lo más reciente a lo más antiguo.
///
/// # Errors
/// [`ApiError`] de validación de paginación o interno.
pub async fn list_collection(
    state: &AppState,
    user_id: &str,
    collection: Collection,
    query: CollectionQuery,
) -> ApiResult<CollectionPage> {
    let limit = page_limit(query.limit)?;
    let offset = match query.cursor.as_deref() {
        None | Some("") => 0,
        Some(raw) => decode_offset(raw)?,
    };
    let (added_at, source) = match collection {
        Collection::Published => (
            "cp.published_at",
            "community_prompts cp WHERE cp.author_id = $1 AND cp.status <> 'removed'",
        ),
        Collection::Saved => (
            "m.created_at",
            "community_saves m JOIN community_prompts cp ON cp.id = m.community_prompt_id
             WHERE m.user_id = $1",
        ),
        Collection::Starred => (
            "m.created_at",
            "community_stars m JOIN community_prompts cp ON cp.id = m.community_prompt_id
             WHERE m.user_id = $1",
        ),
    };
    let sql = format!(
        "SELECT {SUMMARY_COLUMNS}, cp.status, {added_at} AS added_at
         FROM {source}
         ORDER BY added_at DESC, cp.id DESC
         LIMIT $2 OFFSET $3"
    );
    let rows = sqlx::query(&sql)
        .bind(user_id)
        .bind(limit.saturating_add(1))
        .bind(offset)
        .fetch_all(&state.pool)
        .await?;

    let next_cursor = next_cursor(rows.len(), limit, offset);
    let rows: Vec<_> = rows
        .into_iter()
        .take(usize::try_from(limit).unwrap_or(0))
        .collect();
    let ids: Vec<String> = rows
        .iter()
        .map(|row| row.try_get("id"))
        .collect::<Result<_, _>>()?;
    let mut tags = load_tags_map(&state.pool, &ids).await?;
    let mut viewer = viewer_marks(state, Some(user_id), &ids).await?;

    let mut items = Vec::with_capacity(rows.len());
    for (row, id) in rows.iter().zip(ids) {
        let added_at: OffsetDateTime = row.try_get("added_at")?;
        let status: String = row.try_get("status")?;
        let visible = collection == Collection::Published || status == "published";
        let prompt = if visible {
            Some(row_to_summary(
                row,
                tags.remove(&id).unwrap_or_default(),
                viewer.remove(&id),
            )?)
        } else {
            None
        };
        items.push(CollectionItem {
            id,
            added_at: format_ts(added_at),
            status: if visible {
                status
            } else {
                "unavailable".to_string()
            },
            prompt,
        });
    }
    Ok(CollectionPage { items, next_cursor })
}

/// Marcas del visitante para una página de resultados; vacío si es anónimo.
///
/// # Errors
/// [`ApiError`] interno si la consulta falla.
pub async fn viewer_marks(
    state: &AppState,
    user_id: Option<&str>,
    ids: &[String],
) -> ApiResult<std::collections::HashMap<String, ViewerMarks>> {
    let mut out = std::collections::HashMap::new();
    let Some(user_id) = user_id else {
        return Ok(out);
    };
    if ids.is_empty() {
        return Ok(out);
    }
    let rows = sqlx::query(
        "SELECT cp.id,
                (cp.author_id IS NOT DISTINCT FROM $2) AS is_author,
                (sv.user_id IS NOT NULL) AS saved,
                (st.user_id IS NOT NULL) AS starred
         FROM community_prompts cp
         LEFT JOIN community_saves sv ON sv.community_prompt_id = cp.id AND sv.user_id = $2
         LEFT JOIN community_stars st ON st.community_prompt_id = cp.id AND st.user_id = $2
         WHERE cp.id = ANY($1)",
    )
    .bind(ids.to_vec())
    .bind(user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;
    for row in rows {
        out.insert(
            row.try_get("id")?,
            ViewerMarks {
                saved: row.try_get("saved")?,
                starred: row.try_get("starred")?,
                is_author: row.try_get("is_author")?,
            },
        );
    }
    Ok(out)
}
